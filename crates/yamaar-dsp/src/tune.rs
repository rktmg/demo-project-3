//! YamAar Tune — automatic vocal pitch correction, written from the documented behaviour:
//!  1. a YIN pitch tracker (low-passed, decimated, analysed every ~5 ms, refined at the full rate),
//!  2. a correction stage (target note of the key, hysteresis, Flex-Tune dead zone, Naturalize, Amount, Retune Speed,
//!     Humanize),
//! 3. a pitch-synchronous overlap-add (TD-PSOLA) shifter that keeps the formants (Formant, Formant Preserve),
//! 4. dry/wet mix delayed to the same latency, output gain and a soft clipper.
//!
//! Unvoiced sound (consonants, breath, silence) passes through as identity grains. Mono or stereo; both channels share the
//! pitch marks. Latency: 2.7 × the longest period it tracks (`yamaar_fxparams::tune::latency_for`).
use crate::common::{copy_ring, same_kind, touch, Effect, ProcessContext};
use std::f64::consts::{PI, TAU};
use yamaar_fxparams::tune as p;

const WINDOW: usize = 256; // decimated samples per analysis window
const HOP: usize = 64; // decimated samples between analyses
const UNVOICED_HZ: f64 = 200.0;
const MIN_WINDOW_SUM: f32 = 0.3;
const FORMANT_MAX: f64 = std::f64::consts::SQRT_2;

fn pow2_at_least(n: usize) -> usize {
    n.next_power_of_two().max(2)
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}
impl Biquad {
    fn lowpass(cutoff: f64, rate: f64) -> Biquad {
        let w = TAU * cutoff / rate;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Biquad {
            b0: (1.0 - c) / 2.0 / a0,
            b1: (1.0 - c) / a0,
            b2: (1.0 - c) / 2.0 / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Result of one analysis frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Analysis {
    pub voiced: bool,
    /// Full-rate frames (valid when voiced).
    pub period: f64,
    pub level_db: f32,
    /// 1 − the YIN dip (1 = perfectly periodic).
    pub clarity: f32,
}

/// YIN pitch tracker.
pub struct PitchTracker {
    rate: f64,
    f_min: f64,
    decim: usize,
    tau_min: usize,
    tau_max: usize,
    ds: Vec<f32>,
    full: Vec<f32>,
    ds_mask: usize,
    full_mask: usize,
    ds_write: usize,
    full_write: usize,
    phase: usize,
    since_hop: usize,
    filled: usize,
    lp: [Biquad; 2],
    diff: Vec<f64>,
    cm: Vec<f64>,
    last_good: f64,
    octave_suspect: u32,
    pub last: Analysis,
}

impl PitchTracker {
    pub fn new(rate: f64, low_latency: bool) -> PitchTracker {
        let f_min = if low_latency {
            p::LOW_LATENCY_MIN_HZ
        } else {
            p::NORMAL_MIN_HZ
        };
        let decim = ((rate / 12000.0).round() as usize).max(1);
        let rate_d = rate / decim as f64;
        let tau_min = ((rate_d / p::MAX_HZ).ceil() as usize).max(2);
        let tau_max = (rate_d / f_min).floor() as usize + 1;
        let cutoff = 0.42 * rate_d;
        PitchTracker {
            rate,
            f_min,
            decim,
            tau_min,
            tau_max,
            ds: vec![0.0; 1024],
            full: vec![0.0; pow2_at_least((WINDOW + tau_max) * decim + 2 * decim * tau_max)],
            ds_mask: 1023,
            full_mask: 0,
            ds_write: 0,
            full_write: 0,
            phase: 0,
            since_hop: 0,
            filled: 0,
            lp: [Biquad::lowpass(cutoff, rate), Biquad::lowpass(cutoff, rate)],
            diff: vec![0.0; tau_max + 2],
            cm: vec![1.0; tau_max + 2],
            last_good: 0.0,
            octave_suspect: 0,
            last: Analysis::default(),
        }
        .finish()
    }

    fn finish(mut self) -> PitchTracker {
        self.full_mask = self.full.len() - 1;
        self
    }

    /// Takes over the state of `o`, a tracker for the same rate and range. No allocation.
    fn copy_from(&mut self, o: &PitchTracker) {
        if self.ds.len() != o.ds.len() || self.full.len() != o.full.len() {
            return;
        }
        self.ds.copy_from_slice(&o.ds);
        self.full.copy_from_slice(&o.full);
        self.ds_write = o.ds_write;
        self.full_write = o.full_write;
        self.phase = o.phase;
        self.since_hop = o.since_hop;
        self.filled = o.filled;
        self.lp = o.lp;
        self.last_good = o.last_good;
        self.octave_suspect = o.octave_suspect;
        self.last = o.last;
    }

    pub fn reset(&mut self) {
        self.ds.fill(0.0);
        self.full.fill(0.0);
        self.ds_write = 0;
        self.full_write = 0;
        self.phase = 0;
        self.since_hop = 0;
        self.filled = 0;
        for b in self.lp.iter_mut() {
            b.z1 = 0.0;
            b.z2 = 0.0;
        }
        self.last_good = 0.0;
        self.octave_suspect = 0;
        self.last = Analysis::default();
    }

    /// Frames of the analysed window's centre behind the newest input.
    pub fn frame_delay(&self) -> usize {
        (WINDOW + self.tau_max) * self.decim / 2
    }

    pub fn max_period(&self) -> f64 {
        self.rate / self.f_min
    }

    pub fn hop_frames(&self) -> usize {
        HOP * self.decim
    }

    /// Feeds one sample; true when a new analysis (`self.last`) is ready.
    pub fn push(&mut self, x: f32, threshold: f32, gate_db: f32) -> bool {
        self.full[self.full_write & self.full_mask] = x;
        self.full_write = self.full_write.wrapping_add(1);
        let y0 = self.lp[0].run(x as f64);
        let y = self.lp[1].run(y0);
        self.phase += 1;
        if self.phase < self.decim {
            return false;
        }
        self.phase = 0;
        self.ds[self.ds_write & self.ds_mask] = y as f32;
        self.ds_write = self.ds_write.wrapping_add(1);
        self.filled = (self.filled + 1).min(WINDOW + self.tau_max + 8);
        self.since_hop += 1;
        if self.since_hop < HOP || self.filled < WINDOW + self.tau_max {
            return false;
        }
        self.since_hop = 0;
        self.analyse(threshold, gate_db);
        true
    }

    fn d(&self, back: usize) -> f64 {
        // sample `back` decimated samples before the newest
        self.ds[(self.ds_write.wrapping_sub(1 + back)) & self.ds_mask] as f64
    }

    fn analyse(&mut self, threshold: f32, gate_db: f32) {
        let span = WINDOW + self.tau_max;
        // level of the window
        let mut e = 0.0;
        for j in 0..WINDOW {
            let v = self.d(j);
            e += v * v;
        }
        let rms = (e / WINDOW as f64).sqrt();
        let level_db = if rms > 1e-9 {
            (20.0 * rms.log10()) as f32
        } else {
            -120.0
        };
        self.last = Analysis {
            voiced: false,
            period: 0.0,
            level_db,
            clarity: 0.0,
        };
        if level_db < gate_db {
            self.octave_suspect = 0;
            return;
        }
        // difference function; `a` = window start (older sample index = back)
        let tmax = self.tau_max;
        for tau in 1..=tmax {
            let mut s = 0.0;
            for j in 0..WINDOW {
                let a = self.d(span - 1 - j);
                let bb = self.d(span - 1 - j - tau);
                let dlt = a - bb;
                s += dlt * dlt;
            }
            self.diff[tau] = s;
        }
        // cumulative mean normalised difference
        let mut running = 0.0;
        let cm = &mut self.cm;
        cm.iter_mut().for_each(|v| *v = 1.0);
        for tau in 1..=tmax {
            running += self.diff[tau];
            cm[tau] = if running > 0.0 {
                self.diff[tau] * tau as f64 / running
            } else {
                1.0
            };
        }
        let mut best = 0usize;
        let mut tau = self.tau_min;
        while tau < tmax {
            if (cm[tau] as f32) < threshold {
                while tau + 1 < tmax && cm[tau + 1] < cm[tau] {
                    tau += 1;
                }
                best = tau;
                break;
            }
            tau += 1;
        }
        if best == 0 {
            // no dip under the threshold: unvoiced (clarity of the best candidate for the display)
            let m = (self.tau_min..tmax).map(|t| cm[t]).fold(1.0, f64::min);
            self.last.clarity = (1.0 - m).clamp(0.0, 1.0) as f32;
            self.octave_suspect = 0;
            return;
        }
        // parabolic interpolation
        let (y0, y1, y2) = (cm[best - 1], cm[best], cm[best + 1.min(tmax - best)]);
        let den = y0 - 2.0 * y1 + y2;
        let shift = if den.abs() > 1e-12 {
            0.5 * (y0 - y2) / den
        } else {
            0.0
        };
        let cm_best = cm[best];
        let coarse = (best as f64 + shift.clamp(-1.0, 1.0)) * self.decim as f64;
        let mut period = self.refine(coarse);
        // octave jumps against the previous frame only count when they persist
        if self.last_good > 0.0 {
            let r = period / self.last_good;
            if (r - 2.0).abs() < 0.2 || (r - 0.5).abs() < 0.1 {
                self.octave_suspect += 1;
                if self.octave_suspect < 4 {
                    period = self.last_good;
                }
            } else {
                self.octave_suspect = 0;
            }
        }
        self.last_good = period;
        self.last = Analysis {
            voiced: true,
            period,
            level_db,
            clarity: (1.0 - cm_best).clamp(0.0, 1.0) as f32,
        };
    }

    /// Refines the coarse lag (full-rate frames) with a local search on the full-rate signal.
    fn refine(&self, coarse: f64) -> f64 {
        let reach = self.decim as i64 + 1;
        let c = coarse.round() as i64;
        let n = (2.0 * coarse).round() as usize; // compare two periods
        let n = n.clamp(64, 2048);
        let at = |back: i64| -> f64 {
            self.full[(self.full_write.wrapping_sub(1 + back as usize)) & self.full_mask] as f64
        };
        let mut best = (f64::MAX, c);
        let mut scores = [f64::MAX; 64];
        let mut ns = 0usize;
        for lag in (c - reach)..=(c + reach) {
            if lag < 4 || (lag as usize + n + 2) >= self.full.len() {
                ns += 1;
                continue;
            }
            let mut s = 0.0;
            for j in 0..n as i64 {
                let d = at(j) - at(j + lag);
                s += d * d;
            }
            scores[ns] = s;
            ns += 1;
            if s < best.0 {
                best = (s, lag);
            }
        }
        let i = (best.1 - (c - reach)) as usize;
        if i == 0 || i + 1 >= ns || scores[i - 1] == f64::MAX || scores[i + 1] == f64::MAX {
            return best.1 as f64;
        }
        let (a, b, d) = (scores[i - 1], scores[i], scores[i + 1]);
        let den = a - 2.0 * b + d;
        let sh = if den.abs() > 1e-18 {
            0.5 * (a - d) / den
        } else {
            0.0
        };
        best.1 as f64 + sh.clamp(-1.0, 1.0)
    }
}

#[derive(Clone, Copy, Default)]
struct Frame {
    time: i64,
    period: f64,
    ratio: f64,
    voiced: bool,
}

/// What the editor shows: updated by the audio thread, read by whoever owns the effect.
#[derive(Clone, Copy, Debug, Default)]
pub struct Live {
    pub voiced: bool,
    pub detected_hz: f32,
    pub detected_midi: f32,
    pub output_midi: f32,
    pub target_note: i32,
    pub correction_cents: f32,
}

pub struct Tune {
    rate: f64,
    trackers: [PitchTracker; 2],
    active: usize,
    latency: usize,
    mask: usize,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    in_m: Vec<f32>,
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
    acc_l: Vec<f32>,
    acc_r: Vec<f32>,
    wsum: Vec<f32>,
    now: i64,
    next_syn: f64,
    ana_mark: f64,
    have_mark: bool,
    frames: [Frame; 64],
    frame_head: usize,
    frame_count: usize,
    // correction state
    centre: f64,
    correction: f64,
    target: i32,
    held: f64,
    last_voiced: bool,
    octave_lag: f64,
    // smoothing
    in_gain: f32,
    out_gain: f32,
    wet: f32,
    bypass_mix: f32,
    ready: bool,
    /// While taking over another's state: its frame count at the start, and the ring samples copied so far.
    forked_at: i64,
    fork_done: usize,
    pub live: Live,
}

impl Default for Tune {
    fn default() -> Self {
        Tune::new()
    }
}

impl Tune {
    pub fn new() -> Tune {
        let mut t = Tune {
            rate: 48000.0,
            trackers: [
                PitchTracker::new(48000.0, false),
                PitchTracker::new(48000.0, true),
            ],
            active: 0,
            latency: 0,
            mask: 0,
            in_l: Vec::new(),
            in_r: Vec::new(),
            in_m: Vec::new(),
            dry_l: Vec::new(),
            dry_r: Vec::new(),
            acc_l: Vec::new(),
            acc_r: Vec::new(),
            wsum: Vec::new(),
            now: 0,
            next_syn: 0.0,
            ana_mark: 0.0,
            have_mark: false,
            frames: [Frame::default(); 64],
            frame_head: 0,
            frame_count: 0,
            centre: -1.0,
            correction: 0.0,
            target: -1,
            held: 0.0,
            last_voiced: false,
            octave_lag: 0.0,
            in_gain: 1.0,
            out_gain: 1.0,
            wet: 1.0,
            bypass_mix: 0.0,
            ready: false,
            forked_at: 0,
            fork_done: 0,
            live: Live {
                target_note: -1,
                ..Live::default()
            },
        };
        t.prepare_rate(48000.0);
        t
    }

    fn prepare_rate(&mut self, rate: f64) {
        self.rate = rate;
        self.trackers = [
            PitchTracker::new(rate, false),
            PitchTracker::new(rate, true),
        ];
        let n = pow2_at_least(p::latency_for(rate, false) * 3 + 4096);
        self.mask = n - 1;
        for v in [
            &mut self.in_l,
            &mut self.in_r,
            &mut self.in_m,
            &mut self.dry_l,
            &mut self.dry_r,
            &mut self.acc_l,
            &mut self.acc_r,
            &mut self.wsum,
        ] {
            *v = vec![0.0; n];
            touch(v);
        }
        self.latency = p::latency_for(rate, false);
        self.reset_state();
    }

    fn reset_state(&mut self) {
        for v in [
            &mut self.in_l,
            &mut self.in_r,
            &mut self.in_m,
            &mut self.dry_l,
            &mut self.dry_r,
            &mut self.acc_l,
            &mut self.acc_r,
            &mut self.wsum,
        ] {
            v.fill(0.0);
        }
        for t in self.trackers.iter_mut() {
            t.reset();
        }
        self.now = 0;
        self.next_syn = 0.0;
        self.ana_mark = 0.0;
        self.have_mark = false;
        self.frame_head = 0;
        self.frame_count = 0;
        self.centre = -1.0;
        self.correction = 0.0;
        self.target = -1;
        self.held = 0.0;
        self.last_voiced = false;
        self.octave_lag = 0.0;
        self.ready = false;
        self.live = Live {
            target_note: -1,
            ..Live::default()
        };
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    /// The rings, in one order.
    fn rings(&mut self) -> [&mut Vec<f32>; 8] {
        [
            &mut self.in_l,
            &mut self.in_r,
            &mut self.in_m,
            &mut self.dry_l,
            &mut self.dry_r,
            &mut self.acc_l,
            &mut self.acc_r,
            &mut self.wsum,
        ]
    }

    fn their_rings(o: &Tune) -> [&Vec<f32>; 8] {
        [
            &o.in_l, &o.in_r, &o.in_m, &o.dry_l, &o.dry_r, &o.acc_l, &o.acc_r, &o.wsum,
        ]
    }

    fn fork_begin(&mut self, o: &Tune) {
        self.forked_at = o.now;
        self.fork_done = 0;
    }

    fn fork_step(&mut self, o: &Tune, budget: &mut usize) -> bool {
        let n = o.in_l.len();
        let total = 8 * n;
        let mut done = self.fork_done;
        for (k, (to, src)) in self
            .rings()
            .into_iter()
            .zip(Tune::their_rings(o))
            .enumerate()
        {
            if to.len() != n || done >= (k + 1) * n {
                continue;
            }
            let at = done.saturating_sub(k * n);
            // (two ring samples weigh as much as a stereo frame)
            let take = (n - at).min(2 * *budget);
            to[at..at + take].copy_from_slice(&src[at..at + take]);
            done += take;
            *budget -= take / 2;
            if at + take < n {
                break;
            }
        }
        self.fork_done = done;
        if done < total {
            return false;
        }
        // then what has been written since, when that has become much, so that the last step has little to do
        if o.now - self.forked_at > 2048 {
            self.catch_up(o);
            *budget = budget.saturating_sub(4096);
        }
        true
    }

    /// Takes what `o` has written into the rings since they were last copied from.
    fn catch_up(&mut self, o: &Tune) {
        let n = o.in_l.len();
        // everything written since then lies from a latency (and a longest grain) before it to as much after now
        let reach = 2 * o.latency.max(self.latency) + 2048;
        let count = (o.now - self.forked_at).max(0) as usize + 2 * reach;
        let start = (self.forked_at - reach as i64) as usize & o.mask;
        for (to, src) in self.rings().into_iter().zip(Tune::their_rings(o)) {
            if to.len() == n {
                copy_ring(to, src, start, count);
            }
        }
        self.forked_at = o.now;
    }

    fn fork_finish(&mut self, o: &Tune) {
        self.catch_up(o);
        for (to, src) in self.trackers.iter_mut().zip(&o.trackers) {
            to.copy_from(src);
        }
        self.active = o.active;
        self.latency = o.latency;
        self.now = o.now;
        self.next_syn = o.next_syn;
        self.ana_mark = o.ana_mark;
        self.have_mark = o.have_mark;
        self.frames = o.frames;
        self.frame_head = o.frame_head;
        self.frame_count = o.frame_count;
        self.centre = o.centre;
        self.correction = o.correction;
        self.target = o.target;
        self.held = o.held;
        self.last_voiced = o.last_voiced;
        self.octave_lag = o.octave_lag;
        self.in_gain = o.in_gain;
        self.out_gain = o.out_gain;
        self.wet = o.wet;
        self.bypass_mix = o.bypass_mix;
        self.ready = o.ready;
        self.live = o.live;
    }

    fn frame_at(&self, time: i64) -> Option<Frame> {
        let mut best: Option<Frame> = None;
        for k in 0..self.frame_count {
            let f = self.frames[(self.frame_head + 64 - 1 - k) % 64];
            if f.time <= time {
                best = Some(f);
                break;
            }
        }
        best
    }

    fn read(ring: &[f32], mask: usize, pos: f64) -> f32 {
        let i = pos.floor();
        let fr = (pos - i) as f32;
        let a = ring[(i as i64 as usize) & mask];
        let b = ring[((i as i64 + 1) as usize) & mask];
        a + (b - a) * fr
    }

    /// The input's waveform peak (positive, mono) near `predicted`.
    fn peak_near(&self, predicted: f64, reach: f64) -> f64 {
        let lo = (predicted - reach).floor() as i64;
        let hi = (predicted + reach).ceil() as i64;
        let newest = self.now - 1;
        let (mut best, mut at) = (f32::MIN, predicted.round() as i64);
        for t in lo..=hi.min(newest) {
            let v = self.in_m[(t as usize) & self.mask];
            if v > best {
                best = v;
                at = t;
            }
        }
        at as f64
    }

    fn on_analysis(&mut self, params: &[f32]) {
        let a = self.trackers[self.active].last;
        let time = self.now - self.trackers[self.active].frame_delay() as i64;
        let hop = self.trackers[self.active].hop_frames() as f64 / self.rate;
        let mode = p::param_value(p::MODE, params[p::MODE]) as usize;
        let speed_ms = p::param_value(p::SPEED, params[p::SPEED]);
        let humanize = p::param_value(p::HUMANIZE, params[p::HUMANIZE]) / 100.0;
        let flex = p::param_value(p::FLEX, params[p::FLEX]) / 100.0;
        let naturalize = p::param_value(p::NATURALIZE, params[p::NATURALIZE]) / 100.0;
        let amount = p::param_value(p::AMOUNT, params[p::AMOUNT]) / 100.0;
        let key = p::param_value(p::KEY, params[p::KEY]) as usize;
        let scale = p::param_value(p::SCALE, params[p::SCALE]) as usize;
        let bypass = p::param_value(p::NOTE_BYPASS, params[p::NOTE_BYPASS]) as u32;
        let mask = p::scale_mask(key, scale);
        let mut ratio = 1.0;
        if a.voiced && a.period > 1.0 {
            let hz = self.rate / a.period;
            let m = 69.0 + 12.0 * (hz / 440.0).log2();
            // the slow centre: vibrato removed
            if !self.last_voiced || self.centre < 0.0 || (m - self.centre).abs() > 1.2 {
                self.centre = m;
                self.held = 0.0;
            } else {
                self.centre += (m - self.centre) * (1.0 - (-hop / 0.12).exp());
            }
            self.held += hop;
            // target note with hysteresis
            let margin = [0.30, 0.20, 0.05][mode.min(2)];
            let nearest = |x: f64| -> i32 {
                let mut best = (f64::MAX, -1);
                for n in (x.floor() as i32 - 3)..=(x.ceil() as i32 + 3) {
                    let pc = n.rem_euclid(12) as u32;
                    if (mask | bypass) & (1 << pc) == 0 {
                        continue;
                    }
                    let d = (x - n as f64).abs();
                    if d < best.0 {
                        best = (d, n);
                    }
                }
                best.1
            };
            let cand = nearest(self.centre);
            if self.target < 0 || (self.centre - self.target as f64).abs() > 6.0 {
                self.target = cand;
            } else if cand != self.target
                && (self.centre - cand as f64).abs() + margin
                    < (self.centre - self.target as f64).abs()
            {
                self.target = cand;
            }
            let mut goal = 0.0;
            if self.target >= 0 && bypass & (1 << self.target.rem_euclid(12) as u32) == 0 {
                let err = self.target as f64 - self.centre;
                // Flex-Tune: notes already close to the target stay alone
                let dead = flex * 0.5;
                let eff = if err.abs() <= dead {
                    0.0
                } else {
                    err - dead * err.signum() * (dead > 0.0) as i32 as f64
                };
                let desired = self.centre + eff + naturalize * (m - self.centre);
                goal = (desired - m) * amount;
                if flex > 0.0 && err.abs() <= dead {
                    goal = 0.0;
                }
            }
            let long_note = 1.0 + humanize * (self.held / 1.0).min(1.0) * 3.0;
            let tau = speed_ms / 1000.0 * long_note;
            if tau < 1e-4 {
                self.correction = goal;
            } else {
                self.correction += (goal - self.correction) * (1.0 - (-hop / tau).exp());
            }
            self.correction = self.correction.clamp(-7.0, 7.0);
            ratio = 2f64.powf(self.correction / 12.0);
            self.live = Live {
                voiced: true,
                detected_hz: hz as f32,
                detected_midi: m as f32,
                output_midi: (m + self.correction) as f32,
                target_note: self.target,
                correction_cents: (self.correction * 100.0) as f32,
            };
        } else {
            self.correction *= 0.5;
            self.centre = -1.0;
            self.target = -1;
            self.held = 0.0;
            self.live.voiced = false;
            self.live.target_note = -1;
            self.live.correction_cents = 0.0;
        }
        self.last_voiced = a.voiced;
        self.frames[self.frame_head] = Frame {
            time,
            period: a.period,
            ratio,
            voiced: a.voiced,
        };
        self.frame_head = (self.frame_head + 1) % 64;
        self.frame_count = (self.frame_count + 1).min(64);
    }

    fn place_grain(&mut self, ts: f64, formant: f64, preserve: bool) {
        let ts_i = ts.round() as i64;
        let f = self.frame_at(ts_i);
        let voiced = f.is_some_and(|f| f.voiced && f.period > 8.0);
        let (hop, w, ta, r_read);
        if let (true, Some(f)) = (voiced, f) {
            let period = f.period;
            // the analysis mark closest to the synthesis mark
            if !self.have_mark || (self.ana_mark - ts).abs() > 2.0 * period {
                self.ana_mark = self.peak_near(ts, period * 0.5);
                self.have_mark = true;
            }
            for _ in 0..8 {
                let next = self.peak_near(self.ana_mark + period, period * 0.2);
                if (next - ts).abs() < (self.ana_mark - ts).abs() && next > self.ana_mark {
                    self.ana_mark = next;
                } else {
                    break;
                }
            }
            r_read = formant * if preserve { 1.0 } else { f.ratio };
            w = (period / r_read).round().max(8.0) as i64;
            ta = self.ana_mark;
            hop = period / f.ratio;
        } else {
            let u = (self.rate / UNVOICED_HZ).round();
            w = u as i64;
            ta = ts_i as f64;
            r_read = 1.0;
            hop = u;
            self.have_mark = false;
        }
        for j in -w..=w {
            let win = (0.5 * (1.0 + (PI * j as f64 / w as f64).cos())) as f32;
            let src = ta + j as f64 * r_read;
            let idx = ((ts_i + j) as usize) & self.mask;
            self.acc_l[idx] += win * Self::read(&self.in_l, self.mask, src);
            self.acc_r[idx] += win * Self::read(&self.in_r, self.mask, src);
            self.wsum[idx] += win;
        }
        self.next_syn = ts + hop.max(8.0);
    }

    fn run(&mut self, left: &mut [f32], right: &mut [f32], params: &[f32], bypassed: bool) {
        let low = p::param_value(p::LOW_LATENCY, params[p::LOW_LATENCY]) >= 0.5;
        let want = low as usize;
        if want != self.active {
            self.active = want;
            self.latency = p::latency_for(self.rate, low);
            // restart from silence: both settings share the rings, the tracker history is rebuilt
            self.trackers[want].reset();
            self.frame_count = 0;
            self.have_mark = false;
            self.next_syn = (self.now - self.latency as i64) as f64;
        }
        let tracking = p::param_value(p::TRACKING, params[p::TRACKING]) / 100.0;
        let threshold = (0.08 + 0.22 * tracking) as f32;
        let gate_db = (-35.0 - 30.0 * tracking) as f32;
        let formant = 2f64
            .powf(p::param_value(p::FORMANT, params[p::FORMANT]) / 12.0)
            .clamp(1.0 / FORMANT_MAX, FORMANT_MAX);
        let preserve = p::param_value(p::FORMANT_PRESERVE, params[p::FORMANT_PRESERVE]) >= 0.5;
        let in_target =
            10f32.powf(p::param_value(p::INPUT_GAIN, params[p::INPUT_GAIN]) as f32 / 20.0);
        let out_target =
            10f32.powf(p::param_value(p::OUTPUT_GAIN, params[p::OUTPUT_GAIN]) as f32 / 20.0);
        let wet_target = (p::param_value(p::MIX, params[p::MIX]) / 100.0) as f32;
        let byp_target = if bypassed { 1.0 } else { 0.0 };
        if !self.ready {
            self.in_gain = in_target;
            self.out_gain = out_target;
            self.wet = wet_target;
            self.bypass_mix = byp_target;
            self.next_syn = (self.now - self.latency as i64) as f64;
            self.ready = true;
        }
        let k = (1.0 - (-1.0 / (0.01 * self.rate)).exp()) as f32;
        let wmax_frames = |s: &Self| (s.trackers[s.active].max_period()).ceil() as i64;
        for i in 0..left.len() {
            self.in_gain += (in_target - self.in_gain) * k;
            self.out_gain += (out_target - self.out_gain) * k;
            self.wet += (wet_target - self.wet) * k;
            self.bypass_mix += (byp_target - self.bypass_mix) * k;
            let (dl, dr) = (left[i], right[i]);
            let (gl, gr) = (dl * self.in_gain, dr * self.in_gain);
            let idx = (self.now as usize) & self.mask;
            self.dry_l[idx] = dl;
            self.dry_r[idx] = dr;
            self.in_l[idx] = gl;
            self.in_r[idx] = gr;
            let mono = 0.5 * (gl + gr);
            self.in_m[idx] = mono;
            let got = self.trackers[self.active].push(mono, threshold, gate_db);
            self.now += 1;
            if got {
                self.on_analysis(params);
            }
            // grains whose window can still reach the sample that is due
            let due = self.now - 1 - self.latency as i64;
            let reach = wmax_frames(self) as f64;
            while self.next_syn <= due as f64 + reach && self.frame_count > 0 {
                let ts = self.next_syn;
                if ts - (due as f64) > reach {
                    break;
                }
                self.place_grain(ts, formant, preserve);
            }
            let o = (due as usize) & self.mask;
            let (wl, wr) = if due >= 0 {
                let ws = self.wsum[o];
                let norm = 1.0 / ws.max(MIN_WINDOW_SUM);
                let cover = (ws / MIN_WINDOW_SUM).min(1.0);
                let di = (due as usize) & self.mask;
                (
                    self.acc_l[o] * norm + (1.0 - cover) * self.dry_l[di] * self.in_gain,
                    self.acc_r[o] * norm + (1.0 - cover) * self.dry_r[di] * self.in_gain,
                )
            } else {
                (0.0, 0.0)
            };
            self.acc_l[o] = 0.0;
            self.acc_r[o] = 0.0;
            self.wsum[o] = 0.0;
            let di = (due as usize) & self.mask;
            let (dryl, dryr) = if due >= 0 {
                (self.dry_l[di], self.dry_r[di])
            } else {
                (0.0, 0.0)
            };
            let w = self.wet * (1.0 - self.bypass_mix);
            let (ol, or_) = (
                (dryl * (1.0 - w) + wl * w) * self.out_gain,
                (dryr * (1.0 - w) + wr * w) * self.out_gain,
            );
            left[i] = soft_clip(ol);
            right[i] = soft_clip(or_);
        }
    }
}

/// Transparent below 0.9, bends smoothly to 1.0.
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.9 {
        x
    } else {
        x.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh())
    }
}

/// The engine-facing effect.
pub struct TuneEffect {
    pub dsp: Tune,
    bypassed: bool,
}

impl TuneEffect {
    pub fn new() -> TuneEffect {
        TuneEffect {
            dsp: Tune::new(),
            bypassed: false,
        }
    }
}

impl Default for TuneEffect {
    fn default() -> Self {
        Self::new()
    }
}

impl Effect for TuneEffect {
    fn fork_begin(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<TuneEffect>(from) {
            self.dsp.fork_begin(&o.dsp);
        }
    }
    fn fork_step(&mut self, from: &dyn Effect, budget: &mut usize) -> bool {
        same_kind::<TuneEffect>(from).is_none_or(|o| self.dsp.fork_step(&o.dsp, budget))
    }
    fn fork_finish(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<TuneEffect>(from) {
            self.bypassed = o.bypassed;
            self.dsp.fork_finish(&o.dsp);
        }
    }
    fn prepare(&mut self, sample_rate: f64) {
        self.dsp.prepare_rate(sample_rate);
    }
    fn reset(&mut self) {
        self.dsp.reset_state();
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        params: &[f32],
        _ctx: &ProcessContext,
        _key: Option<(&[f32], &[f32])>,
    ) {
        let mut buf = [0.0f32; p::COUNT];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = params
                .get(i)
                .copied()
                .unwrap_or_else(|| p::param_default(i));
        }
        self.dsp.run(l, r, &buf, self.bypassed);
    }
    fn tail_frames(&self) -> usize {
        self.dsp.latency + 64
    }
    fn latency_frames(&self) -> usize {
        self.dsp.latency
    }
    fn handles_bypass_itself(&self) -> bool {
        true
    }
    fn set_bypassed(&mut self, bypassed: bool) {
        self.bypassed = bypassed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48000.0;

    /// A voice-like tone: fundamental + harmonics with a falling spectrum, optional vibrato (cents depth, 5.5 Hz).
    fn voice(freq: f64, seconds: f64, vibrato_cents: f64) -> Vec<f32> {
        let n = (seconds * FS) as usize;
        let mut ph = 0.0f64;
        (0..n)
            .map(|i| {
                let t = i as f64 / FS;
                let f = freq * 2f64.powf(vibrato_cents / 1200.0 * (TAU * 5.5 * t).sin());
                ph += TAU * f / FS;
                let mut v = 0.0;
                for h in 1..=6 {
                    v += (ph * h as f64).sin() / h as f64;
                }
                (v * 0.3) as f32
            })
            .collect()
    }

    fn params(f: impl Fn(&mut Vec<f32>)) -> Vec<f32> {
        let mut v = p::default_params();
        f(&mut v);
        v
    }

    fn run(t: &mut TuneEffect, input: &[f32], prm: &[f32]) -> Vec<f32> {
        let mut l = input.to_vec();
        let mut r = input.to_vec();
        for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            t.process(cl, cr, prm, &ProcessContext::default(), None);
        }
        l
    }

    /// Frequency estimated from rising zero crossings of the (harmonic) signal over a span.
    fn freq_of(x: &[f32]) -> f64 {
        let mut crossings = Vec::new();
        for i in 1..x.len() {
            if x[i - 1] < 0.0 && x[i] >= 0.0 {
                crossings.push(i as f64 - x[i] as f64 / (x[i] - x[i - 1]) as f64);
            }
        }
        if crossings.len() < 3 {
            return 0.0;
        }
        (crossings.len() - 1) as f64 * FS / (crossings[crossings.len() - 1] - crossings[0])
    }

    #[test]
    fn tracker_finds_the_pitch_of_voices_and_ignores_noise() {
        for hz in [110.0, 196.0, 330.0, 523.0, 880.0] {
            let mut t = PitchTracker::new(FS, false);
            let x = voice(hz, 0.5, 0.0);
            let mut last = None;
            for v in &x {
                if t.push(*v, 0.15, -50.0) && t.last.voiced {
                    last = Some(t.last.period);
                }
            }
            let f = FS / last.unwrap_or(1.0);
            assert!((f / hz - 1.0).abs() < 0.004, "{hz}: {f}");
        }
        // noise is unvoiced
        let mut t = PitchTracker::new(FS, false);
        let mut s = 12345u32;
        let mut voiced = 0;
        let mut frames = 0;
        for _ in 0..24000 {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            if t.push((s as f64 / 2147483647.5 - 1.0) as f32 * 0.3, 0.15, -50.0) {
                frames += 1;
                voiced += t.last.voiced as i32;
            }
        }
        assert!(frames > 50 && voiced * 10 < frames, "{voiced}/{frames}");
        // silence is gated
        let mut t = PitchTracker::new(FS, false);
        assert!((0..24000).all(|_| !t.push(0.0, 0.15, -50.0) || !t.last.voiced));
    }

    #[test]
    fn hard_tune_moves_a_sharp_note_onto_the_nearest_scale_note() {
        // 450 Hz is 39 cents above A4 (440); C major contains A
        let mut t = TuneEffect::new();
        t.prepare(FS);
        let prm = params(|v| p::apply_mode(v, 2));
        let out = run(&mut t, &voice(450.0, 1.2, 0.0), &prm);
        let tail = &out[out.len() - 12000..];
        let f = freq_of(tail);
        assert!((f / 440.0 - 1.0).abs() < 0.006, "{f}");
        assert!(rms(tail) > 0.1);
    }

    #[test]
    fn amount_and_mix_scale_the_correction() {
        let input = voice(450.0, 1.2, 0.0);
        let at = |prm: Vec<f32>| {
            let mut t = TuneEffect::new();
            t.prepare(FS);
            let out = run(&mut t, &input, &prm);
            freq_of(&out[out.len() - 12000..])
        };
        let hard = |v: &mut Vec<f32>| p::apply_mode(v, 2);
        let half = at(params(|v| {
            hard(v);
            v[p::AMOUNT] = 0.5;
        }));
        assert!(
            half > 440.0 * 1.002 && half < 450.0 * 0.998,
            "half correction lands in between: {half}"
        );
        let off = at(params(|v| {
            hard(v);
            v[p::AMOUNT] = 0.0;
        }));
        assert!((off / 450.0 - 1.0).abs() < 0.004, "{off}");
        // a note switched off on the keyboard (A) is not corrected
        let bypassed = at(params(|v| {
            hard(v);
            v[p::NOTE_BYPASS] = p::param_normalised(p::NOTE_BYPASS, (1 << 9) as f64);
        }));
        assert!((bypassed / 450.0 - 1.0).abs() < 0.004, "{bypassed}");
    }

    #[test]
    fn slow_retune_speed_takes_longer_than_fast() {
        let input = voice(450.0, 1.0, 0.0);
        let err_at = |speed_ms: f64, from: usize, len: usize| {
            let mut t = TuneEffect::new();
            t.prepare(FS);
            let prm = params(|v| {
                p::apply_mode(v, 2);
                v[p::SPEED] = p::param_normalised(p::SPEED, speed_ms);
            });
            let out = run(&mut t, &input, &prm);
            (freq_of(&out[from..from + len]) / 440.0 - 1.0).abs()
        };
        // shortly after the note starts: the fast setting is already on pitch, the slow one still moving
        let early = (0.12 * FS) as usize + t_latency();
        assert!(err_at(0.0, early, 4800) < err_at(300.0, early, 4800));
    }

    fn t_latency() -> usize {
        p::latency_for(FS, false)
    }

    #[test]
    fn unvoiced_sound_and_zero_wet_pass_through() {
        let mut s = 777u32;
        let noise: Vec<f32> = (0..48000)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f64 / 2147483647.5 - 1.0) as f32 * 0.2
            })
            .collect();
        let mut t = TuneEffect::new();
        t.prepare(FS);
        let prm = params(|v| p::apply_mode(v, 2));
        let out = run(&mut t, &noise, &prm);
        let lat = t.latency_frames();
        // identity grains: the noise comes out as the delayed noise, closely
        let (a, b) = (&noise[24000..40000], &out[24000 + lat..40000 + lat]);
        let err = a
            .iter()
            .zip(b)
            .map(|(x, y)| ((x - y) as f64).powi(2))
            .sum::<f64>()
            / a.iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
        assert!(err < 0.05, "relative error {err}");
        // Mix = 0: exactly the delayed dry signal
        let mut t = TuneEffect::new();
        t.prepare(FS);
        let dry = params(|v| {
            p::apply_mode(v, 2);
            v[p::MIX] = 0.0;
        });
        let out = run(&mut t, &noise, &dry);
        assert!(noise[1000..20000]
            .iter()
            .zip(&out[1000 + lat..20000 + lat])
            .all(|(x, y)| (x - y).abs() < 1e-5));
    }

    #[test]
    fn bypass_keeps_the_latency_and_output_is_bounded() {
        let input = voice(450.0, 0.6, 20.0);
        let mut t = TuneEffect::new();
        t.prepare(FS);
        Effect::set_bypassed(&mut t, true);
        let lat = t.latency_frames();
        let out = run(&mut t, &input, &p::default_params());
        assert!(
            input[2000..12000]
                .iter()
                .zip(&out[2000 + lat..12000 + lat])
                .all(|(x, y)| (x - y).abs() < 1e-4),
            "bypass = delayed dry"
        );
        let mut t = TuneEffect::new();
        t.prepare(FS);
        let loud: Vec<f32> = voice(450.0, 0.5, 0.0).iter().map(|v| v * 6.0).collect();
        let out = run(&mut t, &loud, &p::default_params());
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0001));
        // latency figures
        assert!((lat as f64 / 48.0 - 39.0).abs() < 1.0);
    }

    #[test]
    fn low_latency_and_formant_settings_stay_stable_and_pitch_stays_put() {
        let input = voice(220.0, 1.0, 0.0);
        let mut t = TuneEffect::new();
        t.prepare(FS);
        let prm = params(|v| {
            v[p::LOW_LATENCY] = 1.0;
            v[p::FORMANT] = p::param_normalised(p::FORMANT, 4.0);
            v[p::AMOUNT] = 0.0;
        });
        let out = run(&mut t, &input, &prm);
        assert_eq!(t.latency_frames(), p::latency_for(FS, true));
        let f = freq_of(&out[out.len() - 12000..]);
        assert!(
            (f / 220.0 - 1.0).abs() < 0.006,
            "formant shift must not move the pitch: {f}"
        );
        assert!(out.iter().all(|v| v.is_finite()));
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }
}
