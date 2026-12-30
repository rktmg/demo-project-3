//! Lock-free transport state shared between the UI/control thread and the audio callback.
//! Commands travel through a fixed ring of atomics (no locks on the audio side); the producer side is serialised by a mutex
//! (the control thread may block, the audio thread never does). State flows back through plain atomics.

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicU8, Ordering::*};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Stop,
    /// Absolute timeline frame.
    Seek(i64),
    LoopStart(i64),
    LoopEnd(i64),
    LoopEnabled(bool),
    /// While recording the transport runs straight on: no loop wrap, no stop at the end of the project.
    FreeRun(bool),
}

const KIND_SHIFT: u32 = 56;
const ARG_MASK: u64 = (1u64 << KIND_SHIFT) - 1;

fn pack(c: Command) -> u64 {
    let (k, a): (u64, i64) = match c {
        Command::Play => (1, 0),
        Command::Pause => (2, 0),
        Command::Stop => (3, 0),
        Command::Seek(f) => (4, f),
        Command::LoopStart(f) => (5, f),
        Command::LoopEnd(f) => (6, f),
        Command::LoopEnabled(b) => (7, b as i64),
        Command::FreeRun(b) => (8, b as i64),
    };
    (k << KIND_SHIFT) | (a as u64 & ARG_MASK)
}

fn unpack(w: u64) -> Option<Command> {
    let k = w >> KIND_SHIFT;
    // sign-extend the 56-bit argument
    let a = ((w & ARG_MASK) << 8) as i64 >> 8;
    Some(match k {
        1 => Command::Play,
        2 => Command::Pause,
        3 => Command::Stop,
        4 => Command::Seek(a),
        5 => Command::LoopStart(a),
        6 => Command::LoopEnd(a),
        7 => Command::LoopEnabled(a != 0),
        8 => Command::FreeRun(a != 0),
        _ => return None,
    })
}

const RING: usize = 128;

/// Tracks whose meters the engine can publish at once (more are simply not metered).
pub(crate) const METERED_TRACKS: usize = 256;

/// Effect meters the engine can publish at once.
pub(crate) const METERED_EFFECTS: usize = 512;

/// One published effect meter: owning track id (`-1` = unused slot), GUI insert index, peaks and gain reduction.
/// Effect spectra published at once (an EQ per track in view; the rest are not shown).
pub(crate) const SPECTRA: usize = 16;
/// Bands per spectrum (`yamaar_dsp::spectrum::SPECTRUM_BANDS`).
pub const SPECTRUM_BANDS: usize = 48;

/// One published spectrum: the effect it belongs to (`track == -1`: unused slot) and its bands as `f32` bits.
pub(crate) struct SpectrumSlot {
    track: AtomicI64,
    index: AtomicU32,
    bands: [AtomicU32; SPECTRUM_BANDS],
}

pub(crate) struct FxPeak {
    track: AtomicI64,
    index: AtomicU32,
    inp: AtomicU32,
    out: AtomicU32,
    gr: AtomicU32,
}

/// One published track meter: the track id (`-1` = unused slot) and its peak since the last read.
pub(crate) struct TrackPeak {
    id: AtomicI64,
    l: AtomicU32,
    r: AtomicU32,
}

pub(crate) struct Shared {
    ring: [AtomicU64; RING],
    head: AtomicU64, // written by the consumer (audio thread)
    tail: AtomicU64, // written by the producer
    producer: Mutex<()>,
    pub dropped_commands: AtomicU64,
    state: AtomicU8,
    /// Next frame the engine will render (frames already handed to the device).
    position: AtomicI64,
    latency_frames: AtomicU32,
    /// The number of the newest renderer whose change-over is over.
    settled: AtomicU64,
    /// Frames until a new order that is warming is heard.
    preparing: AtomicU64,
    pub callbacks: AtomicU64,
    pub frames_out: AtomicU64,
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    track_peaks: Box<[TrackPeak]>,
    fx_peaks: Box<[FxPeak]>,
    spectra: Box<[SpectrumSlot]>,
    sample_rate: AtomicU32,
}

impl Shared {
    pub(crate) fn new(sample_rate: u32, start_frame: i64) -> Arc<Shared> {
        Arc::new(Shared {
            ring: std::array::from_fn(|_| AtomicU64::new(0)),
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            producer: Mutex::new(()),
            dropped_commands: AtomicU64::new(0),
            state: AtomicU8::new(0),
            position: AtomicI64::new(start_frame),
            latency_frames: AtomicU32::new(0),
            settled: AtomicU64::new(0),
            preparing: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            frames_out: AtomicU64::new(0),
            peak_l: AtomicU32::new(0),
            peak_r: AtomicU32::new(0),
            track_peaks: (0..METERED_TRACKS)
                .map(|_| TrackPeak {
                    id: AtomicI64::new(-1),
                    l: AtomicU32::new(0),
                    r: AtomicU32::new(0),
                })
                .collect(),
            spectra: (0..SPECTRA)
                .map(|_| SpectrumSlot {
                    track: AtomicI64::new(-1),
                    index: AtomicU32::new(0),
                    bands: std::array::from_fn(|_| AtomicU32::new(0)),
                })
                .collect(),
            fx_peaks: (0..METERED_EFFECTS)
                .map(|_| FxPeak {
                    track: AtomicI64::new(-1),
                    index: AtomicU32::new(0),
                    inp: AtomicU32::new(0),
                    out: AtomicU32::new(0),
                    gr: AtomicU32::new(0),
                })
                .collect(),
            sample_rate: AtomicU32::new(sample_rate),
        })
    }

    /// Audio thread: next pending command, if any. Lock-free, allocation-free.
    pub(crate) fn pop(&self) -> Option<Command> {
        let h = self.head.load(Relaxed);
        if h == self.tail.load(Acquire) {
            return None;
        }
        let w = self.ring[(h as usize) % RING].load(Relaxed);
        self.head.store(h + 1, Release);
        unpack(w)
    }

    pub(crate) fn set_state(&self, s: TransportState) {
        self.state.store(s as u8, Release);
    }
    pub(crate) fn set_position(&self, p: i64) {
        self.position.store(p, Release);
    }
    pub(crate) fn set_peaks(&self, l: f32, r: f32) {
        // peaks are non-negative, so the bit patterns order like the values
        self.peak_l.fetch_max(l.to_bits(), Relaxed);
        self.peak_r.fetch_max(r.to_bits(), Relaxed);
    }
    /// Audio thread: publish slot `slot`'s track peak (keeps the maximum until the control side reads it).
    pub(crate) fn set_track_peak(&self, slot: usize, id: i64, l: f32, r: f32) {
        if let Some(t) = self.track_peaks.get(slot) {
            t.id.store(id, Relaxed);
            t.l.fetch_max(l.to_bits(), Relaxed);
            t.r.fetch_max(r.to_bits(), Relaxed);
        }
    }
    /// Audio thread: mark slots `from..to` unused (the renderer now has fewer tracks).
    pub(crate) fn clear_track_peaks(&self, from: usize, to: usize) {
        for t in self.track_peaks.iter().take(to).skip(from) {
            t.id.store(-1, Relaxed);
            t.l.store(0, Relaxed);
            t.r.store(0, Relaxed);
        }
    }
    /// Audio thread: publish slot `slot`'s effect meter (keeps the maximum until the control side reads it).
    pub(crate) fn set_fx_peak(
        &self,
        slot: usize,
        track: i64,
        index: usize,
        inp: f32,
        out: f32,
        gr: f32,
    ) {
        if let Some(t) = self.fx_peaks.get(slot) {
            t.track.store(track, Relaxed);
            t.index.store(index as u32, Relaxed);
            t.inp.fetch_max(inp.to_bits(), Relaxed);
            t.out.fetch_max(out.to_bits(), Relaxed);
            t.gr.fetch_max(gr.max(0.0).to_bits(), Relaxed);
        }
    }
    /// Audio thread: publish spectrum slot `slot` (the newest analysis replaces the previous one).
    pub(crate) fn set_spectrum(&self, slot: usize, track: i64, index: usize, bands: &[f32]) {
        if let Some(t) = self.spectra.get(slot) {
            t.track.store(track, Relaxed);
            t.index.store(index as u32, Relaxed);
            for (a, b) in t.bands.iter().zip(bands) {
                a.store(b.to_bits(), Relaxed);
            }
        }
    }
    /// Audio thread: mark spectrum slots `from..to` unused.
    pub(crate) fn clear_spectra(&self, from: usize, to: usize) {
        for t in self.spectra.iter().take(to).skip(from) {
            t.track.store(-1, Relaxed);
        }
    }
    /// Audio thread: mark effect slots `from..to` unused.
    pub(crate) fn clear_fx_peaks(&self, from: usize, to: usize) {
        for t in self.fx_peaks.iter().take(to).skip(from) {
            t.track.store(-1, Relaxed);
            t.inp.store(0, Relaxed);
            t.out.store(0, Relaxed);
            t.gr.store(0, Relaxed);
        }
    }
    pub(crate) fn set_preparing(&self, frames: usize) {
        self.preparing.store(frames as u64, Release);
    }

    pub(crate) fn set_settled(&self, n: u64) {
        self.settled.store(n, Release);
    }
    pub(crate) fn set_latency(&self, f: u32) {
        self.latency_frames.store(f, Relaxed);
    }
}

/// Control-side handle. Cheap to clone; all methods are non-blocking for the audio thread.
#[derive(Clone)]
pub struct TransportHandle {
    pub(crate) shared: Arc<Shared>,
}

impl TransportHandle {
    /// Queue a command. Returns false (and counts a drop) if the 128-entry ring is full.
    pub fn send(&self, c: Command) -> bool {
        let _g = self
            .shared
            .producer
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let t = self.shared.tail.load(Relaxed);
        if t - self.shared.head.load(Acquire) >= RING as u64 {
            self.shared.dropped_commands.fetch_add(1, Relaxed);
            return false;
        }
        self.shared.ring[(t as usize) % RING].store(pack(c), Relaxed);
        self.shared.tail.store(t + 1, Release);
        true
    }
    pub fn play(&self) -> bool {
        self.send(Command::Play)
    }
    pub fn pause(&self) -> bool {
        self.send(Command::Pause)
    }
    pub fn stop(&self) -> bool {
        self.send(Command::Stop)
    }
    pub fn seek(&self, frame: i64) -> bool {
        self.send(Command::Seek(frame))
    }

    /// The newest renderer (numbered by [`RendererSwap::submit`](crate::RendererSwap::submit)) whose change-over is over:
    /// it is heard alone and what the plug-ins before it had on their way has arrived. 0 before the first.
    pub fn settled_generation(&self) -> u64 {
        self.shared.settled.load(Acquire)
    }

    /// Frames of audio until a new plug-in order, whose plug-ins are being run beside the old one, is heard. 0 = none.
    pub fn preparing_frames(&self) -> u64 {
        self.shared.preparing.load(Acquire)
    }

    pub fn state(&self) -> TransportState {
        match self.shared.state.load(Acquire) {
            1 => TransportState::Playing,
            2 => TransportState::Paused,
            _ => TransportState::Stopped,
        }
    }
    /// Frames the engine has rendered up to (next frame to render) on the timeline.
    pub fn rendered_position(&self) -> i64 {
        self.shared.position.load(Acquire)
    }
    pub fn latency_frames(&self) -> u32 {
        self.shared.latency_frames.load(Relaxed)
    }
    /// The timeline frame being heard *now*: rendered position minus the device's output latency, never before 0.
    /// While stopped or paused nothing is queued in the device, so this is the rendered position itself.
    pub fn audible_position(&self) -> i64 {
        let p = self.rendered_position();
        if self.state() == TransportState::Playing {
            (p - self.latency_frames() as i64).max(0)
        } else {
            p
        }
    }
    pub fn audible_beats(&self, bpm: f64) -> f64 {
        self.audible_position() as f64 / self.shared.sample_rate.load(Relaxed) as f64 * bpm / 60.0
    }
    /// Peak of the actual output since the previous call (left, right), then cleared. Real signal only.
    pub fn take_peaks(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.peak_l.swap(0, Relaxed)),
            f32::from_bits(self.shared.peak_r.swap(0, Relaxed)),
        )
    }
    /// Per-track peaks (track id, left, right) since the previous call, then cleared. Replaces the contents of `out`.
    pub fn take_track_peaks(&self, out: &mut Vec<(i64, f32, f32)>) {
        out.clear();
        for t in self.shared.track_peaks.iter() {
            let id = t.id.load(Relaxed);
            if id < 0 {
                continue;
            }
            out.push((
                id,
                f32::from_bits(t.l.swap(0, Relaxed)),
                f32::from_bits(t.r.swap(0, Relaxed)),
            ));
        }
    }
    /// Per-effect meters (track id, insert index, input peak, output peak, gain reduction dB) since the previous
    /// call, then cleared. Replaces the contents of `out`.
    pub fn take_fx_peaks(&self, out: &mut Vec<(i64, usize, f32, f32, f32)>) {
        out.clear();
        for t in self.shared.fx_peaks.iter() {
            let track = t.track.load(Relaxed);
            if track < 0 {
                continue;
            }
            out.push((
                track,
                t.index.load(Relaxed) as usize,
                f32::from_bits(t.inp.swap(0, Relaxed)),
                f32::from_bits(t.out.swap(0, Relaxed)),
                f32::from_bits(t.gr.swap(0, Relaxed)),
            ));
        }
    }
    /// Spectra of the effects that have one (track id, insert index, bands 0..1). Replaces the contents of `out`.
    pub fn take_spectra(&self, out: &mut Vec<(i64, usize, Vec<f32>)>) {
        out.clear();
        for t in self.shared.spectra.iter() {
            let track = t.track.load(Relaxed);
            if track < 0 {
                continue;
            }
            out.push((
                track,
                t.index.load(Relaxed) as usize,
                t.bands
                    .iter()
                    .map(|b| f32::from_bits(b.load(Relaxed)))
                    .collect(),
            ));
        }
    }
    pub fn callbacks(&self) -> u64 {
        self.shared.callbacks.load(Relaxed)
    }
    pub fn frames_out(&self) -> u64 {
        self.shared.frames_out.load(Relaxed)
    }
    pub fn dropped_commands(&self) -> u64 {
        self.shared.dropped_commands.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pack_round_trip_including_negative_and_large() {
        for c in [
            Command::Play,
            Command::Pause,
            Command::Stop,
            Command::Seek(0),
            Command::Seek(123_456_789_012),
            Command::Seek(-5),
            Command::LoopStart(48000),
            Command::LoopEnd(96000),
            Command::LoopEnabled(true),
            Command::LoopEnabled(false),
            Command::FreeRun(true),
            Command::FreeRun(false),
        ] {
            assert_eq!(unpack(pack(c)), Some(c), "{c:?}");
        }
        assert_eq!(unpack(0), None);
    }
    #[test]
    fn ring_is_fifo_and_reports_overflow() {
        let h = TransportHandle {
            shared: Shared::new(48000, 0),
        };
        for i in 0..RING as i64 {
            assert!(h.send(Command::Seek(i)));
        }
        assert!(!h.send(Command::Play));
        assert_eq!(h.dropped_commands(), 1);
        for i in 0..RING as i64 {
            assert_eq!(h.shared.pop(), Some(Command::Seek(i)));
        }
        assert_eq!(h.shared.pop(), None);
        assert!(h.send(Command::Stop));
        assert_eq!(h.shared.pop(), Some(Command::Stop));
    }
    #[test]
    fn peaks_keep_the_maximum_then_clear() {
        let h = TransportHandle {
            shared: Shared::new(48000, 0),
        };
        h.shared.set_peaks(0.2, 0.0);
        h.shared.set_peaks(0.7, 0.1);
        h.shared.set_peaks(0.3, 0.05);
        assert_eq!(h.take_peaks(), (0.7, 0.1));
        assert_eq!(h.take_peaks(), (0.0, 0.0));
    }
}
