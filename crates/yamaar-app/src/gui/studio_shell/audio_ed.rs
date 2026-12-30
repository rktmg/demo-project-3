//! The Audio Editor's host side: decodes the edited clip's file (waveform peaks + the audio), and carries out what the
//! editor asks for — Normalize (peak of the processed audio), tempo detection, play / loop and the spectrum.

use super::*;
use std::sync::Arc;
use yamaar_engine::clip_edit::{detect_tempo, ClipEdit};
use yamaar_media::AudioBuffer;
use yamaar_ui::app::{AudioHostResult, AudioRequest};
use yamaar_ui::arrangement::AudioEdit;
use yamaar_ui::audioeditor::{FileWave, Spectrum};

pub(super) type SpecJob = (
    i64,
    AudioEdit,
    f64,
    std::sync::mpsc::Receiver<Option<Spectrum>>,
);

/// Audio playing from the editor: the preview player on a temporary WAV of the played range.
pub(super) struct AudioPlay {
    preview: crate::preview::Preview,
    clip: i64,
    edit: AudioEdit,
    bpm: f64,
    from: f64,
    to: f64,
}

/// The audio a clip plays with `edit` (`renderClipEdit`).
pub(crate) fn render_edit(
    file: &AudioBuffer,
    edit: &AudioEdit,
    base: Option<ClipEdit>,
    bpm: f64,
) -> Option<AudioBuffer> {
    crate::project_view::edit_from_ui(edit, base).apply(file, bpm)
}

/// Loudest sample of a buffer.
pub(crate) fn peak_of(b: &AudioBuffer) -> f32 {
    b.channels
        .iter()
        .flat_map(|c| c.iter())
        .fold(0.0f32, |m, &v| m.max(v.abs()))
}

/// The spectrum image data of the buffer's channel mix (the original's "L+R" lane).
pub(crate) fn spectrum_of(b: &AudioBuffer) -> Option<Spectrum> {
    use yamaar_dsp::spectrogram::{compute, image_levels, IMAGE_ROWS};
    let frames = b.frames();
    if frames == 0 {
        return None;
    }
    let n = b.channels.len().max(1) as f32;
    let mut mix = vec![0.0f32; frames];
    for ch in &b.channels {
        for (m, v) in mix.iter_mut().zip(ch) {
            *m += v / n;
        }
    }
    let rate = f64::from(b.sample_rate);
    let fft = if rate > 60000.0 { 4096 } else { 2048 };
    let s = compute(&mix, rate, fft, 6000, None)?;
    Some(Spectrum {
        sample_rate: rate,
        hop: s.hop,
        columns: s.columns as usize,
        rows: IMAGE_ROWS,
        levels: image_levels(&s, IMAGE_ROWS),
    })
}

impl StudioShell {
    fn clip_asset(&self, id: i64) -> Option<String> {
        self.app
            .manager
            .as_ref()
            .map(|m| m.project())
            .and_then(|p| p.clips.iter().find(|c| c.id == id))
            .map(|c| c.asset_id.clone())
            .filter(|a| !a.is_empty())
    }

    fn clip_base_edit(&self, id: i64) -> Option<ClipEdit> {
        self.app
            .manager
            .as_ref()
            .map(|m| m.project())
            .and_then(|p| p.clips.iter().find(|c| c.id == id))
            .and_then(|c| ClipEdit::from_clip_raw(&c.raw))
    }

    /// The decoded file of the clip, when it is the one loaded.
    fn clip_buffer(&self, id: i64) -> Option<Arc<AudioBuffer>> {
        let asset = self.clip_asset(id)?;
        self.audio_buf
            .as_ref()
            .filter(|(a, _)| *a == asset)
            .map(|(_, b)| b.clone())
    }

    /// The Audio Editor's waveform: decodes the file of the edited clip on a thread and hands the peaks over; then carries out
    /// the editor's requests.
    pub(super) fn drive_audio_editor(&mut self) {
        if let Some((id, asset, rx)) = self.audio_wave_rx.as_ref() {
            let (id, asset) = (*id, asset.clone());
            let res = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err("waveform unavailable".to_string()))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(r) = res {
                self.audio_wave_rx = None;
                let r = r.map(|(w, buf)| {
                    self.audio_waves.insert(asset.clone(), w.clone());
                    self.audio_buf = Some((asset.clone(), buf));
                    w
                });
                self.app.set_audio_wave(id, r);
                self.dirty = true;
            }
        } else if let Some(id) = self.app.audio_wave_wanted() {
            self.start_wave_decode(id);
        }
        self.drive_audio_requests();
        self.drive_audio_jobs();
        self.drive_audio_play();
    }

    fn start_wave_decode(&mut self, id: i64) {
        let asset = self.clip_asset(id);
        let (Some(asset), Some(p)) = (asset, self.app.manager.as_ref().map(|m| m.project())) else {
            self.app
                .set_audio_wave(id, Err("This clip has no audio file.".into()));
            self.dirty = true;
            return;
        };
        // the cached waveform is only used while the decoded audio of that file is loaded too
        if let (Some(w), true) = (
            self.audio_waves.get(&asset),
            self.audio_buf.as_ref().is_some_and(|(a, _)| *a == asset),
        ) {
            let w = w.clone();
            self.app.set_audio_wave(id, Ok(w));
            self.dirty = true;
            return;
        }
        let dir = self
            .project_path
            .as_ref()
            .and_then(|f| std::path::Path::new(f).parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let proj = p.clone();
        let a2 = asset.clone();
        let name = proj
            .asset(&asset)
            .map(|a| {
                std::path::Path::new(&a.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = crate::assets::read_asset(&proj, &dir, &a2).and_then(|b| {
                let peaks = yamaar_media::peaks::peaks(&b, yamaar_media::peaks::PEAKS);
                if peaks.is_empty() || b.sample_rate == 0 {
                    Err("no audio data".to_string())
                } else {
                    let mut w = FileWave::new(
                        b.frames() as f64 / f64::from(b.sample_rate),
                        Arc::new(peaks),
                    );
                    w.sample_rate = b.sample_rate;
                    w.channels = b.channels.len();
                    w.name = name;
                    w.peak = peak_of(&b);
                    if b.channels.len() >= 2 {
                        w.lanes = b.channels[..2]
                            .iter()
                            .map(|ch| {
                                let one = AudioBuffer {
                                    sample_rate: b.sample_rate,
                                    channels: vec![ch.clone()],
                                };
                                Arc::new(yamaar_media::peaks::peaks(
                                    &one,
                                    yamaar_media::peaks::PEAKS,
                                ))
                            })
                            .collect();
                    }
                    Ok((w, Arc::new(b)))
                }
            });
            let _ = tx.send(r);
        });
        self.audio_wave_rx = Some((id, asset, rx));
    }

    fn drive_audio_requests(&mut self) {
        let reqs = std::mem::take(&mut self.app.audio_requests);
        for r in reqs {
            match r {
                AudioRequest::Normalize(clip, edit) => {
                    let bpm = yamaar_ui::studio::project_bpm(&self.app.studio);
                    let peak = self
                        .clip_buffer(clip)
                        .and_then(|b| render_edit(&b, &edit, self.clip_base_edit(clip), bpm))
                        .map(|b| peak_of(&b));
                    match peak {
                        Some(p) => self.app.audio_host_result(clip, AudioHostResult::Peak(p)),
                        None => {
                            self.app.studio.status_message =
                                "The clip's audio is still being prepared. Try again in a moment."
                                    .into();
                        }
                    }
                    self.dirty = true;
                }
                AudioRequest::DetectTempo(clip, edit) => {
                    let Some(buf) = self.clip_buffer(clip) else {
                        self.app.audio_host_result(
                            clip,
                            AudioHostResult::Tempo {
                                ok: false,
                                bpm: 0.0,
                                first_beat: 0.0,
                                confidence: 0.0,
                            },
                        );
                        self.dirty = true;
                        continue;
                    };
                    let base = self.clip_base_edit(clip);
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        // the clip at its own speed: its pieces (and reverse), no tempo sync, pitch, gain or fades
                        let mut e = edit;
                        e.tempo_sync = false;
                        e.warp_markers.clear();
                        e.pitch = 0.0;
                        e.gain_db = 0.0;
                        e.fade_in = 0.0;
                        e.fade_out = 0.0;
                        let t = render_edit(&buf, &e, base, 120.0)
                            .map(|a| detect_tempo(&a, 60.0, 200.0))
                            .unwrap_or_default();
                        let _ = tx.send(AudioHostResult::Tempo {
                            ok: t.ok,
                            bpm: t.bpm,
                            first_beat: t.first_beat_seconds,
                            confidence: t.confidence,
                        });
                    });
                    self.audio_job_rx = Some((clip, rx));
                }
                AudioRequest::Play {
                    clip,
                    edit,
                    bpm,
                    from,
                    to,
                } => {
                    self.audio_play = None;
                    if !self.start_audio_play(clip, edit, bpm, from, to) {
                        self.app.set_audio_play_pos(None);
                    }
                    self.dirty = true;
                }
                AudioRequest::StopPlay => {
                    self.audio_play = None;
                    self.dirty = true;
                }
            }
        }
    }

    fn start_audio_play(
        &mut self,
        clip: i64,
        edit: AudioEdit,
        bpm: f64,
        from: f64,
        to: f64,
    ) -> bool {
        let Some(buf) = self.clip_buffer(clip) else {
            self.app.studio.status_message =
                "The clip's audio is still being prepared. Try again in a moment.".into();
            return false;
        };
        let Some(out) = render_edit(&buf, &edit, self.clip_base_edit(clip), bpm) else {
            return false;
        };
        let rate = f64::from(out.sample_rate);
        let frames = out.frames();
        let a = ((from * rate).round() as usize).min(frames);
        let b = ((to * rate).round() as usize).clamp(a, frames);
        if b - a < 16 {
            return false;
        }
        let slice = AudioBuffer {
            sample_rate: out.sample_rate,
            channels: out.channels.iter().map(|c| c[a..b].to_vec()).collect(),
        };
        let bytes =
            match yamaar_media::wav::write(&slice, yamaar_media::SampleFormat::Float32, None) {
                Ok(b) => b,
                Err(e) => {
                    self.app.studio.status_message = format!("Cannot play: {e}");
                    return false;
                }
            };
        let path =
            std::env::temp_dir().join(format!("yamaar-audio-editor-{}.wav", std::process::id()));
        if let Err(e) = std::fs::write(&path, bytes) {
            self.app.studio.status_message = format!("Cannot play: {e}");
            return false;
        }
        match self.start_preview(&path.to_string_lossy(), 0.8) {
            Ok(preview) => {
                self.audio_play = Some(AudioPlay {
                    preview,
                    clip,
                    edit,
                    bpm,
                    from,
                    to,
                });
                true
            }
            Err(e) => {
                self.app.studio.status_message = e;
                false
            }
        }
    }

    fn drive_audio_jobs(&mut self) {
        if let Some((clip, rx)) = self.audio_job_rx.as_ref() {
            let clip = *clip;
            match rx.try_recv() {
                Ok(r) => {
                    self.audio_job_rx = None;
                    self.app.audio_host_result(clip, r);
                    self.dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.audio_job_rx = None;
                    self.app.audio_host_result(
                        clip,
                        AudioHostResult::Tempo {
                            ok: false,
                            bpm: 0.0,
                            first_beat: 0.0,
                            confidence: 0.0,
                        },
                    );
                    self.dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((clip, edit, bpm, rx)) = self.audio_spec_rx.as_ref() {
            let (clip, edit, bpm) = (*clip, edit.clone(), *bpm);
            let got = match rx.try_recv() {
                Ok(s) => Some(s),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(None),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(s) = got {
                self.audio_spec_rx = None;
                self.app.set_audio_spectrum(clip, edit, bpm, s);
                self.dirty = true;
            }
        } else if let Some((clip, edit, bpm)) = self.app.audio_spectrum_wanted() {
            if let Some(buf) = self.clip_buffer(clip) {
                let base = self.clip_base_edit(clip);
                let (tx, rx) = std::sync::mpsc::channel();
                let e2 = edit.clone();
                std::thread::spawn(move || {
                    let _ =
                        tx.send(render_edit(&buf, &e2, base, bpm).and_then(|b| spectrum_of(&b)));
                });
                self.app.audio_spectrum_started();
                self.audio_spec_rx = Some((clip, edit, bpm, rx));
            }
        }
    }

    /// Follows the clip playing from the editor; a looping one starts again from its beginning.
    fn drive_audio_play(&mut self) {
        let Some(pl) = self.audio_play.as_mut() else {
            // the editor's Play toggle may have been left on by something that ended the sound
            return;
        };
        if self.app.studio.audioed.playing.is_none() {
            self.audio_play = None; // stopped from the editor
            return;
        }
        let alive = pl.preview.poll();
        let pos = pl.from + f64::from(pl.preview.progress) * (pl.to - pl.from);
        if alive {
            self.app.set_audio_play_pos(Some(pos));
            self.dirty = true;
            return;
        }
        let (clip, edit, bpm, from, to) = (pl.clip, pl.edit.clone(), pl.bpm, pl.from, pl.to);
        self.audio_play = None;
        if self.app.studio.audioed.looping && self.start_audio_play(clip, edit, bpm, from, to) {
            return;
        }
        self.app.set_audio_play_pos(None);
        self.dirty = true;
    }
}
