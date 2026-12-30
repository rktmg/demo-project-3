//! Stereo reverb in the public-domain Freeverb topology: 8 parallel damped feedback combs and 4 series all-pass
//! filters per channel; right channel lines are lengthened by a fixed stereo spread. Tunings are defined at 44.1 kHz
//! and scaled to the session rate.
use crate::common::{
    copy_ring, flush32, same_kind, smoothing_coeff, touch, Effect, ProcessContext, Smoother,
};
use crate::params::*;

const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;
const INPUT_GAIN: f32 = 0.015;

#[derive(Clone, Default)]
struct Line {
    buf: Vec<f32>,
    idx: usize,
    written: usize,
    store: f32,
}

impl Line {
    fn with_len(n: usize) -> Line {
        let mut buf = vec![0.0; n.max(1)];
        touch(&mut buf);
        Line {
            buf,
            idx: 0,
            written: 0,
            store: 0.0,
        }
    }
    /// Output of the line; silent until the line has been filled once after a reset.
    #[inline]
    fn read(&self) -> f32 {
        if self.written >= self.buf.len() {
            self.buf[self.idx]
        } else {
            0.0
        }
    }
    #[inline]
    fn write(&mut self, v: f32) {
        self.buf[self.idx] = v;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        if self.written < self.buf.len() {
            self.written += 1;
        }
    }
    /// The samples written since `since` frames ago, and the position, taken from `from`.
    fn take_newest(&mut self, from: &Line, since: usize) {
        let len = from.buf.len();
        let since = since.min(len);
        copy_ring(&mut self.buf, &from.buf, from.idx + len - since, since);
        self.idx = from.idx;
        self.written = from.written;
        self.store = from.store;
    }
    fn clear(&mut self) {
        self.idx = 0;
        self.written = 0;
        self.store = 0.0;
        // contents need not be zeroed: `read` is silent until the line has been rewritten completely
    }
}

pub struct Reverb {
    combs: [[Line; 8]; 2],
    allpasses: [[Line; 4]; 2],
    smoothing: f64,
    size: Smoother,
    damp: Smoother,
    wet: Smoother,
    dry: Smoother,
    width: Smoother,
    longest: usize,
    /// Frames processed in all (tells how much has changed while another reverb takes over this one's state).
    frames: u64,
    /// While taking over: the other's `frames` at the start, and the lines already copied.
    forked_at: u64,
    fork_line: usize,
}

impl Reverb {
    pub fn new() -> Self {
        let mut r = Reverb {
            combs: Default::default(),
            allpasses: Default::default(),
            smoothing: 0.001,
            size: Smoother::default(),
            damp: Smoother::default(),
            wet: Smoother::default(),
            dry: Smoother::default(),
            width: Smoother::default(),
            longest: 0,
            frames: 0,
            forked_at: 0,
            fork_line: 0,
        };
        r.prepare(44100.0);
        r
    }
}

impl Default for Reverb {
    fn default() -> Self {
        Self::new()
    }
}

impl Reverb {
    /// Takes what `o` has written into its lines since they were last copied from. How much that was, in frames of the
    /// copying budget.
    fn catch_up(&mut self, o: &Reverb) -> usize {
        let since = (o.frames - self.forked_at).min(usize::MAX as u64) as usize;
        let mut taken = 0;
        let lines = self.combs.iter_mut().flatten();
        let lines = lines.chain(self.allpasses.iter_mut().flatten());
        let theirs = o.combs.iter().flatten();
        let theirs = theirs.chain(o.allpasses.iter().flatten());
        for (to, src) in lines.zip(theirs) {
            to.take_newest(src, since);
            taken += since.min(src.buf.len());
        }
        self.forked_at = o.frames;
        taken / 2
    }
}

impl Effect for Reverb {
    fn fork_begin(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<Reverb>(from) {
            self.forked_at = o.frames;
            self.fork_line = 0;
        }
    }

    fn fork_step(&mut self, from: &dyn Effect, budget: &mut usize) -> bool {
        let Some(o) = same_kind::<Reverb>(from) else {
            return true;
        };
        let lines = self.combs.iter_mut().flatten();
        let lines = lines.chain(self.allpasses.iter_mut().flatten());
        let theirs = o.combs.iter().flatten();
        let theirs = theirs.chain(o.allpasses.iter().flatten());
        for (to, src) in lines.zip(theirs).skip(self.fork_line) {
            if *budget == 0 {
                return false;
            }
            if to.buf.len() == src.buf.len() {
                to.buf.copy_from_slice(&src.buf);
            }
            *budget = budget.saturating_sub(src.buf.len() / 2);
            self.fork_line += 1;
        }
        // then what has been written since, so that the last step has little to do
        let written = self.catch_up(o);
        *budget = budget.saturating_sub(written);
        true
    }

    fn fork_finish(&mut self, from: &dyn Effect) {
        let Some(o) = same_kind::<Reverb>(from) else {
            return;
        };
        self.catch_up(o);
        self.frames = o.frames;
        self.size = o.size;
        self.damp = o.damp;
        self.wet = o.wet;
        self.dry = o.dry;
        self.width = o.width;
    }

    fn prepare(&mut self, sample_rate: f64) {
        let scale = sample_rate / 44100.0;
        let len = |base: usize, ch: usize| {
            (((base + if ch == 1 { STEREO_SPREAD } else { 0 }) as f64 * scale).round() as usize)
                .max(1)
        };
        let mut longest = 0usize;
        for ch in 0..2 {
            for k in 0..8 {
                let n = len(COMB_TUNING[k], ch);
                self.combs[ch][k] = Line::with_len(n);
                longest = longest.max(n);
            }
            for k in 0..4 {
                let n = len(ALLPASS_TUNING[k], ch);
                self.allpasses[ch][k] = Line::with_len(n);
                longest += n;
            }
        }
        self.longest = longest;
        self.smoothing = smoothing_coeff(0.03, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        for ch in self.combs.iter_mut() {
            for l in ch.iter_mut() {
                l.clear();
            }
        }
        for ch in self.allpasses.iter_mut() {
            for l in ch.iter_mut() {
                l.clear();
            }
        }
        for s in [
            &mut self.size,
            &mut self.damp,
            &mut self.wet,
            &mut self.dry,
            &mut self.width,
        ] {
            s.reset();
        }
    }

    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        p: &[f32],
        _ctx: &ProcessContext,
        _key: Option<(&[f32], &[f32])>,
    ) {
        let norm = |i: usize| -> f64 {
            let v = p[i];
            (if v.is_finite() { v } else { reverb_default(i) }).clamp(0.0, 1.0) as f64
        };
        let (t_size, t_damp, t_wet, t_dry, t_width) = (
            norm(REVERB_SIZE),
            norm(REVERB_DAMPING),
            norm(REVERB_WET),
            norm(REVERB_DRY),
            norm(REVERB_WIDTH),
        );
        self.frames += l.len().min(r.len()) as u64;
        for i in 0..l.len().min(r.len()) {
            let feedback = self.size.step(t_size * 0.28 + 0.7, self.smoothing) as f32;
            let d = self.damp.step(t_damp * 0.4, self.smoothing) as f32;
            let w = self.wet.step(t_wet * 3.0, self.smoothing);
            let dry = self.dry.step(t_dry, self.smoothing);
            let width = self.width.step(t_width, self.smoothing);
            let (d1, d2) = (d, 1.0 - d);
            let input = (l[i] + r[i]) * INPUT_GAIN;
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let mut acc = 0.0f32;
                for comb in self.combs[ch].iter_mut() {
                    let y = comb.read();
                    comb.store = flush32(y * d2 + comb.store * d1);
                    comb.write(input + comb.store * feedback);
                    acc += y;
                }
                for ap in self.allpasses[ch].iter_mut() {
                    let b = ap.read();
                    let y = -acc + b;
                    ap.write(flush32(acc + b * 0.5));
                    acc = y;
                }
                out[ch] = acc;
            }
            let wet1 = (w * (width * 0.5 + 0.5)) as f32;
            let wet2 = (w * ((1.0 - width) * 0.5)) as f32;
            let (in_l, in_r) = (l[i], r[i]);
            l[i] = out[0] * wet1 + out[1] * wet2 + in_l * dry as f32;
            r[i] = out[1] * wet1 + out[0] * wet2 + in_r * dry as f32;
        }
    }

    fn tail_frames(&self) -> usize {
        self.longest + 16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(params: &[f32], fs: f64, input_l: Vec<f32>, input_r: Vec<f32>) -> (Vec<f32>, Vec<f32>) {
        let mut rv = Reverb::new();
        rv.prepare(fs);
        let (mut l, mut r) = (input_l, input_r);
        rv.process(&mut l, &mut r, params, &ProcessContext::default(), None);
        (l, r)
    }

    fn impulse(n: usize) -> Vec<f32> {
        let mut v = vec![0.0; n];
        v[0] = 1.0;
        v
    }

    #[test]
    fn dry_only_passes_input_exactly() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_WET] = 0.0;
        p[REVERB_DRY] = 1.0;
        let src: Vec<f32> = (0..3000).map(|i| ((i % 97) as f32 / 48.0) - 1.0).collect();
        let (l, r) = run(&p, 44100.0, src.clone(), src.iter().map(|x| -x).collect());
        assert_eq!(l, src);
        assert!(r.iter().zip(&src).all(|(a, b)| *a == -*b));
    }

    #[test]
    fn first_echo_arrives_after_shortest_comb() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_DRY] = 0.0;
        let (l, r) = run(&p, 44100.0, impulse(8000), vec![0.0; 8000]);
        let first = l.iter().position(|x| x.abs() > 0.0).unwrap();
        assert_eq!(
            first, 1116,
            "shortest comb of the left channel (44.1 kHz tuning)"
        );
        let first_r = r.iter().position(|x| x.abs() > 0.0).unwrap();
        assert_eq!(
            first_r, 1139,
            "width 1: right output carries only the right lines (1116 + stereo spread 23)"
        );
    }

    #[test]
    fn tuning_scales_with_sample_rate() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_DRY] = 0.0;
        let (l, _) = run(&p, 88200.0, impulse(8000), vec![0.0; 8000]);
        assert_eq!(l.iter().position(|x| x.abs() > 0.0).unwrap(), 2232);
    }

    #[test]
    fn width_zero_makes_wet_mono() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_DRY] = 0.0;
        p[REVERB_WIDTH] = 0.0;
        let (l, r) = run(&p, 44100.0, impulse(20000), impulse(20000));
        let diff = l
            .iter()
            .zip(&r)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        // the right channel lines are longer, so outputs differ unless width mixes both equally: at width 0 each output is the average
        let sum: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a + b).collect();
        assert!(sum.iter().any(|x| x.abs() > 1e-6));
        assert!(diff < 1e-5, "width 0 → identical channels, max diff {diff}");
    }

    #[test]
    fn decays_and_stays_finite_for_ten_seconds_at_maximum_size() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_SIZE] = 1.0;
        p[REVERB_DAMPING] = 0.0;
        p[REVERB_DRY] = 0.0;
        let n = 441_000;
        let (l, _) = run(&p, 44100.0, impulse(n), impulse(n));
        assert!(l.iter().all(|x| x.is_finite()));
        let early = l[..44100].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        let late = l[n - 44100..]
            .iter()
            .map(|x| x.abs())
            .fold(0.0f32, f32::max);
        assert!(
            early > 0.0 && late < early,
            "tail decays (early {early}, late {late})"
        );
    }

    #[test]
    fn silence_in_silence_out_and_reset_clears() {
        let p = default_params("reverb").unwrap();
        let mut rv = Reverb::new();
        rv.prepare(48000.0);
        let (mut l, mut r) = (impulse(5000), impulse(5000));
        rv.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        rv.reset();
        let (mut l, mut r) = (vec![0.0; 5000], vec![0.0; 5000]);
        rv.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        assert!(l.iter().chain(&r).all(|x| *x == 0.0));
    }

    #[test]
    fn nan_parameters_do_not_poison_state() {
        let mut p = default_params("reverb").unwrap();
        p[REVERB_SIZE] = f32::NAN;
        p[REVERB_WET] = f32::INFINITY;
        let (l, r) = run(&p, 44100.0, impulse(5000), impulse(5000));
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }
}
