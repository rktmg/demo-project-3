//! The way from one renderer's sound to the next one's where only one of them can be run.
//!
//! An edit that changes the order of two effects cannot be crossfaded by rendering both orders: each effect runs once. So
//! how the old sound would have gone on for the next few milliseconds is worked out from what was last heard of it, by
//! linear prediction (Burg's method, which always gives a stable filter), and the new sound is crossfaded in from that. A
//! predicted continuation is close for held tones and chords. What cannot be predicted (noise) is made up from the errors
//! the prediction made before, taken in a shuffled order: it has the same level and colour, but it is not the same sound.
//! Nothing is muted.
//!
//! **The work is spread out.** Working out the filter is by far the dearest part (about two million multiplications for
//! both channels). The caller starts it with [`Splice::prepare`], gives it a share of each block with [`Splice::step`]
//! while the old sound goes on playing, and switches with [`Splice::start`] when it is ready, after about
//! [`PREPARE_SECONDS`] of audio (at least one block); if a new hit or echo has begun meanwhile the filter is worked out
//! again on the newer sound (up to twice). The predicted samples themselves are made one by one as they are
//! played. Every loop here has a fixed bound, and all buffers are made with the splice; nothing here allocates or locks.
//! (This crate is built optimised in debug builds too, see the workspace's `Cargo.toml`.)

/// Frames of what was heard that the prediction is worked out from.
const HISTORY: usize = 2048;
/// Past samples each predicted one is made of.
const ORDER: usize = 128;
/// Above 50 kHz the samples used are every second one (x[t-2], x[t-4], ...), so that the filter reaches as far back in
/// time as at the usual rates: a voice or a synthesiser is then followed far more closely (measured with
/// `splice_quality`), at the same cost. Each of the two interleaved halves is continued on its own, which leaves a small
/// alternating error above the audible band.
const HIGH_RATE_STRIDE: usize = 2;
/// Samples before the current one that a prediction can reach.
const SPAN: usize = ORDER * HIGH_RATE_STRIDE;
/// Length of the crossfade from the prediction to the new sound: as long as the engine's other crossfades. The longer it
/// is, the further the prediction strays before the new sound has taken over (measured: 10 ms left holes of up to 24 dB).
const SECONDS: f64 = 0.005;
/// Audio time over which the preparation is spread. Longer makes each callback's share smaller; a sound that changes
/// meanwhile is caught by trying the filter before it is used (see [`CHECK`]). At most [`AGAIN`] further rounds, so a
/// change of order is taken over within three times this plus three blocks.
pub const PREPARE_SECONDS: f64 = 0.002;
/// The stretch of recent prediction errors that the unpredictable part is made from, and the parts its usual size is read
/// from.
const EXCITE: usize = 1024;
const PARTS: usize = 8;
/// A new hit or echo that begins while the filter is being worked out is not in it. Before the filter is used it is
/// therefore tried on the samples heard since (at most [`CHECK`] of them); if it misses them by far more than it missed
/// what it was made from, the work is begun again on the newer sound, at most [`AGAIN`] times.
const CHECK: usize = 128;
const AGAIN: u32 = 2;
/// Each step further from what was heard counts for a little less, so that no rounding error can grow.
const DAMP: f64 = 0.9999;
/// A sample of the new sound this many times louder than anything of the old sound's last [`RECENT`] frames is the start
/// of a new hit: the old sound, which knows nothing of it, then gives way within [`ONSET_SECONDS`], or the hit would
/// lose its attack.
const ONSET: f32 = 1.5;
const RECENT: usize = 512;
const ONSET_SECONDS: f64 = 0.5 * 0.001;
/// Parts the sums of a pass are kept in.
const LANES: usize = 8;
/// Orders to work out in all: both channels.
const TOTAL: usize = 2 * ORDER;
struct Channel {
    /// The last `HISTORY` samples, a ring.
    heard: Vec<f32>,
    /// What the prediction is worked out from: the forward errors (in the end, what the filter cannot foresee) and the
    /// backward errors.
    fwd: Vec<f64>,
    bwd: Vec<f64>,
    /// The filter: x[t] + a[1] x[t-s] + ... + a[ORDER] x[t-ORDER s] is small (s: the stride).
    a: [f64; ORDER + 1],
    /// Frames in `fwd`, their energy and their loudest.
    n: usize,
    power: f64,
    peak: f64,
    /// Set when the filter has explained everything: no further orders.
    done: bool,
    /// The size an unforeseen error usually has, and how much of it is put back.
    usual: f64,
    amount: f64,
    /// While predicting: the last samples, newest last, and the draw of the errors.
    last: [f64; SPAN],
    /// Samples between those the filter uses.
    stride: usize,
    seed: u32,
    /// During a crossfade: the loudest of the old sound just before it, and how far a new hit has pushed the old sound
    /// out (0 = none has).
    recent: f32,
    onset: f32,
}

pub struct Splice {
    channels: [Channel; 2],
    /// Where the next sample goes in the rings, and how many samples they hold.
    at: usize,
    held: usize,
    rate: f64,
    /// Frames of the crossfade, and how many of them are done.
    len: usize,
    done: usize,
    /// Orders worked out so far (of `total`); `None` when nothing is being prepared.
    work: Option<usize>,
    /// Frames heard since the preparation took its copy, and how often it has been begun again.
    since: usize,
    again: u32,
}

impl Splice {
    pub fn new(rate: f64) -> Splice {
        let len = ((SECONDS * rate) as usize).max(1);
        let stride = if rate <= 50_000.0 {
            1
        } else {
            HIGH_RATE_STRIDE
        };
        let channel = || Channel {
            heard: vec![0.0; HISTORY],
            fwd: vec![0.0; HISTORY],
            bwd: vec![0.0; HISTORY],
            a: [0.0; ORDER + 1],
            n: 0,
            power: 0.0,
            peak: 0.0,
            done: false,
            usual: 0.0,
            amount: 0.0,
            last: [0.0; SPAN],
            stride,
            seed: 1,
            recent: 0.0,
            onset: 0.0,
        };
        Splice {
            channels: [channel(), channel()],
            at: 0,
            held: 0,
            rate,
            len,
            done: len,
            work: None,
            since: 0,
            again: 0,
        }
    }

    /// Forgets what was heard, ends a crossfade and drops a preparation: after silence, a stop or a seek there is nothing
    /// to go on from.
    pub fn clear(&mut self) {
        self.held = 0;
        self.done = self.len;
        self.work = None;
        self.again = 0;
    }

    /// Whether a crossfade is under way.
    pub fn active(&self) -> bool {
        self.done < self.len
    }

    /// Whether a preparation has been begun and not yet used or dropped.
    pub fn preparing(&self) -> bool {
        self.work.is_some()
    }

    /// Whether [`start`](Self::start) has nothing left to work out.
    pub fn ready(&self) -> bool {
        self.work == Some(TOTAL)
    }

    /// Drops a preparation that is not needed after all.
    pub fn cancel(&mut self) {
        self.work = None;
        self.again = 0;
    }

    /// Begins a preparation from what has been heard up to now (a copy of [`HISTORY`] frames for each channel).
    pub fn prepare(&mut self) {
        let start = (self.at + HISTORY - self.held) % HISTORY;
        for c in &mut self.channels {
            c.n = self.held;
            let first = (HISTORY - start).min(c.n);
            for (x, v) in c.fwd[..first].iter_mut().zip(&c.heard[start..]) {
                *x = f64::from(*v);
            }
            for (x, v) in c.fwd[first..c.n].iter_mut().zip(&c.heard) {
                *x = f64::from(*v);
            }
            c.bwd[..c.n].copy_from_slice(&c.fwd[..c.n]);
            c.peak = c.fwd[..c.n].iter().fold(0.0f64, |m, v| m.max(v.abs()));
            c.power = c.fwd[..c.n].iter().map(|v| v * v).sum();
            c.a = [0.0; ORDER + 1];
            c.a[0] = 1.0;
            c.done = false;
        }
        self.work = Some(0);
        self.since = 0;
    }

    /// Orders of the preparation that a block of `frames` frames pays for: proportional to its length, at least one.
    fn share(&self, frames: usize) -> usize {
        let share = frames as f64 * TOTAL as f64 / (self.rate * PREPARE_SECONDS);
        (share as usize).clamp(1, TOTAL)
    }

    /// Does the part of the preparation that a block of `frames` frames pays for. True when it is ready.
    pub fn step(&mut self, frames: usize) -> bool {
        self.advance(self.share(frames));
        if !self.ready() {
            return false;
        }
        if self.again < AGAIN && self.outdated() {
            self.again += 1;
            self.prepare();
            return false;
        }
        true
    }

    /// Whether the filter, worked out on an earlier copy, no longer fits what has been heard since.
    fn outdated(&self) -> bool {
        let new = self.since.min(CHECK);
        self.channels.iter().any(|c| {
            let order = ORDER.min(c.n / 2 / c.stride);
            // (there must be enough in the ring behind the samples tried)
            let new = new.min(self.held.saturating_sub(order * c.stride));
            let at = |back: usize| f64::from(c.heard[(self.at + HISTORY - back) % HISTORY]);
            let (mut error, mut loudest) = (0.0, 0.0f64);
            for back in 1..=new {
                let mut e = at(back);
                for j in 1..=order {
                    e += c.a[j] * at(back + j * c.stride);
                }
                error += e * e;
                loudest = loudest.max(at(back).abs());
            }
            let allowed = 4.0 * c.usual + 0.01 * c.peak;
            loudest > 1.5 * c.peak || error > new as f64 * allowed * allowed
        })
    }

    fn advance(&mut self, orders: usize) {
        let Some(mut work) = self.work else {
            return;
        };
        let end = (work + orders).min(TOTAL);
        while work < end {
            // (the two channels take turns)
            let c = &mut self.channels[work % 2];
            c.order(work / 2 + 1);
            work += 1;
            if work + 2 > TOTAL {
                c.finish();
            }
        }
        self.work = Some(work);
    }

    /// The sound given to [`process`](Self::process) from now on comes from another source: cross over to it. Anything of
    /// the preparation that is left is done here (the audio engine only calls this when [`ready`](Self::ready)).
    pub fn start(&mut self) {
        if self.work.is_none() {
            self.prepare();
        }
        self.advance(TOTAL);
        for c in &mut self.channels {
            c.last = [0.0; SPAN];
            let have = SPAN.min(self.held);
            for k in 0..have {
                c.last[SPAN - have + k] =
                    f64::from(c.heard[(self.at + HISTORY - have + k) % HISTORY]);
            }
            c.seed = 0x2545_f491;
            let have = RECENT.min(self.held);
            c.recent = (1..=have).fold(0.0f32, |m, back| {
                m.max(c.heard[(self.at + HISTORY - back) % HISTORY].abs())
            });
            c.onset = 0.0;
            // the sound may have grown since the copy was taken: the guard against runaway goes by what it is now
            c.peak = c.last.iter().fold(c.peak, |m, v| m.max(v.abs()));
        }
        self.work = None;
        self.again = 0;
        self.done = 0;
    }

    /// Takes a block of what is about to be heard: crossfades it while a crossfade is under way, and remembers it.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let fading = n.min(self.len - self.done);
        let rise = (1.0 / (ONSET_SECONDS * self.rate)).min(1.0) as f32;
        // one decision for both channels, or a hit would move the stereo picture
        let hit = l.iter().zip(r.iter()).take(fading).position(|(a, b)| {
            let [x, y] = &self.channels;
            a.abs() > ONSET * x.recent + 0.02 || b.abs() > ONSET * y.recent + 0.02
        });
        for (c, x) in self.channels.iter_mut().zip([l, r]) {
            for (k, v) in x.iter_mut().take(fading).enumerate() {
                let t = (self.done + k + 1) as f32 / self.len as f32;
                // raised cosine: 0 -> 1, level at both ends
                let mut new = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
                if c.onset > 0.0 || hit.is_some_and(|at| k >= at) {
                    c.onset = (c.onset + rise).min(1.0);
                    // from where it is to the new sound alone
                    new += (1.0 - new) * c.onset;
                }
                let was = c.predict();
                *v = was + (*v - was) * new;
            }
            for (k, v) in x.iter().take(n).enumerate() {
                c.heard[(self.at + k) % HISTORY] = if v.is_finite() { *v } else { 0.0 };
            }
        }
        self.done += fading;
        self.since = self.since.saturating_add(n).min(HISTORY);
        self.at = (self.at + n) % HISTORY;
        self.held = (self.held + n).min(HISTORY);
    }
}

/// The shortest and longest length over which [`Smooth`] takes a step away. Short is better for the level (what is added
/// can stand against the signal while it lasts), long is better for a low tone (the ramp has a slope of its own).
const SMOOTH_SECONDS: (f64, f64) = (0.001, 0.003);
/// The steepest the ramp may be, against the signal's own largest sample step, where the longest length allows it.
const RAMP_SLOPE: f32 = 0.25;
/// Samples of the new sound whose largest step tells what the signal does by itself.
const OWN: usize = 64;

/// Takes the step out of a switch whose two sides cannot both be rendered and whose new sound is there at once. Where the
/// jump from the last sample heard to the first new one is larger than the steps the signal makes by itself (the last one
/// of the old sound, the first [`OWN`] of the new), the excess is added to the new sound and lets go of it over
/// [`SMOOTH_SECONDS`]: as short as keeps the slope of the ramp below [`RAMP_SLOPE`] of the signal's own. Nothing of the old sound is predicted or made up, and the new sound is at its full level from its
/// first sample. It does not hide a change of timbre or level, and it can add a short low thump where the step is large.
pub struct Smooth {
    /// The last two samples heard, newest last, of each channel.
    last: [[f32; 2]; 2],
    off: [f32; 2],
    /// The shortest and longest ramp, and the one under way, in samples.
    bounds: (usize, usize),
    len: usize,
    done: usize,
    armed: bool,
}

impl Smooth {
    pub fn new(rate: f64) -> Smooth {
        let samples = |s: f64| ((s * rate) as usize).max(1);
        let bounds = (samples(SMOOTH_SECONDS.0), samples(SMOOTH_SECONDS.1));
        let len = bounds.0;
        Smooth {
            last: [[0.0; 2]; 2],
            off: [0.0; 2],
            bounds,
            len,
            done: len,
            armed: false,
        }
    }

    /// What is given to [`process`](Self::process) next comes after a switch.
    pub fn arm(&mut self) {
        self.armed = true;
    }

    pub fn clear(&mut self) {
        self.last = [[0.0; 2]; 2];
        self.done = self.len;
        self.armed = false;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        if n == 0 {
            return;
        }
        if self.armed {
            self.armed = false;
            self.done = 0;
            self.len = self.bounds.0;
            for c in 0..2 {
                let side: &[f32] = if c == 0 { &l[..n] } else { &r[..n] };
                let [before, was] = self.last[c];
                // only what is more than the signal does by itself is a step: the rest (all of it, for noise) stays
                let own = side[..n.min(OWN)]
                    .windows(2)
                    .fold((was - before).abs(), |m, w| m.max((w[1] - w[0]).abs()));
                let off = was - side[0];
                let off = off - off.clamp(-own, own);
                self.off[c] = if off.is_finite() { off } else { 0.0 };
                if self.off[c] != 0.0 {
                    // (a raised cosine is at its steepest halfway: pi / 2 of the step per length)
                    let gentle = std::f32::consts::FRAC_PI_2 * self.off[c].abs()
                        / (RAMP_SLOPE * own.max(f32::MIN_POSITIVE));
                    self.len = self.len.max(gentle.min(self.bounds.1 as f32) as usize);
                }
            }
        }
        let fading = n.min(self.len - self.done);
        for (c, side) in [l, r].into_iter().enumerate() {
            for (k, v) in side.iter_mut().take(fading).enumerate() {
                let t = (self.done + k) as f32 / self.len as f32;
                *v += self.off[c] * (0.5 + 0.5 * (std::f32::consts::PI * t).cos());
            }
            self.last[c] = match n {
                1 => [self.last[c][1], side[0]],
                _ => [side[n - 2], side[n - 1]],
            };
        }
        self.done += fading;
    }
}

impl Channel {
    /// One order of Burg's method: two passes over the history.
    ///
    /// The backward errors are kept shifted by the order (`bwd[i - m]` is the one that goes with `fwd[i]` after order
    /// `m - 1`), so that both passes pair the same two slices element by element and the compiler can do several samples
    /// at once. The sums are kept in [`LANES`] parts for the same reason.
    fn order(&mut self, m: usize) {
        let n = self.n;
        // too little to go on for this order
        if self.done || m * self.stride > n / 2 {
            return;
        }
        let lag = m * self.stride;
        let (x, bwd) = (&mut self.fwd[lag..n], &mut self.bwd[..n - lag]);
        let (mut num, mut den) = ([0.0f64; LANES], [0.0f64; LANES]);
        let ((xs, x_rest), (bs, b_rest)) = (x.as_chunks::<LANES>(), bwd.as_chunks::<LANES>());
        for (i, (f, b)) in x_rest.iter().zip(b_rest).enumerate() {
            num[i] += f * b;
            den[i] += f * f + b * b;
        }
        for (f, b) in xs.iter().zip(bs) {
            for i in 0..LANES {
                num[i] += f[i] * b[i];
                den[i] += f[i] * f[i] + b[i] * b[i];
            }
        }
        let (num, den): (f64, f64) = (num.iter().sum(), den.iter().sum());
        // what is left to explain is rounding noise: stop here
        if den <= self.power * 1e-12 {
            self.done = true;
            return;
        }
        let k = (-2.0 * num / den).clamp(-1.0, 1.0);
        let a = &mut self.a;
        for i in 0..=m / 2 {
            let (lo, hi) = (a[i], a[m - i]);
            a[i] = lo + k * hi;
            a[m - i] = hi + k * lo;
        }
        for (f, b) in x.iter_mut().zip(bwd) {
            let (was_f, was_b) = (*f, *b);
            *f = was_f + k * was_b;
            *b = was_b + k * was_f;
        }
    }

    /// After the last order: the usual size of what was not foreseen, and the damping.
    fn finish(&mut self) {
        let n = self.n;
        let order = ORDER.min(n / 2 / self.stride);
        let first = order * self.stride;
        self.usual = 0.0;
        self.amount = 0.0;
        if order > 0 {
            // what the filter could not foresee: its usual size (the median over parts of the recent past, so that one
            // click does not set it), and draws from those errors themselves, the same draws for both channels
            let recent = &self.fwd[n - EXCITE.min(n - first)..n];
            let mut sizes = [0.0f64; PARTS];
            let part = (recent.len() / PARTS).max(1);
            for (size, p) in sizes.iter_mut().zip(recent.rchunks(part)) {
                *size = p.iter().map(|e| e * e).sum::<f64>() / p.len() as f64;
            }
            sizes.sort_unstable_by(f64::total_cmp);
            self.usual = sizes[PARTS / 2].sqrt();
            // a sound that is nearly all foreseen (held tones) gets none of this: the errors are then those of the odd
            // bend or earlier change, which must not be replayed. In full from an eighth of the signal's size on.
            let level = (self.power / n as f64).sqrt();
            if level > 0.0 {
                self.amount = (self.usual / level * 8.0).min(1.0).powi(2);
            }
        }
        let mut damp = 1.0;
        for c in self.a.iter_mut() {
            *c *= damp;
            damp *= DAMP;
        }
    }

    /// The next sample of how the old sound goes on. Silence follows from nothing.
    fn predict(&mut self) -> f32 {
        let order = ORDER.min(self.n / 2 / self.stride);
        let mut v = 0.0;
        if self.n == 0 {
            return 0.0;
        }
        if order == 0 {
            // too little to go on: hold the last value and let it die away
            v = self.last[SPAN - 1] * 0.99;
        } else {
            for j in 1..=ORDER {
                v -= self.a[j] * self.last[SPAN - j * self.stride];
            }
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            let recent = EXCITE.min(self.n - order * self.stride);
            let e = self.fwd[self.n - recent + self.seed as usize % recent];
            v += self.amount * e.clamp(-3.0 * self.usual, 3.0 * self.usual);
            v = v.clamp(-self.peak * 1.5, self.peak * 1.5);
        }
        self.last.copy_within(1.., 0);
        self.last[SPAN - 1] = v;
        v as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(splice: &mut Splice, from: usize, n: usize, f: &dyn Fn(usize) -> f32) -> Vec<f32> {
        let mut l: Vec<f32> = (from..from + n).map(f).collect();
        let mut r = l.clone();
        for (a, b) in l.chunks_mut(100).zip(r.chunks_mut(100)) {
            splice.process(a, b);
        }
        assert_eq!(l, r);
        l
    }

    fn tone(k: usize) -> f32 {
        let t = k as f32 * std::f32::consts::TAU / 48000.0;
        0.3 * (t * 220.0).sin() + 0.2 * (t * 277.2).sin() + 0.1 * (t * 1975.0).sin()
    }

    #[test]
    fn a_chord_is_continued_closely() {
        let mut s = Splice::new(48000.0);
        run(&mut s, 0, 5000, &tone);
        s.start();
        // the new source is silent, so what comes out is the prediction under the falling half of the crossfade
        let got = run(&mut s, 5000, 480, &|_| 0.0);
        for (k, v) in got.iter().enumerate().take(96) {
            // the crossfade is 240 frames at this rate
            let t = (k + 1) as f32 / 240.0;
            let old = 0.5 + 0.5 * (std::f32::consts::PI * t).cos();
            // (the tolerance shrinks with the weight of the old sound: the prediction itself is within 0.02)
            assert!((v - tone(5000 + k) * old).abs() < 0.02 * old, "{k}: {v}");
        }
        assert!(!s.active());
    }

    #[test]
    fn a_change_to_the_same_sound_is_not_heard() {
        let mut s = Splice::new(48000.0);
        run(&mut s, 0, 4000, &tone);
        s.start();
        let got = run(&mut s, 4000, 960, &tone);
        let d = got
            .iter()
            .enumerate()
            .fold(0.0f32, |m, (k, v)| m.max((v - tone(4000 + k)).abs()));
        assert!(d < 0.03, "{d}");
    }

    /// Noise cannot be predicted sample by sample, but its level and colour go on: no hole where one noise takes over
    /// from another.
    #[test]
    fn noise_keeps_its_level_through_a_change() {
        let noise = |k: usize| {
            let mut x = (k as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
            x ^= x >> 15;
            x = x.wrapping_mul(0x2c1b_3c6d);
            (x >> 8) as f32 / 16_777_216.0 - 0.5
        };
        let rms = |a: &[f32]| (a.iter().map(|x| x * x).sum::<f32>() / a.len() as f32).sqrt();
        // white noise, and noise with a strong tone in it
        for tone_level in [0.0, 0.3] {
            let old = |k: usize| noise(k) * 0.4 + tone_level * tone(k);
            let new = |k: usize| noise(k + 1_000_000) * 0.4 + tone_level * tone(k);
            let mut s = Splice::new(48000.0);
            let before = run(&mut s, 0, 5000, &old);
            s.start();
            let got = run(&mut s, 5000, 480, &new);
            let usual = rms(&before[4040..]);
            let quietest = got.chunks(96).map(rms).fold(f32::MAX, f32::min);
            assert!(
                quietest > 0.6 * usual,
                "{tone_level}: {quietest} of {usual}"
            );
        }
    }

    #[test]
    fn noise_stays_bounded_and_silence_stays_silent() {
        let noise = |k: usize| {
            let mut x = (k as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
            x ^= x >> 15;
            x = x.wrapping_mul(0x2c1b_3c6d);
            (x >> 8) as f32 / 16_777_216.0 - 0.5
        };
        let mut s = Splice::new(48000.0);
        for len in [1, 2, 7, 63, 129, 3000] {
            s.clear();
            run(&mut s, 0, len, &noise);
            s.start();
            let got = run(&mut s, len, 480, &|_| 0.0);
            assert!(
                got.iter().all(|v| v.is_finite() && v.abs() <= 0.76),
                "{len}"
            );
        }
        s.clear();
        s.start();
        assert!(run(&mut s, 0, 480, &|_| 0.0).iter().all(|v| *v == 0.0));
    }

    /// Spread over blocks of any length, the preparation gives the same result as done at once, takes about
    /// [`PREPARE_SECONDS`] of audio, and no block is given more than its share.
    #[test]
    fn the_work_of_each_block_is_bounded() {
        for rate in [44100.0, 48000.0, 88200.0, 96000.0f64] {
            for block in [32usize, 64, 128, 256, 512] {
                let mut spread = Splice::new(rate);
                let mut at_once = Splice::new(rate);
                run(&mut spread, 0, 5000, &tone);
                run(&mut at_once, 0, 5000, &tone);
                let share = spread.share(block);
                let limit = block as f64 * TOTAL as f64 / (rate * PREPARE_SECONDS);
                assert!(share == 1 || share as f64 <= limit, "{rate} {block}");
                spread.prepare();
                let mut blocks = 1;
                while !spread.step(block) {
                    blocks += 1;
                    assert!(blocks <= TOTAL, "never ready");
                }
                let seconds = (blocks * block) as f64 / rate;
                let limit_seconds = PREPARE_SECONDS * 1.1 + block as f64 / rate;
                assert!(seconds <= limit_seconds, "{rate} {block}: {seconds}");
                spread.start();
                at_once.start();
                let a = run(&mut spread, 5000, 480, &|_| 0.0);
                let b = run(&mut at_once, 5000, 480, &|_| 0.0);
                assert_eq!(a, b, "{rate} {block}");
            }
        }
    }
}
