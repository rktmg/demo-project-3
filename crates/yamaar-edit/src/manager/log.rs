//! Cheap undo log for the commands a view gesture derives (ADR-0012): before a command runs, the parts of the project it will
//! touch are remembered (changed clips by id, the track list, the settings ...), so a list of commands can be applied to a big
//! project all or nothing WITHOUT cloning the whole project (a clone of a large project costs hundreds of milliseconds).

use super::ProjectCommand as C;
use std::collections::HashSet;
use yamaar_core::Value;
use yamaar_model::{Asset, Clip, LaneInfo, Project, Settings, Track};

pub(super) enum Undo {
    None,
    /// Put these clips back at their indices (changed ones; removed ones are re-inserted in ascending index order).
    Clips {
        changed: Vec<(usize, Clip)>,
        removed: Vec<(usize, Clip)>,
        added: Vec<i64>,
        order: Option<Vec<i64>>,
    },
    Midi {
        clip: i64,
        was: Clip,
    },
    Tracks {
        all: Vec<Track>,
    },
    Assets(Vec<Asset>),
    Settings(Box<Settings>),
    BeatLab(
        Vec<LaneInfo>,
        Vec<yamaar_model::inserts::InsertRec>,
        Vec<Track>,
    ),
    Raw(Vec<(String, Option<Value>)>),
    RawAll(yamaar_core::Obj),
    Info(Box<Project>),
}

/// The clips of `p` named by `ids`, with their indices.
fn clips_at(p: &Project, ids: &HashSet<i64>) -> Vec<(usize, Clip)> {
    p.clips
        .iter()
        .enumerate()
        .filter(|(_, x)| ids.contains(&x.id))
        .map(|(i, x)| (i, x.clone()))
        .collect()
}

/// What `c` is about to change in `p`.
pub(super) fn capture(p: &Project, c: &C) -> Undo {
    match c {
        C::AddClips { clips } => Undo::Clips {
            changed: Vec::new(),
            removed: Vec::new(),
            added: clips.iter().map(|c| c.id).collect(),
            order: None,
        },
        C::RemoveClips { clips } => Undo::Clips {
            changed: Vec::new(),
            removed: clips_at(p, &clips.iter().copied().collect()),
            added: Vec::new(),
            order: None,
        },
        C::SetClips { clips } => Undo::Clips {
            changed: clips_at(p, &clips.iter().map(|c| c.id).collect()),
            removed: Vec::new(),
            added: Vec::new(),
            order: None,
        },
        C::SetClipMidi { clip, .. } => match p.clips.iter().find(|x| x.id == *clip) {
            Some(was) => Undo::Midi {
                clip: *clip,
                was: was.clone(),
            },
            None => Undo::None,
        },
        C::SetClipOrder { .. } => Undo::Clips {
            changed: Vec::new(),
            removed: Vec::new(),
            added: Vec::new(),
            order: Some(p.clips.iter().map(|c| c.id).collect()),
        },
        C::AddTrack { .. }
        | C::SetTracks { .. }
        | C::RemoveTracks { .. }
        | C::SetTrackOrder { .. } => Undo::Tracks {
            all: p.tracks.clone(),
        },
        C::Track(_) => Undo::None, // its own inverse is taken by the caller (`Command::apply` returns it)
        C::SetAssets { .. } => Undo::Assets(p.assets.clone()),
        C::SetSettings { .. } => Undo::Settings(Box::new(p.settings.clone())),
        C::SetBeatLabData { .. } => Undo::BeatLab(
            p.beat_lab_lanes.clone(),
            p.inserts.clone(),
            p.insert_channels.clone(),
        ),
        C::SetRawKeys { set, remove } => Undo::Raw(
            set.iter()
                .map(|(k, _)| k.as_str())
                .chain(remove.iter().map(String::as_str))
                .map(|k| (k.to_string(), p.raw.get(k).cloned()))
                .collect(),
        ),
        C::SetRack { .. } => Undo::RawAll(p.raw.clone()),
        C::SetProjectInfo { .. } => Undo::Info(Box::new(p.clone_without_clips())),
        _ => Undo::None,
    }
}

/// Puts `removed` clips back at the indices they had (ascending), in one pass.
fn reinsert(clips: &mut Vec<Clip>, removed: Vec<(usize, Clip)>) {
    if removed.is_empty() {
        return;
    }
    let total = clips.len() + removed.len();
    let mut kept = std::mem::take(clips).into_iter();
    let mut back = removed.into_iter().peekable();
    clips.reserve(total);
    while clips.len() < total {
        match back.next_if(|(i, _)| *i <= clips.len()) {
            Some((_, c)) => clips.push(c),
            None => match kept.next() {
                Some(c) => clips.push(c),
                None => clips.extend(back.by_ref().map(|(_, c)| c)),
            },
        }
    }
}

/// Puts back what `capture` remembered.
pub(super) fn restore(p: &mut Project, u: Undo) {
    match u {
        Undo::None => {}
        Undo::Clips {
            changed,
            removed,
            added,
            order,
        } => {
            let added: HashSet<i64> = added.into_iter().collect();
            p.clips.retain(|c| !added.contains(&c.id));
            for (i, c) in changed {
                if let Some(slot) = p.clips.get_mut(i) {
                    *slot = c;
                }
            }
            reinsert(&mut p.clips, removed);
            if let Some(order) = order {
                super::reorder_clips(&mut p.clips, &order);
            }
        }
        Undo::Midi { clip, was } => {
            if let Some(slot) = p.clips.iter_mut().find(|c| c.id == clip) {
                *slot = was;
            }
        }
        Undo::Tracks { all } => p.tracks = all,
        Undo::Assets(a) => p.assets = a,
        Undo::Settings(s) => p.settings = *s,
        Undo::BeatLab(l, i, c) => {
            p.beat_lab_lanes = l;
            p.inserts = i;
            p.insert_channels = c;
        }
        Undo::Raw(keys) => {
            for (k, v) in keys {
                match v {
                    Some(v) => p.raw.set(&k, v),
                    None => {
                        p.raw.remove(&k);
                    }
                }
            }
        }
        Undo::RawAll(o) => p.raw = o,
        Undo::Info(w) => {
            p.version = w.version;
            p.id = w.id.clone();
            p.name = w.name.clone();
            p.notes = w.notes.clone();
            p.modified = w.modified.clone();
            p.has_arrangement = w.has_arrangement;
            p.warnings = w.warnings.clone();
        }
    }
}
