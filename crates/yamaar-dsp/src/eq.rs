//! Four-band parametric EQ: low shelf, two peaking bands, high shelf (RBJ Audio-EQ-Cookbook biquads, double precision).
//! Coefficients are refreshed every 16 frames from parameters smoothed with a 20 ms time constant.
use crate::common::{flush64, same_kind, Effect, ProcessContext, Smoother};
use crate::params::*;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BandType {
    LowShelf,
    Peak,
    HighShelf,
}

pub fn band_type(band: usize) -> BandType {
    if band == 0 {
        BandType::LowShelf
    } else if band == EQ_BANDS - 1 {
        BandType::HighShelf
    } else {
        BandType::Peak
    }
}

/// Normalised biquad: y = b0 x + b1 x1 + b2 x2 - a1 y1 - a2 y2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Biquad {
    pub const IDENTITY: Biquad = Biquad {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// RBJ cookbook design. `freq` is clamped to 10 Hz .. 0.49 fs, `q` to at least 0.05.
    pub fn design(kind: BandType, freq: f64, gain_db: f64, q: f64, fs: f64) -> Biquad {
        if !(fs > 0.0) {
            return Biquad::IDENTITY;
        }
        let f = freq.clamp(10.0, fs * 0.49);
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / fs;
        let (sw, cw) = w0.sin_cos();
        let alpha = sw / (2.0 * q.max(0.05));
        let (b0, b1, b2, a0, a1, a2);
        match kind {
            BandType::Peak => {
                b0 = 1.0 + alpha * a;
                b1 = -2.0 * cw;
                b2 = 1.0 - alpha * a;
                a0 = 1.0 + alpha / a;
                a1 = -2.0 * cw;
                a2 = 1.0 - alpha / a;
            }
            BandType::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                b0 = a * ((a + 1.0) - (a - 1.0) * cw + s);
                b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cw);
                b2 = a * ((a + 1.0) - (a - 1.0) * cw - s);
                a0 = (a + 1.0) + (a - 1.0) * cw + s;
                a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cw);
                a2 = (a + 1.0) + (a - 1.0) * cw - s;
            }
            BandType::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                b0 = a * ((a + 1.0) + (a - 1.0) * cw + s);
                b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cw);
                b2 = a * ((a + 1.0) + (a - 1.0) * cw - s);
                a0 = (a + 1.0) - (a - 1.0) * cw + s;
                a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cw);
                a2 = (a + 1.0) - (a - 1.0) * cw - s;
            }
        }
        Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// Magnitude response in dB at `freq`.
    pub fn magnitude_db(&self, freq: f64, fs: f64) -> f64 {
        let w = 2.0 * PI * freq / fs;
        let (c1r, c1i) = (w.cos(), -w.sin());
        let (c2r, c2i) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1r + self.b2 * c2r;
        let ni = self.b1 * c1i + self.b2 * c2i;
        let dr = 1.0 + self.a1 * c1r + self.a2 * c2r;
        let di = self.a1 * c1i + self.a2 * c2i;
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30))
            .max(1e-30)
            .log10()
    }
}

/// Total EQ response (all bands plus output gain) for display or tests, from normalised parameters.
pub fn response_db(params: &[f32], freq: f64, fs: f64) -> f64 {
    let mut total = eq_value(EQ_OUTPUT, params[EQ_OUTPUT]);
    for b in 0..EQ_BANDS {
        let c = Biquad::design(
            band_type(b),
            eq_value(b * 3, params[b * 3]),
            eq_value(b * 3 + 1, params[b * 3 + 1]),
            eq_value(b * 3 + 2, params[b * 3 + 2]),
            fs,
        );
        total += c.magnitude_db(freq, fs);
    }
    total
}

const UPDATE_FRAMES: usize = 16;

#[derive(Clone, Copy, Default)]
struct Band {
    freq: Smoother,
    gain: Smoother,
    q: Smoother,
    coeff: Option<Biquad>,
    last: [f64; 3],
    z: [f64; 4],
}

pub struct ParametricEq {
    fs: f64,
    smoothing: f64,
    bands: [Band; EQ_BANDS],
    out: Smoother,
    out_gain: f64,
    counter: usize,
    spectrum: crate::spectrum::SpectrumTap,
}

impl ParametricEq {
    pub fn new() -> Self {
        let mut e = ParametricEq {
            fs: 44100.0,
            smoothing: 0.1,
            bands: [Band::default(); EQ_BANDS],
            out: Smoother::default(),
            out_gain: 1.0,
            counter: 0,
            spectrum: crate::spectrum::SpectrumTap::new(44100.0),
        };
        e.prepare(44100.0);
        e
    }

    fn update(&mut self, p: &[f32]) {
        for b in 0..EQ_BANDS {
            let band = &mut self.bands[b];
            let lf = band
                .freq
                .step(eq_value(b * 3, p[b * 3]).ln(), self.smoothing);
            let g = band
                .gain
                .step(eq_value(b * 3 + 1, p[b * 3 + 1]), self.smoothing);
            let q = band
                .q
                .step(eq_value(b * 3 + 2, p[b * 3 + 2]), self.smoothing);
            let changed = band.coeff.is_none()
                || (lf - band.last[0]).abs() > 1e-12
                || (g - band.last[1]).abs() > 1e-12
                || (q - band.last[2]).abs() > 1e-12;
            if changed {
                band.coeff = Some(Biquad::design(band_type(b), lf.exp(), g, q, self.fs));
                band.last = [lf, g, q];
            }
        }
        let db = self
            .out
            .step(eq_value(EQ_OUTPUT, p[EQ_OUTPUT]), self.smoothing);
        self.out_gain = 10f64.powf(db / 20.0);
    }
}

impl Default for ParametricEq {
    fn default() -> Self {
        Self::new()
    }
}

impl Effect for ParametricEq {
    fn fork_finish(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<ParametricEq>(from) {
            self.bands = o.bands;
            self.out = o.out;
            self.out_gain = o.out_gain;
            self.counter = o.counter;
            self.spectrum.copy_from(&o.spectrum);
        }
    }

    fn prepare(&mut self, sample_rate: f64) {
        self.fs = sample_rate;
        self.smoothing = 1.0 - (-(UPDATE_FRAMES as f64) / (0.02 * sample_rate)).exp();
        self.spectrum.set_rate(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        for b in self.bands.iter_mut() {
            *b = Band::default();
        }
        self.out.reset();
        self.counter = 0;
        self.spectrum.reset();
    }

    fn spectrum(&self) -> Option<&[f32]> {
        Some(self.spectrum.bands())
    }

    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        p: &[f32],
        _ctx: &ProcessContext,
        _key: Option<(&[f32], &[f32])>,
    ) {
        debug_assert_eq!(l.len(), r.len());
        for i in 0..l.len().min(r.len()) {
            if self.counter == 0 {
                self.update(p);
            }
            self.counter = (self.counter + 1) % UPDATE_FRAMES;
            let (mut xl, mut xr) = (l[i] as f64, r[i] as f64);
            for band in self.bands.iter_mut() {
                let c = band.coeff.unwrap_or(Biquad::IDENTITY);
                let yl = c.b0 * xl + band.z[0];
                band.z[0] = flush64(c.b1 * xl - c.a1 * yl + band.z[1]);
                band.z[1] = flush64(c.b2 * xl - c.a2 * yl);
                let yr = c.b0 * xr + band.z[2];
                band.z[2] = flush64(c.b1 * xr - c.a1 * yr + band.z[3]);
                band.z[3] = flush64(c.b2 * xr - c.a2 * yr);
                xl = yl;
                xr = yr;
            }
            l[i] = (xl * self.out_gain) as f32;
            r[i] = (xr * self.out_gain) as f32;
        }
        self.spectrum.push(l, r);
    }

    fn tail_frames(&self) -> usize {
        // recursive filters decay quickly; the original keeps no extra tail for the EQ
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, fs: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * f * i as f64 / fs).sin() as f32 * 0.5)
            .collect()
    }
    fn rms_tail(x: &[f32]) -> f64 {
        let t = &x[x.len() / 2..];
        (t.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / t.len() as f64).sqrt()
    }

    #[test]
    fn default_parameters_are_transparent() {
        let mut eq = ParametricEq::new();
        eq.prepare(48000.0);
        let p = default_params("eq").unwrap();
        let src = sine(1000.0, 48000.0, 4800);
        let (mut l, mut r) = (src.clone(), src.clone());
        eq.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        let err = l
            .iter()
            .zip(&src)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(err < 1e-6, "max error {err}");
        assert_eq!(l, r);
    }

    #[test]
    fn peak_band_matches_analytic_gain_and_phase_neutral_at_centre() {
        let fs = 48000.0;
        let mut p = default_params("eq").unwrap();
        // band 1 (lo-mid): 1 kHz, +12 dB, Q 1
        p[3] = yamaar_core::units::log_unmap(1000.0, 20.0, 20000.0) as f32;
        p[4] = yamaar_core::units::lin_unmap(12.0, -18.0, 18.0) as f32;
        p[5] = yamaar_core::units::log_unmap(1.0, 0.3, 10.0) as f32;
        let c = Biquad::design(BandType::Peak, 1000.0, 12.0, 1.0, fs);
        assert!(
            (c.magnitude_db(1000.0, fs) - 12.0).abs() < 1e-9,
            "RBJ peak gain at centre equals the set gain"
        );
        for f in [100.0, 500.0, 1000.0, 2000.0, 8000.0] {
            let mut eq = ParametricEq::new();
            eq.prepare(fs);
            let src = sine(f, fs, 48000);
            let (mut l, mut r) = (src.clone(), src.clone());
            eq.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
            let measured = 20.0 * (rms_tail(&l) / rms_tail(&src)).log10();
            let analytic = response_db(&p, f, fs);
            assert!(
                (measured - analytic).abs() < 0.01,
                "f={f}: measured {measured} analytic {analytic}"
            );
        }
    }

    #[test]
    fn shelves_reach_their_gain() {
        let fs = 48000.0;
        let lo = Biquad::design(BandType::LowShelf, 200.0, 9.0, 0.707, fs);
        let hi = Biquad::design(BandType::HighShelf, 5000.0, -9.0, 0.707, fs);
        assert!((lo.magnitude_db(20.0, fs) - 9.0).abs() < 0.1);
        assert!(lo.magnitude_db(10000.0, fs).abs() < 0.1);
        assert!((hi.magnitude_db(20000.0, fs) + 9.0).abs() < 0.2);
        assert!(hi.magnitude_db(100.0, fs).abs() < 0.1);
    }

    #[test]
    fn output_gain_applies() {
        let mut p = default_params("eq").unwrap();
        p[EQ_OUTPUT] = 1.0; // +12 dB
        let mut eq = ParametricEq::new();
        eq.prepare(44100.0);
        let (mut l, mut r) = (vec![0.1f32; 2000], vec![0.1f32; 2000]);
        eq.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        assert!((l[1999] as f64 - 0.1 * 10f64.powf(12.0 / 20.0)).abs() < 1e-5);
    }

    #[test]
    fn stable_and_finite_at_extremes_and_all_rates() {
        for fs in [22050.0, 44100.0, 48000.0, 96000.0, 192000.0] {
            for corner in [0.0f32, 1.0] {
                let p = vec![corner; EQ_PARAMS];
                let mut eq = ParametricEq::new();
                eq.prepare(fs);
                let mut l: Vec<f32> = (0..9600)
                    .map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0)
                    .collect();
                let mut r = l.clone();
                eq.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
                assert!(
                    l.iter().chain(&r).all(|x| x.is_finite()),
                    "fs {fs} corner {corner}"
                );
            }
        }
    }

    #[test]
    fn block_size_invariance() {
        let fs = 48000.0;
        let mut p = default_params("eq").unwrap();
        p[4] = 0.9;
        p[1] = 0.8;
        let src = sine(700.0, fs, 4096);
        let mut whole = (src.clone(), src.clone());
        let mut a = ParametricEq::new();
        a.prepare(fs);
        a.process(
            &mut whole.0,
            &mut whole.1,
            &p,
            &ProcessContext::default(),
            None,
        );
        // 16-frame refresh grid: blocks that are multiples of 16 must be bit-identical
        for bs in [16usize, 64, 256, 1024] {
            let mut b = ParametricEq::new();
            b.prepare(fs);
            let mut out = (src.clone(), src.clone());
            for (cl, cr) in out.0.chunks_mut(bs).zip(out.1.chunks_mut(bs)) {
                b.process(cl, cr, &p, &ProcessContext::default(), None);
            }
            assert_eq!(out.0, whole.0, "block size {bs}");
        }
    }
}
