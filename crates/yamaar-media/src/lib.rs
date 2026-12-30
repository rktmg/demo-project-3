//! yamaar-media — audio containers written from the public file-format specifications (no codec libraries):
//! WAV (RIFF) read/write for 16/24/32-bit PCM and 32-bit float (plus a streaming writer for recording); AIFF read/write for 16/24/32-bit PCM.
//! FLAC (`flac_read`), Ogg Vorbis I (`vorbis`), MP3 Layer III (`mp3`) and AAC-LC (`aac`: ADTS and M4A), ALAC (`alac`: M4A and CAF) are decoded in pure
//! Rust (checked against ffmpeg output). AU and CAF (linear PCM, mu-law, A-law) are read too. ALAC and other compressed CAF codecs are NOT decoded (see docs/KNOWN_LIMITATIONS.md).
//! Standard library only.

pub mod aac;
mod aac_tables;
pub mod aiff;
pub mod alac;
pub mod au;
pub mod caf;
pub mod flac;
pub mod flac_read;
pub mod mp3;
mod mp3_tables;
pub mod pcm_file;
pub mod peaks;
pub mod vorbis;
pub mod wav;
pub mod wav_file;
pub mod wav_stream;

use yamaar_core::{YamAarError, YamAarResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
}

impl SampleFormat {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            SampleFormat::Pcm16 => 2,
            SampleFormat::Pcm24 => 3,
            SampleFormat::Pcm32 | SampleFormat::Float32 => 4,
        }
    }
    fn full_scale(self) -> f64 {
        match self {
            SampleFormat::Pcm16 => 32767.0,
            SampleFormat::Pcm24 => 8388607.0,
            _ => 2147483647.0,
        }
    }
}

/// Planar audio: `channels[c][frame]`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, channels: usize, frames: usize) -> AudioBuffer {
        AudioBuffer {
            sample_rate,
            channels: vec![vec![0.0; frames]; channels],
        }
    }
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, |c| c.len())
    }
    pub fn validate(&self) -> YamAarResult<()> {
        if self.channels.is_empty() || self.channels.len() > 8 {
            return Err(YamAarError::Invalid("channel count must be 1..8".into()));
        }
        if self.channels.iter().any(|c| c.len() != self.frames()) {
            return Err(YamAarError::Invalid(
                "channels have different lengths".into(),
            ));
        }
        if self.sample_rate == 0 {
            return Err(YamAarError::Invalid("sample rate is zero".into()));
        }
        Ok(())
    }
}

/// Small deterministic generator (xorshift32) for dither; the same seed always gives the same file.
#[derive(Clone, Debug)]
pub struct DitherRng(u32);

impl DitherRng {
    pub fn new(seed: u32) -> Self {
        DitherRng(if seed == 0 { 0x9E3779B9 } else { seed })
    }
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
}

/// Convert one sample to a fixed-point integer: scale by full scale, optional triangular dither (±1 LSB),
/// round to nearest, clamp symmetrically. Non-finite input becomes 0.
pub fn quantize(x: f32, fmt: SampleFormat, dither: Option<&mut DitherRng>) -> i32 {
    let full = fmt.full_scale();
    let mut v = if x.is_finite() { x as f64 * full } else { 0.0 };
    if let Some(r) = dither {
        v += (r.next() as f64 + r.next() as f64) / 4294967296.0 - 1.0;
    }
    (v + 0.5).floor().clamp(-full, full) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantize_scale_round_clamp() {
        assert_eq!(quantize(1.0, SampleFormat::Pcm16, None), 32767);
        assert_eq!(quantize(-1.0, SampleFormat::Pcm16, None), -32767);
        assert_eq!(quantize(2.0, SampleFormat::Pcm16, None), 32767);
        assert_eq!(quantize(0.5, SampleFormat::Pcm24, None), 4194304); // 4194303.5 rounds up
        assert_eq!(quantize(f32::NAN, SampleFormat::Pcm32, None), 0);
        assert_eq!(quantize(1.0, SampleFormat::Pcm32, None), 2147483647);
    }

    #[test]
    fn dither_is_deterministic_and_small() {
        let mut a = DitherRng::new(7);
        let mut b = DitherRng::new(7);
        for _ in 0..1000 {
            let x = quantize(0.25, SampleFormat::Pcm16, Some(&mut a));
            assert_eq!(x, quantize(0.25, SampleFormat::Pcm16, Some(&mut b)));
            assert!((x - 8192).abs() <= 2);
        }
        let mean: f64 = {
            let mut r = DitherRng::new(1);
            (0..100000)
                .map(|_| quantize(0.0, SampleFormat::Pcm16, Some(&mut r)) as f64)
                .sum::<f64>()
                / 100000.0
        };
        assert!(mean.abs() < 0.02, "dither is unbiased, mean {mean}");
    }
}
