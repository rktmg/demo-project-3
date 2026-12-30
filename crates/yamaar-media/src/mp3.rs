//! MP3 (MPEG-1/2/2.5 Layer III) decoder written from ISO 11172-3 / 13818-3 (no codec library): frame header and side
//! information, the bit reservoir, scale factors (MPEG-1 with `scfsi`, MPEG-2 LSF), Huffman decoding (big values with
//! linbits, count1), requantisation, MS stereo, alias reduction, IMDCT with the four window types (long, start, short,
//! stop; mixed blocks), overlap-add, frequency inversion and the polyphase synthesis filter. ID3v2 tags are skipped; a
//! Xing / Info + LAME header is read for the gapless trim (start `delay + 529`, end as ffmpeg does) and its frame is not
//! decoded. Constant tables are in `mp3_tables.rs`.
//!
//! Intensity stereo is decoded (MPEG-1 and MPEG-2 LSF). NOT decoded: free-format
//! bit rates, CRC checking. Frames whose bit reservoir reaches back before the start
//! of the file decode as silence.
use crate::mp3_tables::*;
use crate::{AudioBuffer, YamAarError, YamAarResult};
use std::sync::OnceLock;

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("MP3: {m}"))
}

// ------------------------------------------------------------------ bit reader

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    fn new(d: &'a [u8]) -> Self {
        Bits { d, pos: 0 }
    }
    fn bit(&mut self) -> u32 {
        let byte = self.d.get(self.pos >> 3).copied().unwrap_or(0);
        let b = (byte >> (7 - (self.pos & 7))) & 1;
        self.pos += 1;
        u32::from(b)
    }
    fn read(&mut self, n: usize) -> u32 {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit();
        }
        v
    }
}

// ------------------------------------------------------------------ Huffman trees

struct Tree {
    nodes: Vec<[i32; 2]>,
}

impl Tree {
    fn build(entries: &[(u16, u8)]) -> Tree {
        let mut nodes = vec![[0i32; 2]];
        for (sym, &(code, len)) in entries.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let mut node = 0usize;
            for b in (0..len).rev() {
                let bit = ((u32::from(code) >> b) & 1) as usize;
                if b == 0 {
                    nodes[node][bit] = -(sym as i32 + 1);
                } else {
                    if nodes[node][bit] == 0 {
                        nodes.push([0, 0]);
                        let n = nodes.len() as i32 - 1;
                        nodes[node][bit] = n;
                    }
                    node = nodes[node][bit] as usize;
                }
            }
        }
        Tree { nodes }
    }
    fn decode(&self, r: &mut Bits) -> Option<usize> {
        let mut node = 0usize;
        loop {
            let nxt = self.nodes[node][r.bit() as usize];
            if nxt < 0 {
                return Some((-nxt - 1) as usize);
            }
            if nxt == 0 {
                return None;
            }
            node = nxt as usize;
        }
    }
}

fn trees() -> &'static Vec<Option<Tree>> {
    static T: OnceLock<Vec<Option<Tree>>> = OnceLock::new();
    T.get_or_init(|| {
        let mut v: Vec<Option<Tree>> = (0..34).map(|_| None).collect();
        let sets: [(usize, &[(u16, u8)]); 15] = [
            (1, &HUFF_1),
            (2, &HUFF_2),
            (3, &HUFF_3),
            (5, &HUFF_5),
            (6, &HUFF_6),
            (7, &HUFF_7),
            (8, &HUFF_8),
            (9, &HUFF_9),
            (10, &HUFF_10),
            (11, &HUFF_11),
            (12, &HUFF_12),
            (13, &HUFF_13),
            (15, &HUFF_15),
            (32, &HUFF_32),
            (33, &HUFF_33),
        ];
        for (i, e) in sets {
            v[i] = Some(Tree::build(e));
        }
        let t16 = Tree::build(&HUFF_16);
        let t24 = Tree::build(&HUFF_24);
        for i in 16..24 {
            v[i] = Some(Tree {
                nodes: t16.nodes.clone(),
            });
        }
        for i in 24..32 {
            v[i] = Some(Tree {
                nodes: t24.nodes.clone(),
            });
        }
        v
    })
}

// ------------------------------------------------------------------ constants

const PRETAB: [u8; 22] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 3, 2, 0,
];
const SLEN: [[u8; 16]; 2] = [
    [0, 0, 0, 0, 3, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4],
    [0, 1, 2, 3, 0, 1, 2, 3, 1, 2, 3, 1, 2, 3, 2, 3],
];
/// MPEG-2 LSF: number of scale factors per partition, `[table][block kind: long, short, mixed][partition]`.
const LSF_NR: [[[usize; 4]; 3]; 6] = [
    [[6, 5, 5, 5], [9, 9, 9, 9], [6, 9, 9, 9]],
    [[6, 5, 7, 3], [9, 9, 12, 6], [6, 9, 12, 6]],
    [[11, 10, 0, 0], [18, 18, 0, 0], [15, 18, 0, 0]],
    // the same three for the right channel of an intensity-stereo frame (`scalefac_compress >> 1`)
    [[7, 7, 7, 0], [12, 12, 12, 0], [6, 15, 12, 0]],
    [[6, 6, 6, 3], [12, 9, 9, 6], [6, 12, 9, 6]],
    [[8, 8, 5, 0], [15, 12, 9, 0], [6, 18, 9, 0]],
];
const BITRATE_1: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const BITRATE_2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

// ------------------------------------------------------------------ header

#[derive(Clone, Copy, Debug)]
struct Header {
    mpeg1: bool,
    /// index into `BAND_LONG` / `BAND_SHORT`
    sr: usize,
    sample_rate: u32,
    channels: usize,
    ms: bool,
    is: bool,
    frame_len: usize,
    crc: bool,
}

impl Header {
    fn spf(&self) -> usize {
        if self.mpeg1 {
            1152
        } else {
            576
        }
    }
    fn side_len(&self) -> usize {
        match (self.mpeg1, self.channels) {
            (true, 2) => 32,
            (true, _) => 17,
            (false, 2) => 17,
            (false, _) => 9,
        }
    }
}

fn parse_header(b: &[u8]) -> Option<Header> {
    if b.len() < 4 || b[0] != 0xFF || b[1] & 0xE0 != 0xE0 {
        return None;
    }
    let ver = (b[1] >> 3) & 3;
    let layer = (b[1] >> 1) & 3;
    if ver == 1 || layer != 1 {
        return None;
    }
    let crc = b[1] & 1 == 0;
    let br = (b[2] >> 4) as usize;
    let sri = ((b[2] >> 2) & 3) as usize;
    if br == 0 || br == 15 || sri == 3 {
        return None;
    }
    let pad = ((b[2] >> 1) & 1) as usize;
    let mode = b[3] >> 6;
    let ext = (b[3] >> 4) & 3;
    let mpeg1 = ver == 3;
    let (sample_rate, sr) = match ver {
        3 => ([44100, 48000, 32000][sri], sri),
        2 => ([22050, 24000, 16000][sri], 3 + sri),
        _ => ([11025, 12000, 8000][sri], 6 + sri),
    };
    let rate = if mpeg1 { BITRATE_1[br] } else { BITRATE_2[br] } * 1000;
    let frame_len = if mpeg1 {
        144 * rate / sample_rate
    } else {
        72 * rate / sample_rate
    } as usize
        + pad;
    Some(Header {
        mpeg1,
        sr,
        sample_rate,
        channels: if mode == 3 { 1 } else { 2 },
        ms: mode == 1 && ext & 2 != 0,
        is: mode == 1 && ext & 1 != 0,
        frame_len,
        crc,
    })
}

// ------------------------------------------------------------------ side information

#[derive(Clone, Copy, Default)]
struct Gr {
    p23: usize,
    big: usize,
    gg: i32,
    sc: usize,
    ws: bool,
    bt: u8,
    mixed: bool,
    tsel: [usize; 3],
    sbg: [i32; 3],
    r0: usize,
    r1: usize,
    preflag: bool,
    sscale: bool,
    c1sel: usize,
}

struct Side {
    mdb: usize,
    scfsi: [[bool; 4]; 2],
    gr: [[Gr; 2]; 2],
}

fn parse_side(h: &Header, d: &[u8]) -> Side {
    let mut r = Bits::new(d);
    let nch = h.channels;
    let ngr = if h.mpeg1 { 2 } else { 1 };
    let mdb = r.read(if h.mpeg1 { 9 } else { 8 }) as usize;
    r.read(if h.mpeg1 {
        if nch == 1 {
            5
        } else {
            3
        }
    } else if nch == 1 {
        1
    } else {
        2
    });
    let mut scfsi = [[false; 4]; 2];
    if h.mpeg1 {
        for ch in 0..nch {
            for band in 0..4 {
                scfsi[ch][band] = r.bit() == 1;
            }
        }
    }
    let mut gr = [[Gr::default(); 2]; 2];
    for g in 0..ngr {
        for ch in 0..nch {
            let mut x = Gr {
                p23: r.read(12) as usize,
                big: r.read(9) as usize,
                gg: r.read(8) as i32,
                sc: r.read(if h.mpeg1 { 4 } else { 9 }) as usize,
                ..Gr::default()
            };
            x.ws = r.bit() == 1;
            if x.ws {
                x.bt = r.read(2) as u8;
                x.mixed = r.bit() == 1;
                x.tsel[0] = r.read(5) as usize;
                x.tsel[1] = r.read(5) as usize;
                for w in 0..3 {
                    x.sbg[w] = r.read(3) as i32;
                }
            } else {
                for t in 0..3 {
                    x.tsel[t] = r.read(5) as usize;
                }
                x.r0 = r.read(4) as usize;
                x.r1 = r.read(3) as usize;
            }
            if h.mpeg1 {
                x.preflag = r.bit() == 1;
            }
            x.sscale = r.bit() == 1;
            x.c1sel = r.bit() as usize;
            gr[g][ch] = x;
        }
    }
    Side { mdb, scfsi, gr }
}

// ------------------------------------------------------------------ scale factors

#[derive(Clone, Copy, Default)]
struct Sf {
    l: [u8; 22],
    /// `[sfb][window]`
    s: [[u8; 3]; 13],
}

/// Reads the scale factors of one granule / channel (`part2`); returns them and the number of bits used.
fn read_sf(
    r: &mut Bits,
    h: &Header,
    g: &Gr,
    scfsi: &[bool; 4],
    prev: &Sf,
    second: bool,
    intensity_right: bool,
) -> (Sf, usize) {
    let start = r.pos;
    let mut sf = Sf::default();
    let short = g.ws && g.bt == 2;
    // long bands below 36 lines (mixed blocks)
    let n_long_mixed = BAND_LONG[h.sr].iter().position(|&e| e == 36).unwrap_or(8);
    if h.mpeg1 {
        let (s1, s2) = (SLEN[0][g.sc] as usize, SLEN[1][g.sc] as usize);
        if short {
            if g.mixed {
                for i in 0..8 {
                    sf.l[i] = r.read(s1) as u8;
                }
                for sfb in 3..12 {
                    for w in 0..3 {
                        sf.s[sfb][w] = r.read(if sfb < 6 { s1 } else { s2 }) as u8;
                    }
                }
            } else {
                for sfb in 0..12 {
                    for w in 0..3 {
                        sf.s[sfb][w] = r.read(if sfb < 6 { s1 } else { s2 }) as u8;
                    }
                }
            }
        } else {
            let groups = [(0, 6), (6, 11), (11, 16), (16, 21)];
            for (gi, &(a, b)) in groups.iter().enumerate() {
                if second && scfsi[gi] {
                    sf.l[a..b].copy_from_slice(&prev.l[a..b]);
                } else {
                    let n = if gi < 2 { s1 } else { s2 };
                    for i in a..b {
                        sf.l[i] = r.read(n) as u8;
                    }
                }
            }
        }
    } else {
        let sc = g.sc;
        let (tab, slen): (usize, [usize; 4]) = if intensity_right {
            // the right channel of an intensity-stereo frame has its own layout (ISO 13818-3)
            let s = sc >> 1;
            if s < 180 {
                (3, [s / 36, (s % 36) / 6, (s % 36) % 6, 0])
            } else if s < 244 {
                let s = s - 180;
                (4, [(s & 63) >> 4, (s & 15) >> 2, s & 3, 0])
            } else {
                let s = s - 244;
                (5, [s / 3, s % 3, 0, 0])
            }
        } else if sc < 400 {
            (0, [(sc >> 4) / 5, (sc >> 4) % 5, (sc & 15) >> 2, sc & 3])
        } else if sc < 500 {
            let s = sc - 400;
            (1, [(s >> 2) / 5, (s >> 2) % 5, s & 3, 0])
        } else {
            let s = sc - 500;
            (2, [s / 3, s % 3, 0, 0])
        };
        let kind = if !short {
            0
        } else if g.mixed {
            2
        } else {
            1
        };
        let nr = LSF_NR[tab][kind];
        // slots in transmission order: Long(sfb) or Short(sfb, window)
        let mut slots: Vec<(bool, usize, usize)> = Vec::new();
        if !short {
            for i in 0..21 {
                slots.push((true, i, 0));
            }
        } else {
            let nl = if g.mixed { n_long_mixed.min(6) } else { 0 };
            for i in 0..nl {
                slots.push((true, i, 0));
            }
            for sfb in (if g.mixed { 3 } else { 0 })..12 {
                for w in 0..3 {
                    slots.push((false, sfb, w));
                }
            }
        }
        let mut at = 0;
        for p in 0..4 {
            for _ in 0..nr[p] {
                if at >= slots.len() {
                    break;
                }
                let v = r.read(slen[p]) as u8;
                let (is_long, a, w) = slots[at];
                if is_long {
                    sf.l[a] = v;
                } else {
                    sf.s[a][w] = v;
                }
                at += 1;
            }
        }
    }
    (sf, r.pos - start)
}

// ------------------------------------------------------------------ Huffman data

fn read_pairs(r: &mut Bits, g: &Gr, h: &Header, end: usize, is: &mut [i32; 576]) -> usize {
    let bl = &BAND_LONG[h.sr];
    let big2 = (g.big * 2).min(576);
    let (r0e, r1e) = if g.ws {
        let e0 = if g.bt == 2 {
            3 * BAND_SHORT[h.sr][3] as usize
        } else {
            bl[8] as usize
        };
        (e0, 576)
    } else {
        let a = bl[(g.r0 + 1).min(22)] as usize;
        let b = bl[(g.r0 + g.r1 + 2).min(22)] as usize;
        (a, b)
    };
    let bounds = [0, r0e.min(big2), r1e.min(big2).max(r0e.min(big2)), big2];
    let trees = trees();
    for reg in 0..3 {
        let t = g.tsel[reg];
        let (lo, hi) = (bounds[reg], bounds[reg + 1]);
        if t == 0 || t == 4 || t == 14 || t >= 32 {
            continue; // table 0 reads nothing (lines stay zero); 4 and 14 are unused
        }
        let Some(tree) = trees[t].as_ref() else {
            continue;
        };
        let (xlen, linbits) = TABLE_SHAPE[t];
        let (xlen, linbits) = (xlen as usize, linbits as usize);
        let mut i = lo;
        while i < hi {
            if r.pos >= end {
                return i;
            }
            let Some(sym) = tree.decode(r) else {
                return i;
            };
            let (mut x, mut y) = ((sym / xlen) as i32, (sym % xlen) as i32);
            if x == 15 && linbits > 0 {
                x += r.read(linbits) as i32;
            }
            if x != 0 && r.bit() == 1 {
                x = -x;
            }
            if y == 15 && linbits > 0 {
                y += r.read(linbits) as i32;
            }
            if y != 0 && r.bit() == 1 {
                y = -y;
            }
            is[i] = x;
            if i + 1 < 576 {
                is[i + 1] = y;
            }
            i += 2;
        }
    }
    big2
}

fn read_count1(r: &mut Bits, g: &Gr, end: usize, from: usize, is: &mut [i32; 576]) {
    let Some(tree) = trees()[32 + g.c1sel].as_ref() else {
        return;
    };
    let mut i = from;
    while i + 4 <= 576 && r.pos < end {
        let Some(sym) = tree.decode(r) else {
            return;
        };
        let mut q = [0i32; 4];
        for (k, qk) in q.iter_mut().enumerate() {
            if sym >> (3 - k) & 1 == 1 {
                *qk = if r.bit() == 1 { -1 } else { 1 };
            }
        }
        if r.pos > end {
            return; // the last quadruple ran past the granule: dropped
        }
        is[i..i + 4].copy_from_slice(&q);
        i += 4;
    }
}

// ------------------------------------------------------------------ requantisation

struct Chan {
    /// long-block lines (also the long part of mixed blocks)
    xr: [f64; 576],
    /// short-block lines `[window][line]`
    xs: [[f64; 192]; 3],
    bt: u8,
    mixed: bool,
    short: bool,
}

fn requant(h: &Header, g: &Gr, sf: &Sf, is: &[i32; 576]) -> Chan {
    let mut c = Chan {
        xr: [0.0; 576],
        xs: [[0.0; 192]; 3],
        bt: if g.ws { g.bt } else { 0 },
        mixed: g.ws && g.bt == 2 && g.mixed,
        short: g.ws && g.bt == 2,
    };
    let mult = if g.sscale { 1.0 } else { 0.5 };
    let base = 0.25 * f64::from(g.gg - 210);
    let pre = if g.preflag { 1.0 } else { 0.0 };
    let val = |v: i32, exp: f64| -> f64 {
        if v == 0 {
            return 0.0;
        }
        let a = f64::from(v.unsigned_abs()).powf(4.0 / 3.0) * (base + exp).exp2();
        if v < 0 {
            -a
        } else {
            a
        }
    };
    let bl = &BAND_LONG[h.sr];
    if !c.short || c.mixed {
        let nb = if c.mixed {
            bl.iter().position(|&e| e == 36).unwrap_or(8)
        } else {
            22
        };
        for sfb in 0..nb {
            let e = -mult * (f64::from(sf.l[sfb]) + pre * f64::from(PRETAB[sfb]));
            for i in bl[sfb] as usize..bl[sfb + 1] as usize {
                c.xr[i] = val(is[i], e);
            }
        }
    }
    if c.short {
        let bs = &BAND_SHORT[h.sr];
        let first = if c.mixed { 3 } else { 0 };
        for sfb in first..13 {
            let (w0, w1) = (bs[sfb] as usize, bs[sfb + 1] as usize);
            let width = w1 - w0;
            for w in 0..3 {
                let e = -2.0 * f64::from(g.sbg[w]) - mult * f64::from(sf.s[sfb][w]);
                for k in 0..width {
                    let idx = 3 * w0 + w * width + k;
                    c.xs[w][w0 + k] = val(is[idx], e);
                }
            }
        }
    }
    c
}

// ------------------------------------------------------------------ IMDCT and synthesis

struct Tables {
    cos36: [[f64; 18]; 36],
    cos12: [[f64; 6]; 12],
    win: [[f64; 36]; 4],
    win12: [f64; 12],
    mat: [[f64; 32]; 64],
    d: [f64; 512],
    cs: [f64; 8],
    ca: [f64; 8],
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        use std::f64::consts::PI;
        let mut t = Tables {
            cos36: [[0.0; 18]; 36],
            cos12: [[0.0; 6]; 12],
            win: [[0.0; 36]; 4],
            win12: [0.0; 12],
            mat: [[0.0; 32]; 64],
            d: [0.0; 512],
            cs: [0.0; 8],
            ca: [0.0; 8],
        };
        for i in 0..36 {
            for k in 0..18 {
                t.cos36[i][k] = (PI / 72.0 * (2 * i + 1 + 18) as f64 * (2 * k + 1) as f64).cos();
            }
        }
        for i in 0..12 {
            for k in 0..6 {
                t.cos12[i][k] = (PI / 24.0 * (2 * i + 1 + 6) as f64 * (2 * k + 1) as f64).cos();
            }
            t.win12[i] = (PI / 12.0 * (i as f64 + 0.5)).sin();
        }
        for i in 0..36 {
            let s36 = (PI / 36.0 * (i as f64 + 0.5)).sin();
            t.win[0][i] = s36;
            t.win[1][i] = match i {
                0..=17 => s36,
                18..=23 => 1.0,
                24..=29 => (PI / 12.0 * ((i - 18) as f64 + 0.5)).sin(),
                _ => 0.0,
            };
            t.win[3][i] = match i {
                0..=5 => 0.0,
                6..=11 => (PI / 12.0 * ((i - 6) as f64 + 0.5)).sin(),
                12..=17 => 1.0,
                _ => s36,
            };
        }
        for i in 0..64 {
            for k in 0..32 {
                t.mat[i][k] = (((16 + i) * (2 * k + 1)) as f64 * PI / 64.0).cos();
            }
        }
        for i in 0..257 {
            let v = f64::from(ENWINDOW[i]) / 65536.0;
            t.d[i] = v;
            if i != 0 && i < 512 {
                t.d[512 - i] = if i & 63 != 0 { -v } else { v };
            }
        }
        let ci = [
            -0.6, -0.535, -0.33, -0.185, -0.095, -0.041, -0.0142, -0.0037,
        ];
        for i in 0..8 {
            let q: f64 = 1.0 + ci[i] * ci[i];
            t.cs[i] = 1.0 / q.sqrt();
            t.ca[i] = ci[i] / q.sqrt();
        }
        t
    })
}

struct ChanState {
    overlap: [[f64; 18]; 32],
    v: Vec<f64>,
}

impl ChanState {
    fn new() -> Self {
        ChanState {
            overlap: [[0.0; 18]; 32],
            v: vec![0.0; 1024],
        }
    }
}

/// Alias reduction, IMDCT + overlap, frequency inversion, polyphase synthesis: 576 samples.
fn synth_granule(c: &Chan, st: &mut ChanState, out: &mut Vec<f32>) {
    let t = tables();
    let mut xr = c.xr;
    if !c.short || c.mixed {
        let boundaries = if c.mixed { 1 } else { 31 };
        for sb in 1..=boundaries {
            for i in 0..8 {
                let lo = xr[18 * sb - 1 - i];
                let hi = xr[18 * sb + i];
                xr[18 * sb - 1 - i] = lo * t.cs[i] - hi * t.ca[i];
                xr[18 * sb + i] = hi * t.cs[i] + lo * t.ca[i];
            }
        }
    }
    // subband samples `sbs[sb][time]`
    let mut sbs = [[0.0f64; 18]; 32];
    for sb in 0..32 {
        let mut y = [0.0f64; 36];
        let short_sb = c.short && !(c.mixed && sb < 2);
        if short_sb {
            for w in 0..3 {
                for i in 0..12 {
                    let mut s = 0.0;
                    for k in 0..6 {
                        s += c.xs[w][sb * 6 + k] * t.cos12[i][k];
                    }
                    y[6 + 6 * w + i] += s * t.win12[i];
                }
            }
        } else {
            let wt = if c.mixed && sb < 2 { 0 } else { c.bt as usize };
            for i in 0..36 {
                let mut s = 0.0;
                for k in 0..18 {
                    s += xr[sb * 18 + k] * t.cos36[i][k];
                }
                y[i] = s * t.win[wt][i];
            }
        }
        for i in 0..18 {
            sbs[sb][i] = y[i] + st.overlap[sb][i];
            st.overlap[sb][i] = y[18 + i];
        }
        if sb & 1 == 1 {
            for i in (1..18).step_by(2) {
                sbs[sb][i] = -sbs[sb][i];
            }
        }
    }
    // polyphase synthesis
    for ts in 0..18 {
        st.v.copy_within(0..960, 64);
        for i in 0..64 {
            let mut s = 0.0;
            for k in 0..32 {
                s += t.mat[i][k] * sbs[k][ts];
            }
            st.v[i] = s;
        }
        let mut u = [0.0f64; 512];
        for i in 0..8 {
            for j in 0..32 {
                u[i * 64 + j] = st.v[i * 128 + j];
                u[i * 64 + 32 + j] = st.v[i * 128 + 96 + j];
            }
        }
        for j in 0..32 {
            let mut s = 0.0;
            for i in 0..16 {
                s += u[j + 32 * i] * t.d[j + 32 * i];
            }
            out.push(s as f32);
        }
    }
}

// ------------------------------------------------------------------ stream

struct Gapless {
    delay: usize,
    padding: usize,
    frames: usize,
}

/// Xing / Info (and LAME) header of the first frame, if it is one.
fn xing(h: &Header, frame: &[u8]) -> Option<Option<Gapless>> {
    let at = 4 + if h.crc { 2 } else { 0 } + h.side_len();
    let tag = frame.get(at..at + 4)?;
    if tag != b"Xing" && tag != b"Info" {
        return None;
    }
    let flags = u32::from_be_bytes(frame.get(at + 4..at + 8)?.try_into().ok()?);
    let mut p = at + 8;
    let mut frames = 0usize;
    if flags & 1 != 0 {
        frames = u32::from_be_bytes(frame.get(p..p + 4)?.try_into().ok()?) as usize;
        p += 4;
    }
    if flags & 2 != 0 {
        p += 4;
    }
    if flags & 4 != 0 {
        p += 100;
    }
    if flags & 8 != 0 {
        p += 4;
    }
    let g = (|| {
        let lame = frame.get(p..p + 36)?;
        if &lame[..4] != b"LAME" && &lame[..4] != b"Lavf" && &lame[..4] != b"Lavc" {
            return None;
        }
        let d = &lame[21..24];
        Some(Gapless {
            delay: (usize::from(d[0]) << 4) | (usize::from(d[1]) >> 4),
            padding: ((usize::from(d[1]) & 15) << 8) | usize::from(d[2]),
            frames,
        })
    })();
    Some(g)
}

fn skip_id3(b: &[u8]) -> usize {
    if b.len() >= 10 && &b[..3] == b"ID3" {
        let size = (usize::from(b[6] & 0x7F) << 21)
            | (usize::from(b[7] & 0x7F) << 14)
            | (usize::from(b[8] & 0x7F) << 7)
            | usize::from(b[9] & 0x7F);
        let footer = if b[5] & 0x10 != 0 { 10 } else { 0 };
        return (10 + size + footer).min(b.len());
    }
    0
}

/// Decodes an MP3 file.
pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let mut pos = skip_id3(bytes);
    let mut first: Option<Header> = None;
    let mut out: Vec<Vec<f32>> = Vec::new();
    let mut states: Vec<ChanState> = Vec::new();
    let mut reservoir: Vec<u8> = Vec::new();
    let mut gapless: Option<Gapless> = None;
    let mut n_frames = 0usize;
    while pos + 4 <= bytes.len() {
        let Some(h) = parse_header(&bytes[pos..]) else {
            pos += 1;
            continue;
        };
        if pos + h.frame_len > bytes.len() {
            break;
        }
        // a real frame is followed by another header (or the end of the data)
        let next = pos + h.frame_len;
        if next + 4 <= bytes.len() && parse_header(&bytes[next..]).is_none() && first.is_none() {
            pos += 1;
            continue;
        }
        if let Some(f) = first {
            if f.sample_rate != h.sample_rate || f.channels != h.channels {
                pos += h.frame_len;
                continue;
            }
        }
        let frame = &bytes[pos..next];
        if first.is_none() {
            first = Some(h);
            out = vec![Vec::new(); h.channels];
            states = (0..h.channels).map(|_| ChanState::new()).collect();
            if let Some(g) = xing(&h, frame) {
                gapless = g;
                pos = next;
                continue; // the tag frame carries no audio
            }
        }
        decode_frame(&h, frame, &mut reservoir, &mut states, &mut out);
        n_frames += 1;
        pos = next;
    }
    let Some(h) = first else {
        return Err(bad("no MP3 frames found"));
    };
    if n_frames == 0 {
        return Err(bad("no audio frames"));
    }
    if let Some(g) = gapless {
        let total = out[0].len();
        let start = (g.delay + 529).min(total);
        let end = if g.frames > 0 {
            (g.frames * h.spf() + 529).saturating_sub(g.padding)
        } else {
            total
        }
        .clamp(start, total);
        for ch in &mut out {
            ch.truncate(end);
            ch.drain(..start);
        }
    }
    Ok(AudioBuffer {
        sample_rate: h.sample_rate,
        channels: out,
    })
}

fn decode_frame(
    h: &Header,
    frame: &[u8],
    reservoir: &mut Vec<u8>,
    states: &mut [ChanState],
    out: &mut [Vec<f32>],
) {
    let nch = h.channels;
    let ngr = if h.mpeg1 { 2 } else { 1 };
    let hl = 4 + if h.crc { 2 } else { 0 };
    let side_end = hl + h.side_len();
    if frame.len() < side_end {
        return;
    }
    let side = parse_side(h, &frame[hl..side_end]);
    let main = &frame[side_end..];
    if side.mdb > reservoir.len() {
        // the data this frame needs came before the start of the stream: silence
        for ch in out.iter_mut() {
            ch.extend(std::iter::repeat_n(0.0, 576 * ngr));
        }
        reservoir.extend_from_slice(main);
        trim(reservoir);
        return;
    }
    let mut buf = reservoir[reservoir.len() - side.mdb..].to_vec();
    buf.extend_from_slice(main);
    reservoir.extend_from_slice(main);
    trim(reservoir);
    let mut pos_bits = 0usize;
    let mut prev_sf = [Sf::default(); 2];
    for gi in 0..ngr {
        let mut chans: Vec<Chan> = Vec::with_capacity(nch);
        for ch in 0..nch {
            let g = &side.gr[gi][ch];
            let end = pos_bits + g.p23;
            let mut r = Bits::new(&buf);
            r.pos = pos_bits;
            let intens = h.is && !h.mpeg1 && ch == 1;
            let (sf, used) = read_sf(&mut r, h, g, &side.scfsi[ch], &prev_sf[ch], gi == 1, intens);
            prev_sf[ch] = sf;
            let mut is = [0i32; 576];
            let _ = used;
            let lines = read_pairs(&mut r, g, h, end, &mut is);
            read_count1(&mut r, g, end, lines, &mut is);
            chans.push(requant(h, g, &sf, &is));
            pos_bits = end;
        }
        if h.is && nch == 2 {
            let (a, b) = chans.split_at_mut(1);
            intensity(h, &side.gr[gi][1], &prev_sf[1], &mut a[0], &mut b[0]);
        } else if h.ms && nch == 2 {
            let (a, b) = chans.split_at_mut(1);
            let (l, r) = (&mut a[0], &mut b[0]);
            let k = std::f64::consts::FRAC_1_SQRT_2;
            for i in 0..576 {
                let (m, s) = (l.xr[i], r.xr[i]);
                l.xr[i] = (m + s) * k;
                r.xr[i] = (m - s) * k;
            }
            for w in 0..3 {
                for i in 0..192 {
                    let (m, s) = (l.xs[w][i], r.xs[w][i]);
                    l.xs[w][i] = (m + s) * k;
                    r.xs[w][i] = (m - s) * k;
                }
            }
        }
        for (ch, c) in chans.iter().enumerate() {
            synth_granule(c, &mut states[ch], &mut out[ch]);
        }
    }
}

/// Intensity stereo (with M/S below the intensity region when the header enables both), as ISO 11172-3 / 13818-3 describe and
/// ffmpeg's `compute_stereo` does it: from the top band down, while the right channel is all zero, the band takes its left/right
/// split from the right channel's scale factor (the "is_pos"); the first non-zero right band and everything below it is plain
/// (or M/S) stereo. A position the standard marks illegal (7 in MPEG-1, 16+ in LSF) counts as "not intensity".
fn intensity(h: &Header, g1: &Gr, sf1: &Sf, l: &mut Chan, r: &mut Chan) {
    use std::f64::consts::{FRAC_1_SQRT_2, PI};
    let lsf_scale = if h.mpeg1 { 0 } else { g1.sc & 1 };
    // (left factor, right factor) of an is_pos, None when illegal
    let pos = |v: u8| -> Option<(f64, f64)> {
        let v = usize::from(v);
        if h.mpeg1 {
            if v >= 7 {
                return None;
            }
            let t = (v as f64 * PI / 12.0).tan();
            Some((t / (1.0 + t), 1.0 / (1.0 + t)))
        } else {
            if v >= 16 {
                return None;
            }
            let i0 = (-(lsf_scale as f64 + 1.0) / 4.0).exp2();
            Some(if v == 0 {
                (1.0, 1.0)
            } else if v & 1 == 1 {
                (i0.powi(v.div_ceil(2) as i32), 1.0)
            } else {
                (1.0, i0.powi((v / 2) as i32))
            })
        }
    };
    let ms = |a: &mut f64, b: &mut f64, on: bool| {
        if on {
            let (m, s) = (*a, *b);
            *a = (m + s) * FRAC_1_SQRT_2;
            *b = (m - s) * FRAC_1_SQRT_2;
        }
    };
    let short = r.short;
    let mut found = [false; 3];
    if short {
        let bs = &BAND_SHORT[h.sr];
        let first = if r.mixed { 3 } else { 0 };
        for sfb in (first..=12).rev() {
            let (w0, w1) = (bs[sfb] as usize, bs[sfb + 1] as usize);
            for w in (0..3).rev() {
                let mut plain = true;
                if !found[w] {
                    if r.xs[w][w0..w1].iter().any(|&v| v != 0.0) {
                        found[w] = true;
                    } else if let Some((kl, kr)) = pos(sf1.s[sfb.min(11)][w]) {
                        for i in w0..w1 {
                            let x = l.xs[w][i];
                            l.xs[w][i] = x * kl;
                            r.xs[w][i] = x * kr;
                        }
                        plain = false;
                    }
                }
                if plain {
                    for i in w0..w1 {
                        let (mut a, mut b) = (l.xs[w][i], r.xs[w][i]);
                        ms(&mut a, &mut b, h.ms);
                        l.xs[w][i] = a;
                        r.xs[w][i] = b;
                    }
                }
            }
        }
    }
    let bl = &BAND_LONG[h.sr];
    let nlong = if !short {
        22
    } else if r.mixed {
        bl.iter().position(|&e| e == 36).unwrap_or(8)
    } else {
        0
    };
    let mut any = found[0] || found[1] || found[2];
    for sfb in (0..nlong).rev() {
        let (a0, a1) = (bl[sfb] as usize, bl[sfb + 1] as usize);
        let mut plain = true;
        if !any {
            if r.xr[a0..a1].iter().any(|&v| v != 0.0) {
                any = true;
            } else if let Some((kl, kr)) = pos(sf1.l[sfb.min(20)]) {
                for i in a0..a1 {
                    let x = l.xr[i];
                    l.xr[i] = x * kl;
                    r.xr[i] = x * kr;
                }
                plain = false;
            }
        }
        if plain {
            for i in a0..a1 {
                let (mut a, mut b) = (l.xr[i], r.xr[i]);
                ms(&mut a, &mut b, h.ms);
                l.xr[i] = a;
                r.xr[i] = b;
            }
        }
    }
}

fn trim(r: &mut Vec<u8>) {
    if r.len() > 1024 {
        r.drain(..r.len() - 1024);
    }
}
