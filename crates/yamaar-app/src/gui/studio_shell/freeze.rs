//! The shell's side of Freeze / Bounce in place (`MockProject::freezeTrack / bounceTrack` of the original): renders one
//! track alone on a worker thread (the same offline renderer as the Render page, never the audio thread), then puts the
//! result into the project as one undo step. What is rendered is `yamaar_engine::track_render`.

use super::*;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use yamaar_engine::export::{
    run_export, run_export_with, ExportControl, ExportOutcome, ExportSettings,
};
use yamaar_model::{Asset, Clip, Track, TrackKind};
use yamaar_ui::app::TrackRenderRequest;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mode {
    Freeze,
    BounceNew,
    BounceReplace,
}

/// A running track render.
pub(super) struct TrackJob {
    control: Arc<ExportControl>,
    result: mpsc::Receiver<Result<ExportOutcome, String>>,
    track: i64,
    mode: Mode,
    start: f64,
    /// The track's clips when the render began: a render of something that has changed since is not used.
    snapshot: String,
}

fn snapshot(p: &yamaar_model::Project, track: i64) -> String {
    let t = p.tracks.iter().find(|t| t.id == track);
    format!(
        "{:?}|{:?}|{:?}",
        p.clips
            .iter()
            .filter(|c| c.track_id == track)
            .collect::<Vec<_>>(),
        t.map(|t| (&t.effects, t.is_frozen())),
        yamaar_model::tempo::Clock::of(p)
    )
}

impl StudioShell {
    pub fn pump_track_render(&mut self) {
        self.drive_track_render();
    }

    pub(super) fn track_render_running(&self) -> bool {
        self.track_job.is_some()
    }

    pub(super) fn drive_track_render(&mut self) {
        let reqs = std::mem::take(&mut self.app.track_render_requests);
        for r in reqs {
            match r {
                TrackRenderRequest::Freeze(t) => self.start_track_job(t, Mode::Freeze),
                TrackRenderRequest::Bounce { track, replace } => self.start_track_job(
                    track,
                    if replace {
                        Mode::BounceReplace
                    } else {
                        Mode::BounceNew
                    },
                ),
                TrackRenderRequest::Unfreeze(t) => self.unfreeze(t),
                TrackRenderRequest::Cancel => match &self.track_job {
                    Some(j) => {
                        j.control.request_cancel();
                        self.app.studio.status_message = "Cancelling the render ...".into();
                    }
                    None => self.app.studio.status_message = "No render is running.".into(),
                },
            }
            self.dirty = true;
        }
        self.poll_track_job();
    }

    fn say(&mut self, text: impl Into<String>) {
        self.app.studio.status_message = text.into();
        self.dirty = true;
    }

    fn start_track_job(&mut self, track: i64, mode: Mode) {
        if self.track_job.is_some() {
            return self
                .say("A track is already being rendered. Wait for it or use \"Cancel render\".");
        }
        if self.is_recording() {
            return self.say("Stop recording before freezing or bouncing a track.");
        }
        self.sync_edits();
        let Some(p) = self.app.manager.as_ref().map(|m| m.project()).cloned() else {
            return self.say("There is no project open.");
        };
        if let Err(e) = yamaar_engine::track_render::check(
            &p,
            track,
            mode == Mode::Freeze,
            mode == Mode::BounceReplace,
        ) {
            return self.say(e);
        }
        let (iso, start, end) = match yamaar_engine::track_render::isolated_project(&p, track) {
            Ok(x) => x,
            Err(e) => return self.say(e),
        };
        let dir = crate::recording::recordings_folder(
            self.project_path.as_deref().map(std::path::Path::new),
            &p.id,
        );
        let dir: PathBuf = dir
            .parent()
            .and_then(|d| d.parent())
            .map(|d| d.join("Renders").join(dir.file_name().unwrap_or_default()))
            .unwrap_or(dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.say(format!(
                "The Renders folder could not be created: {} ({e})",
                dir.display()
            ));
        }
        let mut n = 1;
        let path = loop {
            let f = dir.join(format!("track-{track}-{n}.wav"));
            if !f.exists() {
                break f;
            }
            n += 1;
        };
        let mut s = ExportSettings::new(path);
        s.sample_format = yamaar_media::SampleFormat::Float32;
        s.sample_rate = 48000;
        s.start_beat = start;
        s.end_beat = Some(end);
        s.normalise = false;
        s.include_tail = true;
        s.max_tail_seconds = 10.0;
        s.overwrite = true;
        let control = Arc::new(ExportControl::new());
        let (tx, rx) = mpsc::channel();
        let (c, pd) = (control.clone(), self.project_dir());
        std::thread::spawn(move || {
            let (srcs, _r) = crate::assets::load_assets(&iso, &pd, None);
            let result = match crate::plugins::for_project(&iso) {
                Some(reg) if crate::plugins::has_plugin_effects(&iso) => {
                    let prov = crate::plugins::render_provider(&reg, &c);
                    run_export_with(&iso, &srcs, &s, &c, Some(&prov))
                }
                _ => run_export(&iso, &srcs, &s, &c),
            };
            let _ = tx.send(result);
        });
        let name = p
            .tracks
            .iter()
            .find(|t| t.id == track)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        self.say(format!("Rendering '{name}' ..."));
        self.track_job = Some(TrackJob {
            control,
            result: rx,
            track,
            mode,
            start,
            snapshot: snapshot(&p, track),
        });
    }

    fn poll_track_job(&mut self) {
        let Some(job) = self.track_job.as_ref() else {
            return;
        };
        let got = match job.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The render stopped unexpectedly.".to_string())
            }
            Ok(r) => r,
        };
        let Some(job) = self.track_job.take() else {
            return; // the job was cancelled in the meantime: nothing to finish
        };
        self.dirty = true;
        let out = match got {
            Err(e) => return self.say(format!("The render failed: {e}")),
            Ok(o) if o.cancelled => {
                let _ = std::fs::remove_file(&o.path);
                return self.say("The render was cancelled. Nothing changed.");
            }
            Ok(o) => o,
        };
        self.sync_edits();
        let Some(p) = self.app.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        if snapshot(p, job.track) != job.snapshot {
            let _ = std::fs::remove_file(&out.path);
            return self.say("The track changed while it was rendered. The result was discarded; render it again.");
        }
        let beats = self.app.studio.view.playhead_beats;
        let Some(note) = self.app.edit_project(|p| apply_render(p, &job, &out)) else {
            return; // refused: the status line says why and the project is as it was
        };
        let note = match out.warnings.first() {
            Some(w) => format!("{note} Warning: {w}"),
            None => note,
        };
        self.after_project_edit(note, beats);
    }

    /// The project was changed by one recorded step (and is on screen): the engine plays it, the playhead stays.
    fn after_project_edit(&mut self, note: String, beats: f64) {
        self.sync_edits();
        self.app.set_playhead(beats, false);
        self.say(note);
    }

    fn unfreeze(&mut self, track: i64) {
        if self.track_job.as_ref().is_some_and(|j| j.track == track) {
            return self.say("Wait for the render to finish (or cancel it) first.");
        }
        self.sync_edits();
        let Some(p) = self.app.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        let Some(ti) = p.tracks.iter().position(|t| t.id == track) else {
            return;
        };
        if p.tracks[ti].freeze_clip_id().is_none() {
            let n = p.tracks[ti].name.clone();
            return self.say(format!("'{n}' is not frozen."));
        }
        let name = p.tracks[ti].name.clone();
        let beats = self.app.studio.view.playhead_beats;
        if self
            .app
            .edit_project(|p| {
                let Some(ti) = p.tracks.iter().position(|t| t.id == track) else {
                    return;
                };
                let Some(rendered) = p.tracks[ti].freeze_clip_id() else {
                    return;
                };
                let own = p.tracks[ti].freeze_clips();
                p.tracks[ti].clear_freeze();
                if let Some(k) = p.clips.iter().position(|c| c.id == rendered) {
                    p.clips.remove(k);
                }
                p.clips.extend(own);
            })
            .is_none()
        {
            return; // refused: the status line says why and the project is as it was
        }
        self.after_project_edit(format!("Unfroze '{name}'."), beats);
    }
}

/// Puts a finished render into the project. Returns what the status line says.
fn apply_render(p: &mut yamaar_model::Project, job: &TrackJob, out: &ExportOutcome) -> String {
    let Some(ti) = p.tracks.iter().position(|t| t.id == job.track) else {
        let _ = std::fs::remove_file(&out.path);
        return "The track no longer exists. The render was discarded.".into();
    };
    let clock = yamaar_model::tempo::Clock::of(p);
    let len_beats = clock.beat(clock.seconds(job.start) + out.duration_seconds) - job.start;
    let mut n = p.assets.len() + 1;
    while p.assets.iter().any(|a| a.id == format!("asset-{n}")) {
        n += 1;
    }
    let asset = format!("asset-{n}");
    p.assets.push(Asset {
        id: asset.clone(),
        storage: "absolute".into(),
        path: out.path.display().to_string(),
        relative_path: String::new(),
        sample_rate: out.sample_rate as f64,
        duration_seconds: out.duration_seconds,
        channels: out.channels as i64,
        raw: yamaar_core::Obj::new(),
    });
    let next_clip = p
        .clips
        .iter()
        .map(|c| c.id)
        .chain(p.tracks.iter().flat_map(|t| t.freeze_clips()).map(|c| c.id))
        .max()
        .unwrap_or(0)
        + 1;
    let name = p.tracks[ti].name.clone();
    let mut rendered = Clip::new_audio(next_clip, job.track, &asset, job.start, len_beats);
    rendered.name = name.clone();
    match job.mode {
        Mode::Freeze | Mode::BounceReplace => {
            let own: Vec<Clip> = p
                .clips
                .iter()
                .filter(|c| c.track_id == job.track)
                .cloned()
                .collect();
            p.clips.retain(|c| c.track_id != job.track);
            p.clips.push(rendered);
            if job.mode == Mode::Freeze {
                p.tracks[ti].set_freeze(next_clip, &own);
                format!("Froze '{name}'.")
            } else {
                // the effects are in the rendered audio: they are switched off so that they are not applied twice
                for e in &mut p.tracks[ti].effects {
                    e.bypassed = true;
                }
                format!("Bounced '{name}' in place.")
            }
        }
        Mode::BounceNew => {
            let id = p.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let src = p.tracks[ti].clone();
            let mut t = Track::new(id, &format!("{name} (bounced)"), TrackKind::Audio);
            t.colour = src.colour;
            t.parent_id = src.parent_id;
            t.volume = src.volume;
            t.pan = src.pan;
            t.sends = src.sends.clone();
            for k in ["automation", "panAutomation"] {
                if let Some(v) = src.raw.get(k) {
                    t.raw.set(k, v.clone());
                }
            }
            rendered.track_id = id;
            p.clips.push(rendered);
            let at = p
                .tracks
                .iter()
                .position(|t| t.kind == TrackKind::Master)
                .unwrap_or(p.tracks.len());
            p.tracks.insert(at, t);
            // the source is muted so that the bounce is not heard twice
            p.tracks[ti].mute = true;
            format!("Bounced '{name}' to a new track.")
        }
    }
}
