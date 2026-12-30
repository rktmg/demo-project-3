//! AIFF (big-endian) reader and writer: FORM/AIFF with COMM and SSND chunks; 16/24/32-bit integer PCM.
//! The sample rate is stored as an IEEE 754 80-bit extended float, converted here by hand.
use crate::{quantize, AudioBuffer, DitherRng, SampleFormat};
use yamaar_core::{YamAarError, YamAarResult};

pub fn encode_extended(rate: f64) -> [u8; 10] {
    let mut out = [0u8; 10];
    if rate <= 0.0 || !rate.is_finite() {
        return out;
    }
    let mut exp = rate.log2().floor() as i32;
    let mut mant = rate / 2f64.powi(exp); // in [1, 2)
    if mant >= 2.0 {
        mant /= 2.0;
        exp += 1;
    }
    let m = (mant * 2f64.powi(63)) as u64; // explicit integer bit
    let e = (exp + 16383) as u16;
    out[0..2].copy_from_slice(&e.to_be_bytes());
    out[2..10].copy_from_slice(&m.to_be_bytes());
    out
}

pub fn decode_extended(b: &[u8]) -> f64 {
    let e = (u16::from_be_bytes([b[0], b[1]]) & 0x7FFF) as i32;
    let m = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if e == 0 && m == 0 {
        return 0.0;
    }
    (m as f64) * 2f64.powi(e - 16383 - 63)
}

pub fn write(buf: &AudioBuffer, fmt: SampleFormat, dither: Option<u32>) -> YamAarResult<Vec<u8>> {
    buf.validate()?;
    if fmt == SampleFormat::Float32 {
        return write_aifc_float(buf);
    }
    let (ch, frames, bps) = (buf.channels.len(), buf.frames(), fmt.bytes_per_sample());
    let ssnd_data = (frames * ch * bps) as u64;
    if 46 + ssnd_data > u32::MAX as u64 {
        return Err(YamAarError::Unsupported("AIFF would exceed 4 GB".into()));
    }
    let mut rng = if fmt == SampleFormat::Pcm16 {
        dither.map(DitherRng::new)
    } else {
        None
    };
    let mut out = Vec::new();
    out.extend_from_slice(b"FORM");
    out.extend_from_slice(
        &((4 + 8 + 18 + 8 + 8 + ssnd_data + (ssnd_data & 1)) as u32).to_be_bytes(),
    );
    out.extend_from_slice(b"AIFF");
    out.extend_from_slice(b"COMM");
    out.extend_from_slice(&18u32.to_be_bytes());
    out.extend_from_slice(&(ch as u16).to_be_bytes());
    out.extend_from_slice(&(frames as u32).to_be_bytes());
    out.extend_from_slice(&((bps * 8) as u16).to_be_bytes());
    out.extend_from_slice(&encode_extended(buf.sample_rate as f64));
    out.extend_from_slice(b"SSND");
    out.extend_from_slice(&((8 + ssnd_data) as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // offset
    out.extend_from_slice(&0u32.to_be_bytes()); // block size
    for i in 0..frames {
        for c in &buf.channels {
            let q = quantize(c[i], fmt, rng.as_mut());
            out.extend_from_slice(&q.to_be_bytes()[4 - bps..]);
        }
    }
    if ssnd_data & 1 == 1 {
        out.push(0);
    }
    Ok(out)
}

/// AIFF-C with 32-bit IEEE float samples (`fl32`): FORM/AIFC, FVER, COMM (with the compression type and name), SSND.
fn write_aifc_float(buf: &AudioBuffer) -> YamAarResult<Vec<u8>> {
    let (ch, frames) = (buf.channels.len(), buf.frames());
    let ssnd_data = (frames * ch * 4) as u64;
    // COMM: 18 + 4 (type) + pascal string "IEEE 32-bit float" (1 + 17 = 18, already even)
    let name = b"IEEE 32-bit float";
    let comm_len = 18 + 4 + 1 + name.len() + ((1 + name.len()) & 1);
    let total = 4 + 8 + 4 + 8 + comm_len as u64 + 8 + 8 + ssnd_data;
    if total > u32::MAX as u64 {
        return Err(YamAarError::Unsupported("AIFF would exceed 4 GB".into()));
    }
    let mut out = Vec::with_capacity(total as usize + 8);
    out.extend_from_slice(b"FORM");
    out.extend_from_slice(&(total as u32).to_be_bytes());
    out.extend_from_slice(b"AIFC");
    out.extend_from_slice(b"FVER");
    out.extend_from_slice(&4u32.to_be_bytes());
    out.extend_from_slice(&0xA280_5140u32.to_be_bytes()); // AIFC version 1
    out.extend_from_slice(b"COMM");
    out.extend_from_slice(&(comm_len as u32).to_be_bytes());
    out.extend_from_slice(&(ch as u16).to_be_bytes());
    out.extend_from_slice(&(frames as u32).to_be_bytes());
    out.extend_from_slice(&32u16.to_be_bytes());
    out.extend_from_slice(&encode_extended(buf.sample_rate as f64));
    out.extend_from_slice(b"fl32");
    out.push(name.len() as u8);
    out.extend_from_slice(name);
    if (1 + name.len()) & 1 == 1 {
        out.push(0);
    }
    out.extend_from_slice(b"SSND");
    out.extend_from_slice(&((8 + ssnd_data) as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    for i in 0..frames {
        for c in &buf.channels {
            out.extend_from_slice(&c[i].to_bits().to_be_bytes());
        }
    }
    Ok(out)
}

pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let bad = |m: &str| YamAarError::Invalid(format!("AIFF: {m}"));
    if bytes.len() < 12
        || &bytes[0..4] != b"FORM"
        || (&bytes[8..12] != b"AIFF" && &bytes[8..12] != b"AIFC")
    {
        return Err(bad("not a FORM/AIFF file"));
    }
    let aifc = &bytes[8..12] == b"AIFC";
    // AIFF-C compression type (`NONE` for plain big-endian PCM)
    let mut comp = *b"NONE";
    let (mut ch, mut frames, mut bits, mut rate) = (0usize, 0usize, 0u16, 0.0f64);
    let mut have_comm = false;
    let mut sound: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_be_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body = pos + 8;
        let end = body
            .checked_add(size)
            .ok_or_else(|| bad("chunk size overflow"))?;
        let avail = end.min(bytes.len());
        if id == b"COMM" {
            if avail - body < 18 {
                return Err(bad("COMM chunk too short"));
            }
            ch = u16::from_be_bytes([bytes[body], bytes[body + 1]]) as usize;
            frames = u32::from_be_bytes([
                bytes[body + 2],
                bytes[body + 3],
                bytes[body + 4],
                bytes[body + 5],
            ]) as usize;
            bits = u16::from_be_bytes([bytes[body + 6], bytes[body + 7]]);
            rate = decode_extended(&bytes[body + 8..body + 18]);
            if aifc && avail - body >= 22 {
                comp = bytes[body + 18..body + 22].try_into().unwrap_or(*b"NONE");
            }
            have_comm = true;
        } else if id == b"SSND" && avail - body >= 8 {
            let offset = u32::from_be_bytes([
                bytes[body],
                bytes[body + 1],
                bytes[body + 2],
                bytes[body + 3],
            ]) as usize;
            if body + 8 + offset <= avail {
                sound = Some(&bytes[body + 8 + offset..avail]);
            }
        }
        if end > bytes.len() {
            break;
        }
        pos = end + (size & 1);
    }
    if !have_comm {
        return Err(bad("no COMM chunk"));
    }
    let sound = sound.ok_or_else(|| bad("no SSND chunk"))?;
    if ch == 0 || ch > 8 || !(1.0..4_294_967_295.0).contains(&rate) {
        return Err(bad("unsupported channel count or sample rate"));
    }
    // (bytes per sample, kind): PCM big / little endian, unsigned 8-bit, float big endian, G.711
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Be,
        Le,
        U8,
        Float,
        Ulaw,
        Alaw,
    }
    let kind = match (&comp, bits) {
        (b"NONE" | b"twos" | b"in24" | b"in32", 8 | 16 | 24 | 32) => Kind::Be,
        (b"sowt", 16 | 24 | 32) => Kind::Le,
        (b"raw ", 8) => Kind::U8,
        (b"fl32" | b"FL32", 32) | (b"fl64" | b"FL64", 64) => Kind::Float,
        (b"ulaw" | b"ULAW", _) => Kind::Ulaw,
        (b"alaw" | b"ALAW", _) => Kind::Alaw,
        _ => {
            return Err(YamAarError::Unsupported(format!(
                "AIFF {bits}-bit samples, compression '{}'",
                String::from_utf8_lossy(&comp)
            )))
        }
    };
    let bps = match kind {
        Kind::Ulaw | Kind::Alaw => 1,
        _ => bits as usize / 8,
    };
    let frames = frames.min(sound.len() / (bps * ch));
    let mut out = AudioBuffer::new(rate.round() as u32, ch, frames);
    let div = (1u64 << (bits.min(32) - 1)) as f64;
    for f in 0..frames {
        for c in 0..ch {
            let o = (f * ch + c) * bps;
            let b = &sound[o..o + bps];
            out.channels[c][f] = match kind {
                Kind::Be => {
                    let mut v = [0u8; 4];
                    v[..bps].copy_from_slice(b); // sign bit at the top, then arithmetic shift down
                    (i32::from_be_bytes(v) >> (8 * (4 - bps))) as f64 as f32 / div as f32
                }
                Kind::Le => {
                    let mut v = [0u8; 4];
                    for (i, x) in b.iter().rev().enumerate() {
                        v[i] = *x;
                    }
                    (i32::from_be_bytes(v) >> (8 * (4 - bps))) as f64 as f32 / div as f32
                }
                Kind::U8 => (f32::from(b[0]) - 128.0) / 128.0,
                Kind::Float if bps == 4 => f32::from_be_bytes([b[0], b[1], b[2], b[3]]),
                Kind::Float => {
                    f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32
                }
                Kind::Ulaw => f32::from(crate::au::ulaw(b[0])) / 32768.0,
                Kind::Alaw => f32::from(crate::au::alaw(b[0])) / 32768.0,
            };
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_float_known_values() {
        assert_eq!(
            encode_extended(44100.0),
            [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            encode_extended(48000.0),
            [0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]
        );
        for r in [
            8000.0, 11025.0, 22050.0, 44100.0, 48000.0, 88200.0, 96000.0, 176400.0, 192000.0,
            384000.0,
        ] {
            assert_eq!(decode_extended(&encode_extended(r)), r);
        }
    }

    fn sig(frames: usize, ch: usize) -> AudioBuffer {
        let mut b = AudioBuffer::new(48000, ch, frames);
        for c in 0..ch {
            for i in 0..frames {
                b.channels[c][i] = ((i * (c + 3)) % 200) as f32 / 100.0 - 1.0;
            }
        }
        b.channels[0][0] = 1.0;
        b.channels[0][1] = -1.0;
        b
    }

    #[test]
    fn roundtrip_all_depths() {
        for fmt in [
            SampleFormat::Pcm16,
            SampleFormat::Pcm24,
            SampleFormat::Pcm32,
        ] {
            let b = sig(777, 2);
            let bytes = write(&b, fmt, None).unwrap();
            assert_eq!(&bytes[0..4], b"FORM");
            assert_eq!(
                u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize,
                bytes.len() - 8
            );
            let r = read(&bytes).unwrap();
            assert_eq!(r.sample_rate, 48000);
            assert_eq!(r.frames(), 777);
            let lsb = 1.0 / (1u64 << (fmt.bytes_per_sample() * 8 - 1)) as f64;
            for c in 0..2 {
                let err = b.channels[c]
                    .iter()
                    .zip(&r.channels[c])
                    .map(|(a, b)| (a - b).abs() as f64)
                    .fold(0.0, f64::max);
                assert!(err <= lsb * 1.6 + 1.5e-7, "{fmt:?} err {err}");
            }
        }
    }

    #[test]
    fn odd_data_size_is_padded() {
        let b = sig(3, 1);
        let bytes = write(&b, SampleFormat::Pcm16, None).unwrap();
        assert_eq!(bytes.len() % 2, 0);
        assert_eq!(read(&bytes).unwrap().frames(), 3);
        let b24 = sig(3, 1);
        let bytes = write(&b24, SampleFormat::Pcm24, None).unwrap();
        assert_eq!(bytes.len() % 2, 0, "9 data bytes padded to even");
        assert_eq!(read(&bytes).unwrap().frames(), 3);
    }

    #[test]
    fn float_is_written_as_aifc_and_garbage_rejected() {
        // CHANGED ON PURPOSE: float used to be refused; it is written as AIFC now
        assert!(write(&sig(4, 1), SampleFormat::Float32, None).is_ok());
        for bad in [&b""[..], b"FORM", b"FORM\0\0\0\0AIFF", b"RIFFxxxxWAVE"] {
            assert!(read(bad).is_err());
        }
        let w = write(&sig(20, 2), SampleFormat::Pcm24, None).unwrap();
        for n in 0..w.len() {
            let _ = read(&w[..n]);
        }
    }
}

#[cfg(test)]
mod aifc_float_tests {
    use super::*;

    #[test]
    fn float_aifc_round_trips_every_sample_exactly() {
        let mut b = AudioBuffer::new(44100, 2, 1000);
        for i in 0..1000 {
            b.channels[0][i] = (i as f32 / 500.0 - 1.0) * 1.7; // beyond full scale: float keeps it
            b.channels[1][i] = ((i * 7 % 97) as f32 / 48.0 - 1.0) * 0.3;
        }
        let bytes = write(&b, SampleFormat::Float32, None).unwrap();
        assert_eq!(&bytes[8..12], b"AIFC");
        let back = read(&bytes).unwrap();
        assert_eq!(back.sample_rate, 44100);
        assert_eq!(back.channels, b.channels);
    }
}
