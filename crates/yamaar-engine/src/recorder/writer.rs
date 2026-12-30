//! The recorder's writer thread: takes frames out of the ring, applies the markers (new take / gap fill), and
//! streams them to WAV files. Never touched by the audio thread.

use super::ring::Marker;
use super::{RecordInput, RecordedFile, RecordedPass, Session, Shared, IDLE, PEAK_FRAMES, STOPPED};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::*;
use std::sync::Arc;
use std::time::Duration;
use yamaar_media::wav::MAX_DATA_BYTES;
use yamaar_media::wav_stream::WavStreamWriter;
use yamaar_media::SampleFormat;

/// Frames moved per writer round.
const PIECE: usize = 8192;
/// A gap longer than this (seconds) is a seek, not a dropout.
const MAX_GAP_SECONDS: i64 = 60;
const ROUND_SLEEP_MS: u64 = 3;

struct Out {
    input: RecordInput,
    left_slot: usize,
    right_slot: Option<usize>,
    writer: Option<WavStreamWriter>,
    path: PathBuf,
    frames: u64,
    peak: f32,
    error: String,
    acc_peak: f32,
    acc_n: usize,
}

struct Pass {
    start: i64,
    frames: i64,
    dropped: i64,
    since_flush: u64,
}

pub(super) struct Writer {
    shared: Arc<Shared>,
    session: Arc<Session>,
    outs: Vec<Out>,
    format: SampleFormat,
    scratch: Vec<Vec<f32>>,
    pass: Option<Pass>,
    /// Transport frame the next written frame belongs to.
    expected: i64,
}

fn next_file_name(folder: &Path, base: &str) -> PathBuf {
    for n in 1..100_000 {
        let p = folder.join(format!("{base} Take {n}.wav"));
        if !p.exists() {
            return p;
        }
    }
    folder.join(format!("{base} Take.wav"))
}

impl Writer {
    pub(super) fn new(
        shared: Arc<Shared>,
        session: Arc<Session>,
        inputs: Vec<RecordInput>,
        format: SampleFormat,
    ) -> Writer {
        let slot = |ch: usize| {
            session
                .slot_channels
                .iter()
                .position(|c| *c == ch)
                .unwrap_or(0)
        };
        let outs = inputs
            .into_iter()
            .map(|input| Out {
                left_slot: slot(input.left),
                right_slot: input.right.map(slot),
                input,
                writer: None,
                path: PathBuf::new(),
                frames: 0,
                peak: 0.0,
                error: String::new(),
                acc_peak: 0.0,
                acc_n: 0,
            })
            .collect();
        let slots = session.slot_channels.len();
        Writer {
            shared,
            session,
            outs,
            format,
            scratch: vec![vec![0.0; PIECE]; slots],
            pass: None,
            expected: 0,
        }
    }

    pub(super) fn run(mut self) {
        while self.shared.state.load(Acquire) != STOPPED {
            let mut budget = PIECE as u64;
            self.pump(&mut budget);
            let delay = self.shared.writer_delay_ms.load(Relaxed) as u64;
            std::thread::sleep(Duration::from_millis(ROUND_SLEEP_MS + delay));
        }
        // the audio thread has stopped publishing: take what is left (twice, as the JUCE writer does)
        for _ in 0..2 {
            let mut budget = u64::MAX;
            self.pump(&mut budget);
        }
        let tail = self.session.unmarked_drop.load(Relaxed) as i64;
        if self.pass.is_some() && tail > 0 && tail <= MAX_GAP_SECONDS * self.session.rate as i64 {
            self.emit(tail, true);
        }
        self.finish_pass();
        if let Ok(mut g) = self.shared.session.lock() {
            *g = None;
        }
        if let Ok(mut live) = self.shared.live.lock() {
            live.active = false;
        }
        self.shared.state.store(IDLE, Release);
    }

    /// Moves ring data (at most `budget` frames) and applies the markers on the way.
    fn pump(&mut self, budget: &mut u64) {
        loop {
            let s = self.session.clone();
            let pos = s.ring.read_pos();
            let w = s.ring.published();
            let limit = match s.markers.peek() {
                Some(m) if m.ring_frame <= pos => {
                    self.apply_marker(m);
                    s.markers.pop();
                    continue;
                }
                Some(m) if m.ring_frame <= w => m.ring_frame - pos,
                _ => w - pos,
            };
            if limit == 0 || *budget == 0 {
                return;
            }
            let k = limit.min(*budget);
            *budget -= k;
            self.emit(k as i64, false);
        }
    }

    fn apply_marker(&mut self, m: Marker) {
        if self.pass.is_none() {
            self.start_pass(m.transport);
            return;
        }
        if m.after_drop {
            let gap = m.transport - self.expected;
            if gap == 0 {
                return;
            }
            if gap > 0 && gap <= MAX_GAP_SECONDS * self.session.rate as i64 {
                self.emit(gap, true);
                return;
            }
        }
        self.finish_pass();
        self.start_pass(m.transport);
    }

    fn start_pass(&mut self, transport: i64) {
        let rate = self.session.rate;
        for o in &mut self.outs {
            o.frames = 0;
            o.peak = 0.0;
            o.error.clear();
            o.acc_peak = 0.0;
            o.acc_n = 0;
            o.path = next_file_name(&o.input.folder, &o.input.base_name);
            let channels = if o.right_slot.is_some() { 2 } else { 1 };
            match WavStreamWriter::open(&o.path, channels, rate, self.format) {
                Ok(mut w) => {
                    if !w.flush_header() {
                        o.error = w.error().to_string();
                    }
                    o.writer = Some(w);
                }
                Err(e) => {
                    o.error = e;
                    o.writer = None;
                }
            }
        }
        if let Ok(mut live) = self.shared.live.lock() {
            live.start_frame = transport;
            live.frames = 0;
            live.peaks.iter_mut().for_each(Vec::clear);
        }
        self.expected = transport;
        self.pass = Some(Pass {
            start: transport,
            frames: 0,
            dropped: 0,
            since_flush: 0,
        });
    }

    fn file_limit(&self) -> i64 {
        let by_bytes = MAX_DATA_BYTES / (self.format.bytes_per_sample() as u64 * 2);
        by_bytes.min(self.shared.max_frames_per_file.load(Relaxed)) as i64
    }

    /// Writes `n` frames (from the ring, or silence for a dropout) into the open pass, rolling over into a new file
    /// when the file limit is reached.
    fn emit(&mut self, mut n: i64, silence: bool) {
        let limit = self.file_limit();
        while n > 0 {
            let Some(p) = self.pass.as_ref() else { return };
            if p.frames >= limit {
                let next = self.expected;
                self.finish_pass();
                self.start_pass(next);
                continue;
            }
            let k = n.min(PIECE as i64).min(limit - p.frames) as usize;
            if silence {
                self.scratch.iter_mut().for_each(|pl| pl[..k].fill(0.0));
            } else {
                self.session.ring.take(&mut self.scratch, k);
            }
            self.write_piece(k);
            if let Some(p) = self.pass.as_mut() {
                p.frames += k as i64;
                if silence {
                    p.dropped += k as i64;
                }
                p.since_flush += k as u64;
            }
            self.expected += k as i64;
            n -= k as i64;
            self.flush_if_due();
        }
    }

    fn write_piece(&mut self, k: usize) {
        let mut live_new: Vec<Vec<f32>> = vec![Vec::new(); self.outs.len()];
        for (idx, o) in self.outs.iter_mut().enumerate() {
            let l = &self.scratch[o.left_slot][..k];
            let r = o.right_slot.map(|r| &self.scratch[r][..k]);
            // a peak per PEAK_FRAMES frames; a stereo file's peak is the larger of its two channels
            for i in 0..k {
                let x = r.map_or(l[i].abs(), |r| l[i].abs().max(r[i].abs()));
                o.acc_peak = o.acc_peak.max(if x.is_finite() { x.min(1.0) } else { 0.0 });
                o.acc_n += 1;
                if o.acc_n == PEAK_FRAMES {
                    live_new[idx].push(o.acc_peak);
                    o.acc_peak = 0.0;
                    o.acc_n = 0;
                }
            }
            if let Some(w) = o.writer.as_mut() {
                let ok = match r {
                    Some(r) => w.write(&[l, r], k),
                    None => w.write(&[l], k),
                };
                o.frames = w.frames_written();
                o.peak = w.peak();
                if !ok {
                    o.error = w.error().to_string();
                    w.abort();
                    o.writer = None;
                }
            }
        }
        if let Ok(mut live) = self.shared.live.lock() {
            live.frames += k as i64;
            for (dst, src) in live.peaks.iter_mut().zip(live_new) {
                dst.extend(src);
            }
        }
    }

    fn flush_if_due(&mut self) {
        let rate = self.session.rate as u64;
        let due = self.pass.as_ref().is_some_and(|p| p.since_flush >= rate);
        if !due {
            return;
        }
        for o in &mut self.outs {
            if let Some(w) = o.writer.as_mut() {
                if !w.flush_header() {
                    o.error = w.error().to_string();
                    w.abort();
                    o.writer = None;
                }
            }
        }
        if let Some(p) = self.pass.as_mut() {
            p.since_flush = 0;
        }
    }

    fn finish_pass(&mut self) {
        let Some(pass) = self.pass.take() else { return };
        let mut files = Vec::new();
        for o in &mut self.outs {
            if let Some(w) = o.writer.as_mut() {
                if !w.finish() {
                    o.error = w.error().to_string();
                }
                o.frames = w.frames_written();
                o.peak = w.peak();
            }
            o.writer = None;
            if o.frames == 0 {
                let _ = std::fs::remove_file(&o.path);
                continue;
            }
            files.push(RecordedFile {
                track_id: o.input.track_id,
                file: o.path.clone(),
                channels: if o.right_slot.is_some() { 2 } else { 1 },
                frames: o.frames,
                peak: o.peak,
                error: o.error.clone(),
            });
        }
        if pass.frames > 0 {
            if let Ok(mut f) = self.shared.finished.lock() {
                f.push(RecordedPass {
                    start_frame: pass.start,
                    frames: pass.frames,
                    dropped_frames: pass.dropped,
                    files,
                });
            }
        }
    }
}
