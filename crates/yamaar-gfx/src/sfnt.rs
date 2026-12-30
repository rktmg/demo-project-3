//! A small OpenType/TrueType reader: `cmap` (formats 4 and 12), `head`, `hhea`, `hmtx`, TrueType `glyf` outlines and
//! CFF (Type 2 charstring) outlines. It produces glyph outlines as [`Path`]s in font units (y up) and is used by the
//! system-font provider: YamAarStudio draws text with the operating system's default sans, as the original does.
//! Not implemented: GSUB/GPOS (ligatures, kerning), variable-font instances, CID-keyed CFF, OpenType collections other
//! than reading the first face.

use crate::path::Path;

fn u16at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn i16at(d: &[u8], o: usize) -> Option<i16> {
    u16at(d, o).map(|v| v as i16)
}
fn u32at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *d.get(o)?,
        *d.get(o + 1)?,
        *d.get(o + 2)?,
        *d.get(o + 3)?,
    ]))
}

#[derive(Clone, Debug)]
pub struct Face {
    data: Vec<u8>,
    cmap: usize,
    cmap_fmt: u16,
    hmtx: usize,
    n_hmetrics: u16,
    pub units_per_em: u16,
    /// hhea ascender / descender (descender positive) in font units.
    pub ascent: i16,
    pub descent: i16,
    num_glyphs: u16,
    outlines: Outlines,
}

#[derive(Clone, Debug)]
enum Outlines {
    Glyf {
        loca: usize,
        glyf: usize,
        long: bool,
    },
    Cff(Box<Cff>),
}

#[derive(Clone, Debug)]
struct Cff {
    off: usize,
    charstrings: Vec<(usize, usize)>,
    gsubrs: Vec<(usize, usize)>,
    lsubrs: Vec<(usize, usize)>,
    default_w: f32,
    nominal_w: f32,
}

fn table(d: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    let n = u16at(d, 4)? as usize;
    for i in 0..n {
        let r = 12 + i * 16;
        if d.get(r..r + 4)? == tag {
            return Some((u32at(d, r + 8)? as usize, u32at(d, r + 12)? as usize));
        }
    }
    None
}

fn read_index(d: &[u8], off: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let count = u16at(d, off)? as usize;
    if count == 0 {
        return Some((Vec::new(), off + 2));
    }
    let osz = *d.get(off + 2)? as usize;
    let rd = |i: usize| -> Option<usize> {
        let p = off + 3 + i * osz;
        let mut v = 0usize;
        for k in 0..osz {
            v = (v << 8) | *d.get(p + k)? as usize;
        }
        Some(v)
    };
    let base = off + 3 + (count + 1) * osz - 1;
    let mut v = Vec::with_capacity(count);
    for i in 0..count {
        v.push((base + rd(i)?, base + rd(i + 1)?));
    }
    Some((v, base + rd(count)?))
}

fn parse_dict(d: &[u8], s: usize, e: usize) -> Vec<(u16, Vec<f32>)> {
    let mut out = Vec::new();
    let mut st: Vec<f32> = Vec::new();
    let mut i = s;
    while i < e {
        let b = d[i] as i32;
        i += 1;
        match b {
            0..=21 => {
                let op = if b == 12 {
                    let n = d.get(i).copied().unwrap_or(0) as u16;
                    i += 1;
                    0x0c00 | n
                } else {
                    b as u16
                };
                out.push((op, std::mem::take(&mut st)));
            }
            28 => {
                st.push(i16at(d, i).unwrap_or(0) as f32);
                i += 2;
            }
            29 => {
                st.push(u32at(d, i).unwrap_or(0) as i32 as f32);
                i += 4;
            }
            30 => {
                let mut txt = String::new();
                'n: while i < e {
                    let by = d[i];
                    i += 1;
                    for nib in [by >> 4, by & 15] {
                        match nib {
                            0..=9 => txt.push((b'0' + nib) as char),
                            10 => txt.push('.'),
                            11 => txt.push('E'),
                            12 => txt.push_str("E-"),
                            14 => txt.push('-'),
                            15 => break 'n,
                            _ => {}
                        }
                    }
                }
                st.push(txt.parse().unwrap_or(0.0));
            }
            32..=246 => st.push((b - 139) as f32),
            247..=250 => {
                st.push(((b - 247) * 256 + d.get(i).copied().unwrap_or(0) as i32 + 108) as f32);
                i += 1;
            }
            251..=254 => {
                st.push((-(b - 251) * 256 - d.get(i).copied().unwrap_or(0) as i32 - 108) as f32);
                i += 1;
            }
            _ => {}
        }
    }
    out
}

impl Face {
    /// Parses the first face of an OpenType / TrueType / TTC file.
    pub fn parse(data: Vec<u8>) -> Option<Face> {
        Face::parse_index(data, 0)
    }

    /// Parses face `index` of a TrueType collection (index is ignored for single-face files).
    pub fn parse_index(data: Vec<u8>, index: u32) -> Option<Face> {
        let mut base = 0usize;
        if data.get(0..4)? == b"ttcf" {
            let n = u32at(&data, 8)?;
            base = u32at(&data, 12 + 4 * index.min(n.saturating_sub(1)) as usize)? as usize;
        }
        // table directory lookups are relative to the file; for a TTC the face's own directory is at `base`
        let dir = |tag: &[u8; 4]| -> Option<(usize, usize)> {
            let n = u16at(&data, base + 4)? as usize;
            for i in 0..n {
                let r = base + 12 + i * 16;
                if data.get(r..r + 4)? == tag {
                    return Some((
                        u32at(&data, r + 8)? as usize,
                        u32at(&data, r + 12)? as usize,
                    ));
                }
            }
            None
        };
        let _ = table; // (kept for non-TTC use in tests)
        let (head, _) = dir(b"head")?;
        let units_per_em = u16at(&data, head + 18)?;
        let long = i16at(&data, head + 50)? != 0;
        let (hhea, _) = dir(b"hhea")?;
        let ascent = i16at(&data, hhea + 4)?;
        let descent = -i16at(&data, hhea + 6)?;
        let n_hmetrics = u16at(&data, hhea + 34)?;
        let (hmtx, _) = dir(b"hmtx")?;
        let (maxp, _) = dir(b"maxp")?;
        let num_glyphs = u16at(&data, maxp + 4)?;
        let (cm, _) = dir(b"cmap")?;
        let nsub = u16at(&data, cm + 2)? as usize;
        let (mut best, mut best_fmt, mut best_rank) = (0usize, 0u16, 0);
        for i in 0..nsub {
            let pid = u16at(&data, cm + 4 + i * 8)?;
            let eid = u16at(&data, cm + 6 + i * 8)?;
            let off = cm + u32at(&data, cm + 8 + i * 8)? as usize;
            let fmt = u16at(&data, off)?;
            let rank = match (pid, eid, fmt) {
                (3, 10, 12) => 4,
                (0, _, 12) => 3,
                (3, 1, 4) => 2,
                (0, _, 4) => 1,
                _ => 0,
            };
            if rank > best_rank {
                best_rank = rank;
                best = off;
                best_fmt = fmt;
            }
        }
        if best_rank == 0 {
            return None;
        }
        let outlines = if let Some((cff, _)) = dir(b"CFF ") {
            Outlines::Cff(Box::new(parse_cff(&data, cff)?))
        } else {
            let (loca, _) = dir(b"loca")?;
            let (glyf, _) = dir(b"glyf")?;
            Outlines::Glyf { loca, glyf, long }
        };
        Some(Face {
            data,
            cmap: best,
            cmap_fmt: best_fmt,
            hmtx,
            n_hmetrics,
            units_per_em,
            ascent,
            descent,
            num_glyphs,
            outlines,
        })
    }

    pub fn num_glyphs(&self) -> u16 {
        self.num_glyphs
    }

    /// Glyph index for a code point (0 = .notdef).
    pub fn glyph_index(&self, ch: char) -> u16 {
        let c = ch as u32;
        let d = &self.data;
        let o = self.cmap;
        let r = (|| -> Option<u16> {
            if self.cmap_fmt == 12 {
                let n = u32at(d, o + 12)? as usize;
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let g = o + 16 + mid * 12;
                    let (s, e, sg) = (u32at(d, g)?, u32at(d, g + 4)?, u32at(d, g + 8)?);
                    if c < s {
                        hi = mid;
                    } else if c > e {
                        lo = mid + 1;
                    } else {
                        return Some((sg + (c - s)) as u16);
                    }
                }
                None
            } else {
                if c > 0xffff {
                    return None;
                }
                let segx2 = u16at(d, o + 6)? as usize;
                let ends = o + 14;
                let starts = ends + segx2 + 2;
                let deltas = starts + segx2;
                let ranges = deltas + segx2;
                for i in 0..segx2 / 2 {
                    let end = u16at(d, ends + i * 2)? as u32;
                    if c <= end {
                        let start = u16at(d, starts + i * 2)? as u32;
                        if c < start {
                            return None;
                        }
                        let delta = u16at(d, deltas + i * 2)?;
                        let ro = u16at(d, ranges + i * 2)? as usize;
                        if ro == 0 {
                            return Some((c as u16).wrapping_add(delta));
                        }
                        let p = ranges + i * 2 + ro + (c - start) as usize * 2;
                        let g = u16at(d, p)?;
                        return Some(if g == 0 { 0 } else { g.wrapping_add(delta) });
                    }
                }
                None
            }
        })();
        r.unwrap_or(0)
    }

    /// Advance width in font units.
    pub fn advance(&self, gid: u16) -> f32 {
        let i = gid.min(self.n_hmetrics.saturating_sub(1)) as usize;
        u16at(&self.data, self.hmtx + i * 4).unwrap_or(0) as f32
    }

    /// Appends the glyph outline (font units, y up) to `out`, transformed by `x' = ox + x*s`, `y' = oy - y*s` (y down).
    pub fn outline(&self, gid: u16, ox: f32, oy: f32, s: f32, out: &mut Path) {
        match &self.outlines {
            Outlines::Glyf { loca, glyf, long } => {
                let _ =
                    self.glyf_outline(gid, *loca, *glyf, *long, [s, 0.0, 0.0, s], ox, oy, out, 0);
            }
            Outlines::Cff(c) => cff_outline(&self.data, c, gid, ox, oy, s, out),
        }
    }

    fn glyf_outline(
        &self,
        gid: u16,
        loca: usize,
        glyf: usize,
        long: bool,
        m: [f32; 4],
        ox: f32,
        oy: f32,
        out: &mut Path,
        depth: u8,
    ) -> Option<()> {
        if depth > 6 {
            return None;
        }
        let d = &self.data;
        let (a, b) = if long {
            (
                u32at(d, loca + gid as usize * 4)? as usize,
                u32at(d, loca + gid as usize * 4 + 4)? as usize,
            )
        } else {
            (
                u16at(d, loca + gid as usize * 2)? as usize * 2,
                u16at(d, loca + gid as usize * 2 + 2)? as usize * 2,
            )
        };
        if b <= a {
            return Some(());
        }
        let g = glyf + a;
        let nc = i16at(d, g)?;
        let mut p = g + 10;
        // transform: x' = ox + (m0*x + m2*y), y' = oy - (m1*x + m3*y)
        let tf = |x: f32, y: f32| (ox + m[0] * x + m[2] * y, oy - (m[1] * x + m[3] * y));
        if nc >= 0 {
            let nc = nc as usize;
            let mut ends = Vec::with_capacity(nc);
            for i in 0..nc {
                ends.push(u16at(d, p + i * 2)? as usize);
            }
            p += nc * 2;
            let npts = ends.last().map_or(0, |e| e + 1);
            let il = u16at(d, p)? as usize;
            p += 2 + il;
            let mut flags = Vec::with_capacity(npts);
            while flags.len() < npts {
                let f = *d.get(p)?;
                p += 1;
                flags.push(f);
                if f & 8 != 0 {
                    let r = *d.get(p)?;
                    p += 1;
                    for _ in 0..r {
                        flags.push(f);
                    }
                }
            }
            flags.truncate(npts);
            let mut xs = vec![0i32; npts];
            let mut ys = vec![0i32; npts];
            let mut v = 0i32;
            for i in 0..npts {
                let f = flags[i];
                if f & 2 != 0 {
                    let dx = *d.get(p)? as i32;
                    p += 1;
                    v += if f & 16 != 0 { dx } else { -dx };
                } else if f & 16 == 0 {
                    v += i16at(d, p)? as i32;
                    p += 2;
                }
                xs[i] = v;
            }
            v = 0;
            for i in 0..npts {
                let f = flags[i];
                if f & 4 != 0 {
                    let dy = *d.get(p)? as i32;
                    p += 1;
                    v += if f & 32 != 0 { dy } else { -dy };
                } else if f & 32 == 0 {
                    v += i16at(d, p)? as i32;
                    p += 2;
                }
                ys[i] = v;
            }
            let mut start = 0usize;
            for &e in &ends {
                let pts: Vec<(f32, f32, bool)> = (start..=e)
                    .map(|i| (xs[i] as f32, ys[i] as f32, flags[i] & 1 != 0))
                    .collect();
                start = e + 1;
                if pts.len() < 2 {
                    continue;
                }
                // find a starting on-curve point (or synthesise the midpoint of two off-curve points)
                let n = pts.len();
                let first_on = pts.iter().position(|q| q.2);
                let (sx, sy, begin) = match first_on {
                    Some(i) => (pts[i].0, pts[i].1, i + 1),
                    None => (
                        (pts[0].0 + pts[n - 1].0) * 0.5,
                        (pts[0].1 + pts[n - 1].1) * 0.5,
                        0,
                    ),
                };
                let (px, py) = tf(sx, sy);
                out.move_to(px, py);
                let mut ctrl: Option<(f32, f32)> = None;
                let count = if first_on.is_some() { n - 1 } else { n };
                for k in 0..count {
                    let q = pts[(begin + k) % n];
                    if q.2 {
                        match ctrl.take() {
                            Some(c) => {
                                let (cx, cy) = tf(c.0, c.1);
                                let (x1, y1) = tf(q.0, q.1);
                                out.quad_to(cx, cy, x1, y1);
                            }
                            None => {
                                let (x1, y1) = tf(q.0, q.1);
                                out.line_to(x1, y1);
                            }
                        }
                    } else {
                        if let Some(c) = ctrl {
                            let mx = (c.0 + q.0) * 0.5;
                            let my = (c.1 + q.1) * 0.5;
                            let (cx, cy) = tf(c.0, c.1);
                            let (x1, y1) = tf(mx, my);
                            out.quad_to(cx, cy, x1, y1);
                        }
                        ctrl = Some((q.0, q.1));
                    }
                }
                if let Some(c) = ctrl {
                    let (cx, cy) = tf(c.0, c.1);
                    let (x1, y1) = tf(sx, sy);
                    out.quad_to(cx, cy, x1, y1);
                }
                out.close();
            }
        } else {
            loop {
                let fl = u16at(d, p)?;
                let sub = u16at(d, p + 2)?;
                p += 4;
                let (dx, dy);
                if fl & 1 != 0 {
                    dx = i16at(d, p)? as f32;
                    dy = i16at(d, p + 2)? as f32;
                    p += 4;
                } else {
                    dx = *d.get(p)? as i8 as f32;
                    dy = *d.get(p + 1)? as i8 as f32;
                    p += 2;
                }
                let f2 = |o: usize| i16at(d, o).map(|v| v as f32 / 16384.0);
                let mut mm = [1.0, 0.0, 0.0, 1.0];
                if fl & 8 != 0 {
                    let s = f2(p)?;
                    mm = [s, 0.0, 0.0, s];
                    p += 2;
                } else if fl & 0x40 != 0 {
                    mm = [f2(p)?, 0.0, 0.0, f2(p + 2)?];
                    p += 4;
                } else if fl & 0x80 != 0 {
                    mm = [f2(p)?, f2(p + 2)?, f2(p + 4)?, f2(p + 6)?];
                    p += 8;
                }
                // child point (x,y) -> parent: x' = mm0*x + mm2*y + dx, y' = mm1*x + mm3*y + dy (ARGS_ARE_XY only)
                let cm = [
                    m[0] * mm[0] + m[2] * mm[1],
                    m[1] * mm[0] + m[3] * mm[1],
                    m[0] * mm[2] + m[2] * mm[3],
                    m[1] * mm[2] + m[3] * mm[3],
                ];
                let cox = ox + m[0] * dx + m[2] * dy;
                let coy = oy - (m[1] * dx + m[3] * dy);
                self.glyf_outline(sub, loca, glyf, long, cm, cox, coy, out, depth + 1);
                if fl & 0x20 == 0 {
                    break;
                }
            }
        }
        Some(())
    }
}

fn parse_cff(d: &[u8], off: usize) -> Option<Cff> {
    let hdr = *d.get(off + 2)? as usize;
    let (_names, p) = read_index(d, off + hdr)?;
    let (tops, p) = read_index(d, p)?;
    let (_strings, p) = read_index(d, p)?;
    let (gsubrs, _) = read_index(d, p)?;
    let (ts, te) = *tops.first()?;
    let top = parse_dict(d, ts, te);
    let find = |op: u16| top.iter().find(|t| t.0 == op).map(|t| t.1.clone());
    let cs_off = find(17)?.first().copied()? as usize;
    let (charstrings, _) = read_index(d, off + cs_off)?;
    let pv = find(18)?;
    let (psize, poff) = (pv.first().copied()? as usize, pv.get(1).copied()? as usize);
    let pd = parse_dict(d, off + poff, off + poff + psize);
    let pf = |op: u16| {
        pd.iter()
            .find(|t| t.0 == op)
            .and_then(|t| t.1.first().copied())
    };
    let lsubrs = match pf(19) {
        Some(so) => read_index(d, off + poff + so as usize)?.0,
        None => Vec::new(),
    };
    Some(Cff {
        off,
        charstrings,
        gsubrs,
        lsubrs,
        default_w: pf(20).unwrap_or(0.0),
        nominal_w: pf(21).unwrap_or(0.0),
    })
}

fn bias(n: usize) -> i32 {
    if n < 1240 {
        107
    } else if n < 33900 {
        1131
    } else {
        32768
    }
}

struct Interp<'a> {
    d: &'a [u8],
    c: &'a Cff,
    st: Vec<f32>,
    x: f32,
    y: f32,
    open: bool,
    nstems: usize,
    first: bool,
    done: bool,
    ox: f32,
    oy: f32,
    s: f32,
}

impl Interp<'_> {
    fn pt(&self) -> (f32, f32) {
        (self.ox + self.x * self.s, self.oy - self.y * self.s)
    }
    fn mv(&mut self, dx: f32, dy: f32, out: &mut Path) {
        if self.open {
            out.close();
        }
        self.x += dx;
        self.y += dy;
        let (a, b) = self.pt();
        out.move_to(a, b);
        self.open = true;
    }
    fn ln(&mut self, dx: f32, dy: f32, out: &mut Path) {
        self.x += dx;
        self.y += dy;
        let (a, b) = self.pt();
        out.line_to(a, b);
    }
    fn cv(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32, out: &mut Path) {
        let p1 = (self.x + a, self.y + b);
        let p2 = (p1.0 + c, p1.1 + d);
        let p3 = (p2.0 + e, p2.1 + f);
        let t = |p: (f32, f32)| (self.ox + p.0 * self.s, self.oy - p.1 * self.s);
        let (q1, q2, q3) = (t(p1), t(p2), t(p3));
        out.cubic_to(q1.0, q1.1, q2.0, q2.1, q3.0, q3.1);
        self.x = p3.0;
        self.y = p3.1;
    }
    /// Takes an optional leading width argument off the stack for the first stack-clearing operator.
    fn width(&mut self, expected_even: Option<usize>, min_args: usize) {
        if self.first {
            self.first = false;
            let has = match expected_even {
                Some(_) => self.st.len() % 2 == 1,
                None => self.st.len() > min_args,
            };
            if has && !self.st.is_empty() {
                self.st.remove(0);
            }
        }
    }

    fn run(&mut self, s: usize, e: usize, out: &mut Path, depth: u8) {
        if depth > 10 {
            return;
        }
        let d = self.d;
        let mut i = s;
        while i < e && !self.done {
            let b = d[i] as i32;
            i += 1;
            match b {
                28 => {
                    self.st.push(i16at(d, i).unwrap_or(0) as f32);
                    i += 2;
                }
                32..=246 => self.st.push((b - 139) as f32),
                247..=250 => {
                    self.st.push(
                        ((b - 247) * 256 + d.get(i).copied().unwrap_or(0) as i32 + 108) as f32,
                    );
                    i += 1;
                }
                251..=254 => {
                    self.st.push(
                        (-(b - 251) * 256 - d.get(i).copied().unwrap_or(0) as i32 - 108) as f32,
                    );
                    i += 1;
                }
                255 => {
                    self.st
                        .push(u32at(d, i).unwrap_or(0) as i32 as f32 / 65536.0);
                    i += 4;
                }
                1 | 3 | 18 | 23 => {
                    self.width(Some(0), 0);
                    self.nstems += self.st.len() / 2;
                    self.st.clear();
                }
                19 | 20 => {
                    self.width(Some(0), 0);
                    self.nstems += self.st.len() / 2;
                    self.st.clear();
                    i += self.nstems.div_ceil(8);
                }
                21 => {
                    self.width(None, 2);
                    let n = self.st.len();
                    if n >= 2 {
                        let (a, b2) = (self.st[n - 2], self.st[n - 1]);
                        self.mv(a, b2, out);
                    }
                    self.st.clear();
                }
                22 => {
                    self.width(None, 1);
                    if let Some(&a) = self.st.last() {
                        self.mv(a, 0.0, out);
                    }
                    self.st.clear();
                }
                4 => {
                    self.width(None, 1);
                    if let Some(&a) = self.st.last() {
                        self.mv(0.0, a, out);
                    }
                    self.st.clear();
                }
                5 => {
                    let v = std::mem::take(&mut self.st);
                    for c in v.as_chunks::<2>().0.iter() {
                        self.ln(c[0], c[1], out);
                    }
                }
                6 | 7 => {
                    let v = std::mem::take(&mut self.st);
                    let mut horiz = b == 6;
                    for &a in &v {
                        if horiz {
                            self.ln(a, 0.0, out);
                        } else {
                            self.ln(0.0, a, out);
                        }
                        horiz = !horiz;
                    }
                }
                8 => {
                    let v = std::mem::take(&mut self.st);
                    for c in v.as_chunks::<6>().0.iter() {
                        self.cv(c[0], c[1], c[2], c[3], c[4], c[5], out);
                    }
                }
                24 => {
                    let v = std::mem::take(&mut self.st);
                    let nc = v.len().saturating_sub(2) / 6;
                    for k in 0..nc {
                        let c = &v[k * 6..k * 6 + 6];
                        self.cv(c[0], c[1], c[2], c[3], c[4], c[5], out);
                    }
                    if v.len() >= nc * 6 + 2 {
                        self.ln(v[nc * 6], v[nc * 6 + 1], out);
                    }
                }
                25 => {
                    let v = std::mem::take(&mut self.st);
                    let nl = v.len().saturating_sub(6) / 2;
                    for k in 0..nl {
                        self.ln(v[k * 2], v[k * 2 + 1], out);
                    }
                    let c = &v[nl * 2..];
                    if c.len() >= 6 {
                        self.cv(c[0], c[1], c[2], c[3], c[4], c[5], out);
                    }
                }
                26 => {
                    let mut v = std::mem::take(&mut self.st);
                    let mut dx1 = 0.0;
                    if v.len() % 4 == 1 {
                        dx1 = v.remove(0);
                    }
                    for c in v.as_chunks::<4>().0.iter() {
                        self.cv(dx1, c[0], c[1], c[2], 0.0, c[3], out);
                        dx1 = 0.0;
                    }
                }
                27 => {
                    let mut v = std::mem::take(&mut self.st);
                    let mut dy1 = 0.0;
                    if v.len() % 4 == 1 {
                        dy1 = v.remove(0);
                    }
                    for c in v.as_chunks::<4>().0.iter() {
                        self.cv(c[0], dy1, c[1], c[2], c[3], 0.0, out);
                        dy1 = 0.0;
                    }
                }
                30 | 31 => {
                    let v = std::mem::take(&mut self.st);
                    let mut horiz = b == 31;
                    let mut k = 0;
                    while k + 4 <= v.len() {
                        let last = v.len() - k == 5;
                        let extra = if last { v[k + 4] } else { 0.0 };
                        if horiz {
                            self.cv(v[k], 0.0, v[k + 1], v[k + 2], extra, v[k + 3], out);
                        } else {
                            self.cv(0.0, v[k], v[k + 1], v[k + 2], v[k + 3], extra, out);
                        }
                        horiz = !horiz;
                        k += 4;
                    }
                }
                10 | 29 => {
                    let idx = self.st.pop().unwrap_or(0.0) as i32;
                    let subrs = if b == 10 {
                        &self.c.lsubrs
                    } else {
                        &self.c.gsubrs
                    };
                    let n = idx + bias(subrs.len());
                    if n >= 0 {
                        if let Some(&(a, z)) = subrs.get(n as usize) {
                            self.run(a, z, out, depth + 1);
                        }
                    }
                }
                11 => return,
                14 => {
                    self.width(None, 0);
                    if self.st.len() == 4 || self.st.len() == 5 {
                        // seac-style accent composites are not supported
                    }
                    if self.open {
                        out.close();
                        self.open = false;
                    }
                    self.done = true;
                }
                12 => {
                    let b2 = d.get(i).copied().unwrap_or(0);
                    i += 1;
                    let v = std::mem::take(&mut self.st);
                    match b2 {
                        35 if v.len() >= 12 => {
                            self.cv(v[0], v[1], v[2], v[3], v[4], v[5], out);
                            self.cv(v[6], v[7], v[8], v[9], v[10], v[11], out);
                        }
                        34 if v.len() >= 7 => {
                            self.cv(v[0], 0.0, v[1], v[2], v[3], 0.0, out);
                            self.cv(v[4], 0.0, v[5], -v[2], v[6], 0.0, out);
                        }
                        36 if v.len() >= 9 => {
                            self.cv(v[0], v[1], v[2], v[3], v[4], 0.0, out);
                            self.cv(v[5], 0.0, v[6], v[7], v[8], -(v[1] + v[3] + v[7]), out);
                        }
                        37 if v.len() >= 11 => {
                            let dx = v[0] + v[2] + v[4] + v[6] + v[8];
                            let dy = v[1] + v[3] + v[5] + v[7] + v[9];
                            self.cv(v[0], v[1], v[2], v[3], v[4], v[5], out);
                            if dx.abs() > dy.abs() {
                                self.cv(v[6], v[7], v[8], v[9], v[10], -dy, out);
                            } else {
                                self.cv(v[6], v[7], v[8], v[9], -dx, v[10], out);
                            }
                        }
                        _ => {}
                    }
                }
                _ => self.st.clear(),
            }
        }
    }
}

fn cff_outline(d: &[u8], c: &Cff, gid: u16, ox: f32, oy: f32, s: f32, out: &mut Path) {
    let Some(&(a, z)) = c.charstrings.get(gid as usize) else {
        return;
    };
    let mut it = Interp {
        d,
        c,
        st: Vec::new(),
        x: 0.0,
        y: 0.0,
        open: false,
        nstems: 0,
        first: true,
        done: false,
        ox,
        oy,
        s,
    };
    let _ = (c.off, c.default_w, c.nominal_w);
    it.run(a, z, out, 0);
    if it.open {
        out.close();
    }
}
