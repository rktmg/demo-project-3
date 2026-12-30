//! Editing operations on the notes of one clip (`Midi/MidiOps.cpp`). Each takes the notes and the indices of the notes it
//! works on ("targets"), changes the note data and returns whether anything changed. Times are beats from the clip start;
//! nothing is ever moved before 0.
use crate::rng::Mt19937;
use crate::scales::{snap_to_scale, transpose_in_scale, Key};
use crate::types::Note;

pub type Targets = Vec<usize>;
const MIN_LENGTH: f64 = 1.0 / 256.0;

fn by_time(notes: &[Note], mut t: Targets) -> Targets {
    t.sort_by(|&a, &b| {
        notes[a]
            .start
            .partial_cmp(&notes[b].start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(notes[a].pitch.cmp(&notes[b].pitch))
    });
    t
}
fn valid(notes: &[Note], t: &[usize]) -> bool {
    !t.is_empty() && t.iter().all(|&i| i < notes.len())
}

pub fn selected_only(n: &[Note]) -> Targets {
    (0..n.len()).filter(|&i| n[i].selected).collect()
}
/// The selected notes, or every note when none is selected.
pub fn selected_or_all(n: &[Note]) -> Targets {
    let t = selected_only(n);
    if t.is_empty() {
        (0..n.len()).collect()
    } else {
        t
    }
}

pub fn select_all(n: &mut [Note], on: bool) {
    n.iter_mut().for_each(|x| x.selected = on);
}
pub fn invert_selection(n: &mut [Note]) {
    n.iter_mut().for_each(|x| x.selected = !x.selected);
}
/// Notes that start inside [from, to) with a pitch in [lo, hi]; `add` keeps the current selection.
pub fn select_range(
    n: &mut [Note],
    mut from: f64,
    mut to: f64,
    mut lo: i32,
    mut hi: i32,
    add: bool,
) -> i32 {
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    let mut count = 0;
    for x in n.iter_mut() {
        let inside =
            x.start >= from - 1e-9 && x.start < to - 1e-9 && x.pitch >= lo && x.pitch <= hi;
        x.selected = inside || (add && x.selected);
        if x.selected {
            count += 1;
        }
    }
    count
}

pub fn transpose(n: &mut [Note], t: &[usize], semis: i32) -> bool {
    if !valid(n, t) || semis == 0 {
        return false;
    }
    if t.iter()
        .any(|&i| n[i].pitch + semis < 0 || n[i].pitch + semis > 127)
    {
        return false;
    }
    for &i in t {
        n[i].pitch += semis;
    }
    true
}

pub fn transpose_scale(n: &mut [Note], t: &[usize], k: &Key, degrees: i32) -> bool {
    if !valid(n, t) || degrees == 0 {
        return false;
    }
    let mut to = Vec::new();
    for &i in t {
        let p = transpose_in_scale(k, n[i].pitch, degrees);
        if p < 0 {
            return false;
        }
        to.push(p);
    }
    for (j, &i) in t.iter().enumerate() {
        n[i].pitch = to[j];
    }
    true
}

pub fn snap_pitches_to_scale(n: &mut [Note], t: &[usize], k: &Key) -> bool {
    let mut any = false;
    for &i in t {
        if i < n.len() {
            let p = snap_to_scale(k, n[i].pitch);
            if p != n[i].pitch {
                n[i].pitch = p;
                any = true;
            }
        }
    }
    any
}

#[derive(Clone, Debug)]
pub struct QuantizeSettings {
    /// Beats (1/16 = 0.25).
    pub grid: f64,
    /// 0..1: how far notes move towards the grid.
    pub strength: f64,
    pub starts: bool,
    pub ends: bool,
    pub keep_length: bool,
    /// 0..0.75: every second grid line is late by swing * grid / 2.
    pub swing: f64,
    /// Only notes within window * grid / 2 of a grid line move (1 = all).
    pub window: f64,
    /// Optional per-step offsets in grid units (a cycle).
    pub groove: Vec<f64>,
}

impl Default for QuantizeSettings {
    fn default() -> QuantizeSettings {
        QuantizeSettings {
            grid: 0.25,
            strength: 1.0,
            starts: true,
            ends: false,
            keep_length: true,
            swing: 0.0,
            window: 1.0,
            groove: Vec::new(),
        }
    }
}

pub struct Groove {
    pub name: &'static str,
    pub offsets: Vec<f64>,
}

/// Built-in groove templates.
pub fn grooves() -> Vec<Groove> {
    vec![
        Groove {
            name: "Straight",
            offsets: vec![0.0],
        },
        Groove {
            name: "Swing 54%",
            offsets: vec![0.0, 0.08],
        },
        Groove {
            name: "Swing 58%",
            offsets: vec![0.0, 0.16],
        },
        Groove {
            name: "Shuffle (triplet)",
            offsets: vec![0.0, 1.0 / 3.0],
        },
        Groove {
            name: "Push (offbeats early)",
            offsets: vec![0.0, -0.12],
        },
        Groove {
            name: "Laid back",
            offsets: vec![0.04, 0.12, 0.04, 0.16],
        },
    ]
}

/// The grid line a time goes to (with swing / groove).
pub fn quantize_position(beat: f64, s: &QuantizeSettings) -> f64 {
    let grid = s.grid.max(1.0e-6);
    let k = (beat / grid).round();
    let mut line = k * grid;
    let step = k as i64;
    if s.swing > 0.0 && step % 2 != 0 {
        line += s.swing.clamp(0.0, 0.75) * grid * 0.5;
    }
    if !s.groove.is_empty() {
        let n = s.groove.len() as i64;
        line += s.groove[(((step % n) + n) % n) as usize] * grid;
    }
    line.max(0.0)
}

pub fn quantize(n: &mut [Note], t: &[usize], s: &QuantizeSettings) -> bool {
    if !valid(n, t) || s.grid <= 0.0 {
        return false;
    }
    let strength = s.strength.clamp(0.0, 1.0);
    let window = s.window.clamp(0.0, 1.0) * s.grid * 0.5 + 1.0e-9;
    let mut any = false;
    for &i in t {
        let x = &mut n[i];
        let (old_start, old_end) = (x.start, x.end());
        let (mut start, mut end) = (old_start, old_end);
        if s.starts {
            let q = quantize_position(old_start, s);
            if (q - old_start).abs() <= window {
                start = old_start + (q - old_start) * strength;
            }
        }
        if s.ends {
            let q = quantize_position(old_end, s);
            if (q - old_end).abs() <= window {
                end = old_end + (q - old_end) * strength;
            }
        } else if s.keep_length {
            end = start + (old_end - old_start);
        }
        if !s.ends && !s.keep_length {
            end = old_end;
        }
        if end - start < MIN_LENGTH {
            let len = if s.ends {
                s.grid * strength
            } else {
                old_end - old_start
            };
            end = start + MIN_LENGTH.max(len);
        }
        if (start - x.start).abs() > 1e-12 || ((end - start) - x.length).abs() > 1e-12 {
            any = true;
        }
        x.start = start.max(0.0);
        x.length = MIN_LENGTH.max(end - start);
    }
    any
}

/// Nudge / timing offset; refuses before 0.
pub fn shift_time(n: &mut [Note], t: &[usize], beats: f64) -> bool {
    if !valid(n, t) || beats == 0.0 {
        return false;
    }
    if t.iter().any(|&i| n[i].start + beats < -1.0e-9) {
        return false;
    }
    for &i in t {
        n[i].start = (n[i].start + beats).max(0.0);
    }
    true
}

/// Each note (chord) ends where the next one starts.
pub fn legato(n: &mut [Note], t_in: &[usize]) -> bool {
    if !valid(n, t_in) {
        return false;
    }
    let t = by_time(n, t_in.to_vec());
    let mut any = false;
    for a in 0..t.len() {
        let mut next = -1.0;
        for b in a + 1..t.len() {
            if n[t[b]].start > n[t[a]].start + 1.0e-6 {
                next = n[t[b]].start;
                break;
            }
        }
        if next < 0.0 {
            continue;
        }
        let len = next - n[t[a]].start;
        if (len - n[t[a]].length).abs() > 1e-12 {
            n[t[a]].length = len;
            any = true;
        }
    }
    any
}

/// Same pitch: the earlier note ends where the later starts.
pub fn fix_overlaps(n: &mut Vec<Note>) -> bool {
    let mut any = false;
    let mut order: Vec<usize> = (0..n.len()).collect();
    order.sort_by(|&a, &b| {
        n[a].pitch.cmp(&n[b].pitch).then(
            n[a].start
                .partial_cmp(&n[b].start)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    let mut remove = vec![false; n.len()];
    for k in 1..order.len() {
        let (pi, ci) = (order[k - 1], order[k]);
        if remove[pi] || n[pi].pitch != n[ci].pitch {
            continue;
        }
        if n[ci].start < n[pi].end() - 1e-9 {
            if n[ci].start - n[pi].start < MIN_LENGTH {
                let (pl, pv, ps) = (n[pi].length, n[pi].velocity, n[pi].selected);
                n[ci].length = n[ci].length.max(pl);
                n[ci].velocity = n[ci].velocity.max(pv);
                n[ci].selected = n[ci].selected || ps;
                remove[pi] = true;
            } else {
                n[pi].length = n[ci].start - n[pi].start;
            }
            any = true;
        }
    }
    if any {
        let mut i = 0;
        n.retain(|_| {
            let keep = !remove[i];
            i += 1;
            keep
        });
    }
    any
}

pub fn set_length(n: &mut [Note], t: &[usize], beats: f64) -> bool {
    if !valid(n, t) || beats < MIN_LENGTH {
        return false;
    }
    for &i in t {
        n[i].length = beats;
    }
    true
}

pub fn scale_length(n: &mut [Note], t: &[usize], f: f64) -> bool {
    if !valid(n, t) || f.is_nan() || f <= 0.0 {
        return false;
    }
    for &i in t {
        n[i].length = MIN_LENGTH.max(n[i].length * f);
    }
    true
}

pub fn humanize_timing(n: &mut [Note], t: &[usize], max_beats: f64, seed: u32) -> bool {
    if !valid(n, t) || max_beats <= 0.0 {
        return false;
    }
    let mut rng = Mt19937::new(seed);
    for i in by_time(n, t.to_vec()) {
        n[i].start = (n[i].start + rng.uniform_real(-max_beats, max_beats)).max(0.0);
    }
    true
}

/// Copies after the targets' span (rounded up to `grid`); the new notes become the selection. Returns how many.
pub fn duplicate(
    n: &mut Vec<Note>,
    t: &[usize],
    next_id: &mut dyn FnMut() -> i32,
    grid: f64,
) -> usize {
    if !valid(n, t) {
        return 0;
    }
    let (mut lo, mut hi) = (1.0e18f64, -1.0e18f64);
    for &i in t {
        lo = lo.min(n[i].start);
        hi = hi.max(n[i].end());
    }
    let mut span = hi - lo;
    if grid > 0.0 {
        span = grid.max((span / grid - 1.0e-9).ceil() * grid);
    }
    let mut copies = Vec::new();
    for &i in t {
        let mut c = n[i].clone();
        c.start += span;
        c.id = next_id();
        c.selected = true;
        copies.push(c);
    }
    n.iter_mut().for_each(|x| x.selected = false);
    let k = copies.len();
    n.extend(copies);
    k
}

pub fn repeat(
    n: &mut Vec<Note>,
    t: &[usize],
    times: i32,
    interval: f64,
    next_id: &mut dyn FnMut() -> i32,
) -> usize {
    if !valid(n, t) || times < 1 || interval.is_nan() || interval <= 0.0 {
        return 0;
    }
    let mut copies = Vec::new();
    for k in 1..=times {
        for &i in t {
            let mut c = n[i].clone();
            c.start += interval * k as f64;
            c.id = next_id();
            c.selected = false;
            copies.push(c);
        }
    }
    let k = copies.len();
    n.extend(copies);
    k
}

pub fn slice(n: &mut Vec<Note>, index: usize, at: f64, next_id: &mut dyn FnMut() -> i32) -> bool {
    if index >= n.len() {
        return false;
    }
    let x = &mut n[index];
    if at <= x.start + MIN_LENGTH || at >= x.end() - MIN_LENGTH {
        return false;
    }
    let mut right = x.clone();
    right.id = next_id();
    right.start = at;
    right.length = x.end() - at;
    x.length = at - x.start;
    n.push(right);
    true
}

pub fn clamp_velocity(v: i32) -> i32 {
    v.clamp(1, 127)
}

fn each_velocity(n: &mut [Note], t: &[usize], f: impl Fn(i32) -> i32) -> bool {
    if !valid(n, t) {
        return false;
    }
    let mut any = false;
    for &i in t {
        let v = clamp_velocity(f(n[i].velocity));
        if v != n[i].velocity {
            n[i].velocity = v;
            any = true;
        }
    }
    any
}

pub fn set_velocity(n: &mut [Note], t: &[usize], v: i32) -> bool {
    each_velocity(n, t, |_| v)
}
pub fn add_velocity(n: &mut [Note], t: &[usize], d: i32) -> bool {
    each_velocity(n, t, |v| v + d)
}
pub fn scale_velocity(n: &mut [Note], t: &[usize], f: f64) -> bool {
    each_velocity(n, t, |v| (v as f64 * f).round() as i32)
}

/// In time order: from the first note's velocity `from` to the last one's `to`.
pub fn ramp_velocity(n: &mut [Note], t_in: &[usize], from: i32, to: i32) -> bool {
    if !valid(n, t_in) {
        return false;
    }
    let t = by_time(n, t_in.to_vec());
    let (t0, t1) = (n[t[0]].start, n[t[t.len() - 1]].start);
    let mut any = false;
    for &i in &t {
        let f = if t1 > t0 {
            (n[i].start - t0) / (t1 - t0)
        } else {
            0.0
        };
        let v = clamp_velocity((from as f64 + (to - from) as f64 * f).round() as i32);
        if v != n[i].velocity {
            n[i].velocity = v;
            any = true;
        }
    }
    any
}

/// Around the mean: < 1 compress, > 1 expand.
pub fn compress_velocity(n: &mut [Note], t: &[usize], factor: f64) -> bool {
    if !valid(n, t) {
        return false;
    }
    let mut mean = 0.0f64;
    for &i in t {
        mean += n[i].velocity as f64;
    }
    mean /= t.len() as f64;
    each_velocity(n, t, |v| (mean + (v as f64 - mean) * factor).round() as i32)
}

pub fn random_velocity(n: &mut [Note], t_in: &[usize], lo: i32, hi: i32, seed: u32) -> bool {
    if !valid(n, t_in) {
        return false;
    }
    let (mut lo, mut hi) = (clamp_velocity(lo), clamp_velocity(hi));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    let mut rng = Mt19937::new(seed);
    let mut any = false;
    for i in by_time(n, t_in.to_vec()) {
        let v = rng.uniform_int(lo, hi);
        if v != n[i].velocity {
            n[i].velocity = v;
            any = true;
        }
    }
    any
}

/// +- `amount`.
pub fn humanize_velocity(n: &mut [Note], t_in: &[usize], amount: i32, seed: u32) -> bool {
    if !valid(n, t_in) || amount <= 0 {
        return false;
    }
    let mut rng = Mt19937::new(seed);
    let mut any = false;
    for i in by_time(n, t_in.to_vec()) {
        let v = clamp_velocity(n[i].velocity + rng.uniform_int(-amount, amount));
        if v != n[i].velocity {
            n[i].velocity = v;
            any = true;
        }
    }
    any
}

pub fn velocity_pattern(n: &[Note], t: &[usize]) -> Vec<i32> {
    if !valid(n, t) {
        return Vec::new();
    }
    by_time(n, t.to_vec())
        .into_iter()
        .map(|i| n[i].velocity)
        .collect()
}

/// Cycles `pattern` over the targets in time order.
pub fn apply_velocity_pattern(n: &mut [Note], t_in: &[usize], pattern: &[i32]) -> bool {
    if !valid(n, t_in) || pattern.is_empty() {
        return false;
    }
    let mut any = false;
    for (k, i) in by_time(n, t_in.to_vec()).into_iter().enumerate() {
        let v = clamp_velocity(pattern[k % pattern.len()]);
        if v != n[i].velocity {
            n[i].velocity = v;
            any = true;
        }
    }
    any
}
