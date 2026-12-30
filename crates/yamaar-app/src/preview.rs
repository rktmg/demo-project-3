//! The Browser's Preview Player: plays one audio file through a second output stream by rendering a tiny one-clip project.

use crate::project_view::EngineBridge;
use std::path::Path;
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::app::TransportRequest;

const BPM: f64 = 120.0;

pub struct Preview {
    bridge: EngineBridge,
    project: Project,
    pub seconds: f64,
    pub playing: bool,
    /// Progress 0..1.
    pub progress: f32,
}

fn mini_project(path: &str, seconds: f64, rate: f64, channels: usize, volume: f32) -> Project {
    let mut p = Project::new("preview", "Preview");
    p.settings.bpm = BPM;
    let mut t = Track::new(1, "Preview", TrackKind::Audio);
    t.volume = (volume as f64 * 1.25).clamp(0.0, 1.25);
    p.tracks = vec![t, Track::new(2, "Master", TrackKind::Master)];
    p.assets.push(Asset {
        id: "preview-asset".into(),
        storage: "absolute".into(),
        path: path.into(),
        relative_path: String::new(),
        sample_rate: rate,
        duration_seconds: seconds,
        channels: channels as i64,
        raw: yamaar_core::Obj::new(),
    });
    p.clips.push(Clip::new_audio(
        1,
        1,
        "preview-asset",
        0.0,
        seconds * BPM / 60.0,
    ));
    p
}

impl Preview {
    /// Decodes `path` and starts playing it (a new request replaces the one before). `Err`: the message for the player card.
    pub fn start(path: &str, volume: f32) -> Result<Preview, String> {
        Self::start_inner(None, path, volume)
    }

    /// Like `start`, on the given back-end and output device with the given rate and buffer: this is how the Browser's
    /// preview and the Settings test tone reach the output device the person SELECTED (not just the system default).
    pub fn start_on(
        backend: &dyn yamaar_audio_io::AudioBackend,
        device: Option<&str>,
        rate: u32,
        buffer: u32,
        path: &str,
        volume: f32,
    ) -> Result<Preview, String> {
        Self::start_inner(Some((backend, device, rate, buffer)), path, volume)
    }

    fn start_inner(
        on: Option<(&dyn yamaar_audio_io::AudioBackend, Option<&str>, u32, u32)>,
        path: &str,
        volume: f32,
    ) -> Result<Preview, String> {
        // only the header of a PCM file is read here (the engine streams a long one); other formats are decoded as before
        let info = crate::assets::audio_info(Path::new(path))
            .map_err(|e| format!("Cannot preview: {e}"))?;
        let rate = info.sample_rate as f64;
        let seconds = info.frames as f64 / rate.max(1.0);
        let project = mini_project(path, seconds, rate, info.channels, volume);
        let mut bridge = match on {
            Some((backend, device, rate, buffer)) => {
                EngineBridge::open_with(backend, &project, Path::new(""), rate, buffer, device)
            }
            None => EngineBridge::open(&project, Path::new(""), 48000, None),
        }
        .map_err(|e| format!("No audio output ({e})"))?;
        bridge.send(TransportRequest::Play);
        Ok(Preview {
            bridge,
            project,
            seconds,
            playing: true,
            progress: 0.0,
        })
    }

    pub fn pause(&mut self) {
        self.bridge.send(TransportRequest::Pause);
        self.playing = false;
    }

    pub fn resume(&mut self) {
        self.bridge.send(TransportRequest::Play);
        self.playing = true;
    }

    pub fn set_volume(&mut self, v: f32) {
        self.project.tracks[0].volume = (v as f64 * 1.25).clamp(0.0, 1.25);
        self.bridge.update_project(&self.project);
    }

    /// Updates `progress`; returns false once the file has played to its end.
    pub fn poll(&mut self) -> bool {
        let (beats, _) = self.bridge.poll();
        let len = self.seconds * BPM / 60.0;
        self.progress = if len > 0.0 {
            (beats / len).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        !(self.playing && beats >= len + 0.05)
    }
}
