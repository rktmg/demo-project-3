//! Canonical routing view of a project (ADR-0001 / ADR-0003 / ADR-0004): where does each clip play?
//!
//! The file still stores a clip's routing as `Clip::insert_index` (0 = the clip's own track strip, N > 0 = Insert N). This module
//! gives that data its approved meaning without changing the stored form:
//!
//! * [`Assignment::Bound`] - the clip plays through one mixer channel (a track strip, or an Insert);
//! * [`Assignment::Unassigned`] - the clip belongs to no track; the engine still plays it to the Master (O-1), never silently.
//!
//! [`resolve_assignments`] is the pure migration rule of ADR-0003 (`insert_index == 0` -> `Bound(own track channel)`), with a
//! report of everything it had to create or could not resolve. [`validate_routing`] finds routing cycles and dangling routes.
//! Nothing here mutates a project.

use crate::clip::ClipKind;
use crate::ids::{InsertNo, TrackId};
use crate::inserts::{mapped_track_of_insert, MAX_INSERT};
use crate::project::Project;
use crate::track::TrackKind;
use std::collections::{BTreeMap, BTreeSet};

/// A mixer channel a clip can be bound to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChannelRef {
    /// The strip of a Studio track (by track id).
    TrackStrip(i64),
    /// A Mixer Insert (by Insert number).
    Insert(i64),
}

impl From<TrackId> for ChannelRef {
    fn from(t: TrackId) -> Self {
        ChannelRef::TrackStrip(t.get())
    }
}

impl From<InsertNo> for ChannelRef {
    fn from(n: InsertNo) -> Self {
        ChannelRef::Insert(n.get())
    }
}

impl std::fmt::Display for ChannelRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChannelRef::TrackStrip(t) => write!(f, "track {t}"),
            ChannelRef::Insert(n) => write!(f, "Insert {n}"),
        }
    }
}

impl ChannelRef {
    /// The channel as a node of the routing graph: a track is its id, an Insert a number no track id uses.
    pub fn node(self) -> i64 {
        match self {
            ChannelRef::TrackStrip(t) => t,
            ChannelRef::Insert(n) => i64::MIN + n,
        }
    }
}

/// Where a clip plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assignment {
    Bound(ChannelRef),
    /// No track and no channel: the content is kept and plays to the Master until the user assigns it.
    Unassigned,
}

/// What a resolution had to do (ADR-0003 reporting rule).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutingReport {
    /// Clips bound to the strip of their own track (`insert_index == 0`).
    pub own_track: usize,
    /// Clips bound to a track strip that carries their Insert number.
    pub via_track_insert: usize,
    /// Clips bound to a stand-alone Insert that has a record or channel.
    pub via_standalone_insert: usize,
    /// Insert numbers that no strip, record or channel described: a new default Insert channel is implied for each.
    pub implied_insert_channels: BTreeSet<i64>,
    /// Clips with no valid track and no Insert: kept as Unassigned (the only exception of ADR-0003, always reported).
    pub unassigned: Vec<i64>,
    /// Clips that cannot be routed through an Insert at all (not audio, or an Insert number out of range).
    pub notes: Vec<String>,
}

impl RoutingReport {
    /// True when every clip kept the routing it had: nothing implied, nothing unassigned, no notes.
    pub fn is_clean(&self) -> bool {
        self.implied_insert_channels.is_empty()
            && self.unassigned.is_empty()
            && self.notes.is_empty()
    }
}

/// The assignment of one clip, and which counter of the report it belongs to.
fn assignment_of(p: &Project, c: &crate::clip::Clip, report: &mut RoutingReport) -> Assignment {
    let n = c.insert_index;
    if c.kind == ClipKind::Audio && n > 0 {
        if n > MAX_INSERT {
            report
                .notes
                .push(format!("clip {} uses the out-of-range Insert {n}", c.id));
        } else if let Some(t) = mapped_track_of_insert(p, n) {
            report.via_track_insert += 1;
            return Assignment::Bound(ChannelRef::TrackStrip(t));
        } else {
            let known = p.inserts.iter().any(|r| r.index == n)
                || p.insert_channels.iter().any(|ch| ch.id == n);
            if known {
                report.via_standalone_insert += 1;
            } else {
                report.implied_insert_channels.insert(n);
            }
            return Assignment::Bound(ChannelRef::Insert(n));
        }
    } else if n > 0 {
        report.notes.push(format!(
            "clip {} is not audio and cannot use Insert {n}; it follows its own track",
            c.id
        ));
    }
    match p.track(c.track_id) {
        Some(t) if t.kind != TrackKind::Master => {
            report.own_track += 1;
            Assignment::Bound(ChannelRef::TrackStrip(t.id))
        }
        _ => {
            report.unassigned.push(c.id);
            Assignment::Unassigned
        }
    }
}

/// ADR-0003: the assignment of every clip (clip id -> assignment) and the report. Pure and idempotent: resolving a project twice
/// gives the same answer, and no valid clip becomes `Unassigned`.
pub fn resolve_assignments(p: &Project) -> (BTreeMap<i64, Assignment>, RoutingReport) {
    let mut report = RoutingReport::default();
    let map = p
        .clips
        .iter()
        .map(|c| (c.id, assignment_of(p, c, &mut report)))
        .collect();
    (map, report)
}

/// Routing problems of a project: dangling routes and cycles through sends, track outputs and folders. Empty = a valid graph.
pub fn validate_routing(p: &Project) -> Vec<String> {
    let mut out = Vec::new();
    let ids: BTreeSet<i64> = p.tracks.iter().map(|t| t.id).collect();
    // edges: track -> where its signal goes
    let mut edges: BTreeMap<i64, Vec<(i64, &'static str)>> = BTreeMap::new();
    for t in &p.tracks {
        let e = edges.entry(t.id).or_default();
        for s in &t.sends {
            if !ids.contains(&s.return_id) {
                out.push(format!(
                    "track {} has a send into the missing track {}",
                    t.id, s.return_id
                ));
            } else {
                e.push((s.return_id, "send"));
            }
        }
        if t.out_insert >= 0 {
            if ids.contains(&t.out_insert) {
                e.push((t.out_insert, "output"));
            } else {
                out.push(format!(
                    "track {} outputs to the missing track {}",
                    t.id, t.out_insert
                ));
            }
        }
        if t.parent_id >= 0 {
            if ids.contains(&t.parent_id) {
                e.push((t.parent_id, "folder"));
            } else {
                out.push(format!(
                    "track {} is in the missing folder {}",
                    t.id, t.parent_id
                ));
            }
        }
    }
    // cycle search (iterative colouring); every cycle is reported once by its first track
    let mut state: BTreeMap<i64, u8> = BTreeMap::new(); // 1 = on the stack, 2 = done
    for &start in &ids {
        if state.contains_key(&start) {
            continue;
        }
        let mut stack: Vec<(i64, usize)> = vec![(start, 0)];
        state.insert(start, 1);
        while let Some(&mut (node, ref mut i)) = stack.last_mut() {
            let next = edges.get(&node).and_then(|v| v.get(*i)).copied();
            *i += 1;
            match next {
                None => {
                    state.insert(node, 2);
                    stack.pop();
                }
                Some((to, kind)) => match state.get(&to) {
                    Some(1) => out.push(format!(
                        "routing cycle: track {node} reaches track {to} again through a {kind}"
                    )),
                    Some(_) => {}
                    None => {
                        state.insert(to, 1);
                        stack.push((to, 0));
                    }
                },
            }
        }
    }
    out
}

/// Would adding a route (send, output or side-chain key) from `from` to `to` make a cycle? Used before an edit is accepted. Both
/// are nodes ([`ChannelRef::node`]): a track id, or the node of an Insert, whose sends and side-chain keys are routes too.
pub fn would_cycle(p: &Project, from: i64, to: i64) -> bool {
    if from == to {
        return true;
    }
    // is `from` reachable from `to` through the existing routes?
    let mut seen = BTreeSet::new();
    let mut stack = vec![to];
    while let Some(n) = stack.pop() {
        if n == from {
            return true;
        }
        if !seen.insert(n) {
            continue;
        }
        let insert = |t: &&crate::Track| ChannelRef::Insert(t.id).node() == n;
        if let Some(t) = p.track(n).or_else(|| p.insert_channels.iter().find(insert)) {
            stack.extend(t.sends.iter().map(|s| s.return_id));
            if t.out_insert >= 0 {
                stack.push(t.out_insert);
            }
            if t.parent_id >= 0 {
                stack.push(t.parent_id);
            }
        }
        // a side-chain key is a route too: the signal of `n` reaches every channel with an effect keyed on it
        let keyed = |t: &&crate::Track| t.effects.iter().any(|e| e.sidechain_source() == Some(n));
        stack.extend(p.tracks.iter().filter(keyed).map(|t| t.id));
        stack.extend(
            p.insert_channels
                .iter()
                .filter(keyed)
                .map(|t| ChannelRef::Insert(t.id).node()),
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inserts::{assign_clip_insert, InsertRec, InsertSettings};
    use crate::{Clip, Send, Track};

    fn project() -> Project {
        let mut p = Project::new("r", "R");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(2, "B", TrackKind::Audio));
        p.tracks.push(Track::new(9, "Ret", TrackKind::Return));
        p.tracks.push(Track::new(10, "Master", TrackKind::Master));
        p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
        p.clips.push(Clip::new_audio(11, 2, "b", 4.0, 4.0));
        p
    }

    #[test]
    fn migrate_insert_zero_is_bound_own_channel() {
        let p = project();
        let (m, r) = resolve_assignments(&p);
        assert_eq!(m[&10], Assignment::Bound(ChannelRef::TrackStrip(1)));
        assert_eq!(m[&11], Assignment::Bound(ChannelRef::TrackStrip(2)));
        assert_eq!(r.own_track, 2);
        assert!(r.is_clean());
    }

    #[test]
    fn migrate_never_creates_unassigned_for_valid_clips() {
        let mut p = project();
        assign_clip_insert(&mut p, 10, 5).unwrap();
        p.inserts.push(InsertRec::new(7, InsertSettings::default()));
        p.clips[1].insert_index = 7;
        let (m, r) = resolve_assignments(&p);
        assert!(m.values().all(|a| *a != Assignment::Unassigned));
        assert!(r.unassigned.is_empty());
    }

    #[test]
    fn migrate_shared_insert() {
        let mut p = project();
        p.tracks[0].insert_number = 5; // saved before ADR-0020: track 1 is the strip of Insert 5
        assign_clip_insert(&mut p, 10, 5).unwrap();
        assign_clip_insert(&mut p, 11, 5).unwrap(); // the clip on track 2 shares it
        let (m, r) = resolve_assignments(&p);
        assert_eq!(m[&10], Assignment::Bound(ChannelRef::TrackStrip(1)));
        assert_eq!(m[&11], Assignment::Bound(ChannelRef::TrackStrip(1)));
        assert_eq!(r.via_track_insert, 2);
    }

    #[test]
    fn migrate_standalone_insert_and_implied_channel() {
        let mut p = project();
        p.inserts.push(InsertRec::new(7, InsertSettings::default()));
        p.clips[0].insert_index = 7; // described by a record
        p.clips[1].insert_index = 8; // described by nothing
        let (m, r) = resolve_assignments(&p);
        assert_eq!(m[&10], Assignment::Bound(ChannelRef::Insert(7)));
        assert_eq!(m[&11], Assignment::Bound(ChannelRef::Insert(8)));
        assert_eq!(r.via_standalone_insert, 1);
        assert_eq!(
            r.implied_insert_channels
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [8]
        );
        assert!(!r.is_clean(), "an implied channel is always reported");
    }

    #[test]
    fn migrate_damaged_reports_and_keeps_the_clip() {
        let mut p = project();
        p.clips.push(Clip::new_audio(12, 77, "x", 0.0, 1.0)); // its track does not exist
        p.clips.push(Clip::new_audio(13, 10, "y", 0.0, 1.0)); // on the Master
        let (m, r) = resolve_assignments(&p);
        assert_eq!(m[&12], Assignment::Unassigned);
        assert_eq!(m[&13], Assignment::Unassigned);
        assert_eq!(r.unassigned, [12, 13]);
        assert_eq!(m.len(), p.clips.len(), "no clip is dropped");
    }

    #[test]
    fn migrate_idempotent() {
        let mut p = project();
        assign_clip_insert(&mut p, 10, 5).unwrap();
        p.clips.push(Clip::new_audio(12, 77, "x", 0.0, 1.0));
        assert_eq!(resolve_assignments(&p), resolve_assignments(&p));
    }

    #[test]
    fn routing_cycle_rejected() {
        let mut p = project();
        p.tracks.push(Track::new(11, "Ret2", TrackKind::Return));
        p.tracks[2].sends.push(Send::new(1, 11, 0.5, false)); // Ret -> Ret2
        assert!(validate_routing(&p).is_empty());
        assert!(!would_cycle(&p, 9, 11));
        assert!(would_cycle(&p, 11, 9), "Ret2 -> Ret would close the loop");
        assert!(would_cycle(&p, 9, 9));
        p.tracks[4].sends.push(Send::new(2, 9, 0.5, false)); // Ret2 -> Ret: a cycle
        let issues = validate_routing(&p);
        assert!(issues.iter().any(|i| i.contains("cycle")), "{issues:?}");
    }

    #[test]
    fn dangling_routes_are_reported() {
        let mut p = project();
        p.tracks[0].sends.push(Send::new(1, 99, 0.5, false));
        p.tracks[1].parent_id = 55;
        let issues = validate_routing(&p);
        assert_eq!(issues.len(), 2, "{issues:?}");
    }

    #[test]
    fn unassigned_audio_is_played_not_dropped() {
        let mut p = project();
        p.clips.push(Clip::new_audio(12, 77, "x", 0.0, 1.0));
        let routed =
            crate::inserts::route_inserts(&p).expect("an orphan clip needs the routed copy");
        let id = crate::inserts::unassigned_strip_id(&p);
        let c = routed.clips.iter().find(|c| c.id == 12).unwrap();
        assert_eq!(c.track_id, id);
        let strip = routed.track(id).unwrap();
        assert_eq!(strip.volume, 1.0);
        assert!(strip.effects.is_empty());
        // the saved project is untouched
        assert_eq!(p.clips[2].track_id, 77);
    }
}

// ---- Mixer Graph: folder membership and saved node positions (Campaign 6) ----

/// Node positions are kept inside +-this many pixels from the graph's origin.
pub const GRAPH_COORD_LIMIT: f64 = 100_000.0;

/// Puts `track` into folder `parent` (`None`: out of its folder). Refused: a missing track or folder, the Master or an Insert's
/// organiser track as a member, a parent that is not a folder, a folder inside itself or inside one of its own members.
pub fn set_track_parent(p: &mut Project, track: i64, parent: Option<i64>) -> Result<(), String> {
    let t = p
        .track(track)
        .ok_or_else(|| format!("Track {track} does not exist."))?;
    if t.kind == TrackKind::Master {
        return Err("The Master cannot be inside a folder.".into());
    }
    if t.auto_organised {
        return Err("An Insert's organiser track is not placed in folders.".into());
    }
    if let Some(f) = parent {
        let fol = p
            .track(f)
            .ok_or_else(|| format!("Folder {f} does not exist."))?;
        if fol.kind != TrackKind::Folder {
            return Err(format!("{} is not a folder.", fol.name));
        }
        // the folder must not be the track itself or lie below it
        let mut at = f;
        let mut steps = 0;
        loop {
            if at == track {
                return Err("A folder cannot be put inside itself.".into());
            }
            match p.track(at).map(|x| x.parent_id) {
                Some(up) if up >= 0 && steps < p.tracks.len() => {
                    at = up;
                    steps += 1;
                }
                _ => break,
            }
        }
    }
    let want = parent.unwrap_or(-1);
    if let Some(t) = p.track_mut(track) {
        t.parent_id = want;
    }
    Ok(())
}

/// The saved Mixer Graph node positions (root key `mixerGraph`): track id, x, y relative to the graph's origin.
pub fn graph_positions(p: &Project) -> Vec<(i64, f64, f64)> {
    p.raw
        .get("mixerGraph")
        .and_then(|v| v.as_obj())
        .and_then(|o| o.get("nodes"))
        .and_then(|v| v.as_arr())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_obj())
                .filter_map(|o| {
                    let id = o.get("track")?.as_f64()? as i64;
                    let (x, y) = (o.get("x")?.as_f64()?, o.get("y")?.as_f64()?);
                    (x.is_finite() && y.is_finite()).then_some((id, x, y))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Saves the node positions (an empty list forgets them). Refused: a coordinate that is not finite or is beyond
/// +-[`GRAPH_COORD_LIMIT`], a track that does not exist, the same track twice. Other keys of `mixerGraph` are kept.
pub fn set_graph_positions(p: &mut Project, nodes: &[(i64, f64, f64)]) -> Result<(), String> {
    use yamaar_core::{Obj, Value};
    let mut seen = BTreeSet::new();
    for (id, x, y) in nodes {
        if !x.is_finite()
            || !y.is_finite()
            || x.abs() > GRAPH_COORD_LIMIT
            || y.abs() > GRAPH_COORD_LIMIT
        {
            return Err("A node position must be a finite number of reasonable size.".into());
        }
        if p.track(*id).is_none() {
            return Err(format!("Track {id} does not exist."));
        }
        if !seen.insert(*id) {
            return Err(format!("Track {id} has two positions."));
        }
    }
    let mut o: Obj = p
        .raw
        .get("mixerGraph")
        .and_then(|v| v.as_obj())
        .cloned()
        .unwrap_or_default();
    if nodes.is_empty() {
        o.remove("nodes");
    } else {
        o.set(
            "nodes",
            Value::Arr(
                nodes
                    .iter()
                    .map(|(id, x, y)| {
                        let mut n = Obj::new();
                        n.set("track", Value::Num(*id as f64));
                        n.set("x", Value::Num(*x));
                        n.set("y", Value::Num(*y));
                        Value::Obj(n)
                    })
                    .collect(),
            ),
        );
    }
    if o.is_empty() {
        p.raw.remove("mixerGraph");
    } else {
        p.raw.set("mixerGraph", Value::Obj(o));
    }
    Ok(())
}

#[cfg(test)]
mod graph_tests {
    use super::*;
    use crate::track::Track;

    fn proj() -> Project {
        let mut p = Project::new("g", "G");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(2, "F", TrackKind::Folder));
        p.tracks.push(Track::new(3, "G", TrackKind::Folder));
        p.tracks.push(Track::new(9, "Master", TrackKind::Master));
        p
    }

    #[test]
    fn folder_membership_is_validated_and_cycle_free() {
        let mut p = proj();
        assert!(set_track_parent(&mut p, 1, Some(2)).is_ok());
        assert_eq!(p.track(1).unwrap().parent_id, 2);
        assert!(set_track_parent(&mut p, 3, Some(2)).is_ok());
        // F inside G, which is inside F: refused, nothing changed
        let snap = p.tracks.iter().map(|t| t.parent_id).collect::<Vec<_>>();
        assert!(set_track_parent(&mut p, 2, Some(3)).is_err());
        assert!(set_track_parent(&mut p, 2, Some(2)).is_err());
        assert!(
            set_track_parent(&mut p, 1, Some(1)).is_err(),
            "not a folder"
        );
        assert!(set_track_parent(&mut p, 9, Some(2)).is_err(), "Master");
        assert!(set_track_parent(&mut p, 1, Some(77)).is_err());
        assert!(set_track_parent(&mut p, 77, None).is_err());
        assert_eq!(
            snap,
            p.tracks.iter().map(|t| t.parent_id).collect::<Vec<_>>()
        );
        assert!(set_track_parent(&mut p, 1, None).is_ok());
        assert_eq!(p.track(1).unwrap().parent_id, -1);
    }

    #[test]
    fn graph_positions_are_saved_validated_and_forgotten() {
        let mut p = proj();
        assert!(graph_positions(&p).is_empty());
        set_graph_positions(&mut p, &[(1, 10.0, 20.5), (2, 300.0, 40.0)]).unwrap();
        assert_eq!(graph_positions(&p), vec![(1, 10.0, 20.5), (2, 300.0, 40.0)]);
        let snap = p.raw.clone();
        for bad in [
            vec![(1, f64::NAN, 0.0)],
            vec![(1, 1e9, 0.0)],
            vec![(77, 0.0, 0.0)],
            vec![(1, 0.0, 0.0), (1, 1.0, 1.0)],
        ] {
            assert!(set_graph_positions(&mut p, &bad).is_err());
            assert_eq!(p.raw, snap, "a refused save changes nothing");
        }
        set_graph_positions(&mut p, &[]).unwrap();
        assert!(p.raw.get("mixerGraph").is_none());
    }
}
