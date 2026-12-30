//! The waveforms the arrangement draws in its audio clips: the peaks of every file the project's clips play, measured one file
//! at a time on a thread and kept for as long as a clip uses the file.

use super::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use yamaar_model::{Asset, ClipKind};
use yamaar_ui::arrangement::ClipWave;
use yamaar_ui::audioeditor::FileWave;

/// Where a file is looked for: the project's folder and the paths the asset stores. (An asset id is only unique in its project.)
type FileKey = (PathBuf, String, String);

/// Slices per second of audio, and the most one file gets (about 3 MB of memory).
const PER_SECOND: f64 = 200.0;
const MOST: usize = 400_000;

#[derive(Default)]
pub(super) struct ClipWaveHost {
    files: HashMap<FileKey, ClipWave>,
    /// The project state (epoch, revision) the shown map was made from.
    made_for: Option<(u64, u64)>,
    shown: Arc<HashMap<i64, ClipWave>>,
    /// The files of the takes that are not (or not only) on the arrangement, by asset id.
    takes: Arc<HashMap<String, ClipWave>>,
    reading: Option<(FileKey, Receiver<Option<FileWave>>)>,
}

/// The peaks of the asset's file; `None` when no file is there or it cannot be read.
fn measure(asset: &Asset, dir: &std::path::Path) -> Option<FileWave> {
    let slices = |seconds: f64| {
        ((seconds * PER_SECOND) as usize).clamp(yamaar_media::peaks::PEAKS, MOST.max(1))
    };
    let path = crate::assets::existing_file(asset, dir)?;
    // a PCM file is read block by block; anything else is decoded in full
    let of_file = yamaar_engine::StreamAsset::probe(&path)
        .ok()
        .and_then(|a| {
            let n = slices(a.frames() as f64 / f64::from(a.sample_rate().max(1)));
            yamaar_media::peaks::peaks_of_file(&path, n).ok()
        })
        .map(|f| (f.peaks, f.frames, f.sample_rate, f.channels));
    let (peaks, frames, rate, channels) = of_file.or_else(|| {
        let b = crate::assets::read_audio(&path).ok()?;
        let n = slices(b.frames() as f64 / f64::from(b.sample_rate.max(1)));
        let p = yamaar_media::peaks::peaks(&b, n);
        Some((p, b.frames(), b.sample_rate, b.channels.len()))
    })?;
    if peaks.is_empty() || rate == 0 {
        return None;
    }
    let mut w = FileWave::new(frames as f64 / f64::from(rate), Arc::new(peaks));
    w.sample_rate = rate;
    w.channels = channels;
    Some(w)
}

impl StudioShell {
    /// Hands the arrangement the waveform of every audio clip; files not measured yet are measured one after another.
    pub(super) fn drive_clip_waves(&mut self) {
        let dir = self.project_dir();
        let host = &mut self.clip_waves;
        if let Some((key, rx)) = host.reading.as_ref() {
            let done = match rx.try_recv() {
                Ok(w) => Some(w),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(w) = done {
                let wave = w.map_or(ClipWave::Missing, ClipWave::Ready);
                host.files.insert(key.clone(), wave);
                host.reading = None;
                host.made_for = None;
            }
        }
        let Some(m) = self.app.manager.as_ref() else {
            return;
        };
        let p = m.project();
        let key_of = |a: &Asset| (dir.clone(), a.path.clone(), a.relative_path.clone());
        let now = (m.epoch(), m.revision());
        if host.made_for != Some(now) {
            if host.made_for.is_some_and(|(epoch, _)| epoch != now.0) {
                // another project, or this one read again: a file that was missing may be there now
                host.files.retain(|_, w| matches!(w, ClipWave::Ready(_)));
            }
            host.made_for = Some(now);
            let assets: HashMap<&str, &Asset> =
                p.assets.iter().map(|a| (a.id.as_str(), a)).collect();
            let mut used = HashSet::new();
            let mut map = HashMap::new();
            for c in &p.clips {
                let wave = match assets.get(c.asset_id.as_str()) {
                    _ if c.kind != ClipKind::Audio => ClipWave::NotAudio,
                    Some(a) => {
                        let key = key_of(a);
                        let w = host.files.get(&key).cloned().unwrap_or(ClipWave::Reading);
                        used.insert(key);
                        w
                    }
                    None => ClipWave::Missing,
                };
                map.insert(c.id, wave);
            }
            let mut takes = HashMap::new();
            for id in yamaar_model::takes::assets(p) {
                let wave = match assets.get(id.as_str()) {
                    Some(a) => {
                        let key = key_of(a);
                        let w = host.files.get(&key).cloned().unwrap_or(ClipWave::Reading);
                        used.insert(key);
                        w
                    }
                    None => ClipWave::Missing,
                };
                takes.insert(id, wave);
            }
            host.files.retain(|k, _| used.contains(k));
            host.shown = Arc::new(map);
            host.takes = Arc::new(takes);
        }
        if !Arc::ptr_eq(&host.shown, &self.app.studio.clip_waves) {
            self.app.studio.clip_waves = host.shown.clone();
            self.app.studio.asset_waves = host.takes.clone();
            self.dirty = true;
        }
        if host.reading.is_none() {
            let next = p
                .clips
                .iter()
                .filter(|c| c.kind == ClipKind::Audio)
                .find(|c| matches!(host.shown.get(&c.id), Some(ClipWave::Reading)));
            let take = || {
                let mut waiting = host.takes.iter();
                waiting.find_map(|(id, w)| matches!(w, ClipWave::Reading).then_some(id.as_str()))
            };
            let next = next.map(|c| c.asset_id.as_str()).or_else(take);
            if let Some(a) = next.and_then(|id| p.asset(id)).cloned() {
                let key = key_of(&a);
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(measure(&a, &dir));
                });
                host.reading = Some((key, rx));
            }
        }
    }

    /// Waits until the waveform of every audio clip has been measured (tests).
    pub fn finish_clip_waves(&mut self) {
        loop {
            self.drive_clip_waves();
            if self.clip_waves.reading.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
