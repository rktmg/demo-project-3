//! Live spectrum of an effect's output (the EQ's display): a 1024-point Hann-windowed FFT of the mono mix, every time 1024
//! frames have come in, folded into [`SPECTRUM_BANDS`] log-spaced bands between 20 Hz and 20 kHz. Each band is the
//! loudest bin inside it, as 0..1 over -90..0 dBFS. Read-only: it never changes audio. `push` does not allocate.

use crate::spectrogram::fft;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const SPECTRUM_BANDS: usize = 48;
const N: usize = 1024;
const FLOOR_DB: f32 = -90.0;
const F_LO: f64 = 20.0;
const F_HI: f64 = 20_000.0;

/// Frames by which one tap's analyses fall after those of the tap made before it (odd and near 0.618 of [`N`], so that
/// any number of taps spread over the whole window).
const STAGGER: usize = 633;
static MADE: AtomicUsize = AtomicUsize::new(0);

pub struct SpectrumTap {
    fs: f64,
    buf: Vec<f32>,
    fill: usize,
    /// Where `fill` starts. Taps that all began together would all run their FFT in the same audio callback, every
    /// 1024 frames; each one therefore starts its first window at a different place.
    phase: usize,
    /// Real frames taken in since the last reset (counted up to [`N`]): nothing is shown before a full window of them.
    seen: usize,
    window: Vec<f32>,
    work: Vec<(f32, f32)>,
    /// (first bin, last bin) of every band.
    edges: [(usize, usize); SPECTRUM_BANDS],
    bands: [f32; SPECTRUM_BANDS],
    gain: f32,
}

impl SpectrumTap {
    pub fn new(fs: f64) -> SpectrumTap {
        let window: Vec<f32> = (0..N)
            .map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N as f64).cos()) as f32)
            .collect();
        let sum: f32 = window.iter().sum();
        let mut t = SpectrumTap {
            fs,
            buf: vec![0.0; N],
            fill: 0,
            phase: MADE.fetch_add(1, Ordering::Relaxed).wrapping_mul(STAGGER) % N,
            seen: 0,
            window,
            work: vec![(0.0, 0.0); N],
            edges: [(0, 0); SPECTRUM_BANDS],
            bands: [0.0; SPECTRUM_BANDS],
            gain: 2.0 / sum, // a full-scale sine reads 1.0 (0 dBFS)
        };
        t.set_rate(fs);
        t
    }

    pub fn set_rate(&mut self, fs: f64) {
        self.fs = fs.max(8000.0);
        let nyq_bin = N / 2 - 1;
        let bin_of = |f: f64| ((f / self.fs * N as f64).round() as usize).min(nyq_bin);
        for (b, e) in self.edges.iter_mut().enumerate() {
            let f0 = F_LO * (F_HI / F_LO).powf(b as f64 / SPECTRUM_BANDS as f64);
            let f1 = F_LO * (F_HI / F_LO).powf((b + 1) as f64 / SPECTRUM_BANDS as f64);
            let (lo, hi) = (bin_of(f0), bin_of(f1));
            *e = (lo, hi.max(lo));
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        // (the frames before `phase` count as silence)
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.fill = self.phase;
        self.seen = 0;
        self.bands = [0.0; SPECTRUM_BANDS];
    }

    /// Takes over what `other` has collected and shows (both for the same rate). No allocation.
    pub fn copy_from(&mut self, other: &SpectrumTap) {
        self.buf.copy_from_slice(&other.buf);
        self.fill = other.fill;
        self.phase = other.phase;
        self.seen = other.seen;
        self.bands = other.bands;
    }

    /// The latest bands (0..1), from the last full analysis.
    pub fn bands(&self) -> &[f32; SPECTRUM_BANDS] {
        &self.bands
    }

    pub fn push(&mut self, l: &[f32], r: &[f32]) {
        for (a, b) in l.iter().zip(r) {
            self.buf[self.fill] = 0.5 * (a + b);
            self.fill += 1;
            self.seen = (self.seen + 1).min(N);
            if self.fill == N {
                if self.seen == N {
                    self.analyse();
                }
                self.fill = 0;
            }
        }
    }

    fn analyse(&mut self) {
        for i in 0..N {
            self.work[i] = (self.buf[i] * self.window[i], 0.0);
        }
        if !fft(&mut self.work) {
            return;
        }
        for (b, &(lo, hi)) in self.edges.iter().enumerate() {
            let mut m = 0.0f32;
            for k in lo..=hi {
                let (re, im) = self.work[k];
                m = m.max((re * re + im * im).sqrt() * self.gain);
            }
            let db = if m > 1e-9 { 20.0 * m.log10() } else { FLOOR_DB };
            self.bands[b] = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, fs: f64, n: usize, a: f32) -> Vec<f32> {
        (0..n)
            .map(|i| a * (2.0 * std::f64::consts::PI * f * i as f64 / fs).sin() as f32)
            .collect()
    }

    fn peak_band(t: &SpectrumTap) -> usize {
        let b = t.bands();
        (0..SPECTRUM_BANDS)
            .max_by(|&x, &y| b[x].total_cmp(&b[y]))
            .unwrap()
    }

    /// Taps made one after another analyse in different blocks, so that their cost does not land in one callback.
    #[test]
    fn taps_made_together_analyse_at_different_times() {
        let taps: Vec<SpectrumTap> = (0..8).map(|_| SpectrumTap::new(48000.0)).collect();
        for (i, a) in taps.iter().enumerate() {
            for b in &taps[i + 1..] {
                let apart = a.phase.abs_diff(b.phase);
                assert!(apart.min(N - apart) >= 32, "{} {}", a.phase, b.phase);
            }
        }
    }

    #[test]
    fn a_tone_lights_the_band_that_holds_its_frequency() {
        for f in [100.0, 1000.0, 8000.0] {
            let mut t = SpectrumTap::new(48000.0);
            let x = sine(f, 48000.0, 4096, 0.5);
            t.push(&x, &x);
            let b = peak_band(&t);
            let f0 = F_LO * (F_HI / F_LO).powf(b as f64 / SPECTRUM_BANDS as f64);
            let f1 = F_LO * (F_HI / F_LO).powf((b + 1) as f64 / SPECTRUM_BANDS as f64);
            // bins are 47 Hz wide, so allow one band of slack
            assert!(
                f >= f0 * 0.8 && f <= f1 * 1.25,
                "{f} Hz in band {b} ({f0}..{f1})"
            );
            assert!(t.bands()[b] > 0.8, "a 0.5 sine is loud: {}", t.bands()[b]);
        }
    }

    #[test]
    fn silence_reads_zero_and_full_scale_reads_about_one() {
        let mut t = SpectrumTap::new(48000.0);
        t.push(&vec![0.0; 2048], &vec![0.0; 2048]);
        assert!(t.bands().iter().all(|v| *v == 0.0));
        let x = sine(2000.0, 48000.0, 2048, 1.0);
        t.push(&x, &x);
        let top = t.bands().iter().cloned().fold(0.0, f32::max);
        assert!(top > 0.95 && top <= 1.0, "{top}");
    }

    #[test]
    fn nothing_is_published_before_a_full_window() {
        let mut t = SpectrumTap::new(48000.0);
        let x = sine(1000.0, 48000.0, 1000, 0.5);
        t.push(&x, &x);
        assert!(t.bands().iter().all(|v| *v == 0.0));
    }
}
