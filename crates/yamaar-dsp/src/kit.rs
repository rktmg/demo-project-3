//! The effects of ADR-0022. Parameters, ranges and curves are the table `yamaar_fxparams::kit`; the DSP is written here from
//! textbook definitions. `prepare` allocates every buffer; `process` never allocates.

use crate::common::{flush64, same_kind, smoothing_coeff, Effect, ProcessContext, Smoother};
use std::any::Any;
use yamaar_core::units::db_to_lin;
use yamaar_fxparams::kit::{self, Kit};

pub fn make(tag: &str) -> Option<Box<dyn Effect>> {
    let k = kit::find(tag)?;
    let dsp: Box<dyn Dsp> = match tag {
        "limiter" => Box::<Limiter>::default(),
        "gate" => Box::<Gate>::default(),
        "saturator" => Box::<Saturator>::default(),
        "crusher" => Box::<Crusher>::default(),
        "filter" => Box::<Filter>::default(),
        "chorus" => Box::<Modulated<Chorus>>::default(),
        "flanger" => Box::<Modulated<Flanger>>::default(),
        "phaser" => Box::<Phaser>::default(),
        "tremolo" => Box::<Tremolo>::default(),
        "utility" => Box::<Utility>::default(),
        _ => return None,
    };
    let mut fx = KitEffect {
        kit: k,
        dsp,
        smooth: vec![Smoother::default(); k.params.len()],
        at: vec![f64::NAN; k.params.len()],
        values: vec![0.0; k.params.len()],
        coeff: 0.0,
        reduction_db: 0.0,
    };
    fx.prepare(44100.0);
    Some(Box::new(fx))
}

/// What one effect does with one frame; the shell around it reads and glides the parameters.
trait Dsp: Send + Any {
    /// Takes over the running state of `from`, the same effect prepared for the same rate. No allocation.
    fn copy_from(&mut self, from: &dyn Dsp);
    fn prepare(&mut self, fs: f64);
    fn reset(&mut self);
    /// One stereo frame. `v` = the parameters in real units; `key` = the detector's level.
    fn frame(&mut self, x: [f64; 2], v: &[f64], key: f64) -> [f64; 2];
    fn latency(&self) -> usize {
        0
    }
    fn tail(&self) -> usize {
        0
    }
    /// Gain reduction of the last frame in dB.
    fn reduction_db(&self) -> f64 {
        0.0
    }
}

struct KitEffect {
    kit: &'static Kit,
    dsp: Box<dyn Dsp>,
    smooth: Vec<Smoother>,
    /// The normalised value each entry of `values` was worked out from.
    at: Vec<f64>,
    values: Vec<f64>,
    coeff: f64,
    reduction_db: f64,
}

impl Effect for KitEffect {
    fn fork_finish(&mut self, from: &dyn Effect) {
        let Some(o) = same_kind::<KitEffect>(from) else {
            return;
        };
        if self.kit.params.len() != o.kit.params.len() {
            return;
        }
        self.smooth.copy_from_slice(&o.smooth);
        self.at.copy_from_slice(&o.at);
        self.values.copy_from_slice(&o.values);
        self.reduction_db = o.reduction_db;
        self.dsp.copy_from(o.dsp.as_ref());
    }

    fn prepare(&mut self, fs: f64) {
        self.coeff = smoothing_coeff(0.01, fs);
        self.dsp.prepare(fs);
        self.reset();
    }

    fn reset(&mut self) {
        self.smooth.iter_mut().for_each(Smoother::reset);
        self.dsp.reset();
        self.reduction_db = 0.0;
    }

    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        params: &[f32],
        _ctx: &ProcessContext,
        key: Option<(&[f32], &[f32])>,
    ) {
        for i in 0..l.len().min(r.len()) {
            for (k, q) in self.kit.params.iter().enumerate() {
                // glide where the knob moves evenly (the normalised value); a choice jumps
                let n = params.get(k).copied().unwrap_or(q.default_normalised());
                let n = if q.steps() > 0 {
                    f64::from(n)
                } else {
                    self.smooth[k].step(f64::from(n), self.coeff)
                };
                if n != self.at[k] {
                    self.at[k] = n;
                    self.values[k] = q.value(n as f32);
                }
            }
            let finite = |x: f32| if x.is_finite() { f64::from(x) } else { 0.0 };
            let x = [finite(l[i]), finite(r[i])];
            let level = match key {
                Some((a, b)) if i < a.len() && i < b.len() => {
                    finite(a[i]).abs().max(finite(b[i]).abs())
                }
                _ => x[0].abs().max(x[1].abs()),
            };
            let y = self.dsp.frame(x, &self.values, level);
            self.reduction_db = self.reduction_db.max(self.dsp.reduction_db());
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
        }
    }

    fn tail_frames(&self) -> usize {
        self.dsp.tail()
    }

    fn latency_frames(&self) -> usize {
        self.dsp.latency()
    }

    fn take_gain_reduction_db(&mut self) -> f32 {
        std::mem::take(&mut self.reduction_db) as f32
    }
}

fn blend(dry: [f64; 2], wet: [f64; 2], mix: f64) -> [f64; 2] {
    [0, 1].map(|c| dry[c] + (wet[c] - dry[c]) * mix)
}

/// One-pole coefficient that covers 63 % of a step in `ms`.
fn one_pole(ms: f64, fs: f64) -> f64 {
    1.0 - (-1.0 / (ms * 0.001 * fs).max(1e-3)).exp()
}

/// A phase 0..1 that runs at a rate in Hz.
#[derive(Default)]
struct Phase {
    at: f64,
    fs: f64,
}

impl Phase {
    fn step(&mut self, hz: f64) -> f64 {
        let now = self.at;
        self.at = (self.at + hz / self.fs).fract();
        now
    }
}

/// A brick-wall limiter: the gain is known 2 ms before the peak it is for, so no sample leaves above the ceiling.
#[derive(Default)]
struct Limiter {
    fs: f64,
    delay: Vec<[f64; 2]>,
    /// The gain each delayed frame needs, and a rising-minimum window over them (frame number, gain).
    window: std::collections::VecDeque<(u64, f64)>,
    now: u64,
    gain: f64,
    /// Box filter over the window's minimum: a straight ramp down to each peak.
    ramp: Vec<f64>,
    sum: f64,
}

impl Dsp for Limiter {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        // (same rate, same lengths; the window keeps its capacity)
        if self.delay.len() == o.delay.len() {
            self.delay.copy_from_slice(&o.delay);
            self.ramp.copy_from_slice(&o.ramp);
            self.window.clear();
            self.window.extend(o.window.iter().copied());
            (self.now, self.gain, self.sum) = (o.now, o.gain, o.sum);
        }
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        let n = ((fs * 0.002).round() as usize).max(1);
        self.delay = vec![[0.0; 2]; n];
        self.ramp = vec![1.0; n + 1];
        self.window = std::collections::VecDeque::with_capacity(n + 2);
        self.reset();
    }

    fn reset(&mut self) {
        self.delay.fill([0.0; 2]);
        self.ramp.fill(1.0);
        self.sum = self.ramp.len() as f64;
        self.window.clear();
        self.now = 0;
        self.gain = 1.0;
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        let g = db_to_lin(v[kit::limiter::GAIN]);
        let ceiling = db_to_lin(v[kit::limiter::CEILING]);
        let x = [x[0] * g, x[1] * g];
        let peak = x[0].abs().max(x[1].abs());
        let need = if peak > ceiling { ceiling / peak } else { 1.0 };
        // the smallest gain any frame of the look-ahead needs
        while self.window.back().is_some_and(|(_, w)| *w >= need) {
            self.window.pop_back();
        }
        self.window.push_back((self.now, need));
        let n = self.delay.len() as u64;
        while self.window.front().is_some_and(|(t, _)| t + n < self.now) {
            self.window.pop_front();
        }
        let least = self.window.front().map_or(1.0, |w| w.1);
        // down at once, up with the release; then the ramp
        let up = one_pole(v[kit::limiter::RELEASE], self.fs);
        self.gain = if least < self.gain {
            least
        } else {
            self.gain + (least - self.gain) * up
        };
        let at = (self.now % self.ramp.len() as u64) as usize;
        self.sum += self.gain - self.ramp[at];
        self.ramp[at] = self.gain;
        if at == 0 {
            self.sum = self.ramp.iter().sum(); // no rounding drift
        }
        let gain = self.sum / self.ramp.len() as f64;
        let at = (self.now % n) as usize;
        let out = std::mem::replace(&mut self.delay[at], x);
        self.now += 1;
        // the ramp reaches each peak in time; the clamp only takes what rounding leaves
        out.map(|y| (y * gain).clamp(-ceiling, ceiling))
    }

    fn latency(&self) -> usize {
        self.delay.len()
    }

    fn reduction_db(&self) -> f64 {
        -20.0 * self.gain.max(1e-9).log10()
    }
}

#[derive(Default)]
struct Gate {
    fs: f64,
    open: f64,
    hold: f64,
    range: f64,
}

impl Dsp for Gate {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.open, self.hold, self.range) = (o.open, o.hold, o.range);
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
    }

    fn reset(&mut self) {
        self.open = 0.0;
        self.hold = 0.0;
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], key: f64) -> [f64; 2] {
        use kit::gate as g;
        if key >= db_to_lin(v[g::THRESHOLD]) {
            self.hold = v[g::HOLD] * 0.001 * self.fs;
        } else {
            self.hold = (self.hold - 1.0).max(0.0);
        }
        let (to, ms) = if self.hold > 0.0 {
            (1.0, v[g::ATTACK])
        } else {
            (0.0, v[g::RELEASE])
        };
        self.open = flush64(self.open + (to - self.open) * one_pole(ms, self.fs));
        // -80 dB is "closed"
        self.range = if v[g::RANGE] <= -79.95 {
            0.0
        } else {
            db_to_lin(v[g::RANGE])
        };
        let gain = self.range + (1.0 - self.range) * self.open;
        x.map(|s| s * gain)
    }

    fn reduction_db(&self) -> f64 {
        let gain = self.range + (1.0 - self.range) * self.open;
        (-20.0 * gain.max(1e-4).log10()).max(0.0)
    }
}

/// Waveshaping with a tone filter behind it.
#[derive(Default)]
struct Saturator {
    fs: f64,
    last: [f64; 2],
    tone: [f64; 2],
    dc: [f64; 2],
}

impl Dsp for Saturator {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.last, self.tone, self.dc) = (o.last, o.tone, o.dc);
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
    }

    fn reset(&mut self) {
        self.last = [0.0; 2];
        self.tone = [0.0; 2];
        self.dc = [0.0; 2];
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::saturator as s;
        let drive = db_to_lin(v[s::DRIVE]);
        let kind = v[s::CURVE] as usize;
        let lp = 1.0 - (-std::f64::consts::TAU * v[s::TONE] / self.fs).exp();
        let slow = one_pole(50.0, self.fs);
        let out = db_to_lin(v[s::OUTPUT]);
        let mut wet = [0.0; 2];
        for c in 0..2 {
            // the curve at the frame and half a frame before it, averaged: folds back less of what it adds
            let now = x[c] * drive;
            let y =
                0.5 * (kit::saturate(kind, now) + kit::saturate(kind, 0.5 * (now + self.last[c])));
            self.last[c] = now;
            self.tone[c] = flush64(self.tone[c] + (y - self.tone[c]) * lp);
            let y = if v[s::TONE] >= 19_990.0 {
                y
            } else {
                self.tone[c]
            };
            // the Tube curve is not symmetric: take its DC out
            self.dc[c] = flush64(self.dc[c] + (y - self.dc[c]) * slow);
            wet[c] = (if kind == 1 { y - self.dc[c] } else { y }) * out;
        }
        blend(x, wet, v[s::MIX])
    }
}

#[derive(Default)]
struct Crusher {
    held: [f64; 2],
    wait: f64,
}

impl Dsp for Crusher {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.held, self.wait) = (o.held, o.wait);
    }

    fn prepare(&mut self, _: f64) {}

    fn reset(&mut self) {
        self.held = [0.0; 2];
        self.wait = 0.0;
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::crusher as c;
        self.wait -= 1.0;
        if self.wait <= 0.0 {
            self.wait += v[c::HOLD].max(1.0);
            self.held = x.map(|s| kit::quantise(s.clamp(-1.0, 1.0), v[c::BITS]));
        }
        let out = db_to_lin(v[c::OUTPUT]);
        blend(x, self.held.map(|s| s * out), v[c::MIX])
    }
}

/// A state-variable filter (trapezoidal, stable at any cutoff below Nyquist) with an LFO on its cutoff.
#[derive(Default)]
struct Filter {
    fs: f64,
    phase: Phase,
    ic: [[f64; 2]; 2],
}

impl Dsp for Filter {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.phase.at, self.ic) = (o.phase.at, o.ic);
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.phase.fs = fs;
    }

    fn reset(&mut self) {
        self.phase.at = 0.0;
        self.ic = [[0.0; 2]; 2];
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::filter as f;
        let sweep = kit::lfo(0, self.phase.step(v[f::LFO_RATE])) * v[f::LFO_DEPTH];
        let fc = (v[f::CUTOFF] * 2f64.powf(sweep)).clamp(10.0, 0.45 * self.fs);
        let g = (std::f64::consts::PI * fc / self.fs).tan();
        let k = 1.0 / v[f::RESONANCE];
        let a1 = 1.0 / (1.0 + g * (g + k));
        let mut wet = [0.0; 2];
        for c in 0..2 {
            let [s1, s2] = self.ic[c];
            let v3 = x[c] - s2;
            let bp = a1 * (s1 + g * v3);
            let lp = s2 + g * bp;
            self.ic[c] = [flush64(2.0 * bp - s1), flush64(2.0 * lp - s2)];
            wet[c] = match v[f::TYPE] as usize {
                1 => x[c] - k * bp - lp,
                2 => k * bp,
                3 => x[c] - k * bp,
                _ => lp,
            };
        }
        blend(x, wet, v[f::MIX])
    }

    fn tail(&self) -> usize {
        (self.fs * 0.2) as usize
    }
}

/// Which delay the chorus and the flanger read, from the same parameter slots.
trait Voice: Default + Send + 'static {
    /// Delay in ms of channel `c` for LFO phase `at`, and the feedback.
    fn read(at: f64, c: usize, v: &[f64]) -> (f64, f64);
}

#[derive(Default)]
struct Chorus;
impl Voice for Chorus {
    fn read(at: f64, c: usize, v: &[f64]) -> (f64, f64) {
        use kit::chorus as k;
        // the right voice runs a quarter turn ahead: the width
        let turn = 0.25 * v[k::WIDTH] * c as f64;
        let w = kit::lfo(0, (at + turn).fract());
        (v[k::DELAY] + v[k::DEPTH] * 0.5 * (1.0 + w), 0.0)
    }
}

#[derive(Default)]
struct Flanger;
impl Voice for Flanger {
    fn read(at: f64, c: usize, v: &[f64]) -> (f64, f64) {
        use kit::flanger as k;
        let w = kit::lfo(1, (at + 0.25 * c as f64).fract());
        (v[k::DELAY] + v[k::DEPTH] * 0.5 * (1.0 + w), v[k::FEEDBACK])
    }
}

/// A delay line read at a moving point (linear interpolation).
#[derive(Default)]
struct Modulated<V> {
    fs: f64,
    phase: Phase,
    line: Vec<[f64; 2]>,
    at: usize,
    voice: std::marker::PhantomData<V>,
}

impl<V: Voice> Dsp for Modulated<V> {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.phase.at, self.at) = (o.phase.at, o.at);
        if self.line.len() == o.line.len() {
            self.line.copy_from_slice(&o.line);
        }
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.phase.fs = fs;
        self.line = vec![[0.0; 2]; (fs * 0.045) as usize + 4];
    }

    fn reset(&mut self) {
        self.phase.at = 0.0;
        self.line.fill([0.0; 2]);
        self.at = 0;
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        let len = self.line.len();
        let phase = self.phase.step(v[0]);
        let mut wet = [0.0; 2];
        let mut write = x;
        for c in 0..2 {
            let (ms, feedback) = V::read(phase, c, v);
            let d = (ms * 0.001 * self.fs).clamp(1.0, (len - 2) as f64);
            let (whole, part) = (d as usize, d.fract());
            let a = self.line[(self.at + len - whole) % len][c];
            let b = self.line[(self.at + len - whole - 1) % len][c];
            wet[c] = a + (b - a) * part;
            write[c] = flush64(x[c] + wet[c] * feedback);
        }
        self.line[self.at] = write;
        self.at = (self.at + 1) % len;
        blend(x, wet, v[4])
    }

    fn tail(&self) -> usize {
        self.fs as usize / 2
    }
}

/// Six first-order all-pass stages swept by an LFO.
#[derive(Default)]
struct Phaser {
    fs: f64,
    phase: Phase,
    z: [[f64; 6]; 2],
    last: [f64; 2],
}

impl Dsp for Phaser {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.phase.at, self.z, self.last) = (o.phase.at, o.z, o.last);
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.phase.fs = fs;
    }

    fn reset(&mut self) {
        self.phase.at = 0.0;
        self.z = [[0.0; 6]; 2];
        self.last = [0.0; 2];
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::phaser as k;
        let at = self.phase.step(v[k::RATE]);
        let mut wet = [0.0; 2];
        for c in 0..2 {
            let w = kit::lfo(0, (at + 0.25 * c as f64).fract()) * v[k::DEPTH];
            let f = (v[k::CENTRE] * 2f64.powf(w)).clamp(20.0, 0.45 * self.fs);
            let t = (std::f64::consts::PI * f / self.fs).tan();
            let a = (t - 1.0) / (t + 1.0);
            let mut y = x[c] + self.last[c] * v[k::FEEDBACK];
            for z in &mut self.z[c] {
                let o = a * y + *z;
                *z = flush64(y - a * o);
                y = o;
            }
            self.last[c] = y;
            wet[c] = y;
        }
        blend(x, wet, v[k::MIX])
    }

    fn tail(&self) -> usize {
        (self.fs * 0.2) as usize
    }
}

#[derive(Default)]
struct Tremolo {
    fs: f64,
    phase: Phase,
    /// The square wave's edges are rounded over 1 ms: no clicks.
    now: [f64; 2],
}

impl Dsp for Tremolo {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        (self.phase.at, self.now) = (o.phase.at, o.now);
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.phase.fs = fs;
    }

    fn reset(&mut self) {
        self.phase.at = 0.0;
        self.now = [1.0; 2];
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::tremolo as k;
        let at = self.phase.step(v[k::RATE]);
        let turn = if v[k::MODE] >= 0.5 { 0.5 } else { 0.0 };
        let soft = one_pole(1.0, self.fs);
        let mut out = x;
        for (c, s) in out.iter_mut().enumerate() {
            let w = kit::lfo(v[k::SHAPE] as usize, (at + turn * c as f64).fract());
            let g = 1.0 - v[k::DEPTH] * 0.5 * (1.0 - w);
            self.now[c] += (g - self.now[c]) * soft;
            *s *= self.now[c];
        }
        out
    }
}

#[derive(Default)]
struct Utility {
    fs: f64,
    low: f64,
}

impl Dsp for Utility {
    fn copy_from(&mut self, from: &dyn Dsp) {
        let Some(o) = (from as &dyn Any).downcast_ref::<Self>() else {
            return;
        };
        self.low = o.low;
    }

    fn prepare(&mut self, fs: f64) {
        self.fs = fs;
    }

    fn reset(&mut self) {
        self.low = 0.0;
    }

    fn frame(&mut self, x: [f64; 2], v: &[f64], _: f64) -> [f64; 2] {
        use kit::utility as k;
        let sign = |i: usize| if v[i] >= 0.5 { -1.0 } else { 1.0 };
        let (l, r) = (x[0] * sign(k::PHASE_L), x[1] * sign(k::PHASE_R));
        let mid = 0.5 * (l + r);
        let mut side = 0.5 * (l - r) * v[k::WIDTH];
        if v[k::BASS_MONO] > 20.5 {
            // what is left of the side below the frequency goes: the bass is mono
            let a = 1.0 - (-std::f64::consts::TAU * v[k::BASS_MONO] / self.fs).exp();
            self.low = flush64(self.low + (side - self.low) * a);
            side -= self.low;
        }
        let g = db_to_lin(v[k::GAIN]);
        let pan = v[k::PAN];
        [
            (mid + side) * g * (1.0 - pan).min(1.0),
            (mid - side) * g * (1.0 + pan).min(1.0),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_fxparams::kit::KITS;

    const FS: f64 = 48000.0;

    fn set(tag: &str, values: &[(usize, f64)]) -> Vec<f32> {
        let k = kit::find(tag).unwrap();
        let mut p = k.defaults();
        for (i, v) in values {
            p[*i] = k.params[*i].normalised(*v);
        }
        p
    }

    fn run(tag: &str, p: &[f32], l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut fx = make(tag).unwrap();
        fx.prepare(FS);
        let (mut a, mut b) = (l.to_vec(), r.to_vec());
        // uneven blocks: the result must not depend on them
        let mut at = 0;
        for size in [1usize, 64, 1024, 333].into_iter().cycle() {
            if at >= a.len() {
                break;
            }
            let to = (at + size).min(a.len());
            let ctx = ProcessContext::default();
            fx.process(&mut a[at..to], &mut b[at..to], p, &ctx, None);
            at = to;
        }
        (a, b)
    }

    fn sine(hz: f64, amp: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (amp * (i as f64 * hz * std::f64::consts::TAU / FS).sin()) as f32)
            .collect()
    }

    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0, |m, x| m.max(x.abs()))
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    /// Noise with bursts, silence and steps: the signal that finds an unstable filter or a wild pointer.
    fn torture(n: usize) -> Vec<f32> {
        let mut s = 0x1234_5678u32;
        (0..n)
            .map(|i| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let noise = f64::from(s) / f64::from(u32::MAX) * 2.0 - 1.0;
                match (i / 3000) % 4 {
                    0 => (noise * 4.0) as f32,
                    1 => 0.0,
                    2 => 1.0,
                    _ => (noise * 0.001) as f32,
                }
            })
            .collect()
    }

    #[test]
    fn every_effect_stays_finite_and_bounded_at_every_corner_of_its_knobs() {
        let x = torture(24_000);
        for k in KITS {
            let n = k.params.len();
            for corner in 0..(1usize << n) {
                let p: Vec<f32> = (0..n).map(|i| ((corner >> i) & 1) as f32).collect();
                let (l, r) = run(k.tag, &p, &x, &x);
                let m = peak(&l).max(peak(&r));
                assert!(m.is_finite() && m < 2000.0, "{} {p:?}: {m}", k.tag);
            }
            let mut bad = x[..2000].to_vec();
            bad[10] = f32::NAN;
            bad[11] = f32::INFINITY;
            let (l, _) = run(k.tag, &k.defaults(), &bad, &bad);
            assert!(l.iter().all(|v| v.is_finite()), "{}", k.tag);
        }
    }

    #[test]
    fn reset_brings_back_the_state_of_a_new_effect() {
        let x = torture(8_000);
        for k in KITS {
            let p = k.defaults();
            let mut fx = make(k.tag).unwrap();
            fx.prepare(FS);
            let ctx = ProcessContext::default();
            let go = |fx: &mut Box<dyn Effect>| {
                let (mut l, mut r) = (x.clone(), x.clone());
                fx.process(&mut l, &mut r, &p, &ctx, None);
                (l, r)
            };
            let first = go(&mut fx);
            fx.reset();
            assert!(go(&mut fx) == first, "{}", k.tag);
        }
    }

    #[test]
    fn the_limiter_never_passes_its_ceiling_and_leaves_quiet_sound_alone() {
        let x = torture(48_000);
        for ceiling in [-12.0, -0.3] {
            let p = set("limiter", &[(0, 12.0), (1, ceiling), (2, 5.0)]);
            let (l, r) = run("limiter", &p, &x, &sine(90.0, 1.5, x.len()));
            let top = db_to_lin(ceiling) as f32 + 1e-6;
            assert!(peak(&l) <= top && peak(&r) <= top);
            assert!(peak(&l) > top * 0.9, "it is loud");
        }
        let quiet = sine(440.0, 0.25, 9600);
        let (l, _) = run("limiter", &set("limiter", &[]), &quiet, &quiet);
        let late = make("limiter").unwrap();
        let mut late = late;
        late.prepare(FS);
        let d = late.latency_frames();
        assert_eq!(d, 96, "2 ms");
        let off = |i: usize| (l[i + d] - quiet[i]).abs();
        assert!((0..9600 - d).all(|i| off(i) < 1e-5));
    }

    #[test]
    fn the_gate_closes_on_quiet_sound_and_opens_on_loud_sound_or_its_key() {
        let p = set("gate", &[]);
        let quiet = sine(200.0, 0.001, 48_000); // -60 dB
        let loud = sine(200.0, 0.5, 48_000);
        assert!(rms(&run("gate", &p, &quiet, &quiet).0[24_000..]) < 1e-6);
        let kept = rms(&run("gate", &p, &loud, &loud).0[24_000..]) / rms(&loud[24_000..]);
        assert!((kept - 1.0).abs() < 1e-3, "{kept}");
        let mut fx = make("gate").unwrap();
        fx.prepare(FS);
        let (mut l, mut r) = (quiet.clone(), quiet.clone());
        let ctx = ProcessContext::default();
        fx.process(&mut l, &mut r, &p, &ctx, Some((&loud, &loud)));
        assert!(
            rms(&l[24_000..]) > 0.9 * rms(&quiet[24_000..]),
            "keyed open"
        );
    }

    #[test]
    fn the_filter_types_pass_and_stop_the_right_band() {
        let gain = |kind: f64, hz: f64| {
            let p = set(
                "filter",
                &[(0, kind), (1, 1000.0), (2, std::f64::consts::FRAC_1_SQRT_2)],
            );
            let x = sine(hz, 0.5, 24_000);
            rms(&run("filter", &p, &x, &x).0[12_000..]) / rms(&x[12_000..])
        };
        assert!(gain(0.0, 100.0) > 0.98 && gain(0.0, 10_000.0) < 0.02);
        assert!(gain(1.0, 100.0) < 0.02 && gain(1.0, 10_000.0) > 0.98);
        assert!(gain(2.0, 1000.0) > 0.98 && gain(2.0, 50.0) < 0.1);
        assert!(gain(3.0, 1000.0) < 0.02 && gain(3.0, 50.0) > 0.98);
        assert!(
            (gain(0.0, 1000.0) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01,
            "-3 dB at the cutoff"
        );
    }

    #[test]
    fn a_dry_mix_is_the_input_and_modulation_moves_the_sound() {
        let x = sine(330.0, 0.5, 24_000);
        for (tag, mix) in [
            ("saturator", 4),
            ("crusher", 3),
            ("filter", 5),
            ("chorus", 4),
            ("flanger", 4),
            ("phaser", 4),
        ] {
            let (l, _) = run(tag, &set(tag, &[(mix, 0.0)]), &x, &x);
            assert!(l == x, "{tag}");
            let (l, r) = run(tag, &set(tag, &[(mix, 1.0)]), &x, &x);
            assert!(l != x, "{tag}");
            if matches!(tag, "chorus" | "flanger" | "phaser") {
                assert!(l != r, "{tag} is stereo");
            }
        }
    }

    #[test]
    fn tremolo_moves_the_level_and_auto_pan_moves_it_from_side_to_side() {
        let x = vec![1.0f32; 48_000];
        let p = set("tremolo", &[(0, 4.0), (1, 1.0)]);
        let (l, r) = run("tremolo", &p, &x, &x);
        assert!(l == r && peak(&l[4800..]) > 0.99);
        assert!(l[4800..].iter().fold(1.0f32, |m, v| m.min(*v)) < 0.01);
        let (l, r) = run("tremolo", &set("tremolo", &[(1, 1.0), (3, 1.0)]), &x, &x);
        assert!((4800..48_000).all(|i| (l[i] + r[i] - 1.0).abs() < 0.01));
    }

    #[test]
    fn utility_sets_gain_width_pan_phase_and_a_mono_bass() {
        let (a, b) = (sine(1000.0, 0.5, 4800), sine(1500.0, 0.5, 4800));
        let (l, r) = run("utility", &set("utility", &[]), &a, &b);
        let same = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-6);
        assert!(same(&l, &a) && same(&r, &b), "the defaults change nothing");
        let (l, r) = run("utility", &set("utility", &[(2, 0.0)]), &a, &b);
        assert!(same(&l, &r), "no width is mono");
        let (l, r) = run("utility", &set("utility", &[(1, -1.0)]), &a, &a);
        assert!(same(&l, &a) && peak(&r) < 1e-6, "hard left");
        let (l, _) = run("utility", &set("utility", &[(4, 1.0)]), &a, &a);
        let neg: Vec<f32> = a.iter().map(|v| -v).collect();
        assert!(same(&l, &neg));
        let low = sine(40.0, 0.5, 48_000);
        let anti: Vec<f32> = low.iter().map(|v| -v).collect();
        let (l, _) = run("utility", &set("utility", &[(3, 500.0)]), &low, &anti);
        assert!(
            rms(&l[24_000..]) < 0.1 * rms(&low),
            "a 40 Hz side signal goes"
        );
    }
}
