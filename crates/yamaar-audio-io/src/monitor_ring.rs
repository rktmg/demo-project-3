//! The hand-over of live input from the capture stream to the playback stream (input monitoring). The two streams run on
//! their own device clocks and threads, so this is a fixed ring of stereo frames: the capture thread pushes, the playback
//! callback pops. Both sides are allocation-free, lock-free and never log. Samples are stored as `AtomicU32` bit
//! patterns, so no `unsafe` is needed.
//!
//! What it does when the clocks disagree (no duplex stream here, unlike the original): it keeps a small cushion
//! (`prefill`) so that jitter does not cause dropouts, and **follows the clock of the input**: two devices never run at exactly the
//! same rate, so the cushion would run dry (or grow) sooner or later. The playback side watches how much of it is left at its lowest
//! point. As long as that stays where it was the clocks agree (one device for both) and the samples pass through unchanged, with
//! no more delay than the cushion. Once it has moved, the input is read a trace slower or faster (a few cents of a semitone at most
//! for real devices), and a block more is kept: the lowest point does not creep, it falls by a whole block at the moment the two
//! devices' callbacks change places. That first fall can cost one short gap; the next ones do not.
//! When it runs dry again and again (a busy machine calls one of the two sides late) the cushion grows step by step until it
//! suffices; the delay is what [`MonitorRing::cushion_frames`] says.
//! When the input stops altogether it outputs silence until the cushion is back, and it drops the oldest frames when the playback
//! side falls too far behind, so the delay cannot grow without bound. Every such event is counted; nothing is hidden.

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::sync::Arc;

/// Stereo: the playback side mixes channel 0 and 1 of the capture (a wider capture is not carried yet).
pub const MONITOR_CHANNELS: usize = 2;

pub struct MonitorRing {
    /// Capacity in frames (a power of two).
    cap: u64,
    data: Vec<AtomicU32>,
    /// Frames pushed / popped since the start (never wrap in practice: 64 bit).
    write: AtomicU64,
    read: AtomicU64,
    /// Cushion of frames the playback side waits for before it starts reading.
    prefill: AtomicU32,
    /// Playback side only: true once the cushion is there.
    primed: AtomicBool,
    /// The largest block the capture side has handed over.
    burst: AtomicU32,
    drift: Drift,
    overruns: AtomicU64,
    underruns: AtomicU64,
    skipped: AtomicU64,
}

/// Frames after which the reading speed is thought over again (a quarter of a second).
const WINDOW: u64 = 12_000;
/// Frames in which a cushion that is too small or too large is put right.
const CORRECT_IN: f64 = 24_000.0;
/// Running dry again within this many frames is no accident: the cushion is too small.
const SOON: u64 = 5 * 48_000;
/// The reading speed stays within this of the normal one.
const MOST: f64 = 0.05;

const NONE: u64 = i64::MAX as u64;

/// How the playback side follows the clock of the input. Only that side writes it (`f64` and `i64` as bits).
struct Drift {
    /// Where between two frames the next one is read, 0..1.
    phase: AtomicU64,
    /// The reading speed less 1: for good, and what puts the cushion right.
    steady: AtomicU64,
    passing: AtomicU64,
    /// The least that was left of the cushion after a read in this window, and the frames read in it.
    least: AtomicU64,
    seen: AtomicU64,
    /// The least of the first window (`NONE` = not known yet), and whether it has moved since: the clocks are not the same one.
    first: AtomicU64,
    moving: AtomicBool,
    /// Frames the cushion has grown by, and the frames asked for since it last ran dry (`NONE` = it never did).
    extra: AtomicU32,
    since_dry: AtomicU64,
    /// The frame before the next one.
    before: [AtomicU32; MONITOR_CHANNELS],
}

impl Drift {
    fn new() -> Drift {
        Drift {
            phase: AtomicU64::new(0),
            steady: AtomicU64::new(0),
            passing: AtomicU64::new(0),
            least: AtomicU64::new(NONE),
            seen: AtomicU64::new(0),
            first: AtomicU64::new(NONE),
            moving: AtomicBool::new(false),
            extra: AtomicU32::new(0),
            since_dry: AtomicU64::new(NONE),
            before: [AtomicU32::new(0), AtomicU32::new(0)],
        }
    }

    fn reset(&self) {
        for x in [&self.phase, &self.steady, &self.passing, &self.seen] {
            x.store(0, Relaxed);
        }
        self.least.store(NONE, Relaxed);
        self.first.store(NONE, Relaxed);
        self.moving.store(false, Relaxed);
        self.extra.store(0, Relaxed);
        self.since_dry.store(NONE, Relaxed);
    }

    /// It ran dry in a read of `n` frames. `most` = what the cushion may grow by altogether.
    fn dry(&self, n: u64, burst: u64, most: u64) {
        self.phase.store(0, Relaxed);
        self.moving.store(true, Relaxed);
        if self.since_dry.swap(0, Relaxed) < SOON {
            let grown = self.extra.load(Relaxed) as u64 + burst.min(n);
            self.extra.store(grown.min(most) as u32, Relaxed);
        }
    }

    /// `left` frames of the cushion are left after a read of `n`; returns the speed less 1 to read on with. `burst` = the block the
    /// capture side hands over.
    fn watch(&self, left: i64, n: u64, prefill: u64, burst: u64) -> f64 {
        let get = |x: &AtomicU64| f64::from_bits(x.load(Relaxed));
        let least = left.min(self.least.load(Relaxed) as i64);
        let seen = self.seen.load(Relaxed) + n;
        if seen < WINDOW {
            self.least.store(least as u64, Relaxed);
            self.seen.store(seen, Relaxed);
            return (get(&self.steady) + get(&self.passing)).clamp(-MOST, MOST);
        }
        self.least.store(NONE, Relaxed);
        self.seen.store(0, Relaxed);
        // what the lowest point falls or rises by when the callbacks of the two devices change places
        let slip = burst.min(n) as i64;
        let first = self.first.load(Relaxed);
        if first == NONE {
            self.first.store(least as u64, Relaxed);
        } else if (least - first as i64).abs() > slip / 4 {
            self.moving.store(true, Relaxed);
        }
        if !self.moving.load(Relaxed) {
            return 0.0;
        }
        // all is well while the next fall leaves something and the next rise does not add up
        let low = prefill as f64 * 0.25 + slip as f64;
        let high = low + slip as f64 * 1.5;
        let least = least as f64;
        let off = least - least.clamp(low, high);
        let passing = off / CORRECT_IN;
        let steady = (get(&self.steady) + passing * 0.25).clamp(-MOST, MOST);
        self.passing.store(passing.to_bits(), Relaxed);
        self.steady.store(steady.to_bits(), Relaxed);
        (steady + passing).clamp(-MOST, MOST)
    }
}

/// What happened since the start, for the status line and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MonitorStats {
    /// Frames the capture side had to drop because the ring was full.
    pub overrun_frames: u64,
    /// Times the playback side ran dry after it had started.
    pub underruns: u64,
    /// Frames the playback side dropped to catch up.
    pub skipped_frames: u64,
}

impl MonitorRing {
    /// `frames` is rounded up to a power of two (at least 64).
    pub fn new(frames: usize) -> Arc<MonitorRing> {
        let cap = frames.max(64).next_power_of_two() as u64;
        Arc::new(MonitorRing {
            cap,
            data: (0..cap as usize * MONITOR_CHANNELS)
                .map(|_| AtomicU32::new(0))
                .collect(),
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
            prefill: AtomicU32::new(0),
            primed: AtomicBool::new(false),
            burst: AtomicU32::new(0),
            drift: Drift::new(),
            overruns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
        })
    }

    pub fn capacity_frames(&self) -> usize {
        self.cap as usize
    }

    /// Sets the cushion (control thread, when the capture opens). It is also the most the delay may grow to, times 4.
    pub fn set_prefill(&self, frames: u32) {
        self.prefill
            .store(frames.min((self.cap / 4) as u32), Relaxed);
    }

    pub fn prefill_frames(&self) -> u32 {
        self.prefill.load(Relaxed)
    }

    /// The cushion as it is now: `prefill_frames` and what it has grown by because that was too little.
    pub fn cushion_frames(&self) -> u32 {
        self.prefill_frames() + self.drift.extra.load(Relaxed)
    }

    /// Forgets everything in the ring (control thread, before a capture starts; the audio threads must not be pushing).
    pub fn clear(&self) {
        self.read.store(self.write.load(Acquire), Release);
        self.primed.store(false, Relaxed);
        self.burst.store(0, Relaxed);
        self.drift.reset();
    }

    /// How much faster (or slower) than its own clock the playback side reads the input now, less 1.
    pub fn drift(&self) -> f64 {
        f64::from_bits(self.drift.steady.load(Relaxed))
    }

    pub fn stats(&self) -> MonitorStats {
        MonitorStats {
            overrun_frames: self.overruns.load(Relaxed),
            underruns: self.underruns.load(Relaxed),
            skipped_frames: self.skipped.load(Relaxed),
        }
    }

    /// Capture thread. `input` = interleaved samples of `channels` channels. A missing channel 1 is silence.
    pub fn push(&self, input: &[f32], channels: usize) {
        if channels == 0 {
            return;
        }
        let frames = (input.len() / channels) as u64;
        let (w, r) = (self.write.load(Relaxed), self.read.load(Acquire));
        let room = self.cap - (w - r).min(self.cap);
        let take = frames.min(room);
        if take < frames {
            self.overruns.fetch_add(frames - take, Relaxed);
        }
        self.burst.fetch_max(frames as u32, Relaxed);
        let mask = self.cap - 1;
        for i in 0..take as usize {
            let slot = (((w + i as u64) & mask) as usize) * MONITOR_CHANNELS;
            let l = input[i * channels];
            let rt = if channels > 1 {
                input[i * channels + 1]
            } else {
                0.0
            };
            self.data[slot].store(l.to_bits(), Relaxed);
            self.data[slot + 1].store(rt.to_bits(), Relaxed);
        }
        self.write.store(w + take, Release);
    }

    /// Playback thread. Fills `out_l` / `out_r` (same length) with the next frames, silence where there are none.
    pub fn pop(&self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        let (w, mut r) = (self.write.load(Acquire), self.read.load(Relaxed));
        let mut avail = w - r;
        let prefill = self.cushion_frames() as u64;
        let since = self.drift.since_dry.load(Relaxed);
        self.drift
            .since_dry
            .store(since.saturating_add(n as u64).min(NONE), Relaxed);
        // too far behind: drop the oldest frames, keep the cushion
        if avail > prefill * 4 + n as u64 {
            let drop = avail - prefill;
            r += drop;
            avail = prefill;
            self.skipped.fetch_add(drop, Relaxed);
        }
        if !self.primed.load(Relaxed) {
            // a block larger than the cushion would run dry at once
            if avail < prefill.max(n as u64).max(1) {
                out_l[..n].fill(0.0);
                out_r[..n].fill(0.0);
                self.read.store(r, Release);
                return;
            }
            self.primed.store(true, Relaxed);
        }
        let burst = self.burst.load(Relaxed) as u64;
        let off = self
            .drift
            .watch(avail as i64 - n as i64, n as u64, prefill, burst);
        if avail < n as u64 {
            // ran dry: silence for this block, rebuild the cushion
            self.underruns.fetch_add(1, Relaxed);
            self.primed.store(false, Relaxed);
            let most = (self.cap / 4).saturating_sub(self.prefill_frames() as u64);
            self.drift.dry(n as u64, burst, most);
            out_l[..n].fill(0.0);
            out_r[..n].fill(0.0);
            self.read.store(r, Release);
            return;
        }
        if n == 0 {
            return;
        }
        let mask = self.cap - 1;
        let at = |i: u64, ch: usize| {
            let slot = ((i & mask) as usize) * MONITOR_CHANNELS;
            f32::from_bits(self.data[slot + ch].load(Relaxed))
        };
        let phase = f64::from_bits(self.drift.phase.load(Relaxed));
        let step = match off {
            // back in step with the input: glide to the next whole frame, from there on the samples pass unchanged
            0.0 if phase > 0.0 => 1.0 + ((1.0 - phase) / n as f64).min(0.0005),
            off => 1.0 + off,
        };
        let end = phase + n as f64 * step;
        let whole = (end + 1e-9).floor();
        let (r, phase) = if (step == 1.0 && phase == 0.0) || avail < whole as u64 {
            for (i, (l, rt)) in out_l.iter_mut().zip(out_r.iter_mut()).enumerate() {
                *l = at(r + i as u64, 0);
                *rt = at(r + i as u64, 1);
            }
            (r + n as u64, 0.0)
        } else {
            // two frames behind the last one take part in it; where they are not there yet the last one stands in
            let last = r + avail - 1;
            let at = |i: u64, ch: usize| at(i.min(last), ch);
            for (ch, out) in [&mut out_l[..n], &mut out_r[..n]].into_iter().enumerate() {
                let before = f32::from_bits(self.drift.before[ch].load(Relaxed));
                for (k, o) in out.iter_mut().enumerate() {
                    let pos = phase + k as f64 * step;
                    let i = pos as u64;
                    let a = if i == 0 { before } else { at(r + i - 1, ch) };
                    let (b, c, d) = (at(r + i, ch), at(r + i + 1, ch), at(r + i + 2, ch));
                    *o = between(a, b, c, d, (pos - i as f64) as f32);
                }
            }
            let rest = end - whole;
            (r + whole as u64, if rest < 1e-6 { 0.0 } else { rest })
        };
        for ch in 0..MONITOR_CHANNELS {
            self.drift.before[ch].store(at(r - 1, ch).to_bits(), Relaxed);
        }
        self.drift.phase.store(phase.to_bits(), Relaxed);
        self.read.store(r, Release);
    }
}

/// The value between `b` and `c` at `t` (0..1), on a smooth curve through the four frames.
fn between(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let (p, q) = (c - a, d - b);
    let u = b - c;
    b + 0.5 * t * (p + t * (-6.0 * u - 2.0 * p - q + t * (4.0 * u + p + q)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(from: usize, n: usize) -> Vec<f32> {
        (from..from + n)
            .flat_map(|i| [i as f32, -(i as f32)])
            .collect()
    }

    #[test]
    fn frames_come_out_in_order_once_the_cushion_is_there() {
        let ring = MonitorRing::new(256);
        ring.set_prefill(32);
        let (mut l, mut r) = ([9.0f32; 16], [9.0f32; 16]);
        ring.push(&stereo(0, 16), 2);
        ring.pop(&mut l, &mut r);
        assert!(l.iter().all(|x| *x == 0.0), "16 < 32: still priming");
        ring.push(&stereo(16, 32), 2);
        ring.pop(&mut l, &mut r);
        assert_eq!((l[0], r[0], l[15], r[15]), (0.0, 0.0, 15.0, -15.0));
        ring.pop(&mut l, &mut r);
        assert_eq!(l[0], 16.0);
        assert_eq!(ring.stats(), MonitorStats::default());
    }

    #[test]
    fn running_dry_is_counted_and_silent_until_the_cushion_is_back() {
        let ring = MonitorRing::new(256);
        ring.set_prefill(8);
        let (mut l, mut r) = ([0.0f32; 16], [0.0f32; 16]);
        ring.push(&stereo(0, 16), 2);
        ring.pop(&mut l, &mut r); // reads all 16
        ring.pop(&mut l, &mut r); // nothing left
        assert_eq!(ring.stats().underruns, 1);
        assert!(l.iter().all(|x| *x == 0.0));
        ring.push(&stereo(100, 16), 2);
        ring.pop(&mut l, &mut r);
        assert_eq!(l[0], 100.0, "the cushion is back");
    }

    #[test]
    fn a_full_ring_drops_the_newest_frames_and_counts_them() {
        let ring = MonitorRing::new(64);
        ring.push(&stereo(0, 100), 2);
        assert_eq!(ring.stats().overrun_frames, 36);
        ring.set_prefill(1);
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
        ring.pop(&mut l, &mut r);
        assert_eq!(l[63], 63.0, "the oldest 64 frames were kept");
    }

    #[test]
    fn falling_far_behind_skips_to_the_cushion() {
        let ring = MonitorRing::new(1024);
        ring.set_prefill(16);
        ring.push(&stereo(0, 400), 2); // > 16 * 4 + n
        let (mut l, mut r) = ([0.0f32; 8], [0.0f32; 8]);
        ring.pop(&mut l, &mut r);
        assert_eq!(ring.stats().skipped_frames, 384);
        assert_eq!(l[0], 384.0, "the newest 16 frames are what is left");
    }

    #[test]
    fn a_mono_capture_fills_the_left_side_only() {
        let ring = MonitorRing::new(64);
        ring.set_prefill(1);
        ring.push(&[0.5, 0.25], 1);
        let (mut l, mut r) = ([0.0f32; 2], [1.0f32; 2]);
        ring.pop(&mut l, &mut r);
        assert_eq!((l, r), ([0.5, 0.25], [0.0, 0.0]));
    }

    /// Runs `seconds` of a 440 Hz tone from an input whose clock is off by `ppm` through the ring; returns what came out.
    fn run(ring: &MonitorRing, ppm: f64, seconds: f64, periods: (usize, usize)) -> Vec<f32> {
        let (push, pop) = periods;
        let ahead = ring.prefill_frames() as f64 * 2.75;
        let tone = |i: u64| (i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() as f32;
        let (mut sent, mut out) = (0u64, Vec::new());
        let (mut l, mut r) = (vec![0.0f32; pop], vec![0.0f32; pop]);
        while (out.len() as f64) < seconds * 48000.0 {
            // what the input device has recorded by now, in whole periods
            let due = (out.len() as f64 + ahead) * (1.0 + ppm * 1e-6);
            while ((sent + push as u64) as f64) <= due {
                let block: Vec<f32> = (sent..sent + push as u64)
                    .flat_map(|i| [tone(i), 0.5])
                    .collect();
                ring.push(&block, 2);
                sent += push as u64;
            }
            ring.pop(&mut l, &mut r);
            out.extend_from_slice(&l);
        }
        out
    }

    #[test]
    fn an_input_with_another_clock_is_heard_for_a_long_time_without_a_gap() {
        for ppm in [-400.0, -60.0, 60.0, 400.0] {
            for periods in [(256, 256), (480, 128), (128, 512)] {
                let ring = MonitorRing::new(16384);
                ring.set_prefill(256);
                let out = run(&ring, ppm, 60.0, periods);
                let stats = ring.stats();
                // the first second may need a second start while the speed is found
                assert!(stats.underruns <= 1, "{ppm} ppm {periods:?}: {stats:?}");
                assert_eq!(stats.skipped_frames + stats.overrun_frames, 0, "{ppm}");
                // a sine has no step larger than 2 pi f / fs: a gap or a jump would show
                let most = 440.0 * std::f32::consts::TAU / 48000.0 * 1.01;
                let late = &out[out.len() / 4..];
                let step = late
                    .windows(2)
                    .fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs()));
                assert!(step <= most, "{ppm} ppm {periods:?}: a step of {step}");
                let peak = late.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                assert!((peak - 1.0).abs() < 0.001, "{peak}");
                assert!(ring.drift().abs() < 0.002, "{}", ring.drift());
            }
        }
    }

    #[test]
    fn while_the_clocks_agree_the_samples_pass_unchanged() {
        let tone = |i: usize| (i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() as f32;
        // also with a cushion that is used up to the last frame by every read (256 and 256), and with one read per four blocks
        for (prefill, periods) in [
            (256, (256, 256)),
            (512, (256, 256)),
            (64, (64, 64)),
            (256, (480, 128)),
            (128, (128, 512)),
        ] {
            let ring = MonitorRing::new(16384);
            ring.set_prefill(prefill);
            let out = run(&ring, 0.0, 20.0, periods);
            assert_eq!(ring.stats(), MonitorStats::default(), "{periods:?}");
            assert_eq!(ring.drift(), 0.0);
            let first = out.iter().position(|x| *x != 0.0).unwrap() - 1;
            for (i, x) in out[first..].iter().enumerate() {
                assert_eq!(*x, tone(i), "{periods:?} frame {i}");
            }
        }
    }

    /// A playback side that is called late, for three blocks at once, needs more than a cushion of one block.
    #[test]
    fn a_cushion_that_is_too_small_grows_until_it_suffices() {
        let ring = MonitorRing::new(16384);
        ring.set_prefill(256);
        let block = [0.5f32; 512];
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        let mut silent = Vec::new();
        for round in 0..2000 {
            // the input delivers one of the three after the reads
            ring.push(&block, 2);
            ring.push(&block, 2);
            for _ in 0..3 {
                ring.pop(&mut l, &mut r);
                if l.iter().all(|x| *x == 0.0) {
                    silent.push(round);
                }
            }
            ring.push(&block, 2);
        }
        // 62 rounds are a second
        assert!(silent.iter().all(|r| *r < 62), "{silent:?}");
        assert!(ring.cushion_frames() > 256 && ring.cushion_frames() <= 1024);
        ring.clear();
        assert_eq!(ring.cushion_frames(), 256, "the next input starts anew");
    }

    #[test]
    fn a_badly_wrong_clock_is_still_followed() {
        // two per cent slow, as a busy machine's timer is
        let ring = MonitorRing::new(16384);
        ring.set_prefill(256);
        let out = run(&ring, -20_000.0, 20.0, (256, 256));
        let late = &out[out.len() / 2..];
        let silent = late
            .windows(4)
            .filter(|w| w.iter().all(|x| *x == 0.0))
            .count();
        assert_eq!(silent, 0, "{:?} {}", ring.stats(), ring.drift());
        assert!((ring.drift() + 0.02).abs() < 0.005, "{}", ring.drift());
    }
}
