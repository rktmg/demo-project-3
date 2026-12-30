//! Feed-forward peak compressor with soft knee and optional external key (sidechain).
//! Detector: stereo-linked absolute peak, converted to dB; gain reduction computed from the static curve, then smoothed
//! with attack/release one-poles in the dB domain; makeup gain applied after.
use crate::common::{same_kind, smoothing_coeff, Effect, ProcessContext, Smoother};
use crate::params::*;

/// Static gain reduction (dB, ≥ 0) for an input level.
pub fn gain_reduction_db(input_db: f64, threshold_db: f64, ratio: f64, knee_db: f64) -> f64 {
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    let over = input_db - threshold_db;
    if knee_db > 0.0 && 2.0 * over.abs() <= knee_db {
        let x = over + knee_db * 0.5;
        return slope * x * x / (2.0 * knee_db);
    }
    if over > 0.0 {
        slope * over
    } else {
        0.0
    }
}

pub struct Compressor {
    fs: f64,
    smoothing: f64,
    env: f64,
    threshold: Smoother,
    ratio: Smoother,
    makeup: Smoother,
    knee: Smoother,
    /// Largest smoothed gain reduction (dB) since the last [`Compressor::take_meter`].
    max_gr: f64,
}

impl Compressor {
    pub fn new() -> Self {
        let mut c = Compressor {
            fs: 44100.0,
            smoothing: 0.001,
            env: 0.0,
            threshold: Smoother::default(),
            ratio: Smoother::default(),
            makeup: Smoother::default(),
            knee: Smoother::default(),
            max_gr: 0.0,
        };
        c.prepare(44100.0);
        c
    }
    /// Peak gain reduction in dB since the previous call (meter hook for the UI).
    pub fn take_meter(&mut self) -> f64 {
        std::mem::take(&mut self.max_gr)
    }
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Effect for Compressor {
    fn fork_finish(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<Compressor>(from) {
            self.env = o.env;
            self.threshold = o.threshold;
            self.ratio = o.ratio;
            self.makeup = o.makeup;
            self.knee = o.knee;
            self.max_gr = o.max_gr;
        }
    }
    fn take_gain_reduction_db(&mut self) -> f32 {
        self.take_meter() as f32
    }
    fn prepare(&mut self, sample_rate: f64) {
        self.fs = sample_rate;
        self.smoothing = smoothing_coeff(0.02, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.env = 0.0;
        self.max_gr = 0.0;
        self.threshold.reset();
        self.ratio.reset();
        self.makeup.reset();
        self.knee.reset();
    }

    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        p: &[f32],
        _ctx: &ProcessContext,
        key: Option<(&[f32], &[f32])>,
    ) {
        let attack = (-1.0 / (comp_value(COMP_ATTACK, p[COMP_ATTACK]) * 0.001 * self.fs)).exp();
        let release = (-1.0 / (comp_value(COMP_RELEASE, p[COMP_RELEASE]) * 0.001 * self.fs)).exp();
        let (t_thr, t_ratio) = (
            comp_value(COMP_THRESHOLD, p[COMP_THRESHOLD]),
            comp_value(COMP_RATIO, p[COMP_RATIO]),
        );
        let (t_mk, t_knee) = (
            comp_value(COMP_MAKEUP, p[COMP_MAKEUP]),
            comp_value(COMP_KNEE, p[COMP_KNEE]),
        );
        let n = l.len().min(r.len());
        for i in 0..n {
            let thr = self.threshold.step(t_thr, self.smoothing);
            let ratio = self.ratio.step(t_ratio, self.smoothing);
            let mk = self.makeup.step(t_mk, self.smoothing);
            let knee = self.knee.step(t_knee, self.smoothing);
            let x = match key {
                Some((kl, kr)) if i < kl.len() && i < kr.len() => {
                    (kl[i] as f64).abs().max((kr[i] as f64).abs())
                }
                _ => (l[i] as f64).abs().max((r[i] as f64).abs()),
            };
            let x_db = 20.0 * x.max(1.0e-9).log10();
            let gr = gain_reduction_db(x_db, thr, ratio, knee);
            self.env = if gr > self.env {
                attack * self.env + (1.0 - attack) * gr
            } else {
                release * self.env + (1.0 - release) * gr
            };
            if self.env.abs() < 1e-30 {
                self.env = 0.0;
            }
            self.max_gr = self.max_gr.max(self.env);
            let g = 10f64.powf((mk - self.env) / 20.0);
            l[i] = (l[i] as f64 * g) as f32;
            r[i] = (r[i] as f64 * g) as f32;
        }
    }

    fn tail_frames(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(
        thr_db: f64,
        ratio: f64,
        attack_ms: f64,
        release_ms: f64,
        makeup_db: f64,
        knee_db: f64,
    ) -> Vec<f32> {
        use yamaar_core::units::*;
        vec![
            lin_unmap(thr_db, -60.0, 0.0) as f32,
            ((ratio - 1.0) / 19.0).sqrt() as f32,
            log_unmap(attack_ms, 0.1, 100.0) as f32,
            log_unmap(release_ms, 10.0, 2000.0) as f32,
            lin_unmap(makeup_db, 0.0, 24.0) as f32,
            lin_unmap(knee_db, 0.0, 12.0) as f32,
        ]
    }

    #[test]
    fn static_curve_hard_knee() {
        assert_eq!(gain_reduction_db(-30.0, -18.0, 4.0, 0.0), 0.0);
        assert!((gain_reduction_db(-6.0, -18.0, 4.0, 0.0) - 9.0).abs() < 1e-12);
        assert!((gain_reduction_db(0.0, -18.0, 20.0, 0.0) - 18.0 * 0.95).abs() < 1e-12);
        assert_eq!(
            gain_reduction_db(-6.0, -18.0, 1.0, 0.0),
            0.0,
            "ratio 1:1 does nothing"
        );
    }

    #[test]
    fn soft_knee_is_continuous_and_monotonic() {
        let (thr, ratio, knee) = (-20.0, 4.0, 10.0);
        let mut prev = 0.0;
        let mut x = -40.0;
        while x < 0.0 {
            let g = gain_reduction_db(x, thr, ratio, knee);
            assert!(g >= prev - 1e-12, "monotonic at {x}");
            assert!((g - prev) < 0.2, "no jumps at {x}");
            prev = g;
            x += 0.05;
        }
        // knee edges join the straight segments
        assert!(gain_reduction_db(thr - knee / 2.0, thr, ratio, knee).abs() < 1e-12);
        let top = gain_reduction_db(thr + knee / 2.0, thr, ratio, knee);
        assert!((top - 0.75 * knee / 2.0).abs() < 1e-9);
    }

    #[test]
    fn steady_dc_settles_to_static_curve_and_makeup() {
        let fs = 48000.0;
        let p = params(-18.0, 4.0, 1.0, 50.0, 3.0, 0.0);
        let mut c = Compressor::new();
        c.prepare(fs);
        let level = 0.5f32; // -6.0206 dB
        let (mut l, mut r) = (vec![level; 96000], vec![level; 96000]);
        c.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        let in_db = 20.0 * (level as f64).log10();
        let gr = gain_reduction_db(in_db, -18.0, 4.0, 0.0);
        let want = level as f64 * 10f64.powf((3.0 - gr) / 20.0);
        assert!(
            ((l[95999] as f64) - want).abs() < 1e-4,
            "got {} want {}",
            l[95999],
            want
        );
        assert!((c.take_meter() - gr).abs() < 0.05);
        assert_eq!(c.take_meter(), 0.0);
    }

    #[test]
    fn attack_time_constant() {
        let fs = 48000.0;
        let attack_ms = 10.0;
        let p = params(-30.0, 20.0, attack_ms, 2000.0, 0.0, 0.0);
        let mut c = Compressor::new();
        c.prepare(fs);
        let (mut l, mut r) = (vec![1.0f32; 4800], vec![1.0f32; 4800]);
        let before = l.clone();
        c.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        // after one time constant the envelope has reached 1 - 1/e of the final gain reduction
        let final_gr = gain_reduction_db(0.0, -30.0, 20.0, 0.0);
        let n = (attack_ms * 0.001 * fs) as usize;
        let gr_at_tau = -20.0 * ((l[n - 1] / before[n - 1]) as f64).log10();
        let expected = final_gr * (1.0 - (-1.0f64).exp());
        assert!(
            (gr_at_tau - expected).abs() < 0.2,
            "gr {gr_at_tau} expected {expected}"
        );
    }

    #[test]
    fn release_recovers_gain() {
        let fs = 48000.0;
        let p = params(-30.0, 20.0, 0.1, 10.0, 0.0, 0.0);
        let mut c = Compressor::new();
        c.prepare(fs);
        let mut l: Vec<f32> = (0..9600)
            .map(|i| if i < 4800 { 1.0 } else { 0.001 })
            .collect();
        let mut r = l.clone();
        c.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        assert!(
            (l[9599] - 0.001).abs() < 2e-5,
            "gain fully recovered: {}",
            l[9599]
        );
        assert!(
            l[4900] < 0.001 * 0.9,
            "still compressing right after the drop"
        );
    }

    #[test]
    fn external_key_drives_the_detector() {
        let fs = 48000.0;
        let p = params(-30.0, 20.0, 0.1, 100.0, 0.0, 0.0);
        let mut c = Compressor::new();
        c.prepare(fs);
        let (mut l, mut r) = (vec![0.01f32; 4800], vec![0.01f32; 4800]);
        let (kl, kr) = (vec![1.0f32; 4800], vec![1.0f32; 4800]);
        c.process(
            &mut l,
            &mut r,
            &p,
            &ProcessContext::default(),
            Some((&kl, &kr)),
        );
        assert!(
            l[4799] < 0.01 * 0.2,
            "quiet signal ducked by loud key: {}",
            l[4799]
        );
        let mut c2 = Compressor::new();
        c2.prepare(fs);
        let (mut l2, mut r2) = (vec![0.01f32; 4800], vec![0.01f32; 4800]);
        c2.process(&mut l2, &mut r2, &p, &ProcessContext::default(), None);
        assert!(
            (l2[4799] - 0.01).abs() < 1e-6,
            "no key and below threshold: untouched"
        );
    }

    #[test]
    fn silence_and_nan_safety() {
        let p = params(-60.0, 20.0, 0.1, 10.0, 24.0, 12.0);
        let mut c = Compressor::new();
        c.prepare(44100.0);
        let (mut l, mut r) = (vec![0.0f32; 1000], vec![0.0f32; 1000]);
        c.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        assert!(l.iter().all(|x| x.is_finite()));
        // makeup of 24 dB on silence stays silence
        assert!(l.iter().all(|x| *x == 0.0));
        let (mut l, mut r) = (vec![1.0f32; 100], vec![-1.0f32; 100]);
        let mut bad = p.clone();
        bad[0] = f32::NAN;
        c.process(&mut l, &mut r, &bad, &ProcessContext::default(), None);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }
}
