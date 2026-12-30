//! Sun / NeXT `.au` (`.snd`) reader **and writer**: 8-bit mu-law and A-law, 8 / 16 / 24 / 32-bit linear PCM and
//! 32 / 64-bit float, all big-endian as the format defines.
//! Written from the file-format description; checked against ffmpeg (`tests/au_caf.rs`).
use crate::{quantize, AudioBuffer, DitherRng, SampleFormat, YamAarError, YamAarResult};

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("AU: {m}"))
}

/// ITU-T G.711 mu-law expansion to a 16-bit linear value.
pub(crate) fn ulaw(b: u8) -> i16 {
    let u = !b;
    let t = (((u & 0x0F) as i32) << 3) + 0x84;
    let t = t << ((u & 0x70) >> 4);
    (if u & 0x80 != 0 { 0x84 - t } else { t - 0x84 }) as i16
}

/// ITU-T G.711 A-law expansion to a 16-bit linear value.
pub(crate) fn alaw(b: u8) -> i16 {
    let a = b ^ 0x55;
    let mut t = ((a & 0x0F) as i32) << 4;
    let seg = (a & 0x70) >> 4;
    match seg {
        0 => t += 8,
        1 => t += 0x108,
        _ => {
            t += 0x108;
            t <<= seg - 1;
        }
    }
    (if a & 0x80 != 0 { t } else { -t }) as i16
}

pub(crate) fn deinterleave(samples: Vec<f32>, ch: usize) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::with_capacity(samples.len() / ch.max(1)); ch];
    for frame in samples.chunks_exact(ch) {
        for (c, v) in frame.iter().enumerate() {
            out[c].push(*v);
        }
    }
    out
}

// ─── writer ───────────────────────────────────────────────────────────────────

/// Write `buf` to a `.au` file (big-endian).
/// Supported: `Pcm16`, `Pcm24`, `Pcm32` (integer), `Float32`.
/// Dithering is applied for `Pcm16` when `dither` is `Some(seed)`.
pub fn write(buf: &AudioBuffer, fmt: SampleFormat, dither: Option<u32>) -> YamAarResult<Vec<u8>> {
    buf.validate()?;
    let (ch, frames, bps) = (buf.channels.len(), buf.frames(), fmt.bytes_per_sample());
    // AU encoding codes: 3=PCM16, 4=PCM24, 5=PCM32, 6=float32
    let encoding: u32 = match fmt {
        SampleFormat::Pcm16 => 3,
        SampleFormat::Pcm24 => 4,
        SampleFormat::Pcm32 => 5,
        SampleFormat::Float32 => 6,
    };
    let data_size = (frames * ch * bps) as u32; // u32::MAX = unknown, but we know it
    const HEADER_SIZE: u32 = 24;
    let mut rng = if fmt == SampleFormat::Pcm16 {
        dither.map(DitherRng::new)
    } else {
        None
    };

    let mut out = Vec::with_capacity(HEADER_SIZE as usize + data_size as usize);
    out.extend_from_slice(b".snd"); // magic
    out.extend_from_slice(&HEADER_SIZE.to_be_bytes()); // data offset
    out.extend_from_slice(&data_size.to_be_bytes()); // data size
    out.extend_from_slice(&encoding.to_be_bytes()); // encoding
    out.extend_from_slice(&buf.sample_rate.to_be_bytes()); // sample rate
    out.extend_from_slice(&(ch as u32).to_be_bytes()); // channels

    for i in 0..frames {
        for c in &buf.channels {
            match fmt {
                SampleFormat::Float32 => {
                    out.extend_from_slice(&c[i].to_be_bytes());
                }
                _ => {
                    let q = quantize(c[i], fmt, rng.as_mut());
                    out.extend_from_slice(&q.to_be_bytes()[4 - bps..]);
                }
            }
        }
    }
    Ok(out)
}

// ─── reader ───────────────────────────────────────────────────────────────────

pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    if bytes.len() < 24 || &bytes[..4] != b".snd" {
        return Err(bad("not an .au file"));
    }
    let be = |o: usize| u32::from_be_bytes(bytes[o..o + 4].try_into().unwrap_or([0; 4]));
    let offset = be(4) as usize;
    let size = be(8);
    let enc = be(12);
    let rate = be(16);
    let ch = be(20) as usize;
    if offset < 24 || offset > bytes.len() {
        return Err(bad("bad data offset"));
    }
    if ch == 0 || ch > 64 || rate == 0 {
        return Err(bad("bad channel count or sample rate"));
    }
    let end = if size == u32::MAX {
        bytes.len()
    } else {
        (offset + size as usize).min(bytes.len())
    };
    let data = &bytes[offset..end];
    let samples: Vec<f32> = match enc {
        1 => data.iter().map(|&b| f32::from(ulaw(b)) / 32768.0).collect(),
        27 => data.iter().map(|&b| f32::from(alaw(b)) / 32768.0).collect(),
        2 => data.iter().map(|&b| f32::from(b as i8) / 128.0).collect(),
        3 => data
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from(i16::from_be_bytes(*b)) / 32768.0)
            .collect(),
        4 => data
            .as_chunks()
            .0
            .iter()
            .map(|&[a, b, c]| (i32::from_be_bytes([a, b, c, 0]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        5 => data
            .as_chunks()
            .0
            .iter()
            .map(|b| i32::from_be_bytes(*b) as f64 as f32 / 2_147_483_648.0)
            .collect(),
        6 => data
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from_be_bytes(*b))
            .collect(),
        7 => data
            .as_chunks()
            .0
            .iter()
            .map(|b| f64::from_be_bytes(*b) as f32)
            .collect(),
        other => return Err(bad(&format!("encoding {other} is not decoded"))),
    };
    Ok(AudioBuffer {
        sample_rate: rate,
        channels: deinterleave(samples, ch),
    })
}
