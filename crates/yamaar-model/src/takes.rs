//! Takes (ADR-0027). Recording over audio keeps what was there: the old clips and the new recording become takes of one group, and for
//! every moment of the group one take is chosen. What is chosen stands on the track as ordinary clips, so playback, export, the mixer
//! and the views need to know nothing about takes; choosing builds those clips again, with a short crossfade where two takes meet.
//!
//! Stored in the optional root key `takeGroups`: `[{id, takes: [{id, name, clips: [...]}], comp: [{from, to, take}]}]`, in beats of
//! the song. A clip made from a group has the key `takeGroup`. Older versions keep both keys and play the clips. A group none of
//! whose clips is left on the track is over.

use crate::raw::{get_f64, get_i64, get_str};
use crate::tempo::{self, Clock};
use crate::{Clip, ClipKind, Project};
use yamaar_core::{Obj, Value};

const KEY: &str = "takeGroups";
const TAG: &str = "takeGroup";
/// Keys of a clip edge that meets another take: how long it fades and where in the clip's audio that edge is. When the clip is cut or
/// trimmed there afterwards, the edge is a different one and plays without the fade.
const JOIN_IN: &str = "joinIn";
const JOIN_OUT: &str = "joinOut";
/// Seconds on each side of a joint in which both takes sound.
const JOIN: f64 = 0.005;
const EPS: f64 = 1e-6;

#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub id: i64,
    pub name: String,
    /// What plays when this take is chosen everywhere, in beats of the song.
    pub clips: Vec<Clip>,
}

impl Take {
    fn covers(&self, from: f64, to: f64) -> bool {
        self.clips
            .iter()
            .any(|c| c.start < to - EPS && c.start + c.length > from + EPS)
    }
}

/// From `from` to `to` the group plays take `take`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub from: f64,
    pub to: f64,
    pub take: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TakeGroup {
    pub id: i64,
    /// Where its clips are now.
    pub track: i64,
    /// In the order they were recorded.
    pub takes: Vec<Take>,
    pub comp: Vec<Part>,
}

impl TakeGroup {
    /// From the first to the last beat any take has.
    pub fn range(&self) -> (f64, f64) {
        let clips = self.takes.iter().flat_map(|t| &t.clips);
        clips.fold((f64::INFINITY, 0.0), |(a, b), c| {
            (a.min(c.start), b.max(c.start + c.length))
        })
    }

    fn shift(&mut self, beats: f64) {
        for c in self.takes.iter_mut().flat_map(|t| &mut t.clips) {
            c.start += beats;
        }
        for p in &mut self.comp {
            p.from += beats;
            p.to += beats;
        }
    }

    /// Puts take `take` over a part of the comp.
    fn overlay(&mut self, from: f64, to: f64, take: i64) {
        let mut out: Vec<Part> = Vec::new();
        for p in &self.comp {
            for (a, b) in [(p.from, p.to.min(from)), (p.from.max(to), p.to)] {
                if b > a + EPS {
                    out.push(Part {
                        from: a,
                        to: b,
                        ..*p
                    });
                }
            }
        }
        out.push(Part { from, to, take });
        out.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut joined: Vec<Part> = Vec::new();
        for p in out {
            match joined.last_mut() {
                Some(l) if l.take == p.take && (l.to - p.from).abs() < EPS => l.to = p.to,
                _ => joined.push(p),
            }
        }
        self.comp = joined;
    }

    fn to_value(&self) -> Value {
        let num = Value::Num;
        let mut o = Obj::new();
        o.set("id", num(self.id as f64));
        let take = |t: &Take| {
            let mut o = Obj::new();
            o.set("id", num(t.id as f64));
            o.set("name", Value::Str(t.name.clone()));
            o.set(
                "clips",
                Value::Arr(t.clips.iter().map(Clip::to_value).collect()),
            );
            Value::Obj(o)
        };
        o.set("takes", Value::Arr(self.takes.iter().map(take).collect()));
        let part = |p: &Part| {
            let mut o = Obj::new();
            o.set("from", num(p.from));
            o.set("to", num(p.to));
            o.set("take", num(p.take as f64));
            Value::Obj(o)
        };
        o.set("comp", Value::Arr(self.comp.iter().map(part).collect()));
        Value::Obj(o)
    }
}

fn read(v: &Value) -> Option<TakeGroup> {
    let o = v.as_obj()?;
    let list = |o: &Obj, k: &str| -> Vec<Value> {
        o.get(k)
            .and_then(Value::as_arr)
            .map(<[Value]>::to_vec)
            .unwrap_or_default()
    };
    let take = |v: &Value| {
        let o = v.as_obj()?;
        let clips: Vec<Clip> = list(o, "clips")
            .iter()
            .filter_map(Clip::from_value)
            .collect();
        (!clips.is_empty()).then(|| Take {
            id: get_i64(o, "id", 0),
            name: get_str(o, "name", ""),
            clips,
        })
    };
    let part = |v: &Value| {
        let o = v.as_obj()?;
        let p = Part {
            from: get_f64(o, "from", 0.0),
            to: get_f64(o, "to", 0.0),
            take: get_i64(o, "take", 0),
        };
        (p.to > p.from).then_some(p)
    };
    let g = TakeGroup {
        id: get_i64(o, "id", 0),
        track: -1,
        takes: list(o, "takes").iter().filter_map(take).collect(),
        comp: list(o, "comp").iter().filter_map(part).collect(),
    };
    (g.id > 0 && !g.takes.is_empty() && !g.comp.is_empty()).then_some(g)
}

/// The group a clip was made from.
pub fn group_of(c: &Clip) -> Option<i64> {
    let id = get_i64(&c.raw, TAG, 0);
    (id > 0 && c.kind == ClipKind::Audio).then_some(id)
}

/// Finds where a stored group is now: the track its clips are on, and how far they were moved together. `None`: it has no clip left.
fn place(p: &Project, mut g: TakeGroup) -> Option<TakeGroup> {
    let mine: Vec<&Clip> = p
        .clips
        .iter()
        .filter(|c| group_of(c) == Some(g.id))
        .collect();
    let on = |t: i64| mine.iter().filter(move |c| c.track_id == t);
    g.track = mine
        .iter()
        .map(|c| c.track_id)
        .max_by_key(|t| (on(*t).count(), -t))?;
    // the clips the comp makes, against those that are there: all moved by one distance = the group was moved
    let mut want: Vec<f64> = build(&g, &Clock::of(p))
        .into_iter()
        .map(|c| c.start)
        .collect();
    let mut have: Vec<f64> = on(g.track).map(|c| c.start).collect();
    want.sort_by(f64::total_cmp);
    have.sort_by(f64::total_cmp);
    if let (Some(a), Some(b)) = (want.first(), have.first()) {
        let by = b - a;
        // (right after a recording the clips have no crossfades yet: their edges are up to `JOIN` away)
        let all = want
            .iter()
            .zip(&have)
            .all(|(a, b)| (b - a - by).abs() < 0.05);
        if want.len() == have.len() && all && by.abs() > 1e-3 {
            g.shift(by);
        }
    }
    Some(g)
}

/// The project's take groups that still have a clip, each where it is now.
pub fn groups(p: &Project) -> Vec<TakeGroup> {
    match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(read)
            .filter_map(|g| place(p, g))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn group(p: &Project, id: i64) -> Option<TakeGroup> {
    match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(read)
            .find(|g| g.id == id)
            .and_then(|g| place(p, g)),
        _ => None,
    }
}

fn store(p: &mut Project, g: &TakeGroup) {
    let mut list = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    let is = |v: &Value| v.as_obj().is_some_and(|o| get_i64(o, "id", 0) == g.id);
    match list.iter().position(is) {
        Some(i) => list[i] = g.to_value(),
        None => list.push(g.to_value()),
    }
    p.raw.set(KEY, Value::Arr(list));
}

fn forget(p: &mut Project, id: i64) {
    if let Some(Value::Arr(a)) = p.raw.get_mut(KEY) {
        a.retain(|v| v.as_obj().is_none_or(|o| get_i64(o, "id", 0) != id));
        if a.is_empty() {
            p.raw.remove(KEY);
        }
    }
}

/// The seconds of audio at the left and the right edge of a clip, counted in its source.
fn edges(c: &Clip, clock: &Clock) -> (f64, f64) {
    let from = c.source_offset_seconds;
    (
        from,
        from + clock.seconds(c.start + c.length) - clock.seconds(c.start),
    )
}

fn put_join(raw: &mut Obj, key: &str, edge: f64, seconds: f64) {
    let mut o = Obj::new();
    o.set("edge", Value::Num(edge));
    o.set("seconds", Value::Num(seconds));
    raw.set(key, Value::Obj(o));
}

/// How many seconds a clip fades in and out because another take meets it there (0 = a plain edge).
pub fn joins(c: &Clip, clock: &Clock) -> (f64, f64) {
    let (left, right) = edges(c, clock);
    let read = |key: &str, edge: f64| {
        let o = c.raw.get(key).and_then(Value::as_obj);
        o.filter(|o| (get_f64(o, "edge", f64::NAN) - edge).abs() < 1e-3)
            .map_or(0.0, |o| get_f64(o, "seconds", 0.0).clamp(0.0, 1.0))
    };
    (read(JOIN_IN, left), read(JOIN_OUT, right))
}

/// The clips a group puts on the track. Their ids and the track are still to be given.
fn build(g: &TakeGroup, clock: &Clock) -> Vec<Clip> {
    let later = |beat: f64, by: f64| clock.beat(clock.seconds(beat) + by) - beat;
    let mut out = Vec::new();
    for (i, part) in g.comp.iter().enumerate() {
        let Some(take) = g.takes.iter().find(|t| t.id == part.take) else {
            continue;
        };
        let meets = |other: Option<&Part>, at: f64| {
            other.is_some_and(|o| {
                let there = |p: f64| (p - at).abs() < EPS;
                let t = g.takes.iter().find(|t| t.id == o.take);
                (there(o.from) || there(o.to)) && t.is_some_and(|t| t.covers(at - 0.01, at + 0.01))
            })
        };
        let joined_left = i > 0 && meets(g.comp.get(i - 1), part.from);
        let joined_right = meets(g.comp.get(i + 1), part.to);
        for src in &take.clips {
            let end = src.start + src.length;
            let (mut a, mut b) = (part.from.max(src.start), part.to.min(end));
            if b <= a + EPS {
                continue;
            }
            let (mut fade_in, mut fade_out) = (0.0, 0.0);
            if joined_left && (a - part.from).abs() < EPS {
                let to = (a + later(a, -JOIN)).max(src.start);
                fade_in = JOIN + clock.seconds(a) - clock.seconds(to);
                a = to;
            }
            if joined_right && (b - part.to).abs() < EPS {
                let to = (b + later(b, JOIN)).min(end);
                fade_out = JOIN + clock.seconds(to) - clock.seconds(b);
                b = to;
            }
            let mut c = src.clone();
            tempo::trim_start(&mut c, clock, a);
            c.length = b - a;
            c.source_length = c.length;
            c.raw.set(TAG, Value::Num(g.id as f64));
            c.raw.remove(JOIN_IN);
            c.raw.remove(JOIN_OUT);
            let (left, right) = edges(&c, clock);
            if fade_in > 0.0 {
                put_join(&mut c.raw, JOIN_IN, left, fade_in);
            }
            if fade_out > 0.0 {
                put_join(&mut c.raw, JOIN_OUT, right, fade_out);
            }
            out.push(c);
        }
    }
    out
}

/// Puts the clips of the comp on the track in place of the ones that are there.
fn rebuild(p: &mut Project, g: &TakeGroup) {
    let clock = Clock::of(p);
    let (from, to) = g.range();
    let mut ids = Vec::new();
    let mut like: Option<(i64, i64)> = None;
    let mut marks = Vec::new(); // (a group whose track was deleted stays where it is)
    p.clips.retain_mut(|c| {
        if group_of(c) != Some(g.id) {
            return true;
        }
        if c.track_id == g.track && c.start < to + 0.1 && c.start + c.length > from - 0.1 {
            if like.is_none() {
                like = Some((c.beat_lab_lane, c.insert_index));
                marks = crate::unassigned::marks(c);
            }
            ids.push(c.id);
            return false;
        }
        c.raw.remove(TAG); // a copy somewhere else is a clip of its own
        true
    });
    let mut next = p.clips.iter().map(|c| c.id).chain(ids.iter().copied());
    let mut next = next.by_ref().max().unwrap_or(0).max(0) + 1;
    let mut ids = ids.into_iter();
    for mut c in build(g, &clock) {
        c.id = ids.next().unwrap_or_else(|| {
            next += 1;
            next - 1
        });
        c.track_id = g.track;
        (c.beat_lab_lane, c.insert_index) = like.unwrap_or((c.beat_lab_lane, c.insert_index));
        for (key, value) in &marks {
            c.raw.set(key, value.clone());
        }
        p.clips.push(c);
    }
}

/// The audio clips a recording from `from` to `to` on a track would cover.
pub(crate) fn covered(p: &Project, track: i64, from: f64, to: f64) -> Vec<Clip> {
    p.clips
        .iter()
        .filter(|c| {
            c.kind == ClipKind::Audio
                && !c.asset_id.is_empty()
                && c.track_id == track
                && c.start < to - EPS
                && c.start + c.length > from + EPS
        })
        .cloned()
        .collect()
}

/// A recording became the clip `new` over the clips `old` (as they were before, see [`covered`]; `was` is the group they belonged to):
/// all of it becomes takes. The clips on the track stay as they are.
pub(crate) fn record_over(p: &mut Project, old: Vec<Clip>, was: Option<TakeGroup>, new: i64) {
    let Some(clip) = p.clips.iter().find(|c| c.id == new).cloned() else {
        return;
    };
    if old.is_empty() {
        return;
    }
    let mut g = was.unwrap_or_else(|| TakeGroup {
        id: match p.raw.get(KEY) {
            Some(Value::Arr(a)) => a
                .iter()
                .filter_map(Value::as_obj)
                .map(|o| get_i64(o, "id", 0))
                .max()
                .unwrap_or(0)
                .max(0),
            _ => 0,
        } + 1,
        track: clip.track_id,
        takes: Vec::new(),
        comp: Vec::new(),
    });
    let add = |g: &mut TakeGroup, clips: Vec<Clip>| {
        let id = g.takes.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        for c in &clips {
            g.overlay(c.start, c.start + c.length, id);
        }
        let name = format!("Take {id}");
        g.takes.push(Take { id, name, clips });
    };
    let loose: Vec<Clip> = old
        .iter()
        .filter(|c| group_of(c) != Some(g.id))
        .cloned()
        .collect();
    if !loose.is_empty() {
        add(&mut g, loose);
    }
    add(&mut g, vec![clip]);
    let (from, to) = g.range();
    let ids: Vec<(String, i64)> = old.iter().map(|c| (c.asset_id.clone(), c.id)).collect();
    for c in &mut p.clips {
        let inside = c.track_id == g.track && c.start < to - EPS && c.start + c.length > from + EPS;
        let piece = ids.iter().any(|(a, _)| *a == c.asset_id);
        if c.id == new || (inside && piece) {
            c.raw.set(TAG, Value::Num(g.id as f64));
        }
    }
    store(p, &g);
}

const GONE: &str = "These takes are no longer in the project.";

fn change(
    p: &mut Project,
    id: i64,
    f: impl FnOnce(&mut TakeGroup) -> Result<(), String>,
) -> Result<(), String> {
    let mut g = group(p, id).ok_or(GONE)?;
    if p.track(g.track).is_some_and(crate::Track::is_frozen) {
        return Err("Unfreeze the track first.".into());
    }
    f(&mut g)?;
    rebuild(p, &g);
    store(p, &g);
    Ok(())
}

/// Plays take `take` from `from` to `to`. Where the take has no audio, what was chosen before stays.
pub fn choose(p: &mut Project, id: i64, take: i64, from: f64, to: f64) -> Result<(), String> {
    if !(from.is_finite() && to.is_finite() && to > from + EPS) {
        return Err("Choose a part of the take that has a length.".into());
    }
    change(p, id, |g| {
        let t = g.takes.iter().find(|t| t.id == take).ok_or(GONE)?;
        let reach = |c: &Clip| (from.max(c.start), to.min(c.start + c.length));
        let parts: Vec<(f64, f64)> = t.clips.iter().map(reach).collect();
        if !parts.iter().any(|(a, b)| b > a) {
            return Err(format!("\"{}\" has no audio here.", t.name));
        }
        for (a, b) in parts.into_iter().filter(|(a, b)| *b > *a + EPS) {
            g.overlay(a, b, take);
        }
        Ok(())
    })
}

/// Removes a take from its group. Where it was chosen the newest other take plays.
pub fn delete_take(p: &mut Project, id: i64, take: i64) -> Result<(), String> {
    change(p, id, |g| {
        if g.takes.len() < 2 {
            return Err("The last take cannot be deleted. Delete its clip instead.".into());
        }
        let i = g.takes.iter().position(|t| t.id == take).ok_or(GONE)?;
        g.takes.remove(i);
        let (gone, rest): (Vec<Part>, Vec<Part>) = g.comp.iter().partition(|c| c.take == take);
        g.comp = rest;
        for part in gone {
            // oldest first, so that the newest ends on top
            let clips = g
                .takes
                .iter()
                .flat_map(|t| t.clips.iter().map(|c| (t.id, c)));
            let fill: Vec<(i64, f64, f64)> = clips
                .map(|(t, c)| (t, part.from.max(c.start), part.to.min(c.start + c.length)))
                .filter(|(_, a, b)| *b > *a + EPS)
                .collect();
            for (t, a, b) in fill {
                g.overlay(a, b, t);
            }
        }
        if g.comp.is_empty() {
            return Err("No other take has audio here.".into());
        }
        Ok(())
    })
}

pub fn rename_take(p: &mut Project, id: i64, take: i64, name: &str) -> Result<(), String> {
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() {
        return Err("A take needs a name.".into());
    }
    let mut g = group(p, id).ok_or(GONE)?;
    g.takes.iter_mut().find(|t| t.id == take).ok_or(GONE)?.name = name;
    store(p, &g);
    Ok(())
}

/// Keeps what is chosen and forgets the other takes: the clips stay as ordinary clips.
pub fn flatten(p: &mut Project, id: i64) -> Result<(), String> {
    group(p, id).ok_or(GONE)?;
    forget(p, id);
    for c in &mut p.clips {
        if get_i64(&c.raw, TAG, 0) == id {
            c.raw.remove(TAG);
        }
    }
    Ok(())
}

/// The assets the takes of the project need, chosen or not.
pub fn assets(p: &Project) -> Vec<String> {
    let clips = groups(p).into_iter().flat_map(|g| g.takes);
    clips
        .flat_map(|t| t.clips)
        .map(|c| c.asset_id)
        .filter(|a| !a.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorded::{add_recorded_takes, RecordedTake};
    use crate::{Track, TrackKind};

    fn record(p: &mut Project, n: i64, start: f64, length: f64) {
        let take = RecordedTake {
            track_id: 1,
            path: format!("/r/Take {n}.wav"),
            channels: 1,
            sample_rate: 48000.0,
            duration_seconds: 60.0,
            start_beats: start,
            length_beats: length,
            offset_seconds: 1.0,
        };
        assert_eq!(add_recorded_takes(p, &[take]).len(), 1);
    }

    /// Three recordings over beats 0..8, 0..8 and 2..6 at 120 BPM.
    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.settings.bpm = 120.0;
        p.tracks.push(Track::new(1, "Vox", TrackKind::Audio));
        record(&mut p, 1, 0.0, 8.0);
        assert!(groups(&p).is_empty(), "one recording has no takes");
        record(&mut p, 2, 0.0, 8.0);
        record(&mut p, 3, 2.0, 4.0);
        p
    }

    /// (asset number, start, end) of what is on the track, rounded to a hundredth of a beat.
    fn heard(p: &Project) -> Vec<(char, f64, f64)> {
        let round = |x: f64| (x * 100.0).round() / 100.0;
        let mut v: Vec<_> = p
            .clips
            .iter()
            .map(|c| {
                let path = &p.asset(&c.asset_id).unwrap().path;
                let n = path.chars().rev().nth(4).unwrap();
                // the audio did not move: beat 0 of the song is second 1 of a take that starts there
                (n, round(c.start), round(c.start + c.length))
            })
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v
    }

    #[test]
    fn recording_over_audio_keeps_every_take_and_plays_the_newest() {
        let p = project();
        assert_eq!(
            heard(&p),
            [('2', 0.0, 2.0), ('3', 2.0, 6.0), ('2', 6.0, 8.0)]
        );
        let g = groups(&p);
        assert_eq!(g.len(), 1);
        let names: Vec<&str> = g[0].takes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Take 1", "Take 2", "Take 3"]);
        let comp: Vec<_> = g[0].comp.iter().map(|c| (c.from, c.to, c.take)).collect();
        assert_eq!(comp, [(0.0, 2.0, 2), (2.0, 6.0, 3), (6.0, 8.0, 2)]);
        // the file of the take that is not heard stays in the project, also after a save
        let mut p = Project::from_value(&p.to_value()).unwrap();
        assert!(crate::assets::prune_unused_assets(&mut p).is_empty());
        assert_eq!(p.assets.len(), 3);
        assert_eq!(groups(&p), g);
    }

    #[test]
    fn choosing_a_part_plays_that_take_there_with_its_audio_in_place() {
        let mut p = project();
        let id = groups(&p)[0].id;
        choose(&mut p, id, 1, 1.0, 4.0).unwrap();
        // 5 ms on each side of a joint is a hundredth of a beat at 120 BPM
        assert_eq!(
            heard(&p),
            [
                ('2', 0.0, 1.01),
                ('1', 0.99, 4.01),
                ('3', 3.99, 6.0),
                ('2', 5.99, 8.0)
            ]
        );
        let clock = Clock::of(&p);
        for c in &p.clips {
            let zero = if p.asset(&c.asset_id).unwrap().path.contains('3') {
                2.0
            } else {
                0.0
            };
            let want = 1.0 + (c.start - zero) * 0.5;
            assert!((c.source_offset_seconds - want).abs() < 1e-9);
            let (a, b) = joins(c, &clock);
            assert_eq!(a > 0.004, c.start > 0.0, "a fade only at a joint");
            assert_eq!(b > 0.004, c.start + c.length < 8.0 - 1e-6);
        }
        // outside its audio a take cannot be chosen, and a longer choice stops where its audio does
        assert!(choose(&mut p, id, 3, 6.5, 7.0).is_err());
        choose(&mut p, id, 3, 0.0, 8.0).unwrap();
        assert_eq!(
            heard(&p),
            [
                ('2', 0.0, 1.01),
                ('1', 0.99, 2.01),
                ('3', 2.0, 6.0),
                ('2', 5.99, 8.0)
            ]
        );
        choose(&mut p, id, 1, 0.0, 8.0).unwrap();
        assert_eq!(heard(&p), [('1', 0.0, 8.0)]);
        assert!(
            choose(&mut p, id, 1, 3.0, 3.0).is_err() && choose(&mut p, 9, 1, 0.0, 1.0).is_err()
        );
    }

    #[test]
    fn a_group_that_was_moved_is_chosen_where_it_is_and_a_copy_is_left_alone() {
        let mut p = project();
        let id = groups(&p)[0].id;
        for c in &mut p.clips {
            c.start += 16.0;
            c.beat_lab_lane = 4;
            c.insert_index = 6;
        }
        let mut copy = p.clips[0].clone();
        copy.id = 77;
        copy.track_id = 5;
        p.clips.push(copy);
        assert_eq!(group(&p, id).unwrap().range(), (16.0, 24.0));
        choose(&mut p, id, 1, 16.0, 24.0).unwrap();
        assert_eq!(p.clips.len(), 2);
        let c = p.clips.iter().find(|c| c.track_id == 1).unwrap();
        assert_eq!((c.start, c.length), (16.0, 8.0));
        assert_eq!((c.beat_lab_lane, c.insert_index), (4, 6));
        assert!(p.clips.iter().any(|c| c.id == 77 && group_of(c).is_none()));
    }

    #[test]
    fn a_take_can_be_deleted_renamed_and_the_rest_forgotten() {
        let mut p = project();
        let id = groups(&p)[0].id;
        rename_take(&mut p, id, 2, " Loud ").unwrap();
        assert_eq!(group(&p, id).unwrap().takes[1].name, "Loud");
        assert!(rename_take(&mut p, id, 2, " ").is_err());
        delete_take(&mut p, id, 3).unwrap();
        assert_eq!(heard(&p), [('2', 0.0, 8.0)]);
        delete_take(&mut p, id, 2).unwrap();
        assert_eq!(heard(&p), [('1', 0.0, 8.0)]);
        assert!(delete_take(&mut p, id, 1).is_err());
        let mut p = project();
        flatten(&mut p, id).unwrap();
        assert!(groups(&p).is_empty() && p.raw.get(KEY).is_none());
        assert_eq!(p.clips.len(), 3);
        assert_eq!(crate::assets::prune_unused_assets(&mut p).len(), 1);
        assert!(flatten(&mut p, id).is_err());
    }
}
