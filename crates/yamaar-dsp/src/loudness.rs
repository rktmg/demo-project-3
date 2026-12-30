//! Loudness measurement after ITU-R BS.1770-4 (P8): K-weighting, momentary loudness (400 ms), gated integrated loudness
//! and the true peak (4x oversampled). Analysis only, for stereo; it allocates (the integrated loudness keeps one value per
//! 100 ms), so it belongs on the control thread or an offline render, not in the audio callback. Not yet shown in the
//! app's meters.

use std::f64::consts::PI;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The two K-weighting stages for `fs` (BS.1770-4 stage 1 high shelf, stage 2 RLB high-pass), designed with the bilinear
/// transform so they hold at any sample rate.
fn k_weighting(fs: f64) -> [Biquad; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let rlb = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    [shelf, rlb]
}

/// Streaming loudness meter for a stereo signal.
pub struct LoudnessMeter {
    fs: f64,
    filt: [[Biquad; 2]; 2],
    /// Frames per 100 ms block, and the sum of the weighted squares of the block being filled.
    block: usize,
    in_block: usize,
    sum: f64,
    /// Mean square of every finished 100 ms block.
    blocks: Vec<f64>,
}

fn lufs(mean_square: f64) -> f64 {
    if mean_square > 0.0 {
        -0.691 + 10.0 * mean_square.log10()
    } else {
        f64::NEG_INFINITY
    }
}

impl LoudnessMeter {
    pub fn new(sample_rate: f64) -> LoudnessMeter {
        let fs = sample_rate.max(8000.0);
        let k = k_weighting(fs);
        LoudnessMeter {
            fs,
            filt: [k, k],
            block: (fs * 0.1).round() as usize,
            in_block: 0,
            sum: 0.0,
            blocks: Vec::new(),
        }
    }

    /// Feeds frames (equal lengths).
    pub fn push(&mut self, l: &[f32], r: &[f32]) {
        for (a, b) in l.iter().zip(r) {
            let mut e = 0.0;
            for (ch, x) in [*a, *b].into_iter().enumerate() {
                let mut y = f64::from(x);
                y = self.filt[ch][0].run(y);
                y = self.filt[ch][1].run(y);
                e += y * y; // channel weights are 1 for left and right
            }
            self.sum += e;
            self.in_block += 1;
            if self.in_block == self.block {
                self.blocks.push(self.sum / self.block as f64);
                self.sum = 0.0;
                self.in_block = 0;
            }
        }
    }

    /// Loudness of the last 400 ms, in LUFS (-inf before 400 ms have been seen).
    pub fn momentary(&self) -> f64 {
        let n = self.blocks.len();
        if n < 4 {
            return f64::NEG_INFINITY;
        }
        lufs(self.blocks[n - 4..].iter().sum::<f64>() / 4.0)
    }

    /// Gated integrated loudness in LUFS: 400 ms windows every 100 ms, absolute gate -70 LUFS, relative gate 10 LU below
    /// the average of what passed the first gate (-inf when nothing passes).
    pub fn integrated(&self) -> f64 {
        let n = self.blocks.len();
        if n < 4 {
            return f64::NEG_INFINITY;
        }
        let win: Vec<f64> = (0..=n - 4)
            .map(|i| self.blocks[i..i + 4].iter().sum::<f64>() / 4.0)
            .collect();
        let above = |gate: f64, w: &[f64]| -> Vec<f64> {
            w.iter().copied().filter(|m| lufs(*m) > gate).collect()
        };
        let abs = above(-70.0, &win);
        if abs.is_empty() {
            return f64::NEG_INFINITY;
        }
        let rel_gate = lufs(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
        let rel = above(rel_gate, &abs);
        if rel.is_empty() {
            return f64::NEG_INFINITY;
        }
        lufs(rel.iter().sum::<f64>() / rel.len() as f64)
    }

    pub fn sample_rate(&self) -> f64 {
        self.fs
    }
}

/// True peak of a signal (linear): the largest absolute value after 4x oversampling with a 48-tap windowed-sinc
/// interpolator. At least the sample peak.
pub fn true_peak(x: &[f32]) -> f32 {
    const TAPS: usize = 12; // per phase
    let mut h = [[0.0f64; TAPS]; 4];
    for (ph, row) in h.iter_mut().enumerate() {
        for (k, c) in row.iter_mut().enumerate() {
            // position of the output relative to input sample k - TAPS/2 + 1
            let t = (k as f64 - (TAPS / 2) as f64 + 1.0) - ph as f64 / 4.0;
            let sinc = if t == 0.0 {
                1.0
            } else {
                (PI * t).sin() / (PI * t)
            };
            let w = 0.5 + 0.5 * (PI * t / (TAPS as f64 / 2.0)).cos(); // Hann over the support
            *c = sinc * if t.abs() < TAPS as f64 / 2.0 { w } else { 0.0 };
        }
    }
    let mut peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for i in 0..x.len() {
        for row in &h[1..] {
            let mut acc = 0.0f64;
            for (k, c) in row.iter().enumerate() {
                let j = i as isize + k as isize - (TAPS / 2) as isize + 1;
                if j >= 0 && (j as usize) < x.len() {
                    acc += c * f64::from(x[j as usize]);
                }
            }
            peak = peak.max(acc.abs() as f32);
        }
    }
    peak
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, fs: f64, secs: f64, a: f32) -> Vec<f32> {
        (0..(secs * fs) as usize)
            .map(|i| a * (2.0 * PI * f * i as f64 / fs).sin() as f32)
            .collect()
    }

    #[test]
    fn a_stereo_1khz_sine_at_minus_20_dbfs_reads_about_minus_20_lufs() {
        for fs in [44100.0, 48000.0, 96000.0] {
            let x = sine(1000.0, fs, 6.0, 0.1);
            let mut m = LoudnessMeter::new(fs);
            m.push(&x, &x);
            let i = m.integrated();
            assert!((i + 20.0).abs() < 0.2, "{fs}: integrated {i}");
            assert!(
                (m.momentary() + 20.0).abs() < 0.2,
                "{fs}: momentary {}",
                m.momentary()
            );
        }
    }

    #[test]
    fn silence_is_minus_infinity_and_quiet_parts_are_gated_out() {
        let mut m = LoudnessMeter::new(48000.0);
        m.push(&vec![0.0; 48000], &vec![0.0; 48000]);
        assert_eq!(m.integrated(), f64::NEG_INFINITY);
        // 4 s of music-level sine, then 4 s 40 dB quieter: the quiet half is under the relative gate
        let loud = sine(1000.0, 48000.0, 4.0, 0.1);
        let quiet = sine(1000.0, 48000.0, 4.0, 0.001);
        let mut m = LoudnessMeter::new(48000.0);
        m.push(&loud, &loud);
        m.push(&quiet, &quiet);
        assert!((m.integrated() + 20.0).abs() < 0.3, "{}", m.integrated());
    }

    #[test]
    fn low_frequencies_count_less_than_one_kilohertz() {
        let a = sine(1000.0, 48000.0, 3.0, 0.1);
        let b = sine(30.0, 48000.0, 3.0, 0.1);
        let (mut ma, mut mb) = (LoudnessMeter::new(48000.0), LoudnessMeter::new(48000.0));
        ma.push(&a, &a);
        mb.push(&b, &b);
        assert!(mb.integrated() < ma.integrated() - 3.0);
    }

    #[test]
    fn the_true_peak_finds_what_lies_between_samples() {
        // a sine at fs/4 sampled 45 degrees off its crest: samples reach only 0.7071, the real crest is 1.0
        let x: Vec<f32> = (0..400)
            .map(|i| (PI / 2.0 * i as f64 + PI / 4.0).sin() as f32)
            .collect();
        let sample_peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((sample_peak - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        let tp = true_peak(&x);
        assert!(tp > 0.97 && tp < 1.03, "true peak {tp}");
        assert_eq!(true_peak(&[]), 0.0);
    }
}
