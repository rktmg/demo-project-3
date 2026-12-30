//! Sample-rate conversion, written from the documented behaviour (not translated code):
//! * [`resample_cubic`] — Catmull-Rom cubic interpolation, no anti-alias filter (playback quality).
//! * [`resample_playback`] — the cubic when the rate goes up or stays, the HQ low-pass when it goes down (a clip played faster),
//!   so content above the new Nyquist is removed instead of folding back as aliasing.
//! * [`resample_hq`] — Kaiser-windowed sinc low-pass (24 zero crossings, beta 9, cut-off at the lower Nyquist), for export.
//!
//! Both repeat the first/last input sample beyond the ends. Output length is `round(n * dst / src)`.
//! These run off the audio thread (they allocate). Status: IMPLEMENTED + unit tested; NOT compared with reference renders.

const TABLE_RES: usize = 256;
const ZERO_CROSSINGS: f64 = 24.0;
const KAISER_BETA: f64 = 9.0;

pub fn resampled_length(n: usize, src: f64, dst: f64) -> usize {
    if src <= 0.0 || dst <= 0.0 {
        return n;
    }
    ((n as f64) * dst / src).round() as usize
}

fn same_rate(src: f64, dst: f64) -> bool {
    (src - dst).abs() < 0.5
}

#[inline]
fn at(x: &[f32], i: i64) -> f32 {
    x[i.clamp(0, x.len() as i64 - 1) as usize]
}

pub fn resample_cubic(input: &[f32], src: f64, dst: f64) -> Vec<f32> {
    if input.is_empty() || same_rate(src, dst) {
        return input.to_vec();
    }
    let out_n = resampled_length(input.len(), src, dst);
    let step = src / dst;
    (0..out_n)
        .map(|i| {
            let pos = i as f64 * step;
            let i1 = pos.floor() as i64;
            let t = (pos - i1 as f64) as f32;
            let (y0, y1, y2, y3) = (
                at(input, i1 - 1),
                at(input, i1),
                at(input, i1 + 1),
                at(input, i1 + 2),
            );
            let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
            let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c = -0.5 * y0 + 0.5 * y2;
            ((a * t + b) * t + c) * t + y1
        })
        .collect()
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0f64, 1.0f64);
    let q = x * x * 0.25;
    for k in 1..60 {
        term *= q / ((k * k) as f64);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Reusable HQ kernel for one (src,dst) pair.
pub struct HqResampler {
    step: f64,
    half_width: f64,
    table: Vec<f64>,
}

impl HqResampler {
    pub fn new(src: f64, dst: f64) -> HqResampler {
        let scale = (dst / src).min(1.0);
        let half_width = ZERO_CROSSINGS / scale;
        let size = (half_width * TABLE_RES as f64).ceil() as usize + 2;
        let i0b = bessel_i0(KAISER_BETA);
        let table = (0..size)
            .map(|i| {
                let d = i as f64 / TABLE_RES as f64;
                let x = d * scale;
                let sinc = if x < 1e-12 {
                    1.0
                } else {
                    (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
                };
                let r = d / half_width;
                let win = if r >= 1.0 {
                    0.0
                } else {
                    bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / i0b
                };
                scale * sinc * win
            })
            .collect();
        HqResampler {
            step: src / dst,
            half_width,
            table,
        }
    }

    pub fn process(&self, input: &[f32]) -> Vec<f32> {
        let n = input.len();
        if n == 0 {
            return Vec::new();
        }
        let out_n = resampled_length(n, self.step, 1.0);
        let mut out = Vec::with_capacity(out_n);
        for i in 0..out_n {
            let pos = i as f64 * self.step;
            let first = (pos - self.half_width).ceil() as i64;
            let last = (pos + self.half_width).floor() as i64;
            let (mut acc, mut norm) = (0.0f64, 0.0f64);
            for k in first..=last {
                let f = (k as f64 - pos).abs() * TABLE_RES as f64;
                let idx = f as usize;
                if idx + 1 >= self.table.len() {
                    continue;
                }
                let w =
                    self.table[idx] + (self.table[idx + 1] - self.table[idx]) * (f - idx as f64);
                acc += w * at(input, k) as f64;
                norm += w;
            }
            out.push(if norm.abs() > 1e-12 {
                (acc / norm) as f32
            } else {
                0.0
            });
        }
        out
    }
}

pub fn resample_hq(input: &[f32], src: f64, dst: f64) -> Vec<f32> {
    if input.is_empty() || same_rate(src, dst) {
        return input.to_vec();
    }
    HqResampler::new(src, dst).process(input)
}

/// Fade curve 0..1 -> gain 0..1. `curve` in -1..1: 0 linear, >0 slow start, <0 fast start.
/// Sample-rate conversion for playback and pitch: anti-aliased whenever the output rate is lower than the input rate.
/// NOT used for the clip pitch path on purpose: the original plays pitched clips with the plain cubic and the reference
/// comparison (`warp_reference.rs`) pins that sound. Use this where a cleaner result matters more than parity.
pub fn resample_playback(input: &[f32], src: f64, dst: f64) -> Vec<f32> {
    if src > dst + 0.5 {
        resample_hq(input, src, dst)
    } else {
        resample_cubic(input, src, dst)
    }
}

pub fn fade_shape(x: f64, curve: f64) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = if curve.is_finite() {
        curve.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let k = 1.0 + 3.0 * c.abs();
    let g = if c >= 0.0 {
        x.powf(k)
    } else {
        1.0 - (1.0 - x).powf(k)
    };
    g.clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sine(f: f64, fs: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / fs).sin() as f32)
            .collect()
    }
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
    #[test]
    fn length_rule() {
        assert_eq!(resampled_length(44100, 44100.0, 48000.0), 48000);
        assert_eq!(resampled_length(10, 0.0, 48000.0), 10);
    }
    #[test]
    fn same_rate_is_identity() {
        let x = sine(440.0, 48000.0, 100);
        assert_eq!(resample_cubic(&x, 48000.0, 48000.0), x);
        assert_eq!(resample_hq(&x, 48000.0, 48000.2), x);
    }
    #[test]
    fn cubic_preserves_sine_frequency_and_level() {
        let x = sine(1000.0, 44100.0, 44100);
        let y = resample_cubic(&x, 44100.0, 48000.0);
        assert_eq!(y.len(), 48000);
        let want = sine(1000.0, 48000.0, 48000);
        let err: f64 = y
            .iter()
            .zip(&want)
            .skip(10)
            .take(47000)
            .map(|(a, b)| ((a - b) as f64).abs())
            .fold(0.0, f64::max);
        assert!(err < 2e-3, "max err {err}");
    }
    #[test]
    fn hq_is_more_accurate_than_cubic() {
        let x = sine(5000.0, 44100.0, 20000);
        let want = sine(5000.0, 48000.0, resampled_length(20000, 44100.0, 48000.0));
        let e = |y: &[f32]| {
            y.iter()
                .zip(&want)
                .skip(2000)
                .take(15000)
                .map(|(a, b)| ((a - b) as f64).abs())
                .fold(0.0, f64::max)
        };
        let (c, h) = (
            e(&resample_cubic(&x, 44100.0, 48000.0)),
            e(&resample_hq(&x, 44100.0, 48000.0)),
        );
        assert!(h < c, "hq {h} cubic {c}");
        assert!(h < 1e-3, "hq {h}");
    }
    #[test]
    fn hq_downsample_rejects_alias() {
        // 30 kHz tone at 96 kHz is above the 22.05 kHz target Nyquist: must be strongly attenuated.
        let x = sine(30000.0, 96000.0, 20000);
        let y = resample_hq(&x, 96000.0, 44100.0);
        assert!(rms(&y[1000..y.len() - 1000]) < 1e-2 * rms(&x));
        // in-band tone survives
        let z = resample_hq(&sine(1000.0, 96000.0, 20000), 96000.0, 44100.0);
        assert!((rms(&z[1000..z.len() - 1000]) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01);
    }
    #[test]
    fn dc_is_preserved_including_edges() {
        let y = resample_hq(&vec![0.5f32; 500], 44100.0, 96000.0);
        assert!(y.iter().all(|v| (v - 0.5).abs() < 1e-5));
    }
    #[test]
    fn fade_shape_endpoints_and_monotonic() {
        for &c in &[-1.0, -0.4, 0.0, 0.7, 1.0] {
            assert_eq!(fade_shape(0.0, c), 0.0);
            assert_eq!(fade_shape(1.0, c), 1.0);
            let mut prev = 0.0;
            for i in 0..=100 {
                let g = fade_shape(i as f64 / 100.0, c);
                assert!(g >= prev);
                prev = g;
            }
        }
        assert_eq!(fade_shape(0.5, 0.0), 0.5);
        assert!(fade_shape(0.5, 1.0) < 0.1 && fade_shape(0.5, -1.0) > 0.9);
        assert_eq!(fade_shape(f64::NAN, 0.0), 0.0);
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;

    fn tone(freq: f64, rate: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * std::f64::consts::PI * freq * i as f64 / rate).sin() as f32)
            .collect()
    }
    /// Amplitude of `freq` in `x` (single-bin DFT).
    fn level(x: &[f32], freq: f64, rate: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * freq * i as f64 / rate;
            re += *v as f64 * ph.cos();
            im += *v as f64 * ph.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    #[test]
    fn playing_faster_does_not_fold_high_content_back_as_aliasing() {
        // 30 kHz at a 96 kHz rate, played at 48 kHz: above the new Nyquist (24 kHz); it would fold to 18 kHz
        let x = tone(30000.0, 96000.0, 96000);
        let cubic = resample_cubic(&x, 96000.0, 48000.0);
        let play = resample_playback(&x, 96000.0, 48000.0);
        let (c, p) = (
            level(&cubic[2000..40000], 18000.0, 48000.0),
            level(&play[2000..40000], 18000.0, 48000.0),
        );
        assert!(c > 0.1, "the plain cubic aliases ({c})");
        assert!(p < 0.01, "the playback resampler removes it ({p})");
        // a tone that survives keeps its level
        let y = tone(1000.0, 96000.0, 96000);
        let q = resample_playback(&y, 96000.0, 48000.0);
        assert!((level(&q[2000..40000], 1000.0, 48000.0) - 1.0).abs() < 0.02);
    }

    #[test]
    fn going_up_or_staying_uses_the_cubic_unchanged() {
        let x = tone(1000.0, 44100.0, 4410);
        assert_eq!(
            resample_playback(&x, 44100.0, 48000.0),
            resample_cubic(&x, 44100.0, 48000.0)
        );
        assert_eq!(resample_playback(&x, 48000.0, 48000.0), x);
    }
}
