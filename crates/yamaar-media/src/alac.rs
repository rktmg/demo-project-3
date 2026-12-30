//! Apple Lossless (ALAC) decoder for M4A (`alac` sample entry) and CAF (`alac` + `kuki` + `pakt`). Mono and stereo, bit depths
//! 16 / 20 / 24 / 32. Written from the format's published description (adaptive Rice residual coding, an adaptive sign-LMS
//! predictor, stereo mix/unmix, "shift bytes" for depths over 16) and checked sample by sample against ffmpeg
//! (`tests/alac_read.rs`). Up to eight channels (SCE / CPE / LFE elements, returned in WAVE channel order like ffmpeg). NOT
//! decoded: the undocumented first-stage predictor mode.
use crate::aac::{boxes, find, mp4_track};
use crate::{AudioBuffer, YamAarError, YamAarResult};

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("ALAC: {m}"))
}

/// The 24-byte `ALACSpecificConfig` ("magic cookie").
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub frame_length: u32,
    pub bit_depth: u32,
    pub pb: u32,
    pub mb: u32,
    pub kb: u32,
    pub channels: usize,
    pub sample_rate: u32,
}

impl Config {
    fn from_24(b: &[u8]) -> Option<Config> {
        let be32 = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        if b.len() < 24 {
            return None;
        }
        Some(Config {
            frame_length: be32(0),
            bit_depth: u32::from(b[5]),
            pb: u32::from(b[6]),
            mb: u32::from(b[7]),
            kb: u32::from(b[8]),
            channels: usize::from(b[9]),
            sample_rate: be32(20),
        })
    }
}

/// Finds the config in a cookie that is either the bare 24 bytes or wrapped in `frma` / `alac` atoms.
pub fn parse_cookie(k: &[u8]) -> Option<Config> {
    if k.len() == 24 {
        return Config::from_24(k);
    }
    let mut i = 4;
    while i + 4 <= k.len() {
        if &k[i..i + 4] == b"alac"
            && u32::from_be_bytes([k[i - 4], k[i - 3], k[i - 2], k[i - 1]]) == 36
        {
            return Config::from_24(k.get(i + 8..)?);
        }
        i += 1;
    }
    None
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn left(&self) -> usize {
        (self.d.len() * 8).saturating_sub(self.pos)
    }
    fn bit(&mut self) -> u32 {
        let v = self
            .d
            .get(self.pos >> 3)
            .map_or(0, |b| (b >> (7 - (self.pos & 7))) & 1);
        self.pos += 1;
        u32::from(v)
    }
    fn read(&mut self, n: u32) -> u32 {
        let mut v = 0u64;
        for _ in 0..n {
            v = (v << 1) | u64::from(self.bit());
        }
        v as u32
    }
    fn peek(&self, n: u32) -> u32 {
        let mut c = Bits {
            d: self.d,
            pos: self.pos,
        };
        c.read(n)
    }
}

fn sext(v: i32, bits: u32) -> i32 {
    if bits >= 32 {
        v
    } else {
        (v << (32 - bits)) >> (32 - bits)
    }
}

fn sign_only(v: i32) -> i32 {
    i32::from(v > 0) - i32::from(v < 0)
}

fn decode_scalar(r: &mut Bits, k: u32, bps: u32) -> u32 {
    let mut x = 0;
    while x < 9 && r.bit() == 1 {
        x += 1;
    }
    if x > 8 {
        return r.read(bps);
    }
    if k != 1 {
        let extra = r.peek(k);
        x = (x << k) - x;
        if extra > 1 {
            x += extra - 1;
            r.pos += k as usize;
        } else {
            r.pos += (k as usize).saturating_sub(1);
        }
    }
    x
}

fn log2(v: u32) -> u32 {
    31 - v.max(1).leading_zeros()
}

fn rice(r: &mut Bits, out: &mut [i32], bps: u32, cfg: &Config, mult: u32) {
    let n = out.len();
    let mut history = cfg.mb;
    let mut sign_mod = 0u32;
    let mut i = 0;
    while i < n && r.left() > 0 {
        let k = log2((history >> 9) + 3).min(cfg.kb);
        let mut x = decode_scalar(r, k, bps).wrapping_add(sign_mod);
        sign_mod = 0;
        out[i] = ((x >> 1) as i32) ^ -((x & 1) as i32);
        i += 1;
        if x > 0xffff {
            history = 0xffff;
        } else {
            history = history
                .wrapping_add(x.wrapping_mul(mult))
                .wrapping_sub(history.wrapping_mul(mult) >> 9);
        }
        if history < 128 && i < n {
            let k = (7 - log2(history) + ((history + 16) >> 6)).min(cfg.kb);
            x = decode_scalar(r, k, 16);
            if x > 0 {
                let z = (x as usize).min(n - i);
                for o in &mut out[i..i + z] {
                    *o = 0;
                }
                i += z;
            }
            if x <= 0xffff {
                sign_mod = 1;
            }
            history = 0;
        }
    }
}

fn predict(err: &[i32], out: &mut [i32], coefs: &mut [i32], quant: u32, bps: u32) {
    let n = err.len();
    let order = coefs.len();
    if n == 0 {
        return;
    }
    out[0] = err[0];
    if order == 0 {
        out[1..n].copy_from_slice(&err[1..n]);
        return;
    }
    for i in 0..order.min(n - 1) {
        out[i + 1] = sext(out[i].wrapping_add(err[i + 1]), bps);
    }
    for i in order + 1..n {
        let d = out[i - order - 1];
        let mut sum = 0i32;
        for j in 0..order {
            sum = sum.wrapping_add((out[i - 1 - j].wrapping_sub(d)).wrapping_mul(coefs[j]));
        }
        let mut val = d.wrapping_add((sum.wrapping_add(1 << (quant - 1))) >> quant);
        let mut e = err[i];
        val = val.wrapping_add(e);
        out[i] = sext(val, bps);
        let es = sign_only(e);
        if es != 0 {
            // adapt from the oldest tap to the newest; the oldest weighs the residual least
            for j in (0..order).rev() {
                if e * es <= 0 {
                    break;
                }
                let v = d.wrapping_sub(out[i - 1 - j]);
                let s = sign_only(v) * es;
                coefs[j] -= s;
                e = e.wrapping_sub(((v * s) >> quant) * (order - j) as i32);
            }
        }
    }
}

/// Decodes one packet into `chans` (per-channel sample vectors, appended).
fn packet(data: &[u8], cfg: &Config, chans: &mut [Vec<i32>]) -> YamAarResult<()> {
    let mut r = Bits { d: data, pos: 0 };
    let mut ch_index = 0;
    while r.left() >= 3 {
        let tag = r.read(3);
        if tag == 7 {
            break;
        }
        if !matches!(tag, 0 | 1 | 3) {
            return Err(bad("unsupported element (only SCE, CPE and LFE)"));
        }
        let channels = if tag == 1 { 2 } else { 1 };
        if ch_index + channels > chans.len() {
            return Err(bad("more channels in the packet than in the header"));
        }
        r.read(4);
        r.read(12);
        let has_size = r.bit();
        let extra_bits = r.read(2) << 3;
        let compressed = r.bit() == 0;
        let n = if has_size == 1 {
            r.read(32)
        } else {
            cfg.frame_length
        } as usize;
        if n > cfg.frame_length.max(1) as usize * 2 || n > 1 << 20 {
            return Err(bad("implausible frame length"));
        }
        let bps = (cfg.bit_depth + channels as u32 - 1).saturating_sub(extra_bits);
        let mut buf: Vec<Vec<i32>> = vec![vec![0; n]; channels];
        if compressed {
            let shift = r.read(8);
            let weight = r.read(8) as u8 as i8 as i32;
            let mut coefs: Vec<Vec<i32>> = Vec::new();
            let mut quant = [0u32; 2];
            let mut pbf = [0u32; 2];
            for c in 0..channels {
                let mode = r.read(4);
                quant[c] = r.read(4);
                pbf[c] = r.read(3);
                let order = r.read(5) as usize;
                if mode != 0 {
                    return Err(bad("unsupported predictor mode"));
                }
                if quant[c] == 0 {
                    return Err(bad("bad predictor quantisation"));
                }
                coefs.push((0..order).map(|_| sext(r.read(16) as i32, 16)).collect());
            }
            let mut extra = vec![vec![0u32; n]; channels];
            if extra_bits > 0 {
                for i in 0..n {
                    for e in extra.iter_mut() {
                        e[i] = r.read(extra_bits);
                    }
                }
            }
            let mut errs: Vec<Vec<i32>> = vec![vec![0; n]; channels];
            for c in 0..channels {
                rice(&mut r, &mut errs[c], bps, cfg, pbf[c] * cfg.pb / 4);
            }
            for c in 0..channels {
                predict(&errs[c], &mut buf[c], &mut coefs[c], quant[c], bps);
            }
            if channels == 2 && weight != 0 {
                for i in 0..n {
                    let mut a = buf[0][i];
                    let mut b = buf[1][i];
                    a = a.wrapping_sub((b.wrapping_mul(weight)) >> shift.min(31));
                    b = b.wrapping_add(a);
                    buf[0][i] = b;
                    buf[1][i] = a;
                }
            }
            if extra_bits > 0 {
                for c in 0..channels {
                    for i in 0..n {
                        buf[c][i] = (buf[c][i] << extra_bits) | extra[c][i] as i32;
                    }
                }
            }
        } else {
            for i in 0..n {
                for b in buf.iter_mut() {
                    b[i] = sext(r.read(cfg.bit_depth) as i32, cfg.bit_depth);
                }
            }
        }
        for (c, b) in buf.into_iter().enumerate() {
            chans[ch_index + c].extend(b);
        }
        ch_index += channels;
    }
    Ok(())
}

/// ALAC stores channels in element order (C, L R, ...); the position of each in WAVE order (FL FR FC LFE BL BR ...).
fn wave_order(n: usize) -> &'static [usize] {
    match n {
        3 => &[2, 0, 1],
        4 => &[2, 0, 1, 3],
        5 => &[2, 0, 1, 3, 4],
        6 => &[2, 0, 1, 4, 5, 3],
        7 => &[2, 0, 1, 4, 5, 6, 3],
        8 => &[2, 6, 7, 0, 1, 4, 5, 3],
        2 => &[0, 1],
        _ => &[0],
    }
}

/// Decodes a list of packets. A packet that fails to decode becomes silence of `frame_length` samples.
pub fn decode<'a>(
    cfg: &Config,
    packets: impl Iterator<Item = &'a [u8]>,
) -> YamAarResult<AudioBuffer> {
    if cfg.channels == 0 || cfg.channels > 8 {
        return Err(bad("only 1 to 8 channels are decoded"));
    }
    if !matches!(cfg.bit_depth, 16 | 20 | 24 | 32) || cfg.frame_length == 0 || cfg.sample_rate == 0
    {
        return Err(bad("unsupported or corrupt configuration"));
    }
    let mut chans: Vec<Vec<i32>> = vec![Vec::new(); cfg.channels];
    for p in packets {
        let before: Vec<usize> = chans.iter().map(Vec::len).collect();
        if packet(p, cfg, &mut chans).is_err() {
            for (c, b) in chans.iter_mut().zip(before) {
                c.truncate(b);
                c.resize(b + cfg.frame_length as usize, 0);
            }
        }
    }
    let order = wave_order(cfg.channels);
    let mut sorted: Vec<Vec<i32>> = vec![Vec::new(); cfg.channels];
    for (c, v) in chans.into_iter().enumerate() {
        sorted[order[c]] = v;
    }
    let chans = sorted;
    let scale = 1.0 / (2f64.powi(cfg.bit_depth as i32 - 1));
    Ok(AudioBuffer {
        sample_rate: cfg.sample_rate,
        channels: chans
            .into_iter()
            .map(|c| {
                c.into_iter()
                    .map(|v| (f64::from(v) * scale) as f32)
                    .collect()
            })
            .collect(),
    })
}

/// Reads an M4A file whose first audio track is ALAC.
pub fn read_m4a(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let t = mp4_track(bytes)?;
    if &t.entry_type != b"alac" {
        return Err(bad("the track is not ALAC"));
    }
    let ver = u16::from_be_bytes([t.entry[8], t.entry[9]]);
    let skip = 28
        + match ver {
            1 => 16,
            2 => 36,
            _ => 0,
        };
    let kids = boxes(t.entry.get(skip..).unwrap_or(&[]));
    let cfg = find(&kids, b"alac")
        .and_then(|b| Config::from_24(b.get(4..)?))
        .ok_or_else(|| bad("no ALAC configuration box"))?;
    decode(&cfg, t.units.iter().copied())
}
