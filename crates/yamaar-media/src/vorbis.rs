//! Ogg Vorbis I decoder written from the public Vorbis I specification (no codec library): Ogg page / packet demux,
//! identification + setup headers (codebooks, floor type 1, residue types 0-2, mappings, modes), floor / residue decode,
//! channel de-coupling, IMDCT (FFT based) with the spec windows and overlap-add. Floor type 0 (deprecated, unused by
//! any known encoder) and chained streams are not read: only the first logical stream is decoded. Output is clipped to
//! the stream's final granule position when the last page carries one.
use crate::{AudioBuffer, YamAarError, YamAarResult};

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("Ogg Vorbis: {m}"))
}

// ---------------------------------------------------------------- Ogg demux

struct Stream {
    packets: Vec<Vec<u8>>,
    /// granule position of the last page (-1 when absent)
    last_granule: i64,
}

fn demux(b: &[u8]) -> YamAarResult<Stream> {
    let mut at = 0;
    let mut serial: Option<u32> = None;
    let mut packets = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut last_granule = -1i64;
    while at + 27 <= b.len() {
        if &b[at..at + 4] != b"OggS" {
            // resync: look for the next capture pattern
            match b[at + 1..].windows(4).position(|w| w == b"OggS") {
                Some(p) => {
                    at += 1 + p;
                    continue;
                }
                None => break,
            }
        }
        let flags = b[at + 5];
        let granule = i64::from_le_bytes(b[at + 6..at + 14].try_into().unwrap());
        let ser = u32::from_le_bytes(b[at + 14..at + 18].try_into().unwrap());
        let nseg = b[at + 26] as usize;
        if at + 27 + nseg > b.len() {
            break;
        }
        let table = &b[at + 27..at + 27 + nseg];
        let body: usize = table.iter().map(|&x| x as usize).sum();
        let start = at + 27 + nseg;
        if start + body > b.len() {
            break;
        }
        match serial {
            None => serial = Some(ser),
            Some(s) if s != ser => {
                if flags & 0x04 != 0 || packets.len() > 2 {
                    // another logical stream began: only the first is read
                }
                at = start + body;
                continue;
            }
            _ => {}
        }
        if flags & 0x01 == 0 && !cur.is_empty() {
            cur.clear(); // a lost continuation: drop the fragment
        }
        let mut p = start;
        for &lace in table {
            cur.extend_from_slice(&b[p..p + lace as usize]);
            p += lace as usize;
            if lace < 255 {
                packets.push(std::mem::take(&mut cur));
            }
        }
        if granule >= 0 {
            last_granule = granule;
        }
        at = start + body;
        if flags & 0x04 != 0 {
            break; // end of the first logical stream
        }
    }
    if packets.len() < 3 {
        return Err(bad("fewer than three header packets"));
    }
    Ok(Stream {
        packets,
        last_granule,
    })
}

// ---------------------------------------------------------------- bit reader

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    eop: bool,
}

impl<'a> Bits<'a> {
    fn new(d: &'a [u8]) -> Self {
        Bits {
            d,
            pos: 0,
            eop: false,
        }
    }
    fn read(&mut self, n: u32) -> u32 {
        let mut v = 0u32;
        for i in 0..n {
            let byte = self.pos >> 3;
            if byte >= self.d.len() {
                self.eop = true;
                return v;
            }
            v |= (((self.d[byte] >> (self.pos & 7)) & 1) as u32) << i;
            self.pos += 1;
        }
        v
    }
    fn bit(&mut self) -> bool {
        self.read(1) == 1
    }
}

fn ilog(v: u32) -> u32 {
    32 - v.leading_zeros()
}

fn float32_unpack(x: u32) -> f64 {
    let mant = (x & 0x1f_ffff) as f64;
    let sign = x & 0x8000_0000 != 0;
    let exp = ((x & 0x7fe0_0000) >> 21) as i32;
    let m = if sign { -mant } else { mant };
    m * 2f64.powi(exp - 788)
}

// ---------------------------------------------------------------- codebooks

struct Codebook {
    dim: usize,
    /// binary tree: node -> [child0, child1]; values >= 0 are nodes, values < 0 are leaves `-(entry + 1)`; 0 = empty
    tree: Vec<[i32; 2]>,
    /// vector lookup (entries * dim) or empty
    vq: Vec<f32>,
}

impl Codebook {
    fn scalar(&self, r: &mut Bits) -> Option<usize> {
        let mut node = 0usize;
        loop {
            let c = self.tree[node][r.read(1) as usize];
            if c < 0 {
                return Some((-c - 1) as usize);
            }
            if c == 0 || r.eop {
                return None;
            }
            node = c as usize;
        }
    }
}

fn place(tree: &mut Vec<[i32; 2]>, node: usize, depth: u32, entry: usize) -> bool {
    for side in 0..2 {
        let c = tree[node][side];
        if depth == 1 {
            if c == 0 {
                tree[node][side] = -(entry as i32) - 1;
                return true;
            }
        } else if c == 0 {
            tree.push([0, 0]);
            let n = tree.len() - 1;
            tree[node][side] = n as i32;
            if place(tree, n, depth - 1, entry) {
                return true;
            }
            // cannot fail on a fresh node, but keep the tree consistent
            return false;
        } else if c > 0 && place(tree, c as usize, depth - 1, entry) {
            return true;
        }
    }
    false
}

fn lookup1_values(entries: u32, dim: u32) -> u32 {
    let mut r = (entries as f64).powf(1.0 / dim as f64).floor() as u32;
    while (r as u64 + 1).pow(dim) <= entries as u64 {
        r += 1;
    }
    while r > 0 && (r as u64).pow(dim) > entries as u64 {
        r -= 1;
    }
    r
}

fn read_codebook(r: &mut Bits) -> YamAarResult<Codebook> {
    if r.read(24) != 0x564342 {
        return Err(bad("bad codebook sync"));
    }
    let dim = r.read(16) as usize;
    let entries = r.read(24) as usize;
    if dim == 0 {
        return Err(bad("codebook with no dimensions"));
    }
    let mut len = vec![0u32; entries];
    if r.bit() {
        let mut cur = r.read(5) + 1;
        let mut e = 0;
        while e < entries {
            let n = r.read(ilog((entries - e) as u32)) as usize;
            if e + n > entries || cur > 32 {
                return Err(bad("bad ordered codebook"));
            }
            for l in len.iter_mut().skip(e).take(n) {
                *l = cur;
            }
            e += n;
            cur += 1;
            if r.eop {
                return Err(bad("truncated codebook"));
            }
        }
    } else {
        let sparse = r.bit();
        for l in len.iter_mut() {
            if sparse && !r.bit() {
                continue;
            }
            *l = r.read(5) + 1;
        }
    }
    let mut tree: Vec<[i32; 2]> = vec![[0, 0]];
    for (e, &l) in len.iter().enumerate() {
        if l == 0 {
            continue;
        }
        if !place(&mut tree, 0, l, e) {
            return Err(bad("over-specified Huffman tree"));
        }
    }
    let lookup = r.read(4);
    let mut vq = Vec::new();
    if lookup == 1 || lookup == 2 {
        let min = float32_unpack(r.read(32));
        let delta = float32_unpack(r.read(32));
        let bits = r.read(4) + 1;
        let seq = r.bit();
        let nvals = if lookup == 1 {
            lookup1_values(entries as u32, dim as u32) as usize
        } else {
            entries * dim
        };
        let mult: Vec<u32> = (0..nvals).map(|_| r.read(bits)).collect();
        if r.eop {
            return Err(bad("truncated codebook"));
        }
        vq = vec![0.0; entries * dim];
        for e in 0..entries {
            let mut last = 0.0f64;
            let mut div = 1usize;
            for k in 0..dim {
                let m = if lookup == 1 {
                    let idx = (e / div) % nvals.max(1);
                    div = div.saturating_mul(nvals.max(1));
                    mult[idx]
                } else {
                    mult[e * dim + k]
                };
                let v = m as f64 * delta + min + last;
                vq[e * dim + k] = v as f32;
                if seq {
                    last = v;
                }
            }
        }
    } else if lookup != 0 {
        return Err(bad("reserved codebook lookup type"));
    }
    Ok(Codebook { dim, tree, vq })
}

// ---------------------------------------------------------------- setup

struct Floor1 {
    classes_dim: Vec<usize>,
    classes_sub: Vec<u32>,
    classes_master: Vec<usize>,
    classes_books: Vec<Vec<i32>>,
    partitions: Vec<usize>,
    mult: usize,
    x: Vec<i32>,
    /// sorted indices into `x`
    order: Vec<usize>,
    low: Vec<usize>,
    high: Vec<usize>,
}

struct Residue {
    kind: u32,
    begin: usize,
    end: usize,
    part: usize,
    classes: usize,
    classbook: usize,
    books: Vec<[i32; 8]>,
}

struct Mapping {
    coupling: Vec<(usize, usize)>,
    mux: Vec<usize>,
    submaps: Vec<(usize, usize)>, // (floor, residue)
}

struct Mode {
    long: bool,
    mapping: usize,
}

struct Setup {
    channels: usize,
    rate: u32,
    bs: [usize; 2],
    books: Vec<Codebook>,
    floors: Vec<Floor1>,
    residues: Vec<Residue>,
    mappings: Vec<Mapping>,
    modes: Vec<Mode>,
}

fn read_floor(r: &mut Bits) -> YamAarResult<Floor1> {
    let nparts = r.read(5) as usize;
    let partitions: Vec<usize> = (0..nparts).map(|_| r.read(4) as usize).collect();
    let maxc = partitions.iter().copied().max().map_or(0, |m| m + 1);
    let (mut cd, mut cs, mut cm, mut cb) = (vec![], vec![], vec![], vec![]);
    for _ in 0..maxc {
        cd.push(r.read(3) as usize + 1);
        let sub = r.read(2);
        cs.push(sub);
        cm.push(if sub != 0 { r.read(8) as usize } else { 0 });
        cb.push(
            (0..1u32 << sub)
                .map(|_| r.read(8) as i32 - 1)
                .collect::<Vec<_>>(),
        );
    }
    let mult = r.read(2) as usize + 1;
    let rangebits = r.read(4);
    let mut x = vec![0i32, 1 << rangebits];
    for &p in &partitions {
        for _ in 0..cd[p] {
            x.push(r.read(rangebits) as i32);
        }
    }
    if r.eop || x.len() > 65 {
        return Err(bad("bad floor"));
    }
    let n = x.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| x[i]);
    for w in order.windows(2) {
        if x[w[0]] == x[w[1]] {
            return Err(bad("duplicate floor point"));
        }
    }
    let mut low = vec![0; n];
    let mut high = vec![0; n];
    for i in 2..n {
        let (mut lo, mut hi) = (0usize, 1usize);
        for j in 0..i {
            if x[j] < x[i] && x[j] > x[lo] {
                lo = j;
            }
            if x[j] > x[i] && x[j] < x[hi] {
                hi = j;
            }
        }
        // the neighbours must start from the real extremes: index 0 (x=0) and 1 (x=range)
        low[i] = lo;
        high[i] = hi;
    }
    Ok(Floor1 {
        classes_dim: cd,
        classes_sub: cs,
        classes_master: cm,
        classes_books: cb,
        partitions,
        mult,
        x,
        order,
        low,
        high,
    })
}

fn parse(packets: &[Vec<u8>]) -> YamAarResult<Setup> {
    let id = &packets[0];
    if id.len() < 30 || id[0] != 1 || &id[1..7] != b"vorbis" {
        return Err(bad("missing identification header"));
    }
    if u32::from_le_bytes(id[7..11].try_into().unwrap()) != 0 {
        return Err(bad("unsupported Vorbis version"));
    }
    let channels = id[11] as usize;
    let rate = u32::from_le_bytes(id[12..16].try_into().unwrap());
    let b0 = 1usize << (id[28] & 15);
    let b1 = 1usize << (id[28] >> 4);
    if channels == 0 || rate == 0 || b0 < 64 || b1 < b0 || b1 > 8192 || id[29] & 1 == 0 {
        return Err(bad("invalid identification header"));
    }
    let s = &packets[2];
    if s.len() < 8 || s[0] != 5 || &s[1..7] != b"vorbis" {
        return Err(bad("missing setup header"));
    }
    let mut r = Bits::new(&s[7..]);
    let nb = r.read(8) as usize + 1;
    let mut books = Vec::new();
    for _ in 0..nb {
        books.push(read_codebook(&mut r)?);
    }
    for _ in 0..r.read(6) + 1 {
        if r.read(16) != 0 {
            return Err(bad("time domain transforms are not used"));
        }
    }
    let nf = r.read(6) as usize + 1;
    let mut floors = Vec::new();
    for _ in 0..nf {
        if r.read(16) != 1 {
            return Err(bad("floor type 0 is not supported"));
        }
        floors.push(read_floor(&mut r)?);
    }
    let nr = r.read(6) as usize + 1;
    let mut residues = Vec::new();
    for _ in 0..nr {
        let kind = r.read(16);
        if kind > 2 {
            return Err(bad("bad residue type"));
        }
        let begin = r.read(24) as usize;
        let end = r.read(24) as usize;
        let part = r.read(24) as usize + 1;
        let classes = r.read(6) as usize + 1;
        let classbook = r.read(8) as usize;
        let cascade: Vec<u32> = (0..classes)
            .map(|_| {
                let low = r.read(3);
                let high = if r.bit() { r.read(5) } else { 0 };
                high * 8 + low
            })
            .collect();
        let books = cascade
            .iter()
            .map(|&c| {
                let mut b = [-1i32; 8];
                for (j, slot) in b.iter_mut().enumerate() {
                    if c & (1 << j) != 0 {
                        *slot = r.read(8) as i32;
                    }
                }
                b
            })
            .collect();
        residues.push(Residue {
            kind,
            begin,
            end,
            part,
            classes,
            classbook,
            books,
        });
    }
    let nm = r.read(6) as usize + 1;
    let mut mappings = Vec::new();
    for _ in 0..nm {
        if r.read(16) != 0 {
            return Err(bad("bad mapping type"));
        }
        let submaps = if r.bit() { r.read(4) as usize + 1 } else { 1 };
        let mut coupling = Vec::new();
        if r.bit() {
            let steps = r.read(8) as usize + 1;
            let bits = ilog(channels as u32 - 1);
            for _ in 0..steps {
                let m = r.read(bits) as usize;
                let a = r.read(bits) as usize;
                if m == a || m >= channels || a >= channels {
                    return Err(bad("bad channel coupling"));
                }
                coupling.push((m, a));
            }
        }
        if r.read(2) != 0 {
            return Err(bad("reserved mapping bits set"));
        }
        let mux: Vec<usize> = if submaps > 1 {
            (0..channels).map(|_| r.read(4) as usize).collect()
        } else {
            vec![0; channels]
        };
        let mut sm = Vec::new();
        for _ in 0..submaps {
            r.read(8);
            let f = r.read(8) as usize;
            let rs = r.read(8) as usize;
            if f >= floors.len() || rs >= residues.len() {
                return Err(bad("mapping refers to a missing floor / residue"));
            }
            sm.push((f, rs));
        }
        if mux.iter().any(|&m| m >= submaps) {
            return Err(bad("bad channel multiplex"));
        }
        mappings.push(Mapping {
            coupling,
            mux,
            submaps: sm,
        });
    }
    let nmode = r.read(6) as usize + 1;
    let mut modes = Vec::new();
    for _ in 0..nmode {
        let long = r.bit();
        let (wt, tt) = (r.read(16), r.read(16));
        let mapping = r.read(8) as usize;
        if wt != 0 || tt != 0 || mapping >= mappings.len() {
            return Err(bad("bad mode"));
        }
        modes.push(Mode { long, mapping });
    }
    if !r.bit() || r.eop {
        return Err(bad("setup header framing error"));
    }
    for res in &residues {
        if res.classbook >= books.len()
            || res.books.iter().flatten().any(|&b| b >= books.len() as i32)
        {
            return Err(bad("residue refers to a missing codebook"));
        }
    }
    for f in &floors {
        if f.classes_books
            .iter()
            .flatten()
            .any(|&b| b >= books.len() as i32)
            || f.classes_master.iter().any(|&m| m >= books.len())
        {
            return Err(bad("floor refers to a missing codebook"));
        }
    }
    Ok(Setup {
        channels,
        rate,
        bs: [b0, b1],
        books,
        floors,
        residues,
        mappings,
        modes,
    })
}

// ---------------------------------------------------------------- floor 1

fn db_table() -> [f32; 256] {
    let mut t = [0f32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        *v = 10f64.powf((i as f64 - 255.0) * 0.546875 / 20.0) as f32;
    }
    t
}

fn render_point(x0: i32, y0: i32, x1: i32, y1: i32, x: i32) -> i32 {
    let dy = y1 - y0;
    let adx = x1 - x0;
    let off = (dy.abs() * (x - x0)) / adx;
    if dy < 0 {
        y0 - off
    } else {
        y0 + off
    }
}

fn render_line(x0: i32, y0: i32, x1: i32, y1: i32, out: &mut [f32], t: &[f32; 256]) {
    let dy = y1 - y0;
    let adx = x1 - x0;
    if adx <= 0 {
        return;
    }
    let base = dy / adx;
    let mut y = y0;
    let mut err = 0;
    let sy = if dy < 0 { base - 1 } else { base + 1 };
    let ady = dy.abs() - base.abs() * adx;
    let put = |x: i32, y: i32, out: &mut [f32]| {
        if (x as usize) < out.len() {
            out[x as usize] = t[y.clamp(0, 255) as usize];
        }
    };
    put(x0, y, out);
    for x in x0 + 1..x1 {
        err += ady;
        if err >= adx {
            err -= adx;
            y += sy;
        } else {
            y += base;
        }
        put(x, y, out);
    }
}

/// Decodes one channel's floor; `None` when the channel carries no floor ("unused").
fn floor_decode(
    f: &Floor1,
    books: &[Codebook],
    r: &mut Bits,
    half: usize,
    t: &[f32; 256],
) -> Option<Vec<f32>> {
    if !r.bit() {
        return None;
    }
    let range: i32 = [256, 128, 86, 64][f.mult - 1];
    let n = f.x.len();
    let mut y = vec![0i32; n];
    y[0] = r.read(ilog(range as u32 - 1)) as i32;
    y[1] = r.read(ilog(range as u32 - 1)) as i32;
    let mut off = 2;
    for &c in &f.partitions {
        let (cd, cb) = (f.classes_dim[c], f.classes_sub[c]);
        let csub = (1u32 << cb) - 1;
        let mut cval = 0u32;
        if cb > 0 {
            cval = books[f.classes_master[c]].scalar(r)? as u32;
        }
        for j in 0..cd {
            let book = f.classes_books[c][(cval & csub) as usize];
            cval >>= cb;
            y[off + j] = if book >= 0 {
                books[book as usize].scalar(r)? as i32
            } else {
                0
            };
        }
        off += cd;
    }
    if r.eop {
        return None;
    }
    let mut fy = vec![0i32; n];
    let mut used = vec![false; n];
    fy[0] = y[0];
    fy[1] = y[1];
    used[0] = true;
    used[1] = true;
    for i in 2..n {
        let (lo, hi) = (f.low[i], f.high[i]);
        let pred = render_point(f.x[lo], fy[lo], f.x[hi], fy[hi], f.x[i]);
        let val = y[i];
        let highroom = range - pred;
        let lowroom = pred;
        let room = highroom.min(lowroom) * 2;
        if val != 0 {
            used[lo] = true;
            used[hi] = true;
            used[i] = true;
            fy[i] = if val >= room {
                if highroom > lowroom {
                    val - lowroom + pred
                } else {
                    pred - val + highroom - 1
                }
            } else if val & 1 == 1 {
                pred - ((val + 1) / 2)
            } else {
                pred + val / 2
            };
        } else {
            fy[i] = pred;
        }
    }
    let mut out = vec![0f32; half];
    let m = f.mult as i32;
    let first = f.order[0];
    let (mut lx, mut ly) = (f.x[first], fy[first] * m);
    let (mut hx, mut hy) = (0, 0);
    for &i in &f.order[1..] {
        if used[i] {
            hx = f.x[i];
            hy = fy[i] * m;
            render_line(lx, ly, hx, hy, &mut out, t);
            lx = hx;
            ly = hy;
        }
    }
    if (hx as usize) < half {
        render_line(hx, hy, half as i32, hy, &mut out, t);
    }
    Some(out)
}

// ---------------------------------------------------------------- residue

fn residue_decode(
    res: &Residue,
    books: &[Codebook],
    r: &mut Bits,
    vecs: &mut [Vec<f32>],
    skip: &[bool],
    half: usize,
) {
    let ch = vecs.len();
    let size = if res.kind == 2 { half * ch } else { half };
    let begin = res.begin.min(size);
    let end = res.end.min(size);
    if end <= begin {
        return;
    }
    let cb = &books[res.classbook];
    let cw = cb.dim;
    let nparts = (end - begin) / res.part;
    let mut classes = vec![vec![0usize; nparts + cw]; ch];
    for pass in 0..8 {
        let mut pc = 0;
        while pc < nparts {
            if pass == 0 {
                for j in 0..ch {
                    if skip[j] {
                        continue;
                    }
                    let mut temp = match cb.scalar(r) {
                        Some(t) => t,
                        None => return,
                    };
                    for i in (0..cw).rev() {
                        classes[j][pc + i] = temp % res.classes;
                        temp /= res.classes;
                    }
                }
            }
            let mut i = 0;
            while i < cw && pc < nparts {
                for j in 0..ch {
                    if skip[j] {
                        continue;
                    }
                    let book = res.books[classes[j][pc]][pass];
                    if book < 0 {
                        continue;
                    }
                    let bk = &books[book as usize];
                    if bk.vq.is_empty() {
                        return;
                    }
                    let off = begin + pc * res.part;
                    let dim = bk.dim;
                    let v = &mut vecs[j];
                    if res.kind == 0 {
                        let step = res.part / dim;
                        for i2 in 0..step {
                            let e = match bk.scalar(r) {
                                Some(e) => e,
                                None => return,
                            };
                            for d in 0..dim {
                                if let Some(s) = v.get_mut(off + i2 + d * step) {
                                    *s += bk.vq[e * dim + d];
                                }
                            }
                        }
                    } else {
                        let mut i2 = 0;
                        while i2 < res.part {
                            let e = match bk.scalar(r) {
                                Some(e) => e,
                                None => return,
                            };
                            for d in 0..dim {
                                if let Some(s) = v.get_mut(off + i2 + d) {
                                    *s += bk.vq[e * dim + d];
                                }
                            }
                            i2 += dim;
                        }
                    }
                }
                pc += 1;
                i += 1;
            }
        }
    }
}

// ---------------------------------------------------------------- IMDCT

/// Inverse MDCT of `n/2` coefficients into `n` samples through a DCT-IV that runs on an `n/4`-point complex FFT.
pub struct Imdct {
    n: usize,
    tw: Vec<(f64, f64)>,   // pre twiddles exp(-i*pi*(k+1/4)/M)
    post: Vec<(f64, f64)>, // post twiddles exp(-i*pi*k/M)
    fft: Vec<(f64, f64)>,  // FFT twiddles
    rev: Vec<usize>,
}

impl Imdct {
    pub fn new(n: usize) -> Imdct {
        let m = n / 2;
        let h = m / 2;
        let tw = (0..h)
            .map(|k| {
                let a = -std::f64::consts::PI * (k as f64 + 0.25) / m as f64;
                (a.cos(), a.sin())
            })
            .collect();
        let post = (0..h)
            .map(|k| {
                let a = -std::f64::consts::PI * k as f64 / m as f64;
                (a.cos(), a.sin())
            })
            .collect();
        let fft = (0..h / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / h as f64;
                (a.cos(), a.sin())
            })
            .collect();
        let bits = h.trailing_zeros();
        let rev = (0..h)
            .map(|i| {
                if bits == 0 {
                    0
                } else {
                    i.reverse_bits() >> (usize::BITS - bits)
                }
            })
            .collect();
        Imdct {
            n,
            tw,
            post,
            fft,
            rev,
        }
    }

    fn dct4(&self, x: &[f64], c: &mut [f64]) {
        let m = self.n / 2;
        let h = m / 2;
        let mut z: Vec<(f64, f64)> = vec![(0.0, 0.0); h];
        for k in 0..h {
            let (re, im) = (x[2 * k], x[m - 1 - 2 * k]);
            let (wr, wi) = self.tw[k];
            z[self.rev[k]] = (re * wr - im * wi, re * wi + im * wr);
        }
        let mut len = 2;
        while len <= h {
            let step = h / len;
            for s in (0..h).step_by(len) {
                for j in 0..len / 2 {
                    let (wr, wi) = self.fft[j * step];
                    let (ar, ai) = z[s + j];
                    let (br, bi) = z[s + j + len / 2];
                    let (tr, ti) = (br * wr - bi * wi, br * wi + bi * wr);
                    z[s + j] = (ar + tr, ai + ti);
                    z[s + j + len / 2] = (ar - tr, ai - ti);
                }
            }
            len <<= 1;
        }
        for k in 0..h {
            let (wr, wi) = self.post[k];
            let (re, im) = z[k];
            let (yr, yi) = (re * wr - im * wi, re * wi + im * wr);
            c[2 * k] = yr;
            c[m - 1 - 2 * k] = -yi;
        }
    }

    /// `x`: n/2 spectral values; returns n samples (unwindowed, unnormalised as in the Vorbis specification).
    pub fn inverse(&self, x: &[f32]) -> Vec<f32> {
        let m = self.n / 2;
        let xin: Vec<f64> = x.iter().map(|&v| v as f64).collect();
        let mut c = vec![0f64; m];
        self.dct4(&xin, &mut c);
        let mut y = vec![0f32; self.n];
        for (i, o) in y.iter_mut().enumerate() {
            let p = i + m / 2;
            *o = if p < m {
                c[p]
            } else if p < 2 * m {
                -c[2 * m - 1 - p]
            } else {
                -c[p - 2 * m]
            } as f32;
        }
        y
    }

    /// The same transform by its definition, O(n^2): used only to test the fast one.
    pub fn inverse_naive(x: &[f32], n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let mut s = 0f64;
                for (k, &v) in x.iter().enumerate() {
                    s += v as f64
                        * (2.0 * std::f64::consts::PI / n as f64
                            * (i as f64 + 0.5 + n as f64 / 4.0)
                            * (k as f64 + 0.5))
                            .cos();
                }
                s as f32
            })
            .collect()
    }
}

fn window(n: usize, bs0: usize, long: bool, prev_long: bool, next_long: bool) -> Vec<f32> {
    let (ls, le, ln) = if long && !prev_long {
        (n / 4 - bs0 / 4, n / 4 + bs0 / 4, bs0 / 2)
    } else {
        (0, n / 2, n / 2)
    };
    let (rs, re, rn) = if long && !next_long {
        (n * 3 / 4 - bs0 / 4, n * 3 / 4 + bs0 / 4, bs0 / 2)
    } else {
        (n / 2, n, n / 2)
    };
    let pi2 = std::f64::consts::FRAC_PI_2;
    (0..n)
        .map(|i| {
            let v = if i < ls {
                0.0
            } else if i < le {
                let s = (pi2 * (i - ls) as f64 + 0.5 * pi2) / ln as f64;
                (pi2 * s.sin().powi(2)).sin()
            } else if i < rs {
                1.0
            } else if i < re {
                let s = (pi2 * (i - rs) as f64 + 0.5 * pi2) / rn as f64 + pi2;
                (pi2 * s.sin().powi(2)).sin()
            } else {
                0.0
            };
            v as f32
        })
        .collect()
}

// ---------------------------------------------------------------- decode

/// Decodes an Ogg Vorbis file.
pub fn read(bytes: &[u8]) -> YamAarResult<AudioBuffer> {
    let st = demux(bytes)?;
    let su = parse(&st.packets)?;
    let table = db_table();
    let mdct = [Imdct::new(su.bs[0]), Imdct::new(su.bs[1])];
    let nch = su.channels;
    let mut out: Vec<Vec<f32>> = vec![Vec::new(); nch];
    let mut prev: Option<(usize, Vec<Vec<f32>>)> = None;
    let modebits = ilog(su.modes.len() as u32 - 1);
    for pkt in &st.packets[3..] {
        let mut r = Bits::new(pkt);
        if r.bit() {
            continue; // not an audio packet
        }
        let mode_ix = r.read(modebits) as usize;
        let Some(mode) = su.modes.get(mode_ix) else {
            return Err(bad("packet refers to a missing mode"));
        };
        let (pl, nl) = if mode.long {
            (r.bit(), r.bit())
        } else {
            (false, false)
        };
        let n = su.bs[mode.long as usize];
        let half = n / 2;
        let map = &su.mappings[mode.mapping];
        let mut floors: Vec<Option<Vec<f32>>> = Vec::with_capacity(nch);
        for c in 0..nch {
            let (fi, _) = map.submaps[map.mux[c]];
            floors.push(floor_decode(
                &su.floors[fi],
                &su.books,
                &mut r,
                half,
                &table,
            ));
        }
        let mut nonzero: Vec<bool> = floors.iter().map(|f| f.is_some()).collect();
        for &(m, a) in &map.coupling {
            if nonzero[m] || nonzero[a] {
                nonzero[m] = true;
                nonzero[a] = true;
            }
        }
        let mut spec: Vec<Vec<f32>> = vec![vec![0.0; half]; nch];
        for (si, &(_, ri)) in map.submaps.iter().enumerate() {
            let chans: Vec<usize> = (0..nch).filter(|&c| map.mux[c] == si).collect();
            let skip: Vec<bool> = chans.iter().map(|&c| !nonzero[c]).collect();
            let res = &su.residues[ri];
            if res.kind == 2 {
                if skip.iter().all(|&s| s) {
                    continue;
                }
                let mut v = vec![vec![0f32; half * chans.len()]];
                residue_decode(res, &su.books, &mut r, &mut v, &[false], half * chans.len());
                for (k, &c) in chans.iter().enumerate() {
                    for i in 0..half {
                        spec[c][i] = v[0][i * chans.len() + k];
                    }
                }
            } else {
                let mut v: Vec<Vec<f32>> = chans.iter().map(|_| vec![0f32; half]).collect();
                residue_decode(res, &su.books, &mut r, &mut v, &skip, half);
                for (k, &c) in chans.iter().enumerate() {
                    spec[c] = std::mem::take(&mut v[k]);
                }
            }
        }
        for &(m, a) in map.coupling.iter().rev() {
            for i in 0..half {
                let (mv, av) = (spec[m][i], spec[a][i]);
                let (nm, na) = if mv > 0.0 {
                    if av > 0.0 {
                        (mv, mv - av)
                    } else {
                        (mv + av, mv)
                    }
                } else if av > 0.0 {
                    (mv, mv + av)
                } else {
                    (mv - av, mv)
                };
                spec[m][i] = nm;
                spec[a][i] = na;
            }
        }
        let win = window(n, su.bs[0], mode.long, pl, nl);
        let mut cur: Vec<Vec<f32>> = Vec::with_capacity(nch);
        for c in 0..nch {
            match &floors[c] {
                Some(f) if nonzero[c] => {
                    for i in 0..half {
                        spec[c][i] *= f[i];
                    }
                    let mut t = mdct[mode.long as usize].inverse(&spec[c]);
                    for (s, w) in t.iter_mut().zip(&win) {
                        *s *= w;
                    }
                    cur.push(t);
                }
                _ => cur.push(vec![0.0; n]),
            }
        }
        if let Some((pn, pv)) = &prev {
            let l = pn / 4 + n / 4;
            for c in 0..nch {
                for t in 0..l {
                    let mut v = pv[c].get(pn / 2 + t).copied().unwrap_or(0.0);
                    let ci = t as isize + (n / 4) as isize - (*pn / 4) as isize;
                    if ci >= 0 {
                        v += cur[c][ci as usize];
                    }
                    out[c].push(v);
                }
            }
        }
        prev = Some((n, cur));
    }
    if st.last_granule >= 0 {
        for c in out.iter_mut() {
            c.truncate(st.last_granule as usize);
        }
    }
    Ok(AudioBuffer {
        sample_rate: su.rate,
        channels: out,
    })
}
