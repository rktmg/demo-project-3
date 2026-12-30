//! AAC decoder (ISO 14496-3 "AAC-LC", Main profile including its backward-adaptive prediction) written from the standard, no codec library:
//! ADTS streams and MP4 / M4A files (`ftyp`/`moov`/`mdat`: `esds` AudioSpecificConfig, `stsz`/`stsc`/`stco`/`co64` sample
//! table, `elst` start skip). Raw data blocks with SCE / CPE / LFE / DSE / PCE / FIL elements; section data, scale factors,
//! Huffman spectra (codebooks 1-11 with escape), pulse data, perceptual noise substitution, M/S and intensity stereo, TNS,
//! the sine and Kaiser-Bessel-derived windows, long / start / eight short / stop window sequences, IMDCT (FFT based, from
//! `vorbis::Imdct`) and overlap-add. Output is `f32` in -1..1 (one 1024-sample frame per raw data block).
//!
//! NOT decoded: SBR / PS (an HE-AAC stream plays its core at half the rate), SSR gain control, LTP verified only for single
//! channels (channel pairs with common_window: from the standard, unverified),
//! coupling channels (CCE), 960-sample frames, `num_raw_blocks > 0` ADTS frames; more than two channels come out in element
//! order (no re-ordering). A frame that uses an unsupported tool decodes as silence. Constant tables are in `aac_tables.rs`.
use crate::aac_tables::*;
use crate::vorbis::Imdct;
use crate::{AudioBuffer, YamAarError, YamAarResult};
use std::sync::OnceLock;

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("AAC: {m}"))
}

const SAMPLE_RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];
const TNS_MAX_BANDS_LONG: [usize; 13] = [31, 31, 34, 40, 42, 51, 46, 46, 42, 42, 42, 39, 39];
const TNS_MAX_BANDS_SHORT: [usize; 13] = [9, 9, 10, 14, 14, 14, 14, 14, 14, 14, 14, 14, 14];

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
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.bit();
        }
        v
    }
    fn align(&mut self) {
        self.pos = (self.pos + 7) & !7;
    }
    fn overrun(&self) -> bool {
        self.pos > self.d.len() * 8
    }
}

// ------------------------------------------------------------------ Huffman

struct Tree {
    nodes: Vec<[i32; 2]>,
}

impl Tree {
    fn build(entries: impl Iterator<Item = (u32, u8)>) -> Tree {
        let mut nodes = vec![[0i32; 2]];
        for (sym, (code, len)) in entries.enumerate() {
            if len == 0 {
                continue;
            }
            let mut node = 0usize;
            for b in (0..len).rev() {
                let bit = ((code >> b) & 1) as usize;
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
            if r.overrun() {
                return None;
            }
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

struct Trees {
    spec: Vec<Tree>, // index 0 = codebook 1
    sf: Tree,
}

fn trees() -> &'static Trees {
    static T: OnceLock<Trees> = OnceLock::new();
    T.get_or_init(|| {
        let b = |t: &[(u16, u8)]| Tree::build(t.iter().map(|&(c, l)| (u32::from(c), l)));
        Trees {
            spec: vec![
                b(&SPEC_1),
                b(&SPEC_2),
                b(&SPEC_3),
                b(&SPEC_4),
                b(&SPEC_5),
                b(&SPEC_6),
                b(&SPEC_7),
                b(&SPEC_8),
                b(&SPEC_9),
                b(&SPEC_10),
                b(&SPEC_11),
            ],
            sf: Tree::build(SCALEFACTOR.iter().copied()),
        }
    })
}

// ------------------------------------------------------------------ windows

struct Win {
    long: [Vec<f32>; 2],  // [shape] 2048 samples
    short: [Vec<f32>; 2], // 256 samples
    imdct_long: Imdct,
    imdct_short: Imdct,
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

fn kbd(n: usize, alpha: f64) -> Vec<f32> {
    let half = n / 2;
    let kern: Vec<f64> = (0..=half)
        .map(|j| {
            let t = 2.0 * j as f64 / half as f64 - 1.0;
            bessel_i0(std::f64::consts::PI * alpha * (1.0 - t * t).max(0.0).sqrt())
        })
        .collect();
    let total: f64 = kern.iter().sum();
    let mut w = vec![0f32; n];
    let mut acc = 0.0;
    for i in 0..half {
        acc += kern[i];
        let v = (acc / total).sqrt() as f32;
        w[i] = v;
        w[n - 1 - i] = v;
    }
    w
}

fn sine(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (std::f64::consts::PI * (i as f64 + 0.5) / n as f64).sin() as f32)
        .collect()
}

fn win() -> &'static Win {
    static W: OnceLock<Win> = OnceLock::new();
    W.get_or_init(|| Win {
        long: [sine(2048), kbd(2048, 4.0)],
        short: [sine(256), kbd(256, 6.0)],
        imdct_long: Imdct::new(2048),
        imdct_short: Imdct::new(256),
    })
}

// ------------------------------------------------------------------ element parsing

const ONLY_LONG: u8 = 0;
const LONG_START: u8 = 1;
const EIGHT_SHORT: u8 = 2;
const NOISE_BT: u8 = 13;
const INTENSITY_BT2: u8 = 14;
const INTENSITY_BT: u8 = 15;

/// Long-term prediction parameters of one channel (`ltp_data()`).
#[derive(Clone, Copy)]
struct Ltp {
    present: bool,
    lag: usize,
    coef: f32,
    used: [bool; 40],
}

const LTP_COEF: [f32; 8] = [
    0.570829, 0.696616, 0.813004, 0.911304, 0.984900, 1.067894, 1.194601, 1.369533,
];

fn read_ltp(r: &mut Bits, max_sfb: usize) -> Ltp {
    let mut l = Ltp {
        present: true,
        lag: r.read(11) as usize,
        coef: LTP_COEF[r.read(3) as usize],
        used: [false; 40],
    };
    for s in 0..max_sfb.min(40) {
        l.used[s] = r.bit() == 1;
    }
    l
}

#[derive(Clone, Copy)]
struct Info {
    seq: u8,
    shape: u8,
    max_sfb: usize,
    ngroups: usize,
    glen: [usize; 8],
    pred_present: bool,
    pred_reset_group: usize,
    pred_used: [bool; 64],
    /// `[0]` the channel's own data; `[1]` the second channel's when the pair shares one `ics_info` (common_window)
    ltp: [Ltp; 2],
}

impl Default for Info {
    fn default() -> Self {
        Info {
            seq: 0,
            shape: 0,
            max_sfb: 0,
            ngroups: 0,
            glen: [0; 8],
            pred_present: false,
            pred_reset_group: 0,
            pred_used: [false; 64],
            ltp: [Ltp {
                present: false,
                lag: 0,
                coef: 0.0,
                used: [false; 40],
            }; 2],
        }
    }
}

#[derive(Clone, Copy, Default)]
struct TnsFilter {
    len: usize,
    order: usize,
    down: bool,
    lpc: [f32; 12],
}

#[derive(Clone, Default)]
struct Tns {
    present: bool,
    n: [usize; 8],
    f: [[TnsFilter; 3]; 8],
}

struct Ics {
    info: Info,
    cb: [[u8; 64]; 8],
    sf: [[i32; 64]; 8],
    tns: Tns,
    spec: Vec<f32>,
    /// which of `info.ltp` belongs to this channel
    ltp_sel: usize,
}

struct Ctx {
    sr: usize,
    main: bool,
    ltp: bool,
    rng: u32,
}

impl Ctx {
    fn swb(&self, info: &Info) -> &'static [u16] {
        if info.seq == EIGHT_SHORT {
            SWB_128[self.sr]
        } else {
            SWB_1024[self.sr]
        }
    }
}

fn read_info(r: &mut Bits, ctx: &Ctx, common: bool) -> YamAarResult<Info> {
    r.bit();
    let seq = r.read(2) as u8;
    let shape = r.bit() as u8;
    let mut info = Info {
        seq,
        shape,
        ..Info::default()
    };
    if seq == EIGHT_SHORT {
        info.max_sfb = r.read(4) as usize;
        let grouping = r.read(7);
        info.ngroups = 1;
        info.glen[0] = 1;
        for i in 0..7 {
            if grouping >> (6 - i) & 1 == 1 {
                info.glen[info.ngroups - 1] += 1;
            } else {
                info.glen[info.ngroups] = 1;
                info.ngroups += 1;
            }
        }
    } else {
        info.max_sfb = r.read(6) as usize;
        info.ngroups = 1;
        info.glen[0] = 1;
        if r.bit() == 1 {
            if ctx.ltp {
                if r.bit() == 1 {
                    info.ltp[0] = read_ltp(r, info.max_sfb);
                }
                if common && r.bit() == 1 {
                    info.ltp[1] = read_ltp(r, info.max_sfb);
                }
            } else if !ctx.main {
                return Err(bad("predictor data in an AAC-LC stream"));
            } else {
                info.pred_present = true;
                if r.bit() == 1 {
                    info.pred_reset_group = r.read(5) as usize;
                }
                let pmax = PRED_SFB_MAX.get(ctx.sr).copied().unwrap_or(0);
                for s in 0..info.max_sfb.min(pmax) {
                    info.pred_used[s] = r.bit() == 1;
                }
            }
        }
    }
    if info.max_sfb + 1 > ctx.swb(&info).len() {
        return Err(bad("max_sfb is larger than the band table"));
    }
    Ok(info)
}

fn read_sections(r: &mut Bits, info: &Info, cb: &mut [[u8; 64]; 8]) -> YamAarResult<()> {
    let (bits, esc) = if info.seq == EIGHT_SHORT {
        (3, 7)
    } else {
        (5, 31)
    };
    for g in 0..info.ngroups {
        let mut k = 0;
        while k < info.max_sfb {
            let c = r.read(4) as u8;
            let mut len = 0usize;
            loop {
                let inc = r.read(bits) as usize;
                len += inc;
                if inc != esc {
                    break;
                }
            }
            if k + len > info.max_sfb || len == 0 || r.overrun() {
                return Err(bad("bad section"));
            }
            for s in k..k + len {
                cb[g][s] = c;
            }
            k += len;
        }
    }
    Ok(())
}

fn read_scalefactors(
    r: &mut Bits,
    info: &Info,
    global_gain: i32,
    cb: &[[u8; 64]; 8],
    sf: &mut [[i32; 64]; 8],
) -> YamAarResult<()> {
    let t = trees();
    let mut scale = global_gain;
    let mut noise = global_gain - 90;
    let mut is_pos = 0i32;
    let mut first_noise = true;
    for g in 0..info.ngroups {
        for s in 0..info.max_sfb {
            match cb[g][s] {
                0 => {}
                INTENSITY_BT | INTENSITY_BT2 => {
                    let d = t.sf.decode(r).ok_or_else(|| bad("scale factor code"))? as i32 - 60;
                    is_pos += d;
                    sf[g][s] = is_pos;
                }
                NOISE_BT => {
                    if first_noise {
                        first_noise = false;
                        noise += r.read(9) as i32 - 256;
                    } else {
                        noise +=
                            t.sf.decode(r).ok_or_else(|| bad("scale factor code"))? as i32 - 60;
                    }
                    sf[g][s] = noise;
                }
                _ => {
                    scale += t.sf.decode(r).ok_or_else(|| bad("scale factor code"))? as i32 - 60;
                    sf[g][s] = scale;
                }
            }
        }
    }
    Ok(())
}

fn read_tns(r: &mut Bits, info: &Info) -> Tns {
    let mut t = Tns {
        present: true,
        ..Tns::default()
    };
    let short = info.seq == EIGHT_SHORT;
    let nw = if short { 8 } else { 1 };
    for w in 0..nw {
        let n = r.read(if short { 1 } else { 2 }) as usize;
        t.n[w] = n;
        if n == 0 {
            continue;
        }
        let res = r.bit() as usize;
        for fi in 0..n {
            let len = r.read(if short { 4 } else { 6 }) as usize;
            let order = r.read(if short { 3 } else { 5 }) as usize;
            let mut f = TnsFilter {
                len,
                order,
                ..TnsFilter::default()
            };
            if order > 0 {
                f.down = r.bit() == 1;
                let compress = r.bit() as usize;
                let res_bits = res + 3;
                let coef_bits = res_bits - compress;
                let mut k = [0f64; 12];
                for ki in 0..order {
                    let kv = &mut k[ki.min(11)];
                    let raw = r.read(coef_bits) as i32;
                    let v = if raw >= 1 << (coef_bits - 1) {
                        raw - (1 << coef_bits)
                    } else {
                        raw
                    };
                    let half = f64::from(1u32 << (res_bits - 1));
                    let iq = if v >= 0 {
                        (half - 0.5) / std::f64::consts::FRAC_PI_2
                    } else {
                        (half + 0.5) / std::f64::consts::FRAC_PI_2
                    };
                    *kv = (f64::from(v) / iq).sin();
                }
                // reflection coefficients -> LPC (step-up)
                let n = order.min(12);
                let mut lpc = [0f64; 12];
                for i in 0..n {
                    let rr = k[i];
                    let prev = lpc;
                    for j in 0..i {
                        lpc[j] = prev[j] + rr * prev[i - 1 - j];
                    }
                    lpc[i] = rr;
                }
                for i in 0..n {
                    f.lpc[i] = lpc[i] as f32;
                }
                f.order = n;
            }
            if fi < 3 {
                t.f[w][fi] = f;
            }
        }
        t.n[w] = n.min(3);
    }
    t
}

/// One codebook run: `out.len()` is a multiple of the codebook's dimension.
fn read_run(r: &mut Bits, cb: u8, out: &mut [i32]) -> YamAarResult<()> {
    if cb == 0 || cb > 11 {
        return Err(bad("reserved spectral codebook"));
    }
    let tree = &trees().spec[cb as usize - 1];
    let dim = if cb <= 4 { 4 } else { 2 };
    let mut i = 0;
    while i < out.len() {
        let sym = tree.decode(r).ok_or_else(|| bad("spectral code"))?;
        let mut v = [0i32; 4];
        match cb {
            1 | 2 => {
                v = [
                    (sym / 27) as i32 - 1,
                    (sym / 9 % 3) as i32 - 1,
                    (sym / 3 % 3) as i32 - 1,
                    (sym % 3) as i32 - 1,
                ];
            }
            3 | 4 => {
                v = [
                    (sym / 27) as i32,
                    (sym / 9 % 3) as i32,
                    (sym / 3 % 3) as i32,
                    (sym % 3) as i32,
                ];
                for x in &mut v {
                    if *x != 0 && r.bit() == 1 {
                        *x = -*x;
                    }
                }
            }
            5 | 6 => {
                v[0] = (sym / 9) as i32 - 4;
                v[1] = (sym % 9) as i32 - 4;
            }
            _ => {
                let base = match cb {
                    7 | 8 => 8,
                    9 | 10 => 13,
                    _ => 17,
                };
                v[0] = (sym / base) as i32;
                v[1] = (sym % base) as i32;
                for x in v.iter_mut().take(2) {
                    if *x != 0 && r.bit() == 1 {
                        *x = -*x;
                    }
                }
                if cb == 11 {
                    for x in v.iter_mut().take(2) {
                        if x.abs() == 16 {
                            let mut n = 4;
                            while r.bit() == 1 && n < 20 {
                                n += 1;
                            }
                            let e = (1i32 << n) + r.read(n) as i32;
                            *x = if *x < 0 { -e } else { e };
                        }
                    }
                }
            }
        }
        out[i..i + dim].copy_from_slice(&v[..dim]);
        i += dim;
    }
    if r.overrun() {
        return Err(bad("truncated spectrum"));
    }
    Ok(())
}

fn lcg(state: &mut u32) -> i32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    *state as i32
}

/// Spectral data of one channel, pulses, dequantisation (noise filled bands included).
fn read_spectrum(
    r: &mut Bits,
    ctx: &mut Ctx,
    info: &Info,
    cb: &[[u8; 64]; 8],
    sf: &[[i32; 64]; 8],
    pulse: Option<(usize, Vec<(usize, i32)>)>,
) -> YamAarResult<Vec<f32>> {
    let swb = ctx.swb(info);
    let short = info.seq == EIGHT_SHORT;
    let mut q = vec![0i32; 1024];
    let mut wstart = 0;
    for g in 0..info.ngroups {
        for s in 0..info.max_sfb {
            let c = cb[g][s];
            if c == 0 || c >= NOISE_BT {
                continue;
            }
            let (lo, hi) = (swb[s] as usize, swb[s + 1] as usize);
            for wi in 0..info.glen[g] {
                let base = if short { (wstart + wi) * 128 } else { 0 };
                read_run(r, c, &mut q[base + lo..base + hi])?;
            }
        }
        wstart += info.glen[g];
    }
    if let Some((start_sfb, pulses)) = pulse {
        let mut pos = swb[start_sfb.min(swb.len() - 1)] as usize;
        for (off, amp) in pulses {
            pos += off;
            if pos < 1024 {
                q[pos] += if q[pos] >= 0 { amp } else { -amp };
            }
        }
    }
    let mut spec = vec![0f32; 1024];
    let mut wstart = 0;
    for g in 0..info.ngroups {
        for s in 0..info.max_sfb {
            let c = cb[g][s];
            let (lo, hi) = (swb[s] as usize, swb[s + 1] as usize);
            for wi in 0..info.glen[g] {
                let base = if short { (wstart + wi) * 128 } else { 0 };
                match c {
                    0 | INTENSITY_BT | INTENSITY_BT2 => {}
                    NOISE_BT => {
                        let mut energy = 0f64;
                        let mut tmp = [0f32; 128];
                        for k in lo..hi {
                            let v = lcg(&mut ctx.rng) as f32;
                            tmp[k - lo] = v;
                            energy += f64::from(v) * f64::from(v);
                        }
                        let scale = (0.25 * f64::from(sf[g][s])).exp2() / energy.sqrt().max(1e-30);
                        for k in lo..hi {
                            spec[base + k] = (f64::from(tmp[k - lo]) * scale) as f32;
                        }
                    }
                    _ => {
                        let gain = (0.25 * f64::from(sf[g][s] - 100)).exp2();
                        for k in lo..hi {
                            let v = q[base + k];
                            if v != 0 {
                                let a = f64::from(v.unsigned_abs()).powf(4.0 / 3.0) * gain;
                                spec[base + k] = if v < 0 { -a } else { a } as f32;
                            }
                        }
                    }
                }
            }
        }
        wstart += info.glen[g];
    }
    Ok(spec)
}

fn read_ics(r: &mut Bits, ctx: &mut Ctx, common: Option<Info>) -> YamAarResult<Ics> {
    let global_gain = r.read(8) as i32;
    let info = match common {
        Some(i) => i,
        None => read_info(r, ctx, false)?,
    };
    let mut cb = [[0u8; 64]; 8];
    let mut sf = [[0i32; 64]; 8];
    read_sections(r, &info, &mut cb)?;
    read_scalefactors(r, &info, global_gain, &cb, &mut sf)?;
    let mut pulse = None;
    if r.bit() == 1 {
        if info.seq == EIGHT_SHORT {
            return Err(bad("pulse data in a short block"));
        }
        let n = r.read(2) as usize + 1;
        let start = r.read(6) as usize;
        let mut p = Vec::new();
        for _ in 0..n {
            let off = r.read(5) as usize;
            let amp = r.read(4) as i32;
            p.push((off, amp));
        }
        pulse = Some((start, p));
    }
    let tns = if r.bit() == 1 {
        read_tns(r, &info)
    } else {
        Tns::default()
    };
    if r.bit() == 1 {
        return Err(bad("SSR gain control is not decoded"));
    }
    let spec = read_spectrum(r, ctx, &info, &cb, &sf, pulse)?;
    Ok(Ics {
        info,
        cb,
        sf,
        tns,
        spec,
        ltp_sel: 0,
    })
}

// ------------------------------------------------------------------ stereo, TNS, synthesis

fn apply_ms(ctx: &Ctx, info: &Info, ms: &[[bool; 64]; 8], l: &mut Ics, r: &mut Ics) {
    let swb = ctx.swb(info);
    let short = info.seq == EIGHT_SHORT;
    let mut wstart = 0;
    for g in 0..info.ngroups {
        for s in 0..info.max_sfb {
            if !ms[g][s] || l.cb[g][s] >= NOISE_BT || r.cb[g][s] >= NOISE_BT {
                continue;
            }
            for wi in 0..info.glen[g] {
                let base = if short { (wstart + wi) * 128 } else { 0 };
                for k in swb[s] as usize..swb[s + 1] as usize {
                    let (a, b) = (l.spec[base + k], r.spec[base + k]);
                    l.spec[base + k] = a + b;
                    r.spec[base + k] = a - b;
                }
            }
        }
        wstart += info.glen[g];
    }
}

fn apply_intensity(ctx: &Ctx, info: &Info, ms: Option<&[[bool; 64]; 8]>, l: &Ics, r: &mut Ics) {
    let swb = ctx.swb(info);
    let short = info.seq == EIGHT_SHORT;
    let mut wstart = 0;
    for g in 0..info.ngroups {
        for s in 0..info.max_sfb {
            let c = r.cb[g][s];
            if c != INTENSITY_BT && c != INTENSITY_BT2 {
                continue;
            }
            let mut sign = if c == INTENSITY_BT { 1.0f64 } else { -1.0 };
            if let Some(m) = ms {
                if m[g][s] {
                    sign = -sign;
                }
            }
            let scale = (sign * (-0.25 * f64::from(r.sf[g][s])).exp2()) as f32;
            for wi in 0..info.glen[g] {
                let base = if short { (wstart + wi) * 128 } else { 0 };
                for k in swb[s] as usize..swb[s + 1] as usize {
                    r.spec[base + k] = scale * l.spec[base + k];
                }
            }
        }
        wstart += info.glen[g];
    }
}

fn apply_tns(ctx: &Ctx, ics: &mut Ics) {
    apply_tns_dir(ctx, ics, false);
}

/// `analysis` is the encoder direction (an FIR over the unfiltered values), used for the LTP prediction.
fn apply_tns_dir(ctx: &Ctx, ics: &mut Ics, analysis: bool) {
    if !ics.tns.present {
        return;
    }
    let info = ics.info;
    let short = info.seq == EIGHT_SHORT;
    let swb = ctx.swb(&info);
    let nswb = swb.len() - 1;
    let max_bands = if short {
        TNS_MAX_BANDS_SHORT[ctx.sr]
    } else {
        TNS_MAX_BANDS_LONG[ctx.sr]
    }
    .min(info.max_sfb);
    let max_order = if short { 7 } else { 12 };
    let nw = if short { 8 } else { 1 };
    for w in 0..nw {
        let mut bottom = nswb;
        for fi in 0..ics.tns.n[w] {
            let f = ics.tns.f[w][fi];
            let top = bottom;
            bottom = top.saturating_sub(f.len);
            let order = f.order.min(max_order);
            if order == 0 {
                continue;
            }
            let start = swb[bottom.min(max_bands)] as usize;
            let end = swb[top.min(max_bands)] as usize;
            if end <= start {
                continue;
            }
            let base = if short { w * 128 } else { 0 };
            let n = end - start;
            let idx = |m: usize| -> usize {
                if f.down {
                    base + end - 1 - m
                } else {
                    base + start + m
                }
            };
            if analysis {
                let orig: Vec<f32> = (0..n).map(|m| ics.spec[idx(m)]).collect();
                for m in 0..n {
                    let mut acc = orig[m];
                    for i in 1..=order.min(m) {
                        acc += f.lpc[i - 1] * orig[m - i];
                    }
                    ics.spec[idx(m)] = acc;
                }
            } else {
                for m in 0..n {
                    let mut acc = ics.spec[idx(m)];
                    for i in 1..=order.min(m) {
                        acc -= f.lpc[i - 1] * ics.spec[idx(m - i)];
                    }
                    ics.spec[idx(m)] = acc;
                }
            }
        }
    }
}

// ------------------------------------------------------------------ AAC Main profile prediction

/// Number of scalefactor bands (long blocks) the predictors cover, per sampling-frequency index.
const PRED_SFB_MAX: [usize; 12] = [33, 33, 38, 40, 40, 40, 41, 41, 37, 37, 37, 34];

/// One backward-adaptive second-order lattice predictor (one per spectral line).
#[derive(Clone, Copy)]
struct Pred {
    r0: f32,
    r1: f32,
    cor0: f32,
    cor1: f32,
    var0: f32,
    var1: f32,
}

impl Pred {
    fn new() -> Pred {
        Pred {
            r0: 0.0,
            r1: 0.0,
            cor0: 0.0,
            cor1: 0.0,
            var0: 1.0,
            var1: 1.0,
        }
    }
}

fn f16_round(x: f32) -> f32 {
    f32::from_bits(x.to_bits().wrapping_add(0x8000) & 0xFFFF_0000)
}

fn f16_even(x: f32) -> f32 {
    let b = x.to_bits();
    f32::from_bits(b.wrapping_add(0x7FFF + ((b >> 16) & 1)) & 0xFFFF_0000)
}

fn f16_trunc(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0xFFFF_0000)
}

fn predict_line(p: &mut Pred, coef: &mut f32, enable: bool) {
    const A: f32 = 0.953125; // 61/64
    const ALPHA: f32 = 0.90625; // 29/32
    let k1 = if p.var0 > 1.0 {
        p.cor0 * f16_even(A / p.var0)
    } else {
        0.0
    };
    let k2 = if p.var1 > 1.0 {
        p.cor1 * f16_even(A / p.var1)
    } else {
        0.0
    };
    let pv = f16_round(k1 * p.r0 + k2 * p.r1);
    if enable {
        *coef += pv;
    }
    let e0 = *coef;
    let e1 = e0 - k1 * p.r0;
    p.cor1 = f16_trunc(ALPHA * p.cor1 + p.r1 * e1);
    p.var1 = f16_trunc(ALPHA * p.var1 + 0.5 * (p.r1 * p.r1 + e1 * e1));
    p.cor0 = f16_trunc(ALPHA * p.cor0 + p.r0 * e0);
    p.var0 = f16_trunc(ALPHA * p.var0 + 0.5 * (p.r0 * p.r0 + e0 * e0));
    p.r1 = f16_trunc(A * (p.r0 - k1 * e0));
    p.r0 = f16_trunc(A * e0);
}

/// Runs the predictors over one channel's spectrum (every frame, so the state keeps adapting), then applies the reset group.
fn apply_prediction(ctx: &Ctx, ics: &mut Ics, pred: &mut [Pred]) {
    let info = ics.info;
    if info.seq == EIGHT_SHORT {
        pred.fill(Pred::new());
        return;
    }
    let swb = ctx.swb(&info);
    let pmax = PRED_SFB_MAX
        .get(ctx.sr)
        .copied()
        .unwrap_or(0)
        .min(swb.len() - 1);
    for s in 0..pmax {
        let on = info.pred_present && info.pred_used[s];
        for k in swb[s] as usize..(swb[s + 1] as usize).min(1024) {
            predict_line(&mut pred[k], &mut ics.spec[k], on);
        }
    }
    if info.pred_reset_group != 0 {
        let mut i = info.pred_reset_group - 1;
        while i < 1024 {
            pred[i] = Pred::new();
            i += 30;
        }
    }
}

struct ChState {
    overlap: Vec<f32>,
    prev_shape: u8,
    pred: Vec<Pred>,
    /// LTP history: 1024 older output samples, the last 1024 output samples, the pending overlap (natural scale)
    ltp_state: Vec<f32>,
}

impl ChState {
    fn new() -> Self {
        ChState {
            overlap: vec![0.0; 1024],
            prev_shape: 0,
            pred: vec![Pred::new(); 1024],
            ltp_state: vec![0.0; 3072],
        }
    }
}

const OUT_SCALE: f32 = 1.0 / 32768.0;

/// Window value `i` (0..2048) of a long-type block (`ONLY_LONG`, `LONG_START`, `LONG_STOP`).
fn long_window(w: &Win, seq: u8, prev: usize, cur: usize, i: usize) -> f32 {
    match seq {
        ONLY_LONG => {
            if i < 1024 {
                w.long[prev][i]
            } else {
                w.long[cur][i]
            }
        }
        LONG_START => {
            if i < 1024 {
                w.long[prev][i]
            } else if i < 1472 {
                1.0
            } else if i < 1600 {
                w.short[cur][i - 1472 + 128]
            } else {
                0.0
            }
        }
        _ => {
            // LONG_STOP (3)
            if i < 448 {
                0.0
            } else if i < 576 {
                w.short[prev][i - 448]
            } else if i < 1024 {
                1.0
            } else {
                w.long[cur][i]
            }
        }
    }
}

/// Forward MDCT of 2048 windowed samples to 1024 lines, `X[k] = 2 sum x[n] cos(2pi/N (n + n0)(k + 1/2))` (ISO 14496-3 4.6.11),
/// the inverse of `synth`'s IMDCT (which carries the 2/N). Direct evaluation through a cosine table: only LTP frames pay for it.
fn forward_mdct(x: &[f32]) -> Vec<f32> {
    static COS: OnceLock<Vec<f32>> = OnceLock::new();
    // cos(pi * j / 4096) for j in 0..8192: (n + 1/2 + 512)(2k + 1) pi / 2048 = (2n + 1025)(2k + 1) * pi / 4096
    let cos = COS.get_or_init(|| {
        (0..8192)
            .map(|j| (std::f64::consts::PI * j as f64 / 4096.0).cos() as f32)
            .collect()
    });
    let mut out = vec![0f32; 1024];
    for (k, o) in out.iter_mut().enumerate() {
        let mut acc = 0f64;
        for (n, &v) in x.iter().enumerate().take(2048) {
            if v != 0.0 {
                acc += f64::from(v) * f64::from(cos[((2 * n + 1025) * (2 * k + 1)) % 8192]);
            }
        }
        *o = (2.0 * acc) as f32;
    }
    out
}

/// Adds the long-term prediction to a channel's spectrum (before TNS synthesis, as the standard orders it).
fn apply_ltp(ctx: &Ctx, ics: &mut Ics, st: &ChState) {
    let l = ics.info.ltp[ics.ltp_sel];
    if !l.present || ics.info.seq == EIGHT_SHORT {
        return;
    }
    let w = win();
    let num = if l.lag < 1024 { l.lag + 1024 } else { 2048 };
    let mut x = vec![0f32; 2048];
    for (i, v) in x.iter_mut().enumerate().take(num) {
        *v = st.ltp_state[i + 2048 - l.lag] * l.coef;
    }
    let (prev, cur) = (st.prev_shape as usize, ics.info.shape as usize);
    for (i, v) in x.iter_mut().enumerate() {
        *v *= long_window(w, ics.info.seq, prev, cur, i);
    }
    let mut pred = forward_mdct(&x);
    if ics.tns.present {
        // the predicted spectrum goes through the TNS analysis (the inverse of the synthesis filter) first
        let mut tmp = Ics {
            info: ics.info,
            cb: ics.cb,
            sf: ics.sf,
            tns: ics.tns.clone(),
            spec: pred.clone(),
            ltp_sel: 0,
        };
        apply_tns_dir(ctx, &mut tmp, true);
        pred = tmp.spec;
    }
    let swb = ctx.swb(&ics.info);
    for s in 0..ics.info.max_sfb.min(40) {
        if l.used[s] {
            for k in swb[s] as usize..swb[s + 1] as usize {
                ics.spec[k] += pred[k];
            }
        }
    }
}

fn synth(ics: &Ics, st: &mut ChState, out: &mut Vec<f32>, ltp: bool) {
    let w = win();
    let info = &ics.info;
    let cur = info.shape as usize;
    let prev = st.prev_shape as usize;
    let mut buf = vec![0f32; 2048];
    match info.seq {
        EIGHT_SHORT => {
            for k in 0..8 {
                let t = w.imdct_short.inverse(&ics.spec[k * 128..k * 128 + 128]);
                let left = if k == 0 { prev } else { cur };
                for i in 0..256 {
                    let wv = if i < 128 {
                        w.short[left][i]
                    } else {
                        w.short[cur][i]
                    };
                    buf[448 + 128 * k + i] += t[i] * wv * (2.0 / 256.0);
                }
            }
        }
        seq => {
            let t = w.imdct_long.inverse(&ics.spec);
            for i in 0..2048 {
                buf[i] = t[i] * long_window(w, seq, prev, cur, i) * (2.0 / 2048.0);
            }
        }
    }
    let mut natural = [0f32; 1024];
    for i in 0..1024 {
        natural[i] = buf[i] + st.overlap[i];
        out.push(natural[i] * OUT_SCALE);
        st.overlap[i] = buf[1024 + i];
    }
    if ltp {
        st.ltp_state.copy_within(1024..2048, 0);
        st.ltp_state[1024..2048].copy_from_slice(&natural);
        st.ltp_state[2048..3072].copy_from_slice(&st.overlap);
    }
    st.prev_shape = info.shape;
}

// ------------------------------------------------------------------ raw data block

struct Decoder {
    ctx: Ctx,
    states: Vec<ChState>,
}

impl Decoder {
    fn new(sr: usize, main: bool, ltp: bool) -> Self {
        Decoder {
            ctx: Ctx {
                sr,
                main,
                ltp,
                rng: 0x1f2e3d4c,
            },
            states: Vec::new(),
        }
    }

    /// Decodes one raw data block: one `Vec<f32>` (1024 samples) per channel in element order.
    fn block(&mut self, d: &[u8]) -> YamAarResult<Vec<Vec<f32>>> {
        let mut r = Bits::new(d);
        let mut chans: Vec<Vec<f32>> = Vec::new();
        let mut index = 0usize;
        loop {
            if r.overrun() {
                return Err(bad("truncated block"));
            }
            match r.read(3) {
                0 | 3 => {
                    r.read(4);
                    let mut ics = read_ics(&mut r, &mut self.ctx, None)?;
                    if self.ctx.main {
                        self.predict(index, &mut ics);
                    }
                    if self.ctx.ltp {
                        self.ltp(index, &mut ics);
                    }
                    apply_tns(&self.ctx, &mut ics);
                    self.emit(index, &ics, &mut chans);
                    index += 1;
                }
                1 => {
                    r.read(4);
                    let common = r.bit() == 1;
                    let (mut a, mut b);
                    let mut ms_used = [[false; 64]; 8];
                    if common {
                        let info = read_info(&mut r, &self.ctx, true)?;
                        let ms_present = r.read(2);
                        if ms_present == 1 {
                            for g in 0..info.ngroups {
                                for s in 0..info.max_sfb {
                                    ms_used[g][s] = r.bit() == 1;
                                }
                            }
                        } else if ms_present == 2 {
                            ms_used = [[true; 64]; 8];
                        }
                        a = read_ics(&mut r, &mut self.ctx, Some(info))?;
                        b = read_ics(&mut r, &mut self.ctx, Some(info))?;
                        if ms_present != 0 {
                            apply_ms(&self.ctx, &info, &ms_used, &mut a, &mut b);
                        }
                        if self.ctx.main {
                            self.predict(index, &mut a);
                            self.predict(index + 1, &mut b);
                        }
                        let ms_opt = if ms_present != 0 {
                            Some(&ms_used)
                        } else {
                            None
                        };
                        apply_intensity(&self.ctx, &info, ms_opt, &a, &mut b);
                    } else {
                        a = read_ics(&mut r, &mut self.ctx, None)?;
                        b = read_ics(&mut r, &mut self.ctx, None)?;
                        if self.ctx.main {
                            self.predict(index, &mut a);
                            self.predict(index + 1, &mut b);
                        }
                    }
                    if self.ctx.ltp {
                        if common {
                            b.ltp_sel = 1;
                        }
                        self.ltp(index, &mut a);
                        self.ltp(index + 1, &mut b);
                    }
                    apply_tns(&self.ctx, &mut a);
                    apply_tns(&self.ctx, &mut b);
                    self.emit(index, &a, &mut chans);
                    self.emit(index + 1, &b, &mut chans);
                    index += 2;
                }
                2 => return Err(bad("coupling channel elements are not decoded")),
                4 => {
                    r.read(4);
                    let align = r.bit() == 1;
                    let mut cnt = r.read(8) as usize;
                    if cnt == 255 {
                        cnt += r.read(8) as usize;
                    }
                    if align {
                        r.align();
                    }
                    r.pos += cnt * 8;
                }
                5 => skip_pce(&mut r),
                6 => {
                    let mut cnt = r.read(4) as usize;
                    if cnt == 15 {
                        cnt += r.read(8) as usize - 1;
                    }
                    r.pos += cnt * 8;
                }
                _ => break, // END
            }
        }
        if chans.is_empty() {
            return Err(bad("block without channels"));
        }
        Ok(chans)
    }

    fn ltp(&mut self, index: usize, ics: &mut Ics) {
        while self.states.len() <= index {
            self.states.push(ChState::new());
        }
        apply_ltp(&self.ctx, ics, &self.states[index]);
    }

    fn predict(&mut self, index: usize, ics: &mut Ics) {
        while self.states.len() <= index {
            self.states.push(ChState::new());
        }
        apply_prediction(&self.ctx, ics, &mut self.states[index].pred);
    }

    fn emit(&mut self, index: usize, ics: &Ics, chans: &mut Vec<Vec<f32>>) {
        while self.states.len() <= index {
            self.states.push(ChState::new());
        }
        let mut out = Vec::with_capacity(1024);
        synth(ics, &mut self.states[index], &mut out, self.ctx.ltp);
        chans.push(out);
    }
}

fn skip_pce(r: &mut Bits) {
    r.read(4 + 2 + 4);
    let nf = r.read(4) as usize;
    let ns = r.read(4) as usize;
    let nb = r.read(4) as usize;
    let nl = r.read(2) as usize;
    let na = r.read(3) as usize;
    let nc = r.read(4) as usize;
    if r.bit() == 1 {
        r.read(4);
    }
    if r.bit() == 1 {
        r.read(4);
    }
    if r.bit() == 1 {
        r.read(3);
    }
    r.pos += (nf + ns + nb) * 5 + nl * 4 + na * 4 + nc * 5;
    r.align();
    let n = r.read(8) as usize;
    r.pos += n * 8;
}

// ------------------------------------------------------------------ containers

struct Frames {
    main: bool,
    ltp: bool,
    sr_index: usize,
    channels_hint: usize,
    units: Vec<Vec<u8>>,
    skip: usize,
}

fn adts(bytes: &[u8]) -> YamAarResult<Frames> {
    let mut pos = skip_id3(bytes);
    let mut units = Vec::new();
    let mut sr_index = None;
    let mut ch = 0;
    let mut main = false;
    let mut ltp = false;
    while pos + 7 <= bytes.len() {
        let b = &bytes[pos..];
        if b[0] != 0xFF || b[1] & 0xF6 != 0xF0 {
            pos += 1;
            continue;
        }
        let protection_absent = b[1] & 1 == 1;
        let sri = ((b[2] >> 2) & 15) as usize;
        let cfg = (((b[2] & 1) << 2) | (b[3] >> 6)) as usize;
        let len = (((b[3] & 3) as usize) << 11) | ((b[4] as usize) << 3) | ((b[5] >> 5) as usize);
        let hdr = if protection_absent { 7 } else { 9 };
        if sri >= 13 || len < hdr || pos + len > bytes.len() {
            pos += 1;
            continue;
        }
        if let Some(s) = sr_index {
            if s != sri {
                pos += 1;
                continue;
            }
        } else {
            sr_index = Some(sri);
            ch = cfg;
            main = b[2] >> 6 == 0;
            ltp = b[2] >> 6 == 3;
        }
        units.push(bytes[pos + hdr..pos + len].to_vec());
        pos += len;
    }
    let Some(sr_index) = sr_index else {
        return Err(bad("no ADTS frames found"));
    };
    Ok(Frames {
        main,
        ltp,
        sr_index,
        channels_hint: ch,
        units,
        skip: 0,
    })
}

fn skip_id3(b: &[u8]) -> usize {
    if b.len() >= 10 && &b[..3] == b"ID3" {
        let size = (usize::from(b[6] & 0x7F) << 21)
            | (usize::from(b[7] & 0x7F) << 14)
            | (usize::from(b[8] & 0x7F) << 7)
            | usize::from(b[9] & 0x7F);
        return (10 + size).min(b.len());
    }
    0
}

pub(crate) fn u32be(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

pub(crate) fn u64be(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// `(type, payload)` of the child boxes in `b`.
pub(crate) fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 8 <= b.len() {
        let mut size = u32be(b, p).unwrap_or(0) as usize;
        let ty: [u8; 4] = b[p + 4..p + 8].try_into().unwrap_or([0; 4]);
        let mut head = 8;
        if size == 1 {
            size = u64be(b, p + 8).unwrap_or(0) as usize;
            head = 16;
        } else if size == 0 {
            size = b.len() - p;
        }
        if size < head || p + size > b.len() {
            break;
        }
        out.push((ty, &b[p + head..p + size]));
        p += size;
    }
    out
}

pub(crate) fn find<'a>(list: &[([u8; 4], &'a [u8])], ty: &[u8; 4]) -> Option<&'a [u8]> {
    list.iter().find(|(t, _)| t == ty).map(|(_, d)| *d)
}

/// The AudioSpecificConfig inside an `esds` payload.
fn esds_asc(esds: &[u8]) -> Option<&[u8]> {
    let mut p = 4; // version / flags
    let desc = |p: &mut usize| -> Option<(u8, usize)> {
        let tag = *esds.get(*p)?;
        *p += 1;
        let mut len = 0usize;
        for _ in 0..4 {
            let b = *esds.get(*p)?;
            *p += 1;
            len = (len << 7) | usize::from(b & 0x7F);
            if b & 0x80 == 0 {
                break;
            }
        }
        Some((tag, len))
    };
    let (tag, _) = desc(&mut p)?;
    if tag != 3 {
        return None;
    }
    p += 2;
    let flags = *esds.get(p)?;
    p += 1;
    if flags & 0x80 != 0 {
        p += 2;
    }
    if flags & 0x40 != 0 {
        p += 1 + usize::from(*esds.get(p)?);
    }
    if flags & 0x20 != 0 {
        p += 2;
    }
    let (tag, _) = desc(&mut p)?;
    if tag != 4 {
        return None;
    }
    p += 13;
    let (tag, len) = desc(&mut p)?;
    if tag != 5 {
        return None;
    }
    esds.get(p..p + len)
}

/// The first audio track of an MP4: sample-entry type and payload, the access units, and the edit-list start skip.
pub(crate) struct Mp4Track<'a> {
    pub entry_type: [u8; 4],
    pub entry: &'a [u8],
    pub units: Vec<&'a [u8]>,
    pub skip: usize,
}

fn mp4(bytes: &[u8]) -> YamAarResult<Frames> {
    let t = mp4_track(bytes)?;
    if &t.entry_type != b"mp4a" {
        return Err(bad(&format!(
            "the track is {}, not mp4a (AAC)",
            String::from_utf8_lossy(&t.entry_type)
        )));
    }
    let edata = t.entry;
    let ver = u16::from_be_bytes([edata[8], edata[9]]);
    let skip = 28
        + match ver {
            1 => 16,
            2 => 36,
            _ => 0,
        };
    let esds = find(&boxes(edata.get(skip..).unwrap_or(&[])), b"esds")
        .ok_or_else(|| bad("no esds box"))?;
    let asc = esds_asc(esds).ok_or_else(|| bad("bad esds"))?;
    let (sr_index, ch, aot) = parse_asc(asc)?;
    Ok(Frames {
        main: aot == 1,
        ltp: aot == 4,
        sr_index,
        channels_hint: ch,
        units: t.units.iter().map(|u| u.to_vec()).collect(),
        skip: t.skip,
    })
}

pub(crate) fn mp4_track(bytes: &[u8]) -> YamAarResult<Mp4Track<'_>> {
    let top = boxes(bytes);
    let moov = find(&top, b"moov").ok_or_else(|| bad("no moov box"))?;
    let moov_b = boxes(moov);
    for (ty, trak) in &moov_b {
        if ty != b"trak" {
            continue;
        }
        let trak_b = boxes(trak);
        let Some(mdia) = find(&trak_b, b"mdia") else {
            continue;
        };
        let mdia_b = boxes(mdia);
        let hdlr = find(&mdia_b, b"hdlr");
        if hdlr.and_then(|h| h.get(8..12)) != Some(b"soun") {
            continue;
        }
        let Some(minf) = find(&mdia_b, b"minf") else {
            continue;
        };
        let Some(stbl) = find(&boxes(minf), b"stbl") else {
            continue;
        };
        let st = boxes(stbl);
        // sample entry and AudioSpecificConfig
        let stsd = find(&st, b"stsd").ok_or_else(|| bad("no stsd"))?;
        let entry = stsd.get(8..).ok_or_else(|| bad("stsd"))?;
        let entries = boxes(entry);
        let (ety, edata) = entries.first().ok_or_else(|| bad("no sample entry"))?;
        // sample table
        let stsz = find(&st, b"stsz").ok_or_else(|| bad("no stsz"))?;
        let fixed = u32be(stsz, 4).unwrap_or(0) as usize;
        let count = u32be(stsz, 8).unwrap_or(0) as usize;
        let size = |i: usize| -> usize {
            if fixed != 0 {
                fixed
            } else {
                u32be(stsz, 12 + 4 * i).unwrap_or(0) as usize
            }
        };
        let stsc = find(&st, b"stsc").ok_or_else(|| bad("no stsc"))?;
        let nsc = u32be(stsc, 4).unwrap_or(0) as usize;
        let runs: Vec<(usize, usize)> = (0..nsc)
            .map(|i| {
                (
                    u32be(stsc, 8 + 12 * i).unwrap_or(1) as usize,
                    u32be(stsc, 12 + 12 * i).unwrap_or(1) as usize,
                )
            })
            .collect();
        let (offs, wide) = if let Some(c) = find(&st, b"stco") {
            (c, false)
        } else if let Some(c) = find(&st, b"co64") {
            (c, true)
        } else {
            return Err(bad("no chunk offsets"));
        };
        let nchunks = u32be(offs, 4).unwrap_or(0) as usize;
        let mut units = Vec::with_capacity(count);
        let mut sample = 0usize;
        for chunk in 0..nchunks {
            let off = if wide {
                u64be(offs, 8 + 8 * chunk).unwrap_or(0) as usize
            } else {
                u32be(offs, 8 + 4 * chunk).unwrap_or(0) as usize
            };
            let per = runs
                .iter()
                .rev()
                .find(|(first, _)| *first <= chunk + 1)
                .map(|r| r.1)
                .unwrap_or(1);
            let mut p = off;
            for _ in 0..per {
                if sample >= count {
                    break;
                }
                let n = size(sample);
                if let Some(d) = bytes.get(p..p + n) {
                    units.push(d);
                }
                p += n;
                sample += 1;
            }
        }
        // edit list: the first non-empty edit's media_time is the start skip
        let mut skip_samples = 0usize;
        if let Some(edts) = find(&trak_b, b"edts") {
            if let Some(elst) = find(&boxes(edts), b"elst") {
                let v = elst[0];
                let n = u32be(elst, 4).unwrap_or(0) as usize;
                for i in 0..n {
                    let mt: i64 = if v == 1 {
                        u64be(elst, 8 + 20 * i + 8).unwrap_or(0) as i64
                    } else {
                        i64::from(u32be(elst, 8 + 12 * i + 4).unwrap_or(0) as i32)
                    };
                    if mt >= 0 {
                        skip_samples = mt as usize;
                        break;
                    }
                }
            }
        }
        return Ok(Mp4Track {
            entry_type: *ety,
            entry: edata,
            units,
            skip: skip_samples,
        });
    }
    Err(bad("no audio track"))
}

fn parse_asc(asc: &[u8]) -> YamAarResult<(usize, usize, u32)> {
    let mut r = Bits::new(asc);
    let mut aot = r.read(5);
    if aot == 31 {
        aot = 32 + r.read(6);
    }
    let mut sri = r.read(4) as usize;
    if sri == 15 {
        let f = r.read(24);
        sri = SAMPLE_RATES
            .iter()
            .position(|&x| x == f)
            .ok_or_else(|| bad("unusual sampling frequency"))?;
    }
    let ch = r.read(4) as usize;
    if aot == 5 || aot == 29 {
        // explicit SBR / PS signalling: the core codec follows; we decode the core
        let ext = r.read(4);
        if ext == 15 {
            r.read(24);
        }
        aot = r.read(5);
        if aot == 31 {
            aot = 32 + r.read(6);
        }
    }
    if !matches!(aot, 1 | 2 | 4) {
        return Err(bad(&format!(
            "audio object type {aot} is not decoded (only AAC Main, LC and LTP)"
        )));
    }
    if r.bit() == 1 {
        return Err(bad("960-sample frames are not decoded"));
    }
    if sri >= 13 {
        return Err(bad("bad sampling frequency index"));
    }
    Ok((sri, ch, aot))
}

/// Decodes an AAC file: ADTS (`.aac`) or MP4 / M4A.
pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let is_mp4 = bytes.len() > 12 && &bytes[4..8] == b"ftyp";
    if is_mp4 && mp4_track(bytes).is_ok_and(|t| &t.entry_type == b"alac") {
        return crate::alac::read_m4a(bytes); // Apple Lossless in an M4A
    }
    let fr = if is_mp4 { mp4(bytes)? } else { adts(bytes)? };
    if fr.units.is_empty() {
        return Err(bad("no audio frames"));
    }
    let mut dec = Decoder::new(fr.sr_index, fr.main, fr.ltp);
    let mut out: Vec<Vec<f32>> = Vec::new();
    let mut nch = fr.channels_hint;
    let mut decoded = 0usize;
    for u in &fr.units {
        match dec.block(u) {
            Ok(chans) => {
                if out.is_empty() {
                    nch = chans.len();
                    out = vec![Vec::new(); nch];
                }
                for (i, o) in out.iter_mut().enumerate() {
                    match chans.get(i) {
                        Some(c) => o.extend_from_slice(c),
                        None => o.extend(std::iter::repeat_n(0.0, 1024)),
                    }
                }
                decoded += 1;
            }
            Err(_) => {
                // an unsupported / damaged frame becomes silence (the overlap is dropped)
                if out.is_empty() {
                    nch = nch.max(1);
                    out = vec![Vec::new(); nch];
                }
                for o in out.iter_mut() {
                    o.extend(std::iter::repeat_n(0.0, 1024));
                }
            }
        }
    }
    if decoded == 0 {
        return Err(bad("no frame could be decoded (unsupported tools?)"));
    }
    let skip = fr.skip.min(out[0].len());
    for c in &mut out {
        c.drain(..skip);
    }
    Ok(AudioBuffer {
        sample_rate: SAMPLE_RATES[fr.sr_index],
        channels: out,
    })
}
