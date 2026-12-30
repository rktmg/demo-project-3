//! FLAC encoder written from the public FLAC format specification (no codec library): fixed predictors of order 0..4,
//! partitioned Rice coding, constant and verbatim subframes, stereo decorrelation (left/right, left/side, right/side,
//! mid/side, whichever is smallest), STREAMINFO with the MD5 of the audio. 16 and 24 bit, 1 or 2 channels.
//! Tests decode the files with the independent `ffmpeg` program when it is installed (otherwise those tests say so and
//! only the structural checks run).

pub use crate::flac_read::read;
use crate::{quantize, AudioBuffer, DitherRng, SampleFormat};
use yamaar_core::{YamAarError, YamAarResult};

const BLOCK: usize = 4096;

// ---------------------------------------------------------------- MD5 (RFC 1321)
pub fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32)
        .collect();
    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk
            .chunks(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f2 = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f2.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, v) in [a0, b0, c0, d0].iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------- CRCs
fn crc8(data: &[u8]) -> u8 {
    let mut c = 0u8;
    for &b in data {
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
fn crc16(data: &[u8]) -> u16 {
    let mut c = 0u16;
    for &b in data {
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

// ---------------------------------------------------------------- bit writer
#[derive(Clone, Default)]
struct Bits {
    bytes: Vec<u8>,
    cur: u64,
    n: u32, // bits in cur
    len: usize,
}
impl Bits {
    fn put(&mut self, v: u64, bits: u32) {
        debug_assert!(bits <= 32);
        if bits == 0 {
            return;
        }
        self.cur = (self.cur << bits) | (v & ((1u64 << bits) - 1));
        self.n += bits;
        self.len += bits as usize;
        while self.n >= 8 {
            self.n -= 8;
            self.bytes.push((self.cur >> self.n) as u8);
        }
        self.cur &= (1u64 << self.n) - 1;
    }
    fn put_signed(&mut self, v: i64, bits: u32) {
        if bits > 32 {
            self.put((v >> 32) as u64, bits - 32);
            self.put(v as u64 & 0xFFFF_FFFF, 32);
        } else {
            self.put(v as u64, bits);
        }
    }
    fn unary_zeros_then_one(&mut self, q: u64) {
        let mut q = q;
        while q >= 32 {
            self.put(0, 32);
            q -= 32;
        }
        self.put(1, q as u32 + 1);
    }
    fn align(&mut self) {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put(0, pad);
            self.len -= pad as usize;
        }
    }
    fn append(&mut self, other: &Bits) {
        for &b in &other.bytes {
            self.put(b as u64, 8);
        }
        if other.n > 0 {
            self.put(other.cur, other.n);
        }
    }
}

fn zigzag(r: i64) -> u64 {
    ((r << 1) ^ (r >> 63)) as u64
}

/// Best partitioned-Rice coding of `res` (residuals after `order` warm-up samples) for a block of `n` samples.
/// Returns (bits, partition order, parameters).
fn best_rice(res: &[i64], n: usize, order: usize) -> (usize, u32, Vec<u32>) {
    let u: Vec<u64> = res.iter().map(|&r| zigzag(r)).collect();
    let mut best: Option<(usize, u32, Vec<u32>)> = None;
    for p in 0..=8u32 {
        let parts = 1usize << p;
        if !n.is_multiple_of(parts) || (n >> p) <= order {
            continue;
        }
        let per = n >> p;
        let mut bits = 6; // method + partition order
        let mut ks = Vec::with_capacity(parts);
        let mut at = 0usize;
        for i in 0..parts {
            let cnt = if i == 0 { per - order } else { per };
            let slice = &u[at..at + cnt];
            at += cnt;
            let sum: u64 = slice.iter().sum();
            let mean = sum / cnt.max(1) as u64;
            let est = if mean == 0 {
                0
            } else {
                63 - mean.leading_zeros() as i32
            };
            let mut bk = (usize::MAX, 0u32);
            for k in (est - 1).clamp(0, 14)..=(est + 1).clamp(0, 14) {
                let b: usize = slice
                    .iter()
                    .map(|&x| (x >> k) as usize + 1 + k as usize)
                    .sum();
                if b < bk.0 {
                    bk = (b, k as u32);
                }
            }
            bits += 4 + bk.0;
            ks.push(bk.1);
        }
        if best.as_ref().is_none_or(|b| bits < b.0) {
            best = Some((bits, p, ks));
        }
    }
    best.unwrap_or((usize::MAX, 0, Vec::new()))
}

struct Sub {
    bits: Bits,
}

fn encode_subframe(x: &[i64], bps: u32) -> Sub {
    let n = x.len();
    let mut w = Bits::default();
    // constant
    if x.iter().all(|&v| v == x[0]) {
        w.put(0b0000_0000, 8);
        w.put_signed(x[0], bps);
        return Sub { bits: w };
    }
    // fixed predictors
    let mut best: Option<(usize, usize, u32, Vec<u32>, Vec<i64>)> = None;
    for order in 0..=4usize.min(n.saturating_sub(1)) {
        let res: Vec<i64> = (order..n)
            .map(|i| match order {
                0 => x[i],
                1 => x[i] - x[i - 1],
                2 => x[i] - 2 * x[i - 1] + x[i - 2],
                3 => x[i] - 3 * x[i - 1] + 3 * x[i - 2] - x[i - 3],
                _ => x[i] - 4 * x[i - 1] + 6 * x[i - 2] - 4 * x[i - 3] + x[i - 4],
            })
            .collect();
        let (bits, p, ks) = best_rice(&res, n, order);
        if bits == usize::MAX {
            continue;
        }
        let total = 8 + order * bps as usize + bits;
        if best.as_ref().is_none_or(|b| total < b.0) {
            best = Some((total, order, p, ks, res));
        }
    }
    let verbatim = 8 + n * bps as usize;
    match best {
        Some((total, order, p, ks, res)) if total < verbatim => {
            w.put(0, 1);
            w.put(0b001000 | order as u64, 6);
            w.put(0, 1);
            for &v in &x[..order] {
                w.put_signed(v, bps);
            }
            w.put(0, 2); // 4-bit Rice parameters
            w.put(p as u64, 4);
            let per = n >> p;
            let mut at = 0usize;
            for (i, &k) in ks.iter().enumerate() {
                let cnt = if i == 0 { per - order } else { per };
                w.put(k as u64, 4);
                for &r in &res[at..at + cnt] {
                    let u = zigzag(r);
                    w.unary_zeros_then_one(u >> k);
                    w.put(u & ((1u64 << k) - 1), k);
                }
                at += cnt;
            }
        }
        _ => {
            w.put(0b0000_0010, 8);
            for &v in x {
                w.put_signed(v, bps);
            }
        }
    }
    Sub { bits: w }
}

fn utf8_number(v: u64, out: &mut Vec<u8>) {
    if v < 0x80 {
        out.push(v as u8);
        return;
    }
    // number of continuation bytes: the lead byte holds 5, 4, 3 ... payload bits
    let mut cont = 1u32;
    while v >= 1u64 << (5 * cont + 6) {
        cont += 1;
    }
    let mark = (0xFF00u16 >> (cont + 1)) as u8;
    out.push(mark | (v >> (6 * cont)) as u8);
    for i in (0..cont).rev() {
        out.push(0x80 | ((v >> (6 * i)) & 0x3F) as u8);
    }
}

/// Encodes `buf` (1 or 2 channels) as a FLAC file. `fmt` must be 16 or 24 bit; `dither` is the 16-bit dither seed.
pub fn write(buf: &AudioBuffer, fmt: SampleFormat, dither: Option<u32>) -> YamAarResult<Vec<u8>> {
    buf.validate()?;
    let bps: u32 = match fmt {
        SampleFormat::Pcm16 => 16,
        SampleFormat::Pcm24 => 24,
        _ => return Err(YamAarError::Invalid("FLAC holds 16 or 24 bit here".into())),
    };
    let nch = buf.channels.len();
    if nch > 2 {
        return Err(YamAarError::Invalid(
            "FLAC export writes mono or stereo".into(),
        ));
    }
    if buf.sample_rate > 655_350 {
        return Err(YamAarError::Invalid("sample rate too high for FLAC".into()));
    }
    let frames = buf.frames();
    let mut rng = dither.map(DitherRng::new);
    let ints: Vec<Vec<i64>> = (0..nch)
        .map(|c| {
            buf.channels[c]
                .iter()
                .map(|&x| quantize(x, fmt, rng.as_mut()) as i64)
                .collect()
        })
        .collect();
    // MD5 over the interleaved little-endian samples
    let bytes_per = (bps / 8) as usize;
    let mut raw = Vec::with_capacity(frames * nch * bytes_per);
    for i in 0..frames {
        for ch in &ints {
            raw.extend_from_slice(&ch[i].to_le_bytes()[..bytes_per]);
        }
    }
    let digest = md5(&raw);
    drop(raw);

    let mut out_frames: Vec<u8> = Vec::new();
    let (mut min_fs, mut max_fs) = (usize::MAX, 0usize);
    let (mut min_bs, mut max_bs) = (usize::MAX, 0usize);
    let mut start = 0usize;
    let mut number = 0u64;
    while start < frames {
        let n = (frames - start).min(BLOCK);
        let blk: Vec<&[i64]> = ints.iter().map(|c| &c[start..start + n]).collect();
        let mut head = vec![0xFF, 0xF8];
        let bs_code: u8 = if n == BLOCK {
            0b1100
        } else if n <= 256 {
            0b0110
        } else {
            0b0111
        };
        head.push(bs_code << 4); // sample rate from STREAMINFO
        let (assign, subs): (u8, Vec<Sub>) = if nch == 1 {
            (0, vec![encode_subframe(blk[0], bps)])
        } else {
            let (l, r) = (blk[0], blk[1]);
            let mid: Vec<i64> = l.iter().zip(r).map(|(a, b)| (a + b) >> 1).collect();
            let side: Vec<i64> = l.iter().zip(r).map(|(a, b)| a - b).collect();
            let (sl, sr) = (encode_subframe(l, bps), encode_subframe(r, bps));
            let (sm, ss) = (encode_subframe(&mid, bps), encode_subframe(&side, bps + 1));
            let cost = |a: &Sub, b: &Sub| a.bits.len + b.bits.len;
            let opts = [
                (1u8, cost(&sl, &sr)),
                (8, cost(&sl, &ss)),
                (9, cost(&sr, &ss)),
                (10, cost(&sm, &ss)),
            ];
            let best = opts.iter().min_by_key(|o| o.1).unwrap().0;
            match best {
                1 => (1, vec![sl, sr]),
                8 => (8, vec![sl, ss]),
                9 => (9, vec![ss, sr]),
                _ => (10, vec![sm, ss]),
            }
        };
        let size_code: u8 = if bps == 16 { 0b100 } else { 0b110 };
        head.push(assign << 4 | size_code << 1);
        utf8_number(number, &mut head);
        if bs_code == 0b0110 {
            head.push((n - 1) as u8);
        } else if bs_code == 0b0111 {
            head.extend_from_slice(&((n - 1) as u16).to_be_bytes());
        }
        let c8 = crc8(&head);
        head.push(c8);
        let mut body = Bits::default();
        for s in &subs {
            body.append(&s.bits);
        }
        body.align();
        let mut frame = head;
        frame.extend_from_slice(&body.bytes);
        let c16 = crc16(&frame);
        frame.extend_from_slice(&c16.to_be_bytes());
        min_fs = min_fs.min(frame.len());
        max_fs = max_fs.max(frame.len());
        if start + n < frames {
            min_bs = min_bs.min(n); // the last block does not count
        }
        max_bs = max_bs.max(n);
        out_frames.extend(frame);
        start += n;
        number += 1;
    }
    if frames == 0 {
        (min_fs, max_fs) = (0, 0);
    }
    if min_bs == usize::MAX {
        min_bs = max_bs; // a single block
    }
    // STREAMINFO block sizes are 16 or more
    let (min_bs, max_bs) = (min_bs.max(16), max_bs.max(16));
    let mut info = Bits::default();
    info.put(min_bs as u64, 16);
    info.put(max_bs as u64, 16);
    info.put(min_fs as u64, 24);
    info.put(max_fs as u64, 24);
    info.put(buf.sample_rate as u64, 20);
    info.put(nch as u64 - 1, 3);
    info.put(bps as u64 - 1, 5);
    info.put(frames as u64 >> 32, 4);
    info.put(frames as u64 & 0xFFFF_FFFF, 32);
    for b in digest {
        info.put(b as u64, 8);
    }
    let mut file = b"fLaC".to_vec();
    file.extend_from_slice(&[0x80, 0, 0, 34]);
    file.extend_from_slice(&info.bytes);
    file.extend(out_frames);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn tone(frames: usize, ch: usize) -> AudioBuffer {
        let mut b = AudioBuffer::new(44100, ch, frames);
        let mut s = 12345u32;
        for c in 0..ch {
            for i in 0..frames {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (s >> 16) as f32 / 65536.0 - 0.5;
                b.channels[c][i] = 0.5 * (i as f32 * (0.03 + 0.01 * c as f32)).sin() + 0.02 * noise;
            }
        }
        b
    }

    #[test]
    fn md5_matches_the_rfc_vectors() {
        let hex = |d: [u8; 16]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(md5(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            )),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn frame_numbers_use_the_utf8_style_coding() {
        let enc = |v| {
            let mut o = Vec::new();
            utf8_number(v, &mut o);
            o
        };
        assert_eq!(enc(0), [0]);
        assert_eq!(enc(0x7F), [0x7F]);
        assert_eq!(enc(0x80), [0xC2, 0x80]);
        assert_eq!(enc(0x7FF), [0xDF, 0xBF]);
        assert_eq!(enc(0x800), [0xE0, 0xA0, 0x80]);
        assert_eq!(enc(0x10000), [0xF0, 0x90, 0x80, 0x80]);
    }

    #[test]
    fn structure_and_size_are_sane() {
        let b = tone(10_000, 2);
        let f = write(&b, SampleFormat::Pcm16, None).unwrap();
        assert_eq!(&f[..4], b"fLaC");
        assert_eq!(f[4], 0x80);
        assert!(f.len() < 10_000 * 4, "it compresses: {}", f.len());
        assert!(write(&b, SampleFormat::Float32, None).is_err());
        assert!(write(&AudioBuffer::new(44100, 3, 10), SampleFormat::Pcm16, None).is_err());
        // an empty buffer and a one-sample buffer are valid files
        assert!(write(&AudioBuffer::new(44100, 2, 0), SampleFormat::Pcm16, None).is_ok());
        assert!(write(&tone(1, 1), SampleFormat::Pcm24, None).is_ok());
    }

    /// Decodes with the independent ffmpeg and compares the decoded PCM with the PCM the encoder was given.
    /// Returns false (and prints why) when ffmpeg is not installed: that run is NOT VERIFIED.
    fn ffmpeg_roundtrip(b: &AudioBuffer, fmt: SampleFormat, tag: &str) -> bool {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("NOT VERIFIED ({tag}): ffmpeg is not installed");
            return false;
        }
        let dir = std::env::temp_dir().join(format!("yamaar-flac-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.flac");
        std::fs::write(&f, write(b, fmt, None).unwrap()).unwrap();
        let (codec, bytes) = if fmt == SampleFormat::Pcm16 {
            ("s16le", 2)
        } else {
            ("s32le", 4)
        };
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&f)
            .args(["-f", codec, "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{tag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let nch = b.channels.len();
        assert_eq!(out.stdout.len(), b.frames() * nch * bytes, "decoded length");
        for i in 0..b.frames() {
            for c in 0..nch {
                let want = quantize(b.channels[c][i], fmt, None);
                let o = (i * nch + c) * bytes;
                let got = if bytes == 2 {
                    i16::from_le_bytes([out.stdout[o], out.stdout[o + 1]]) as i32
                } else {
                    // ffmpeg widens 24-bit to 32-bit by shifting left 8
                    i32::from_le_bytes([
                        out.stdout[o],
                        out.stdout[o + 1],
                        out.stdout[o + 2],
                        out.stdout[o + 3],
                    ]) >> 8
                };
                assert_eq!(got, want, "{tag}: frame {i} channel {c}");
            }
        }
        // ffmpeg's own integrity check (frame CRCs and the MD5 in STREAMINFO)
        let chk = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&f)
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            chk.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&chk.stderr)
        );
        let _ = std::fs::remove_dir_all(&dir);
        true
    }

    #[test]
    fn ffmpeg_decodes_every_layout_to_exactly_the_same_samples() {
        let mut ran = 0;
        for (frames, ch, fmt, tag) in [
            (20_000usize, 2usize, SampleFormat::Pcm16, "st16"),
            (20_000, 2, SampleFormat::Pcm24, "st24"),
            (9_001, 1, SampleFormat::Pcm16, "mono16"),
            (4096, 2, SampleFormat::Pcm16, "exact"),
            (4097, 2, SampleFormat::Pcm16, "plus1"),
            (100, 2, SampleFormat::Pcm24, "short"),
            (1, 1, SampleFormat::Pcm16, "one"),
        ] {
            if ffmpeg_roundtrip(&tone(frames, ch), fmt, tag) {
                ran += 1;
            }
        }
        // silence (constant subframes) and full-scale square waves (verbatim / large residuals)
        let mut sq = AudioBuffer::new(48000, 2, 6000);
        for i in 0..6000 {
            sq.channels[0][i] = if (i / 7) % 2 == 0 { 1.0 } else { -1.0 };
            sq.channels[1][i] = if (i / 5) % 2 == 0 { -1.0 } else { 1.0 };
        }
        if ffmpeg_roundtrip(&sq, SampleFormat::Pcm16, "square") {
            ran += 1;
        }
        if ffmpeg_roundtrip(
            &AudioBuffer::new(44100, 2, 8000),
            SampleFormat::Pcm24,
            "silence",
        ) {
            ran += 1;
        }
        eprintln!("ffmpeg round trips run: {ran}");
    }
}
