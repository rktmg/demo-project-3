//! Browser sample preview and the test tone.

use super::*;

impl StudioShell {
    /// Starts a preview (Browser player, test tone) on the output device selected in Settings > Audio, with its rate and
    /// buffer. Without a device layer (some headless uses) it falls back to the system default output.
    pub(super) fn start_preview(
        &self,
        path: &str,
        volume: f32,
    ) -> Result<crate::preview::Preview, String> {
        match self.devices.as_ref() {
            Some(h) => {
                let r = h.audio.resolve();
                crate::preview::Preview::start_on(
                    h.audio.backend(),
                    r.device.as_deref(),
                    r.sample_rate,
                    r.buffer,
                    path,
                    volume,
                )
            }
            None => crate::preview::Preview::start(path, volume),
        }
    }

    /// Settings > Audio > "Play test tone": a half-second 440 Hz tone on the output, through the preview player's stream.
    pub(super) fn play_test_tone(&mut self) {
        let path = std::env::temp_dir().join("yamaar-test-tone.wav");
        let rate = 48000u32;
        let n = rate as usize / 2;
        let mut data = Vec::with_capacity(n * 2);
        for i in 0..n {
            let t = i as f32 / rate as f32;
            // 20 ms fade in and out so the tone does not click
            let env = (t / 0.02)
                .min(1.0)
                .min(((n as f32 / rate as f32) - t) / 0.02)
                .clamp(0.0, 1.0);
            let v = (t * 440.0 * std::f32::consts::TAU).sin() * 0.25 * env;
            data.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let written = std::fs::write(&path, wav);
        if written.is_ok() {
            self.preview = None; // the old stream is closed before the new one opens
        }
        let started = written
            .as_ref()
            .ok()
            .map(|_| self.start_preview(&path.to_string_lossy(), 0.8));
        let msg = match (written, started) {
            (Err(e), _) => format!("Test tone: cannot write {}: {e}", path.display()),
            (Ok(()), None) => String::new(),
            (Ok(()), Some(res)) => match res {
                Ok(p) => {
                    self.preview = Some(p);
                    "Playing a 440 Hz test tone.".to_string()
                }
                Err(e) => format!("Test tone: {e}"),
            },
        };
        self.app.studio.settings.message = msg.clone();
        self.app.studio.status_message = msg;
    }

    /// Carries out the Preview Player's requests and follows its progress.
    pub(super) fn drive_preview(&mut self) {
        use yamaar_ui::browser::{PlayerState, PreviewRequest};
        let reqs = std::mem::take(&mut self.app.preview_requests);
        for r in reqs {
            match r {
                PreviewRequest::Play(path) => {
                    self.preview = None;
                    if self.app.studio.browser.player.peaks_file != path {
                        self.app.clear_waveform();
                        let (tx, rx) = std::sync::mpsc::channel();
                        let p2 = path.clone();
                        std::thread::spawn(move || {
                            // a PCM file is scanned block by block (never held whole); other files are decoded as before
                            let r = yamaar_media::peaks::peaks_of_file(
                                std::path::Path::new(&p2),
                                yamaar_media::peaks::PEAKS,
                            )
                            .map(|f| f.peaks)
                            .or_else(|_| {
                                crate::assets::read_audio(std::path::Path::new(&p2)).map(|b| {
                                    yamaar_media::peaks::peaks(&b, yamaar_media::peaks::PEAKS)
                                })
                            })
                            .and_then(|v| {
                                if v.is_empty() {
                                    Err("no audio data".to_string())
                                } else {
                                    Ok(v)
                                }
                            });
                            let _ = tx.send(r);
                        });
                        self.wave_rx = Some((path.clone(), rx));
                    }
                    let vol = if self.app.studio.browser.player.volume > 0.0 {
                        self.app.studio.browser.player.volume
                    } else {
                        0.8
                    };
                    self.preview = None;
                    match self.start_preview(&path, vol) {
                        Ok(p) => self.preview = Some(p),
                        Err(e) => self.app.set_preview_message(&e),
                    }
                    self.dirty = true;
                }
                PreviewRequest::Pause => {
                    if let Some(p) = self.preview.as_mut() {
                        p.pause();
                    }
                }
                PreviewRequest::Resume => {
                    if let Some(p) = self.preview.as_mut() {
                        p.resume();
                    }
                }
                PreviewRequest::Stop => {
                    self.preview = None;
                    self.dirty = true;
                }
                PreviewRequest::Volume(v) => {
                    if let Some(p) = self.preview.as_mut() {
                        p.set_volume(v);
                    }
                }
                // the toggle lives in the player state; the restart at the end of the file reads it
                PreviewRequest::Loop(_) => {}
            }
        }
        if let Some((file, rx)) = self.wave_rx.as_ref() {
            match rx.try_recv() {
                Ok(res) => {
                    let file = file.clone();
                    self.wave_rx = None;
                    if self.app.set_waveform(&file, res) {
                        self.dirty = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    // the loader died (e.g. a panic on a corrupt file): say so instead of waiting forever
                    let file = file.clone();
                    self.wave_rx = None;
                    self.app
                        .set_waveform(&file, Err("waveform unavailable".into()));
                    self.dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(p) = self.preview.as_mut() {
            let alive = p.poll();
            let prog = p.progress;
            let paused = !p.playing;
            if alive {
                if self.app.set_preview_state(
                    if paused {
                        PlayerState::Paused
                    } else {
                        PlayerState::Playing
                    },
                    prog,
                ) {
                    self.dirty = true;
                }
            } else {
                self.preview = None;
                let pl = &self.app.studio.browser.player;
                let again = pl.looping && !pl.file.is_empty();
                if again {
                    let (file, vol) = (
                        pl.file.clone(),
                        if pl.volume > 0.0 { pl.volume } else { 0.8 },
                    );
                    // Loop: the file starts again from its beginning
                    match self.start_preview(&file, vol) {
                        Ok(p) => self.preview = Some(p),
                        Err(e) => self.app.set_preview_message(&e),
                    }
                } else {
                    self.app.set_preview_state(PlayerState::Idle, 0.0);
                }
                self.dirty = true;
            }
        }
    }
}
