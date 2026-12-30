//! Apple Core Audio Format (`.caf`) reader **and writer** for the linear PCM codecs (8 / 16 / 24 / 32-bit integer,
//! 32-bit float, big-endian). ALAC is decoded by `alac.rs`. NOT decoded: AAC, IMA4 and every other compressed CAF codec.
//! Written from the file-format description; checked against ffmpeg (`tests/au_caf.rs`).
use crate::au::{alaw, deinterleave, ulaw};
use crate::{quantize, AudioBuffer, DitherRng, SampleFormat, YamAarError, YamAarResult};

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("CAF: {m}"))
}

pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    if bytes.len() < 8 || &bytes[..4] != b"caff" {
        return Err(bad("not a CAF file"));
    }
    let mut p = 8;
    let mut desc: Option<(f64, [u8; 4], u32, usize, u32)> = None; // rate, format, flags, channels, bits
    let mut data: Option<&[u8]> = None;
    let mut kuki: Option<&[u8]> = None;
    let mut pakt: Option<&[u8]> = None;
    while p + 12 <= bytes.len() {
        let id = &bytes[p..p + 4];
        let size = i64::from_be_bytes(bytes[p + 4..p + 12].try_into().unwrap_or([0; 8]));
        let start = p + 12;
        let end = if size < 0 {
            bytes.len()
        } else {
            (start + size as usize).min(bytes.len())
        };
        let body = &bytes[start..end];
        if id == b"kuki" {
            kuki = Some(body);
        } else if id == b"pakt" {
            pakt = Some(body);
        }
        if id == b"desc" && body.len() >= 32 {
            let rate = f64::from_be_bytes(body[..8].try_into().unwrap_or([0; 8]));
            let fmt: [u8; 4] = body[8..12].try_into().unwrap_or([0; 4]);
            let flags = u32::from_be_bytes(body[12..16].try_into().unwrap_or([0; 4]));
            let ch = u32::from_be_bytes(body[24..28].try_into().unwrap_or([0; 4])) as usize;
            let bits = u32::from_be_bytes(body[28..32].try_into().unwrap_or([0; 4]));
            desc = Some((rate, fmt, flags, ch, bits));
        } else if id == b"data" && body.len() >= 4 {
            data = Some(&body[4..]); // the first 4 bytes are the edit count
        }
        if size < 0 {
            break;
        }
        p = start + size as usize;
    }
    let (rate, fmt, flags, ch, bits) = desc.ok_or_else(|| bad("no desc chunk"))?;
    let data = data.ok_or_else(|| bad("no data chunk"))?;
    if ch == 0 || ch > 64 || !(1.0..4.0e6).contains(&rate) {
        return Err(bad("bad channel count or sample rate"));
    }
    if &fmt == b"alac" {
        return alac_caf(kuki, pakt, data);
    }
    let little = flags & 2 != 0;
    let float = flags & 1 != 0;
    let signed = flags & 4 != 0;
    let samples: Vec<f32> = match &fmt {
        b"ulaw" => data.iter().map(|&b| f32::from(ulaw(b)) / 32768.0).collect(),
        b"alaw" => data.iter().map(|&b| f32::from(alaw(b)) / 32768.0).collect(),
        b"lpcm" => {
            let n = (bits / 8) as usize;
            let get = |b: &[u8]| -> f32 {
                let mut v = [0u8; 8];
                if little {
                    v[..n].copy_from_slice(b);
                } else {
                    for (i, x) in b.iter().rev().enumerate() {
                        v[i] = *x; // big-endian -> little-endian order in the first n bytes
                    }
                }
                match (float, n) {
                    (true, 4) => f32::from_le_bytes([v[0], v[1], v[2], v[3]]),
                    (true, 8) => f64::from_le_bytes(v) as f32,
                    (false, 1) => {
                        if signed {
                            f32::from(v[0] as i8) / 128.0
                        } else {
                            (f32::from(v[0]) - 128.0) / 128.0
                        }
                    }
                    (false, 2) => f32::from(i16::from_le_bytes([v[0], v[1]])) / 32768.0,
                    (false, 3) => {
                        (i32::from_le_bytes([0, v[0], v[1], v[2]]) >> 8) as f32 / 8_388_608.0
                    }
                    (false, 4) => {
                        i32::from_le_bytes([v[0], v[1], v[2], v[3]]) as f64 as f32 / 2_147_483_648.0
                    }
                    _ => 0.0,
                }
            };
            if !matches!((float, n), (true, 4 | 8) | (false, 1..=4)) {
                return Err(bad(&format!("{bits}-bit linear PCM is not decoded")));
            }
            data.chunks_exact(n).map(get).collect()
        }
        other => {
            return Err(bad(&format!(
                "codec '{}' is not decoded (only linear PCM, mu-law, A-law)",
                String::from_utf8_lossy(other)
            )))
        }
    };
    Ok(AudioBuffer {
        sample_rate: rate as u32,
        channels: deinterleave(samples, ch),
    })
}

// ─── writer ───────────────────────────────────────────────────────────────────

/// Write `buf` to a CAF file containing one linear-PCM `lpcm` chunk (big-endian).
///
/// Supported formats: `Pcm16`, `Pcm24`, `Pcm32` (integer), `Float32` (IEEE 754).
/// Dithering is applied for `Pcm16` when `dither` is `Some(seed)`.
pub fn write(buf: &AudioBuffer, fmt: SampleFormat, dither: Option<u32>) -> YamAarResult<Vec<u8>> {
    buf.validate()?;
    let (ch, frames, bps) = (buf.channels.len(), buf.frames(), fmt.bytes_per_sample());
    // CAF data chunk: 4-byte edit-count + interleaved samples
    let data_body = 4u64 + (frames * ch * bps) as u64;
    let mut rng = if fmt == SampleFormat::Pcm16 {
        dither.map(DitherRng::new)
    } else {
        None
    };

    let mut out = Vec::new();
    // File header: 'caff' + version (1) + flags (0)
    out.extend_from_slice(b"caff");
    out.extend_from_slice(&1u16.to_be_bytes()); // version
    out.extend_from_slice(&0u16.to_be_bytes()); // file flags (must be 0)

    // desc chunk: 32 bytes body
    // CAF flags: bit 0 = float, bit 1 = little-endian, bit 2 = signed int
    let caf_flags: u32 = match fmt {
        SampleFormat::Float32 => 1, // is_float
        SampleFormat::Pcm16 | SampleFormat::Pcm24 | SampleFormat::Pcm32 => 4, // is_signed_int
    };
    out.extend_from_slice(b"desc");
    out.extend_from_slice(&32i64.to_be_bytes());
    // sample_rate as IEEE 754 big-endian f64
    out.extend_from_slice(&(buf.sample_rate as f64).to_bits().to_be_bytes());
    out.extend_from_slice(b"lpcm"); // format id
    out.extend_from_slice(&caf_flags.to_be_bytes()); // format flags
    out.extend_from_slice(&((ch * bps) as u32).to_be_bytes()); // bytes_per_packet
    out.extend_from_slice(&1u32.to_be_bytes()); // frames_per_packet
    out.extend_from_slice(&(ch as u32).to_be_bytes()); // channels_per_frame
    out.extend_from_slice(&((bps * 8) as u32).to_be_bytes()); // bits_per_channel

    // data chunk
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_body as i64).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // edit count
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

/// ALAC in CAF: the cookie from `kuki`, the packet sizes from `pakt` (7-bit big-endian varints), the packets from `data`.
fn alac_caf(kuki: Option<&[u8]>, pakt: Option<&[u8]>, data: &[u8]) -> YamAarResult<AudioBuffer> {
    let cfg = kuki
        .and_then(crate::alac::parse_cookie)
        .ok_or_else(|| bad("ALAC without a usable kuki chunk"))?;
    let pakt = pakt
        .filter(|p| p.len() >= 24)
        .ok_or_else(|| bad("ALAC without a pakt chunk"))?;
    let n = i64::from_be_bytes(pakt[..8].try_into().unwrap_or([0; 8])).max(0) as usize;
    let valid = i64::from_be_bytes(pakt[8..16].try_into().unwrap_or([0; 8])).max(0) as usize;
    let priming = i32::from_be_bytes(pakt[16..20].try_into().unwrap_or([0; 4])).max(0) as usize;
    let mut p = 24;
    let mut off = 0usize;
    let mut packets: Vec<&[u8]> = Vec::new();
    for _ in 0..n {
        let mut v = 0usize;
        loop {
            let b = *pakt.get(p).ok_or_else(|| bad("truncated pakt chunk"))?;
            p += 1;
            v = (v << 7) | usize::from(b & 0x7f);
            if b & 0x80 == 0 {
                break;
            }
        }
        packets.push(
            data.get(off..off + v)
                .ok_or_else(|| bad("packet beyond the data chunk"))?,
        );
        off += v;
    }
    let mut buf = crate::alac::decode(&cfg, packets.into_iter())?;
    for c in &mut buf.channels {
        let from = priming.min(c.len());
        c.drain(..from);
        if valid > 0 && valid < c.len() {
            c.truncate(valid);
        }
    }
    Ok(buf)
}
