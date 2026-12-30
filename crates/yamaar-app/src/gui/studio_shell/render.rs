//! The shell's side of the Render page: turns a checked form into an export, runs it on a worker thread (never the
//! audio thread), follows its progress and shows the result. The export itself is `yamaar_engine::export`; the page is
//! `yamaar_ui::render_page`.

use super::*;
use crate::export_summary::{describe, STATE_FAILED};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use yamaar_engine::export::{
    run_export, run_export_with, run_stem_export_with, stem_path, stem_tracks, ExportControl,
    ExportOutcome, ExportSettings, FileFormat, StemExportResult, StemSettings,
};
use yamaar_ui::render_page::{RenderForm, RenderRequest};

/// A running export: its cancel flag and progress, and the channel its result arrives on.
pub(super) struct ExportJob {
    control: Arc<ExportControl>,
    result: mpsc::Receiver<JobResult>,
    settings: ExportSettings,
}

/// What a finished export worker hands back: one mix, or one file per track.
pub(super) enum JobResult {
    Mix(Result<ExportOutcome, String>),
    Stems(Result<StemExportResult, String>),
}

/// The stem settings a checked form stands for: the file name (without its extension) prefixes every stem file.
pub fn stem_settings_from_form(form: &RenderForm, folder: PathBuf) -> StemSettings {
    let typed = std::path::Path::new(&form.file_name)
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    StemSettings {
        export: settings_from_form(form, folder.join("stems"), true),
        folder,
        prefix: format!("{typed} - "),
        track_ids: None,
    }
}

/// `~` and `~/x` start at the user's home folder (`HOME`, or `USERPROFILE` on Windows).
pub fn expand_home(text: &str) -> PathBuf {
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match (text, home()) {
        ("~", Some(h)) => PathBuf::from(h),
        (t, Some(h)) if t.starts_with("~/") || t.starts_with("~\\") => {
            PathBuf::from(h).join(&t[2..])
        }
        _ => PathBuf::from(text),
    }
}

/// The export settings a checked form stands for, for the file `path`.
pub fn settings_from_form(form: &RenderForm, path: PathBuf, overwrite: bool) -> ExportSettings {
    let format = FileFormat::ALL[form.format.min(FileFormat::ALL.len() - 1)];
    let depths = format.sample_formats();
    let mut s = ExportSettings::new(path);
    s.format = format;
    if format.is_lossy() {
        // the list holds bit rates
        let rates = yamaar_engine::export::LOSSY_KBPS;
        s.lossy_kbps = rates[form.depth.min(rates.len() - 1)];
        s.sample_format = depths[0];
    } else {
        s.sample_format = depths[form.depth.min(depths.len() - 1)];
    }
    s.sample_rate = form.rate;
    s.mono = form.mono;
    s.start_beat = form.start_beat;
    s.end_beat = form.end_beat;
    s.normalise = form.normalise;
    s.dither = form.dither;
    s.include_tail = form.tail;
    s.max_tail_seconds = form.max_tail_seconds as f64;
    s.overwrite = overwrite;
    s
}

impl StudioShell {
    /// Carries out the Render page's requests and follows a running export. Called every frame.
    pub(super) fn drive_render(&mut self) {
        // "Show in folder" from the Dashboard's Last Export card: the folder that holds the exported file
        for path in std::mem::take(&mut self.app.reveal_requests) {
            let file = std::path::Path::new(&path);
            let folder = file.parent().unwrap_or(file);
            if let Err(e) = (self.folder_opener)(folder) {
                self.app.dashboard.notice = e;
            }
        }
        let st = &mut self.app.studio;
        st.render.follow_project_name(&st.project_name);
        for r in self.app.take_render_requests() {
            match r {
                RenderRequest::Start { form, overwrite } => self.start_export(form, overwrite),
                RenderRequest::BrowseDestination => self.start_dialog(
                    super::DialogFor::RenderFolder,
                    crate::file_dialog::Kind::Folder,
                    "Choose the destination folder",
                ),
                RenderRequest::Cancel => {
                    if let Some(j) = &self.export {
                        j.control.request_cancel();
                    }
                }
            }
            self.dirty = true;
        }
        self.poll_export();
    }

    /// One frame of Render page work now (tests and hosts without a window loop).
    pub fn pump_render(&mut self) {
        self.drive_render();
    }

    /// True while an export runs (the event loop then wakes up often enough to show its progress).
    pub(super) fn export_running(&self) -> bool {
        self.export.is_some()
    }

    fn fail(&mut self, why: &str) {
        self.app
            .studio
            .render
            .finish_error(STATE_FAILED, &format!("Export failed:\n{why}"));
    }

    fn start_export(&mut self, form: RenderForm, overwrite: bool) {
        if self.export.is_some() {
            self.app
                .studio
                .render
                .finish_error("An export is already running.", "");
            return;
        }
        let Some(project) = self.app.manager.as_ref().map(|m| m.project()).cloned() else {
            self.fail(
                "There is no project file open, so nothing can be rendered. Open a project first.",
            );
            return;
        };
        let dir = expand_home(form.destination.trim());
        if dir.is_file() {
            self.app
                .studio
                .render
                .finish_error("The destination is a file, not a folder.", "");
            return;
        }
        if form.stems {
            self.start_stems(form, project, dir, overwrite);
            return;
        }
        let path = dir.join(&form.file_name);
        if path.exists() && !overwrite {
            self.app
                .studio
                .render
                .ask_replace(form, &path.display().to_string());
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.fail(&format!(
                "The destination folder could not be created: {} ({e})",
                dir.display()
            ));
            return;
        }
        let settings = settings_from_form(&form, path, overwrite);
        let control = Arc::new(ExportControl::new());
        let (tx, rx) = mpsc::channel();
        let (c, s, project_dir) = (control.clone(), settings.clone(), self.project_dir());
        std::thread::spawn(move || {
            let (srcs, _report) = crate::assets::load_assets(&project, &project_dir, None);
            // hosted plug-ins render in their own independent instances (what the live ones sound like now)
            let result = match crate::plugins::for_project(&project) {
                Some(reg) if crate::plugins::has_plugin_effects(&project) => {
                    let prov = crate::plugins::render_provider(&reg, &c);
                    run_export_with(&project, &srcs, &s, &c, Some(&prov))
                }
                _ => run_export(&project, &srcs, &s, &c),
            };
            let _ = tx.send(JobResult::Mix(result));
        });
        self.app.studio.render.begin();
        self.export = Some(ExportJob {
            control,
            result: rx,
            settings,
        });
    }

    /// One file per track into `dir` (see `yamaar_engine::export::run_stem_export`).
    fn start_stems(
        &mut self,
        form: RenderForm,
        project: yamaar_model::Project,
        dir: PathBuf,
        overwrite: bool,
    ) {
        let ss = stem_settings_from_form(&form, dir.clone());
        let tracks = stem_tracks(&project);
        if tracks.is_empty() {
            self.fail("No track has a clip, so there are no stems to write.");
            return;
        }
        let existing: Vec<PathBuf> = tracks
            .iter()
            .map(|t| stem_path(&ss, t))
            .filter(|p| p.exists())
            .collect();
        if !existing.is_empty() && !overwrite {
            let text = format!(
                "{} of {} stem files already exist in {} (for example {}).",
                existing.len(),
                tracks.len(),
                dir.display(),
                existing[0]
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            );
            self.app.studio.render.ask_replace(form, &text);
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.fail(&format!(
                "The destination folder could not be created: {} ({e})",
                dir.display()
            ));
            return;
        }
        let settings = ss.export.clone();
        let control = Arc::new(ExportControl::new());
        let (tx, rx) = mpsc::channel();
        let (c, project_dir) = (control.clone(), self.project_dir());
        std::thread::spawn(move || {
            let (srcs, _report) = crate::assets::load_assets(&project, &project_dir, None);
            let result = match crate::plugins::for_project(&project) {
                Some(reg) if crate::plugins::has_plugin_effects(&project) => {
                    let prov = crate::plugins::render_provider(&reg, &c);
                    run_stem_export_with(&project, &srcs, &ss, &c, Some(&prov))
                }
                _ => run_stem_export_with(&project, &srcs, &ss, &c, None),
            };
            let _ = tx.send(JobResult::Stems(result));
        });
        self.app.studio.render.begin();
        self.export = Some(ExportJob {
            control,
            result: rx,
            settings,
        });
    }

    fn poll_export(&mut self) {
        let Some(job) = self.export.as_ref() else {
            return;
        };
        let p = job.control.progress();
        match job.result.try_recv() {
            Ok(result) => {
                let (state, summary, written, failed) = match &result {
                    JobResult::Mix(r) => {
                        let (st, su) = describe(r, &job.settings);
                        (st, su, matches!(r, Ok(o) if !o.cancelled), r.is_err())
                    }
                    JobResult::Stems(r) => {
                        let (st, su) = crate::export_summary::describe_stems(r, &job.settings);
                        (
                            st,
                            su,
                            matches!(r, Ok(o) if !o.cancelled && !o.stems.is_empty()),
                            r.is_err(),
                        )
                    }
                };
                if failed {
                    self.app.studio.render.finish_error(&state, &summary);
                } else {
                    self.app.studio.render.finish(&state, &summary);
                }
                self.app.studio.render.progress = if written { 1.0 } else { 0.0 };
                if let JobResult::Mix(r) = &result {
                    let when = yamaar_ui::dashboard::now_secs();
                    if let Some(rec) = crate::export_summary::export_record(r, &job.settings, when)
                    {
                        self.app.record_export(rec);
                    }
                }
                // a stem batch is recorded by its folder, so Show in folder works for it
                if let JobResult::Stems(Ok(o)) = &result {
                    let folder = o.stems.first().and_then(|s| s.path.parent());
                    let seconds: Vec<f64> =
                        o.stems.iter().map(|s| s.outcome.duration_seconds).collect();
                    if let Some(rec) = crate::export_summary::stem_batch_record(
                        folder,
                        &seconds,
                        o.cancelled,
                        yamaar_ui::dashboard::now_secs(),
                    ) {
                        self.app.record_export(rec);
                    }
                }
                self.export = None;
            }
            Err(mpsc::TryRecvError::Empty) => {
                // the stage names follow the shares of the progress bar (render, then write)
                let stage = if p < 0.92 { "Rendering" } else { "Writing" };
                if !self.app.studio.render.state_text.starts_with("Cancelling") {
                    self.app.studio.render.set_progress(p, stage);
                } else {
                    self.app.studio.render.progress = p;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.export = None;
                self.fail("The export stopped unexpectedly.");
            }
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stem_form_prefixes_files_with_the_typed_name() {
        let form = RenderForm {
            file_name: "my song.wav".into(),
            destination: "/x".into(),
            format: 0,
            depth: 1,
            rate: 48000,
            mono: false,
            start_beat: 0.0,
            end_beat: None,
            normalise: false,
            dither: false,
            tail: false,
            max_tail_seconds: 2,
            stems: true,
        };
        let ss = stem_settings_from_form(&form, PathBuf::from("/x"));
        assert_eq!(ss.prefix, "my song - ");
        assert!(ss.track_ids.is_none() && ss.export.overwrite);
        let t = yamaar_engine::export::StemTrack {
            id: 1,
            name: "Kick".into(),
        };
        assert_eq!(
            yamaar_engine::export::stem_path(&ss, &t),
            PathBuf::from("/x/my song - Kick.wav")
        );
    }

    #[test]
    fn form_maps_to_engine_settings() {
        let form = RenderForm {
            file_name: "a.aiff".into(),
            destination: "/x".into(),
            format: 1,
            depth: 2,
            rate: 96000,
            mono: true,
            start_beat: 4.0,
            end_beat: Some(8.0),
            normalise: false,
            dither: false,
            tail: true,
            max_tail_seconds: 20,
            stems: false,
        };
        let s = settings_from_form(&form, PathBuf::from("/x/a.aiff"), true);
        assert_eq!(s.format, FileFormat::Aiff);
        assert_eq!(s.sample_format, yamaar_media::SampleFormat::Pcm32);
        assert_eq!(
            (s.sample_rate, s.mono, s.max_tail_seconds),
            (96000, true, 20.0)
        );
        assert_eq!(
            (s.start_beat, s.end_beat, s.overwrite),
            (4.0, Some(8.0), true)
        );
    }

    #[test]
    fn home_is_expanded_only_for_a_leading_tilde() {
        std::env::set_var("HOME", "/home/u");
        assert_eq!(expand_home("~"), PathBuf::from("/home/u"));
        assert_eq!(expand_home("~/Music/x"), PathBuf::from("/home/u/Music/x"));
        assert_eq!(expand_home("/a/~/b"), PathBuf::from("/a/~/b"));
        assert_eq!(expand_home("~x"), PathBuf::from("~x"));
    }
}
