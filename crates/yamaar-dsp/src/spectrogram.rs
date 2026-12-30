//! The Audio Editor's Spectral view: a short-time Fourier transform of one channel. Port of the JUCE
//! `Components/AudioEditor/Spectrogram.cpp` (v12): radix-2 FFT, Hann window, quarter-window hop (or wider so there are
//! at most `max_columns` columns), each column centred on `column * hop`. Read-only; never changes audio.

use std::sync::atomic::{AtomicBool, Ordering};

pub const FLOOR_DB: f32 = -120.0;

fn is_pow2(n: usize) -> bool {
    n > 0 && (n & (n - 1)) == 0
}

/// In-place radix-2 FFT of `(re, im)` pairs. Returns false (data untouched) unless the size is a power of two.
pub fn fft(a: &mut [(f32, f32)]) -> bool {
    let n = a.len();
    if !is_pow2(n) {
        return false;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        let (wl_re, wl_im) = (angle.cos(), angle.sin());
        let mut i = 0;
        while i < n {
            let (mut w_re, mut w_im) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let u = a[i + k];
                let x = a[i + k + len / 2];
                let (wr, wi) = (w_re as f32, w_im as f32);
                let v = (x.0 * wr - x.1 * wi, x.0 * wi + x.1 * wr);
                a[i + k] = (u.0 + v.0, u.1 + v.1);
                a[i + k + len / 2] = (u.0 - v.0, u.1 - v.1);
                let nr = w_re * wl_re - w_im * wl_im;
                let ni = w_re * wl_im + w_im * wl_re;
                w_re = nr;
                w_im = ni;
            }
            i += len;
        }
        len <<= 1;
    }
    true
}

/// The hop between columns: a quarter window, or more so there are at most `max_columns` columns.
pub fn choose_hop(num_frames: i64, fft_size: i32, max_columns: i32) -> i32 {
    let quarter = i64::from((fft_size / 4).max(1));
    if max_columns <= 0 || num_frames <= 0 {
        return quarter as i32;
    }
    let needed = (num_frames + i64::from(max_columns) - 1) / i64::from(max_columns);
    quarter.max(needed).min(1 << 24) as i32
}

#[derive(Clone, Debug, Default)]
pub struct Spectrogram {
    pub fft_size: i32,
    pub hop: i32,
    pub columns: i32,
    pub bins: i32,
    pub sample_rate: f64,
    /// columns x bins, level in dB (a full-scale sine is about 0 dB)
    pub db: Vec<f32>,
}

impl Spectrogram {
    pub fn at(&self, column: i32, bin: i32) -> f32 {
        self.db[column as usize * self.bins as usize + bin as usize]
    }
    pub fn bin_frequency(&self, bin: i32) -> f64 {
        if self.sample_rate > 0.0 && self.fft_size > 0 {
            f64::from(bin) * self.sample_rate / f64::from(self.fft_size)
        } else {
            0.0
        }
    }
    pub fn column_seconds(&self, column: i32) -> f64 {
        if self.sample_rate > 0.0 {
            f64::from(column) * f64::from(self.hop) / self.sample_rate
        } else {
            0.0
        }
    }
}

/// The spectrogram of `samples` (None when empty, the size is not a power of two in 64..=16384, or `cancel` turned true).
pub fn compute(
    samples: &[f32],
    sample_rate: f64,
    fft_size: i32,
    max_columns: i32,
    cancel: Option<&AtomicBool>,
) -> Option<Spectrogram> {
    let num_frames = samples.len() as i64;
    if samples.is_empty()
        || sample_rate <= 0.0
        || !(64..=16384).contains(&fft_size)
        || !is_pow2(fft_size as usize)
    {
        return None;
    }
    let hop = choose_hop(num_frames, fft_size, max_columns);
    let columns = (1 + (num_frames - 1) / i64::from(hop)) as i32;
    let bins = fft_size / 2 + 1;
    let mut s = Spectrogram {
        fft_size,
        hop,
        columns,
        bins,
        sample_rate,
        db: vec![FLOOR_DB; columns as usize * bins as usize],
    };
    let n = fft_size as usize;
    let mut window = vec![0f32; n];
    let mut window_sum = 0.0f64;
    for (i, w) in window.iter_mut().enumerate() {
        *w = (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / f64::from(fft_size)).cos())
            as f32;
        window_sum += f64::from(*w);
    }
    let scale = 2.0 / window_sum;
    let mut buf = vec![(0f32, 0f32); n];
    for c in 0..columns {
        if c & 31 == 0 && cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            return None;
        }
        let start = i64::from(c) * i64::from(hop) - i64::from(fft_size / 2);
        for (i, slot) in buf.iter_mut().enumerate() {
            let k = start + i as i64;
            let x = if k >= 0 && k < num_frames {
                samples[k as usize]
            } else {
                0.0
            };
            *slot = (x * window[i], 0.0);
        }
        fft(&mut buf);
        let out = &mut s.db[c as usize * bins as usize..(c as usize + 1) * bins as usize];
        for (b, o) in out.iter_mut().enumerate() {
            let mag = f64::from(buf[b].0.hypot(buf[b].1)) * scale;
            *o = if mag > 1.0e-6 {
                FLOOR_DB.max((20.0 * mag.log10()) as f32)
            } else {
                FLOOR_DB
            };
        }
    }
    Some(s)
}

pub const IMAGE_ROWS: usize = 192;
pub const IMAGE_MIN_HZ: f64 = 30.0;
pub const IMAGE_RANGE_DB: f32 = 96.0;

/// The Spectral view's image (`spectrogramImage` of the original editor): `rows` logarithmic frequency rows (row 0 = Nyquist,
/// the last row = 30 Hz) per column, each row the loudest bin of its band (or interpolated between two bins where bins are wider),
/// as a colour index 0..=255 over a 96 dB range. `levels[column * rows + row]`.
pub fn image_levels(s: &Spectrogram, rows: usize) -> Vec<u8> {
    let row_frequency =
        |row01: f64, nyquist: f64| IMAGE_MIN_HZ * (nyquist / IMAGE_MIN_HZ).powf(1.0 - row01);
    let nyquist = s.sample_rate * 0.5;
    let bin_hz = s.sample_rate / f64::from(s.fft_size);
    let bins = s.bins;
    let (mut lo, mut hi, mut frac) = (vec![0i32; rows], vec![0i32; rows], vec![0f32; rows]);
    for r in 0..rows {
        let f_top = row_frequency(r as f64 / rows as f64, nyquist);
        let f_bottom = row_frequency((r + 1) as f64 / rows as f64, nyquist);
        let (b_top, b_bottom) = (f_top / bin_hz, f_bottom / bin_hz);
        lo[r] = (b_bottom.floor() as i32).clamp(0, bins - 1);
        hi[r] = (b_top.floor() as i32).clamp(0, bins - 1);
        frac[r] = (b_bottom - b_bottom.floor()) as f32;
    }
    let mut out = vec![0u8; s.columns.max(1) as usize * rows];
    for c in 0..s.columns {
        for r in 0..rows {
            let (a, b) = (lo[r], hi[r]);
            let db = if b > a + 1 {
                let mut db = s.at(c, a + 1);
                for k in a + 2..=b {
                    db = db.max(s.at(c, k));
                }
                db
            } else {
                s.at(c, a) + (s.at(c, (bins - 1).min(a + 1)) - s.at(c, a)) * frac[r]
            };
            let t = ((db + IMAGE_RANGE_DB) / IMAGE_RANGE_DB).clamp(0.0, 1.0);
            out[c as usize * rows + r] = (t * 255.0 + 0.5).floor() as u8;
        }
    }
    out
}
