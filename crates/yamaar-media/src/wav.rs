//! RIFF/WAVE reader and writer.
use crate::{quantize, AudioBuffer, DitherRng, SampleFormat};
use yamaar_core::{YamAarError, YamAarResult};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// Largest data chunk a RIFF/WAVE file can hold.
pub const MAX_DATA_BYTES: u64 = u32::MAX as u64 - 36;

pub fn write(buf: &AudioBuffer, fmt: SampleFormat, dither: Option<u32>) -> YamAarResult<Vec<u8>> {
    buf.validate()?;
    let ch = buf.channels.len();
    let frames = buf.frames();
    let bps = fmt.bytes_per_sample();
    let data_bytes = (frames * ch * bps) as u64;
    if data_bytes > MAX_DATA_BYTES {
        return Err(YamAarError::Unsupported(
            "WAV data would exceed 4 GB".into(),
        ));
    }
    let dither = if fmt == SampleFormat::Pcm16 {
        dither
    } else {
        None
    };
    let mut rng = dither.map(DitherRng::new);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    let tag = if fmt == SampleFormat::Float32 {
        WAVE_FORMAT_FLOAT
    } else {
        WAVE_FORMAT_PCM
    };
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&(ch as u16).to_le_bytes());
    out.extend_from_slice(&buf.sample_rate.to_le_bytes());
    out.extend_from_slice(&(buf.sample_rate * (ch * bps) as u32).to_le_bytes());
    out.extend_from_slice(&((ch * bps) as u16).to_le_bytes());
    out.extend_from_slice(&((bps * 8) as u16).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for i in 0..frames {
        for c in &buf.channels {
            let x = c[i];
            match fmt {
                SampleFormat::Float32 => out.extend_from_slice(&x.to_le_bytes()),
                _ => {
                    let q = quantize(x, fmt, rng.as_mut());
                    out.extend_from_slice(&q.to_le_bytes()[..bps]);
                }
            }
        }
    }
    Ok(out)
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Decode a WAV file (PCM 8/16/24/32-bit, IEEE float 32/64, plain or WAVE_FORMAT_EXTENSIBLE). Unknown chunks are skipped.
pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let bad = |m: &str| YamAarError::Invalid(format!("WAV: {m}"));
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad("not a RIFF/WAVE file"));
    }
    let (mut fmt_tag, mut channels, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
    let mut have_fmt = false;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32le(bytes, pos + 4) as usize;
        let body = pos + 8;
        let end = body
            .checked_add(size)
            .ok_or_else(|| bad("chunk size overflow"))?;
        let avail_end = end.min(bytes.len());
        if id == b"fmt " {
            if avail_end - body < 16 {
                return Err(bad("fmt chunk too short"));
            }
            fmt_tag = u16le(bytes, body);
            channels = u16le(bytes, body + 2) as usize;
            rate = u32le(bytes, body + 4);
            bits = u16le(bytes, body + 14);
            if fmt_tag == WAVE_FORMAT_EXTENSIBLE {
                if avail_end - body < 26 {
                    return Err(bad("extensible fmt chunk too short"));
                }
                fmt_tag = u16le(bytes, body + 24); // first two bytes of the sub-format GUID
            }
            have_fmt = true;
        } else if id == b"data" {
            data = Some(&bytes[body..avail_end]); // a truncated data chunk is read as far as it goes
        }
        if end > bytes.len() {
            break;
        }
        pos = end + (size & 1);
    }
    if !have_fmt {
        return Err(bad("no fmt chunk"));
    }
    let data = data.ok_or_else(|| bad("no data chunk"))?;
    if channels == 0 || channels > 8 || rate == 0 {
        return Err(bad("unsupported channel count or sample rate"));
    }
    let bytes_per = (bits as usize).div_ceil(8);
    if !matches!(
        (fmt_tag, bits),
        (WAVE_FORMAT_PCM, 8)
            | (WAVE_FORMAT_PCM, 16)
            | (WAVE_FORMAT_PCM, 24)
            | (WAVE_FORMAT_PCM, 32)
            | (WAVE_FORMAT_FLOAT, 32)
            | (WAVE_FORMAT_FLOAT, 64)
    ) {
        return Err(YamAarError::Unsupported(format!(
            "WAV format tag {fmt_tag} with {bits} bits"
        )));
    }
    let frames = data.len() / (bytes_per * channels);
    let mut out = AudioBuffer::new(rate, channels, frames);
    for f in 0..frames {
        for c in 0..channels {
            let o = (f * channels + c) * bytes_per;
            let s = &data[o..o + bytes_per];
            out.channels[c][f] = match (fmt_tag, bits) {
                (WAVE_FORMAT_PCM, 8) => (s[0] as f32 - 128.0) / 128.0,
                (WAVE_FORMAT_PCM, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                (WAVE_FORMAT_PCM, 24) => {
                    (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8388608.0
                }
                (WAVE_FORMAT_PCM, _) => {
                    i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2147483648.0
                }
                (_, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                _ => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
            };
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize, ch: usize) -> AudioBuffer {
        let mut b = AudioBuffer::new(44100, ch, frames);
        for c in 0..ch {
            for i in 0..frames {
                b.channels[c][i] =
                    ((i as f32 / frames as f32) * 2.0 - 1.0) * (0.9 - 0.1 * c as f32);
            }
        }
        b
    }

    #[test]
    fn header_layout_is_canonical() {
        let w = write(&ramp(10, 2), SampleFormat::Pcm16, None).unwrap();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32le(&w, 4) as usize, w.len() - 8);
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32le(&w, 16), 16);
        assert_eq!(u16le(&w, 20), 1);
        assert_eq!(u16le(&w, 22), 2);
        assert_eq!(u32le(&w, 24), 44100);
        assert_eq!(u32le(&w, 28), 44100 * 4);
        assert_eq!(u16le(&w, 32), 4);
        assert_eq!(u16le(&w, 34), 16);
        assert_eq!(&w[36..40], b"data");
        assert_eq!(u32le(&w, 40), 40);
        assert_eq!(w.len(), 44 + 40);
    }

    #[test]
    fn float_roundtrip_is_bit_exact() {
        let b = ramp(1000, 2);
        let r = read(&write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
        assert_eq!(r, b);
    }

    /// Writers scale by 2^(n-1)-1 (as the documented original does) while readers divide by 2^(n-1): the round trip is within 1.6 LSB.
    #[test]
    fn pcm_roundtrip_within_two_lsb() {
        for (fmt, lsb) in [
            (SampleFormat::Pcm16, 1.0 / 32768.0),
            (SampleFormat::Pcm24, 1.0 / 8388608.0),
            (SampleFormat::Pcm32, 1.0 / 2147483648.0),
        ] {
            let b = ramp(2000, 2);
            let r = read(&write(&b, fmt, None).unwrap()).unwrap();
            assert_eq!(r.sample_rate, 44100);
            for c in 0..2 {
                let err = b.channels[c]
                    .iter()
                    .zip(&r.channels[c])
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                // 32-bit is limited by f32 precision of the source rather than the format
                assert!((err as f64) <= lsb * 1.6 + 1.5e-7, "{fmt:?}: err {err}");
            }
        }
    }

    #[test]
    fn mono_and_many_channels() {
        for ch in [1, 3, 6] {
            let b = ramp(50, ch);
            assert_eq!(
                read(&write(&b, SampleFormat::Float32, None).unwrap())
                    .unwrap()
                    .channels
                    .len(),
                ch
            );
        }
    }

    #[test]
    fn dither_only_for_16_bit_and_deterministic() {
        let b = ramp(500, 1);
        let a = write(&b, SampleFormat::Pcm16, Some(5)).unwrap();
        let c = write(&b, SampleFormat::Pcm16, Some(5)).unwrap();
        let plain = write(&b, SampleFormat::Pcm16, None).unwrap();
        assert_eq!(a, c);
        assert_ne!(a, plain);
        assert_eq!(
            write(&b, SampleFormat::Pcm24, Some(5)).unwrap(),
            write(&b, SampleFormat::Pcm24, None).unwrap()
        );
    }

    #[test]
    fn reads_foreign_layouts() {
        // extra chunk before data, odd-sized chunk padding, 8-bit unsigned
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF\0\0\0\0WAVE");
        w.extend_from_slice(b"LIST\x03\0\0\0abc\0");
        w.extend_from_slice(b"fmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0");
        w.extend_from_slice(b"data\x03\0\0\0\x80\xff\x00\0");
        let r = read(&w).unwrap();
        assert_eq!(r.sample_rate, 8000);
        assert_eq!(r.channels[0], vec![0.0, 127.0 / 128.0, -1.0]);
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        for bad in [
            &b""[..],
            b"RIFF",
            b"RIFF\0\0\0\0WAVE",
            b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0",
            b"hello world, not a wave file",
        ] {
            assert!(read(bad).is_err());
        }
        // every truncation of a valid file is handled
        let w = write(&ramp(20, 2), SampleFormat::Pcm24, None).unwrap();
        for n in 0..w.len() {
            let _ = read(&w[..n]);
        }
    }

    #[test]
    fn invalid_buffers_are_rejected() {
        assert!(write(
            &AudioBuffer {
                sample_rate: 44100,
                channels: vec![]
            },
            SampleFormat::Pcm16,
            None
        )
        .is_err());
        assert!(write(
            &AudioBuffer {
                sample_rate: 44100,
                channels: vec![vec![0.0; 2], vec![0.0; 3]]
            },
            SampleFormat::Pcm16,
            None
        )
        .is_err());
    }
}
