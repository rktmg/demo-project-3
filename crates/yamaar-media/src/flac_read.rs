//! FLAC decoder written from the public FLAC format specification (no codec library).
//! Handles constant / verbatim / fixed / LPC sub-frames, both Rice codings, the three stereo decorrelations, fixed and
//! variable block sizes, 4-32 bit samples and 1-8 channels. Frame CRC-8 / CRC-16 are verified. Samples are scaled by
//! `2^(bits-1)` as the original's FLAC reader does (left-aligned to 32 bits, divided by 2^31).
use crate::{AudioBuffer, YamAarError, YamAarResult};

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("FLAC: {m}"))
}

struct R<'a> {
    d: &'a [u8],
    pos: usize, // bit position
}

impl<'a> R<'a> {
    fn bits_left(&self) -> usize {
        self.d.len() * 8 - self.pos.min(self.d.len() * 8)
    }
    fn u(&mut self, n: u32) -> YamAarResult<u64> {
        if n == 0 {
            return Ok(0);
        }
        if self.bits_left() < n as usize {
            return Err(bad("unexpected end of data"));
        }
        let mut v = 0u64;
        let mut left = n;
        while left > 0 {
            let byte = self.d[self.pos >> 3];
            let avail = 8 - (self.pos & 7) as u32;
            let take = avail.min(left);
            let shifted = (byte >> (avail - take)) & (((1u16 << take) - 1) as u8);
            v = (v << take) | shifted as u64;
            self.pos += take as usize;
            left -= take;
        }
        Ok(v)
    }
    fn s(&mut self, n: u32) -> YamAarResult<i64> {
        let v = self.u(n)?;
        if n == 0 {
            return Ok(0);
        }
        Ok(((v << (64 - n)) as i64) >> (64 - n))
    }
    fn unary(&mut self) -> YamAarResult<u32> {
        let mut n = 0;
        while self.u(1)? == 0 {
            n += 1;
            if n > 1 << 24 {
                return Err(bad("runaway unary code"));
            }
        }
        Ok(n)
    }
    fn align(&mut self) {
        self.pos = (self.pos + 7) & !7;
    }
}

fn crc8(d: &[u8]) -> u8 {
    let mut c = 0u8;
    for &b in d {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 {
                (c << 1) ^ 0x07
            } else {
                c << 1
            };
        }
    }
    c
}
fn crc16(d: &[u8]) -> u16 {
    let mut c = 0u16;
    for &b in d {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x8005
            } else {
                c << 1
            };
        }
    }
    c
}

fn utf8_number(r: &mut R) -> YamAarResult<u64> {
    let b = r.u(8)? as u8;
    let (mut v, n) = match b {
        0x00..=0x7F => return Ok(b as u64),
        0xC0..=0xDF => ((b & 0x1F) as u64, 1),
        0xE0..=0xEF => ((b & 0x0F) as u64, 2),
        0xF0..=0xF7 => ((b & 0x07) as u64, 3),
        0xF8..=0xFB => ((b & 0x03) as u64, 4),
        0xFC..=0xFD => ((b & 0x01) as u64, 5),
        0xFE => (0, 6),
        _ => return Err(bad("bad frame number")),
    };
    for _ in 0..n {
        let c = r.u(8)? as u8;
        if c & 0xC0 != 0x80 {
            return Err(bad("bad frame number"));
        }
        v = (v << 6) | (c & 0x3F) as u64;
    }
    Ok(v)
}

fn residual(r: &mut R, out: &mut [i64], order: usize, n: usize) -> YamAarResult<()> {
    let method = r.u(2)?;
    if method > 1 {
        return Err(bad("reserved residual coding"));
    }
    let pbits = if method == 0 { 4 } else { 5 };
    let esc = if method == 0 { 15 } else { 31 };
    let porder = r.u(4)? as usize;
    let parts = 1usize << porder;
    if !n.is_multiple_of(parts) || n >> porder < order {
        return Err(bad("bad partition order"));
    }
    let mut at = order;
    for p in 0..parts {
        let cnt = (n >> porder) - if p == 0 { order } else { 0 };
        let k = r.u(pbits)? as u32;
        if k == esc {
            let bits = r.u(5)? as u32;
            for _ in 0..cnt {
                out[at] = r.s(bits)?;
                at += 1;
            }
        } else {
            for _ in 0..cnt {
                let q = r.unary()? as i64;
                let low = r.u(k)? as i64;
                let z = (q << k) | low;
                out[at] = (z >> 1) ^ -(z & 1);
                at += 1;
            }
        }
    }
    Ok(())
}

fn subframe(r: &mut R, n: usize, bps: u32) -> YamAarResult<Vec<i64>> {
    if r.u(1)? != 0 {
        return Err(bad("subframe padding bit set"));
    }
    let kind = r.u(6)? as u32;
    let mut wasted = 0;
    if r.u(1)? == 1 {
        wasted = r.unary()? + 1;
    }
    if wasted >= bps {
        return Err(bad("wasted bits exceed sample size"));
    }
    let bps = bps - wasted;
    let mut x = vec![0i64; n];
    match kind {
        0 => {
            let v = r.s(bps)?;
            x.fill(v);
        }
        1 => {
            for v in x.iter_mut() {
                *v = r.s(bps)?;
            }
        }
        8..=12 => {
            let order = (kind - 8) as usize;
            if order > n {
                return Err(bad("fixed order above block size"));
            }
            for v in x.iter_mut().take(order) {
                *v = r.s(bps)?;
            }
            residual(r, &mut x, order, n)?;
            for i in order..n {
                let p = |k: usize| x[i - k];
                let pred = match order {
                    0 => 0,
                    1 => p(1),
                    2 => 2 * p(1) - p(2),
                    3 => 3 * p(1) - 3 * p(2) + p(3),
                    _ => 4 * p(1) - 6 * p(2) + 4 * p(3) - p(4),
                };
                x[i] += pred;
            }
        }
        32..=63 => {
            let order = (kind - 31) as usize;
            if order > n {
                return Err(bad("LPC order above block size"));
            }
            for v in x.iter_mut().take(order) {
                *v = r.s(bps)?;
            }
            let prec = r.u(4)? as u32 + 1;
            if prec == 16 {
                return Err(bad("invalid LPC precision"));
            }
            let shift = r.s(5)?;
            if shift < 0 {
                return Err(bad("negative LPC shift"));
            }
            let coef: Vec<i64> = (0..order).map(|_| r.s(prec)).collect::<YamAarResult<_>>()?;
            residual(r, &mut x, order, n)?;
            for i in order..n {
                let mut acc = 0i64;
                for (j, c) in coef.iter().enumerate() {
                    acc = acc.wrapping_add(c.wrapping_mul(x[i - 1 - j]));
                }
                x[i] += acc >> shift;
            }
        }
        _ => return Err(bad("reserved subframe type")),
    }
    if wasted > 0 {
        for v in x.iter_mut() {
            *v <<= wasted;
        }
    }
    Ok(x)
}

/// Decodes a whole FLAC file.
pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    if bytes.len() < 42 || &bytes[0..4] != b"fLaC" {
        return Err(bad("not a FLAC file"));
    }
    // metadata blocks
    let mut at = 4;
    let mut info: Option<(u32, usize, u32, u64)> = None;
    loop {
        if at + 4 > bytes.len() {
            return Err(bad("truncated metadata"));
        }
        let h = bytes[at];
        let len = ((bytes[at + 1] as usize) << 16)
            | ((bytes[at + 2] as usize) << 8)
            | bytes[at + 3] as usize;
        at += 4;
        if at + len > bytes.len() {
            return Err(bad("truncated metadata block"));
        }
        if h & 0x7F == 0 {
            if len < 34 {
                return Err(bad("short STREAMINFO"));
            }
            let b = &bytes[at..at + len];
            let rate = ((b[10] as u32) << 12) | ((b[11] as u32) << 4) | (b[12] as u32 >> 4);
            let ch = ((b[12] >> 1) & 7) as usize + 1;
            let bps = (((b[12] & 1) as u32) << 4 | (b[13] as u32 >> 4)) + 1;
            let total = (((b[13] & 15) as u64) << 32)
                | ((b[14] as u64) << 24)
                | ((b[15] as u64) << 16)
                | ((b[16] as u64) << 8)
                | b[17] as u64;
            info = Some((rate, ch, bps, total));
        }
        at += len;
        if h & 0x80 != 0 {
            break;
        }
    }
    let (rate, nch, bps, total) = info.ok_or_else(|| bad("no STREAMINFO"))?;
    if rate == 0 || !(4..=32).contains(&bps) {
        return Err(bad("unsupported stream parameters"));
    }
    // `total` comes from the header and may be corrupt. Only a capacity hint, bounded by the input size: the vectors
    // still grow as frames are decoded, so a damaged header cannot ask for a huge allocation up front
    let hint = total.min(bytes.len() as u64 * 8) as usize;
    let mut chans: Vec<Vec<i64>> = vec![Vec::with_capacity(hint); nch];
    let mut r = R {
        d: bytes,
        pos: at * 8,
    };
    while r.bits_left() >= 16 {
        let start = r.pos / 8;
        if r.u(14)? != 0x3FFE {
            return Err(bad("lost frame sync"));
        }
        r.u(1)?;
        let _variable = r.u(1)?;
        let bs_code = r.u(4)? as usize;
        let sr_code = r.u(4)? as usize;
        let ch_code = r.u(4)? as usize;
        let size_code = r.u(3)? as usize;
        r.u(1)?;
        utf8_number(&mut r)?;
        let n = match bs_code {
            0 => return Err(bad("reserved block size")),
            1 => 192,
            2..=5 => 576 << (bs_code - 2),
            6 => r.u(8)? as usize + 1,
            7 => r.u(16)? as usize + 1,
            _ => 256 << (bs_code - 8),
        };
        match sr_code {
            12 => {
                r.u(8)?;
            }
            13 | 14 => {
                r.u(16)?;
            }
            15 => return Err(bad("invalid sample rate code")),
            _ => {}
        }
        let hdr_end = r.pos / 8;
        let want = r.u(8)? as u8;
        if crc8(&bytes[start..hdr_end]) != want {
            return Err(bad("frame header CRC mismatch"));
        }
        let fbps = match size_code {
            0 => bps,
            1 => 8,
            2 => 12,
            4 => 16,
            5 => 20,
            6 => 24,
            _ => return Err(bad("reserved sample size")),
        };
        let (count, mode) = match ch_code {
            0..=7 => (ch_code + 1, 0),
            8 => (2, 1),  // left + side
            9 => (2, 2),  // side + right
            10 => (2, 3), // mid + side
            _ => return Err(bad("reserved channel assignment")),
        };
        if count != nch {
            return Err(bad("channel count differs from STREAMINFO"));
        }
        let mut sub = Vec::with_capacity(count);
        for c in 0..count {
            let extra = match (mode, c) {
                (1, 1) | (2, 0) | (3, 1) => 1,
                _ => 0,
            };
            sub.push(subframe(&mut r, n, fbps + extra)?);
        }
        match mode {
            1 => {
                for i in 0..n {
                    sub[1][i] = sub[0][i] - sub[1][i];
                }
            }
            2 => {
                for i in 0..n {
                    sub[0][i] += sub[1][i];
                }
            }
            3 => {
                for i in 0..n {
                    let side = sub[1][i];
                    let mid = (sub[0][i] << 1) | (side & 1);
                    sub[0][i] = (mid + side) >> 1;
                    sub[1][i] = (mid - side) >> 1;
                }
            }
            _ => {}
        }
        r.align();
        let end = r.pos / 8;
        let crc = r.u(16)? as u16;
        if crc16(&bytes[start..end]) != crc {
            return Err(bad("frame CRC mismatch"));
        }
        for (c, s) in sub.into_iter().enumerate() {
            chans[c].extend(s);
        }
        if total > 0 && chans[0].len() as u64 >= total {
            break;
        }
    }
    let scale = 1.0 / (1u64 << (bps - 1)) as f64;
    Ok(AudioBuffer {
        sample_rate: rate,
        channels: chans
            .into_iter()
            .map(|c| c.into_iter().map(|v| (v as f64 * scale) as f32).collect())
            .collect(),
    })
}
