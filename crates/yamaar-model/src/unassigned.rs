//! Clips that belong to no track (ADR-0004, ADR-0030). Deleting a track keeps its clips: they stay in `Project::clips`, the one list
//! there is, with `track_id == -1`. This module says which they are and what they need, and gives them a track again.
//!
//! Two optional clip keys, both gone as soon as the clip has a track: `keptUnassigned` ([`crate::lanes::KEPT_UNASSIGNED`]) and
//! `unassignedFrom` (`{track, name}`: the track that was deleted). Older versions keep them and do not act on them.

use crate::lanes::{self, KEPT_UNASSIGNED};
use crate::raw::{get_i64, get_str};
use crate::{Clip, ClipKind, Project, Track, TrackKind};
use std::collections::HashSet;
use yamaar_core::{Obj, Value};

const FROM: &str = "unassignedFrom";

/// The kind of track a clip needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Need {
    Audio,
    Midi,
    /// Pattern and automation clips stand on pattern tracks.
    Pattern,
}

impl Need {
    pub fn of(kind: &ClipKind) -> Need {
        match kind {
            ClipKind::Midi => Need::Midi,
            ClipKind::Pattern | ClipKind::Automation => Need::Pattern,
            ClipKind::Audio | ClipKind::Other(_) => Need::Audio,
        }
    }

    pub fn track_kind(self) -> TrackKind {
        match self {
            Need::Audio => TrackKind::Audio,
            Need::Midi => TrackKind::Midi,
            Need::Pattern => TrackKind::Pattern,
        }
    }

    /// "audio", "MIDI", "pattern": for messages.
    pub fn word(self) -> &'static str {
        match self {
            Need::Audio => "audio",
            Need::Midi => "MIDI",
            Need::Pattern => "pattern",
        }
    }
}

/// The track a clip was on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct From {
    pub track: i64,
    pub name: String,
}

/// A clip without a track, and what a list of them shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Unassigned {
    pub clip: i64,
    pub name: String,
    pub kind: ClipKind,
    pub start: f64,
    pub length: f64,
    /// Its legacy lane, 0 = none.
    pub lane: i64,
    /// The Insert it is routed to, 0 = none.
    pub insert: i64,
    /// `None`: the project was saved before the name was kept.
    pub from: Option<From>,
    /// It makes no sound now: the notes of a MIDI clip need the instrument of a track.
    pub silent: bool,
}

impl Unassigned {
    pub fn need(&self) -> Need {
        Need::of(&self.kind)
    }
}

pub fn is_unassigned(p: &Project, c: &Clip) -> bool {
    p.track(c.track_id).is_none()
}

fn from_of(c: &Clip) -> Option<From> {
    let o = c.raw.get(FROM)?.as_obj()?;
    Some(From {
        track: get_i64(o, "track", -1),
        name: get_str(o, "name", ""),
    })
}

/// Every clip without a track, the clips of one deleted track together, in the order of the song.
pub fn list(p: &Project) -> Vec<Unassigned> {
    let tracks: HashSet<i64> = p.tracks.iter().map(|t| t.id).collect();
    let mut out: Vec<Unassigned> = p
        .clips
        .iter()
        .filter(|c| !tracks.contains(&c.track_id))
        .map(|c| Unassigned {
            clip: c.id,
            name: c.name.clone(),
            kind: c.kind.clone(),
            start: c.start,
            length: c.length,
            lane: c.beat_lab_lane.max(0),
            insert: c.insert_index.max(0),
            from: from_of(c),
            silent: c.kind == ClipKind::Midi,
        })
        .collect();
    out.sort_by(|a, b| {
        // (unknown tracks last)
        let key = |u: &Unassigned| (u.from.is_none(), u.from.clone());
        key(a)
            .cmp(&key(b))
            .then(a.start.total_cmp(&b.start))
            .then(a.clip.cmp(&b.clip))
    });
    out
}

/// True when a clip that needs `need` can be put on track `t`.
pub fn fits(need: Need, t: &Track) -> bool {
    t.kind == need.track_kind() && !t.is_frozen() && !t.auto_organised && !t.studio_hidden
}

/// Takes the clips off track `id`, which is about to be deleted. They keep their place in the song and on the legacy lane they are
/// shown on. The clips a frozen track holds back come out again; its render goes when it only repeats them, and stays when they make
/// no sound without the track (MIDI).
pub(crate) fn release(p: &mut Project, id: i64) {
    let Some(t) = p.track(id) else { return };
    let from = {
        let mut o = Obj::new();
        o.set("track", Value::Num(id as f64));
        o.set("name", Value::Str(t.name.clone()));
        Value::Obj(o)
    };
    let held = t.freeze_clips();
    let render = t.freeze_clip_id();
    let map = lanes::compute_lanes(p);
    let lane = |p: &Project, c: &Clip| lanes::clip_lane_with(p, &map, c);
    if let Some(render) = render.filter(|_| !held.is_empty()) {
        if held.iter().any(|c| c.kind == ClipKind::Audio) {
            p.clips.retain(|c| c.id != render);
        }
        let used: HashSet<i64> = p.clips.iter().map(|c| c.id).collect();
        let mut next = used.iter().copied().max().unwrap_or(0).max(0);
        for mut c in held {
            c.track_id = id;
            if used.contains(&c.id) {
                next += 1;
                c.id = next;
            } else {
                next = next.max(c.id);
            }
            p.clips.push(c);
        }
    }
    let on: Vec<(usize, i64)> = p
        .clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.track_id == id)
        .map(|(i, c)| (i, lane(p, c)))
        .collect();
    for (i, lane) in on {
        let c = &mut p.clips[i];
        c.track_id = -1;
        c.beat_lab_lane = lane;
        // the user's deletion made it Unassigned: the ADR-0018 load migration must leave it alone
        c.raw.set(KEPT_UNASSIGNED, Value::Bool(true));
        c.raw.set(FROM, from.clone());
    }
}

/// What a clip carries only while it has no track.
pub(crate) fn marks(c: &Clip) -> Vec<(&'static str, Value)> {
    [KEPT_UNASSIGNED, FROM]
        .into_iter()
        .filter_map(|k| Some((k, c.raw.get(k)?.clone())))
        .collect()
}

fn check(p: &Project, clips: &[i64]) -> Result<Need, String> {
    let mut need = None;
    let mut seen = HashSet::new();
    for id in clips {
        let c = p.clips.iter().find(|c| c.id == *id);
        let c = c.ok_or_else(|| format!("There is no clip {id}."))?;
        if !is_unassigned(p, c) {
            return Err(format!("\"{}\" is on a track already.", c.name));
        }
        if !seen.insert(*id) {
            return Err("A clip was named twice.".into());
        }
        let n = Need::of(&c.kind);
        if need.is_some_and(|m| m != n) {
            return Err("These clips need different kinds of tracks.".into());
        }
        need = Some(n);
    }
    need.ok_or_else(|| "No clip was chosen.".into())
}

/// Puts Unassigned clips on track `track`, moved by `by` beats together (none before the start of the song). All or none.
pub fn assign(p: &mut Project, clips: &[i64], track: i64, by: f64) -> Result<(), String> {
    let need = check(p, clips)?;
    let t = p.track(track);
    let t = t.ok_or_else(|| "The track does not exist any more.".to_string())?;
    if t.is_frozen() {
        return Err(format!("\"{}\" is frozen. Unfreeze it first.", t.name));
    }
    if !fits(need, t) {
        return Err(format!(
            "These clips need {} {} track.",
            if need == Need::Audio { "an" } else { "a" },
            need.word()
        ));
    }
    if !by.is_finite() {
        return Err("The clips cannot be moved there.".into());
    }
    let set: HashSet<i64> = clips.iter().copied().collect();
    let mine = || p.clips.iter().filter(|c| set.contains(&c.id));
    let first = mine().map(|c| c.start).fold(f64::INFINITY, f64::min);
    let by = by.max(-first);
    for c in p.clips.iter_mut().filter(|c| set.contains(&c.id)) {
        c.track_id = track;
        c.start = (c.start + by).max(0.0);
        c.raw.remove(KEPT_UNASSIGNED);
        c.raw.remove(FROM);
    }
    Ok(())
}

/// Puts Unassigned clips on a new track of their kind, before the Master. Returns its id. Without `name` it is called as the track the
/// clips come from, when they all come from one.
pub fn assign_to_new(p: &mut Project, clips: &[i64], name: Option<&str>) -> Result<i64, String> {
    let need = check(p, clips)?;
    let froms: HashSet<Option<From>> = p
        .clips
        .iter()
        .filter(|c| clips.contains(&c.id))
        .map(from_of)
        .collect();
    let old = match (froms.len(), froms.into_iter().next().flatten()) {
        (1, Some(f)) if !f.name.trim().is_empty() => Some(f.name),
        _ => None,
    };
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or(old)
        .unwrap_or_else(|| "Recovered clips".into());
    let used = p.tracks.iter().map(|t| t.id).max().unwrap_or(0);
    let id = used.max(0) + 1;
    let master = p.tracks.iter().position(|t| t.kind == TrackKind::Master);
    let at = master.unwrap_or(p.tracks.len());
    p.tracks
        .insert(at, Track::new(id, &name, need.track_kind()));
    match assign(p, clips, id, 0.0) {
        Ok(()) => Ok(id),
        Err(e) => {
            p.tracks.remove(at);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delete::delete_track;
    use crate::{Asset, Note};

    fn note() -> Note {
        Note {
            id: 1,
            pitch: 60,
            velocity: 0.8,
            start: 0.0,
            length: 1.0,
            raw: Default::default(),
        }
    }

    fn project() -> Project {
        let mut p = Project::new("u", "U");
        p.tracks = vec![
            Track::new(1, "Vox", TrackKind::Audio),
            Track::new(2, "Keys", TrackKind::Midi),
            Track::new(3, "Beats", TrackKind::Pattern),
            Track::new(4, "Other vox", TrackKind::Audio),
            Track::new(9, "Master", TrackKind::Master),
        ];
        p.assets.push(Asset {
            id: "a".into(),
            path: "/a.wav".into(),
            ..Default::default()
        });
        let clip = |id: i64, track: i64, kind: ClipKind, start: f64| {
            let asset = if kind == ClipKind::Audio { "a" } else { "" };
            let mut c = Clip::new_audio(id, track, asset, start, 4.0);
            c.name = format!("c{id}");
            if kind == ClipKind::Midi {
                c.notes.push(note());
            }
            c.kind = kind;
            c
        };
        p.clips = vec![
            clip(10, 1, ClipKind::Audio, 8.0),
            clip(11, 1, ClipKind::Audio, 0.0),
            clip(12, 2, ClipKind::Midi, 0.0),
            clip(13, 3, ClipKind::Pattern, 4.0),
            clip(14, 4, ClipKind::Audio, 0.0),
        ]
        .into();
        p
    }

    fn lanes_of(p: &Project) -> Vec<(i64, i64)> {
        p.clips
            .iter()
            .map(|c| (c.id, lanes::clip_lane(p, c)))
            .collect()
    }

    #[test]
    fn a_deleted_tracks_clips_keep_their_lane_and_know_where_they_come_from() {
        let mut p = project();
        let before = lanes_of(&p);
        delete_track(&mut p, 1).unwrap();
        delete_track(&mut p, 2).unwrap();
        let after = lanes_of(&p);
        for id in [10, 11, 12] {
            let of = |v: &[(i64, i64)]| v.iter().find(|(c, _)| *c == id).unwrap().1;
            assert!(of(&before) > 0);
            assert_eq!(of(&after), of(&before), "clip {id} stays where it is shown");
        }
        let all = list(&p);
        let short: Vec<(i64, &str, bool)> = all
            .iter()
            .map(|u| (u.clip, u.from.as_ref().unwrap().name.as_str(), u.silent))
            .collect();
        assert_eq!(
            short,
            [(11, "Vox", false), (10, "Vox", false), (12, "Keys", true)]
        );
        // the marks survive a save
        let c = &p.clips[0];
        let back = Clip::from_value(&c.to_value()).unwrap();
        assert_eq!(from_of(&back), from_of(c));
    }

    #[test]
    fn clips_are_given_a_track_all_or_none_and_lose_their_marks() {
        let mut p = project();
        delete_track(&mut p, 1).unwrap();
        delete_track(&mut p, 2).unwrap();
        let before = p.clone();
        for (clips, track) in [
            (vec![10, 12], 4), // two kinds
            (vec![12], 4),     // MIDI on an audio track
            (vec![10, 99], 4), // no such clip
            (vec![10, 10], 4), // twice
            (vec![10, 14], 4), // one has a track
            (vec![10], 77),    // no such track
            (vec![10], 9),     // the Master
            (Vec::new(), 4),   // nothing
        ] {
            assert!(assign(&mut p, &clips, track, 0.0).is_err(), "{clips:?}");
            assert_eq!(p, before, "nothing changed");
        }
        p.track_mut(4).unwrap().set_freeze(500, &[]);
        assert!(assign(&mut p, &[10], 4, 0.0)
            .unwrap_err()
            .contains("frozen"));
        p.track_mut(4).unwrap().clear_freeze();
        // moved together, never before the start
        assign(&mut p, &[10, 11], 4, -20.0).unwrap();
        let at = |p: &Project, id| p.clips.iter().find(|c| c.id == id).unwrap().clone();
        assert_eq!((at(&p, 11).start, at(&p, 10).start), (0.0, 8.0));
        assert!([10, 11].iter().all(|i| at(&p, *i).track_id == 4));
        assert!([10, 11].iter().all(|i| marks(&at(&p, *i)).is_empty()));
        assert_eq!(at(&p, 10).beat_lab_lane, at(&before, 10).beat_lab_lane);
        assert_eq!(list(&p).len(), 1);
    }

    #[test]
    fn a_new_track_takes_the_name_of_the_deleted_one() {
        let mut p = project();
        delete_track(&mut p, 1).unwrap();
        let id = assign_to_new(&mut p, &[10, 11], None).unwrap();
        let t = p.track(id).unwrap();
        assert_eq!((t.name.as_str(), &t.kind), ("Vox", &TrackKind::Audio));
        assert_eq!(p.tracks.last().unwrap().kind, TrackKind::Master);
        assert!(list(&p).is_empty());
        delete_track(&mut p, 3).unwrap();
        let id = assign_to_new(&mut p, &[13], Some(" Drums ")).unwrap();
        assert_eq!(p.track(id).unwrap().name, "Drums");
        assert_eq!(p.track(id).unwrap().kind, TrackKind::Pattern);
        let tracks = p.tracks.len();
        assert!(assign_to_new(&mut p, &[], None).is_err());
        assert_eq!(p.tracks.len(), tracks, "no empty track is left behind");
    }

    #[test]
    fn deleting_a_frozen_track_brings_out_the_clips_it_held_back() {
        // MIDI: the notes come back, and the render goes on sounding
        let mut p = project();
        let own: Vec<Clip> = p
            .clips
            .iter()
            .filter(|c| c.track_id == 2)
            .cloned()
            .collect();
        p.clips.retain(|c| c.track_id != 2);
        p.clips.push(Clip::new_audio(50, 2, "a", 0.0, 4.0));
        p.track_mut(2).unwrap().set_freeze(50, &own);
        delete_track(&mut p, 2).unwrap();
        let keys: Vec<Unassigned> = list(&p);
        let ids: Vec<i64> = keys.iter().map(|u| u.clip).collect();
        assert_eq!(ids, [12, 50]);
        let midi = p.clips.iter().find(|c| c.id == 12).unwrap();
        assert_eq!(midi.notes.len(), 1, "the notes are not lost");
        // audio: its own clips take the place of the render, so nothing sounds twice
        let mut p = project();
        let own: Vec<Clip> = p
            .clips
            .iter()
            .filter(|c| c.track_id == 1)
            .cloned()
            .collect();
        p.clips.retain(|c| c.track_id != 1);
        p.clips.push(Clip::new_audio(50, 1, "a", 0.0, 12.0));
        p.track_mut(1).unwrap().set_freeze(50, &own);
        let whole = p.clone();
        delete_track(&mut p, 1).unwrap();
        let ids: Vec<i64> = list(&p).iter().map(|u| u.clip).collect();
        assert_eq!(ids, [11, 10]);
        // and with its clips, nothing of the frozen track is left
        let mut p = whole;
        assert_eq!(crate::delete::delete_track_and_clips(&mut p, 1).unwrap(), 2);
        assert_eq!(p.clips.len(), 3);
        assert!(list(&p).is_empty());
    }

    #[test]
    fn an_old_projects_unassigned_clip_has_no_track_name() {
        let mut p = project();
        p.clips[0].track_id = -1;
        let l = list(&p);
        assert_eq!((l.len(), l[0].from.clone()), (1, None));
        let id = assign_to_new(&mut p, &[10], None).unwrap();
        assert_eq!(p.track(id).unwrap().name, "Recovered clips");
    }
}
