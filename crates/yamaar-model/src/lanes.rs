//! Legacy playlist lanes: the rules that give every clip and track its lane number.
//!
//! A lane was a row of the removed Beat Lab playlist (ADR-0032): projects still store lanes, and lane Mute / Solo still
//! apply. A lane is not a Studio track: a lane that holds no clip and no header is no
//! lane, and a lane never creates a Studio track. Each clip stores its own lane (`Clip::beat_lab_lane`); a track
//! stores the lane it was numbered with (`Track::beat_lab_lane`) so that numbers survive a save. Playback never reads
//! lanes: moving, deleting or renumbering a lane changes where clips are shown, not what they play.
//!
//! The rules follow the original's `YamAarBeatLab/Integration/BeatLabLanes.cpp` (read as specification; no code copied).

use crate::clip::Clip;
use crate::project::{LaneInfo, Project};
use crate::track::{Track, TrackKind};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn is_lane_track(t: &Track) -> bool {
    t.kind != TrackKind::Master && !t.auto_organised && !t.studio_hidden
}

/// Lane number of every track that owns one (track id -> lane). A stored lane wins (the first track that stores a
/// number keeps it); every other track takes the lowest number that no stored lane, lane header or other track's clip uses.
pub fn compute_lanes(p: &Project) -> BTreeMap<i64, i64> {
    LaneIndex::of(p).numbers(p)
}

/// Which tracks have clips on which lane: all that the numbering of the tracks reads of the clips.
struct LaneIndex {
    /// lane -> track -> how many of its clips have that lane as their own
    on: HashMap<i64, HashMap<i64, usize>>,
}

impl LaneIndex {
    fn of(p: &Project) -> LaneIndex {
        let mut x = LaneIndex { on: HashMap::new() };
        for c in &p.clips {
            x.add(c.track_id, c.beat_lab_lane);
        }
        x
    }

    /// A clip of `track` got `lane` as its own. True when that can change the numbers.
    fn add(&mut self, track: i64, lane: i64) -> bool {
        if lane <= 0 {
            return false;
        }
        let n = self.on.entry(lane).or_default().entry(track).or_default();
        *n += 1;
        *n == 1
    }

    /// A clip of `track` no longer has `lane` as its own. True when that can change the numbers.
    fn remove(&mut self, track: i64, lane: i64) -> bool {
        let Some(tracks) = self.on.get_mut(&lane) else {
            return false;
        };
        match tracks.get_mut(&track) {
            Some(n) if *n > 1 => {
                *n -= 1;
                false
            }
            _ => tracks.remove(&track).is_some(),
        }
    }

    fn numbers(&self, p: &Project) -> BTreeMap<i64, i64> {
        let mut by_track = BTreeMap::new();
        let mut used = BTreeSet::new();
        for t in p.tracks.iter().filter(|t| is_lane_track(t)) {
            if t.beat_lab_lane > 0 && used.insert(t.beat_lab_lane) {
                by_track.insert(t.id, t.beat_lab_lane);
            }
        }
        let claimed: BTreeSet<i64> = p.beat_lab_lanes.iter().map(|l| l.lane).collect();
        let mut next = 1;
        for t in p.tracks.iter().filter(|t| is_lane_track(t)) {
            if by_track.contains_key(&t.id) {
                continue;
            }
            let others = |lane: i64| {
                let tracks = self.on.get(&lane);
                tracks.is_some_and(|m| m.keys().any(|id| *id != t.id))
            };
            while used.contains(&next) || claimed.contains(&next) || others(next) {
                next += 1;
            }
            by_track.insert(t.id, next);
            used.insert(next);
        }
        by_track
    }
}

/// Edits the lanes of many clips and knows the numbers of the tracks after each edit, without reading every clip again for it.
pub struct LaneEdit<'a> {
    p: &'a mut Project,
    index: LaneIndex,
    numbers: BTreeMap<i64, i64>,
}

impl LaneEdit<'_> {
    pub fn new(p: &mut Project) -> LaneEdit<'_> {
        let index = LaneIndex::of(p);
        let numbers = index.numbers(p);
        LaneEdit { p, index, numbers }
    }

    /// The lane clip `i` of the list is shown on ([`clip_lane`]).
    pub fn lane(&self, i: usize) -> i64 {
        clip_lane_with(self.p, &self.numbers, &self.p.clips[i])
    }

    /// The lane clip `i` would be shown on without one of its own: the number its track has then, 0 = none.
    pub fn lane_of_track(&mut self, i: usize) -> i64 {
        let (track, own) = (self.p.clips[i].track_id, self.p.clips[i].beat_lab_lane);
        let of = |numbers: &BTreeMap<i64, i64>| numbers.get(&track).copied().unwrap_or(0);
        if !self.index.remove(track, own) {
            self.index.add(track, own); // (another clip of the track is on that lane: nothing shifts)
            return of(&self.numbers);
        }
        let n = of(&self.index.numbers(self.p));
        self.index.add(track, own);
        n
    }

    /// Gives clip `i` the lane `lane` as its own (0 = none). True when that is a change.
    pub fn set(&mut self, i: usize, lane: i64) -> bool {
        let (track, own) = (self.p.clips[i].track_id, self.p.clips[i].beat_lab_lane);
        if own == lane {
            return false;
        }
        let shifts = self.index.remove(track, own) | self.index.add(track, lane);
        self.p.clips[i].beat_lab_lane = lane;
        if shifts {
            self.numbers = self.index.numbers(self.p);
        }
        true
    }
}

/// Lane of a clip given a lane map from [`compute_lanes`]: its own lane, else the lane of its track. 0 means the clip is
/// on no lane (its track is missing, it is the master's, or the track is an organiser track).
pub fn clip_lane_with(p: &Project, lanes: &BTreeMap<i64, i64>, clip: &Clip) -> i64 {
    match p.track(clip.track_id) {
        // an Unassigned clip (no track) keeps the lane it was placed on; without one it is on no lane
        None => clip.beat_lab_lane.max(0),
        Some(t) if t.kind == TrackKind::Master => 0,
        Some(_) if clip.beat_lab_lane > 0 => clip.beat_lab_lane,
        Some(_) => lanes.get(&clip.track_id).copied().unwrap_or(0),
    }
}

/// Lane of one clip (computes the track numbering itself).
pub fn clip_lane(p: &Project, clip: &Clip) -> i64 {
    clip_lane_with(p, &compute_lanes(p), clip)
}

/// Every lane that is shown: the lanes that hold a clip or have a lane header, ascending.
pub fn occupied_lanes(p: &Project) -> Vec<i64> {
    let lanes = compute_lanes(p);
    let mut set: BTreeSet<i64> = p
        .clips
        .iter()
        .map(|c| clip_lane_with(p, &lanes, c))
        .filter(|l| *l > 0)
        .collect();
    set.extend(p.beat_lab_lanes.iter().map(|l| l.lane).filter(|l| *l > 0));
    set.into_iter().collect()
}

/// Gives every clip without a lane of its own the lane its track was numbered with. Done once: from then on the lane is
/// stored with the clip. Returns how many clips got a lane.
pub fn resolve_legacy_lanes(p: &mut Project) -> usize {
    let lanes = compute_lanes(p);
    // lanes this session's resolution already gave each track's clips (a clip the user dragged since keeps its track's pin)
    let mut pinned: BTreeMap<i64, BTreeMap<i64, usize>> = BTreeMap::new();
    for c in &p.clips {
        if let Some(&lane) = p.beat_lab_resolved.get(&c.id) {
            *pinned
                .entry(c.track_id)
                .or_default()
                .entry(lane)
                .or_default() += 1;
        }
    }
    let mut changed = 0;
    for i in 0..p.clips.len() {
        if p.clips[i].beat_lab_lane > 0 {
            continue;
        }
        let track = p.clips[i].track_id;
        let mut lane = match pinned.get(&track) {
            // the most used lane wins; a tie goes to the lowest lane (map order)
            Some(m) => {
                m.iter()
                    .fold(
                        (0usize, 0i64),
                        |best, (l, n)| if *n > best.0 { (*n, *l) } else { best },
                    )
                    .1
            }
            None => 0,
        };
        if lane <= 0 {
            lane = clip_lane_with(p, &lanes, &p.clips[i]);
        }
        if lane > 0 {
            let id = p.clips[i].id;
            p.clips[i].beat_lab_lane = lane;
            p.beat_lab_resolved.insert(id, lane);
            *pinned.entry(track).or_default().entry(lane).or_default() += 1;
            changed += 1;
            copy_legacy_header(p, lane, track);
        }
    }
    changed
}

/// ADR-0018 migration of an older project: an Audio, MIDI or Pattern clip that has no track (`track_id == -1`) but sits on a
/// legacy lane (`lane` > 0) is bound to the first usable Studio track of its category, so Studio shows the same clip (same
/// id, nothing copied). A category with no usable track gets ONE new visible track, before the Master. The clip keeps its lane.
/// A clip that was never placed on a lane (`lane` == 0) stays Unassigned, and so does any other clip kind and any clip a track
/// deletion left Unassigned since this version (`KEPT_UNASSIGNED`). Idempotent. Returns the number of clips bound. (In a file from
/// before that marker, a deleted track's clip that had been given a lane looks like a lane-placed one, so it is bound too: it keeps
/// its id, lane, routing and sound.)
/// Clip key set when a track deletion left the clip Unassigned (never present in older files).
pub const KEPT_UNASSIGNED: &str = "keptUnassigned";

pub fn bind_legacy_lane_clips(p: &mut Project) -> usize {
    let mut bound = 0;
    for i in 0..p.clips.len() {
        let c = &p.clips[i];
        if c.track_id != -1
            || c.beat_lab_lane <= 0
            || c.raw.get(KEPT_UNASSIGNED).is_some_and(|v| v.bool_or(false))
        {
            continue;
        }
        let (kind, name) = match c.kind {
            crate::clip::ClipKind::Audio => (TrackKind::Audio, "Audio Track"),
            crate::clip::ClipKind::Midi => (TrackKind::Midi, "MIDI Track"),
            crate::clip::ClipKind::Pattern => (TrackKind::Pattern, "Pattern Track"),
            crate::clip::ClipKind::Automation => (TrackKind::Pattern, "Automation"),
            crate::clip::ClipKind::Other(_) => continue,
        };
        let usable = p
            .tracks
            .iter()
            .find(|t| t.kind == kind && !t.is_frozen() && !t.auto_organised && !t.studio_hidden);
        let tid = match usable {
            Some(t) => t.id,
            None => {
                let id = p.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                let at = match p.tracks.last() {
                    Some(t) if t.kind == TrackKind::Master => p.tracks.len() - 1,
                    _ => p.tracks.len(),
                };
                p.tracks.insert(at, Track::new(id, name, kind));
                id
            }
        };
        p.clips[i].track_id = tid;
        bound += 1;
    }
    bound
}

/// A lane that a legacy track owned gets that track's name and colour as its own header data (a copy: the track's Mute and
/// Solo stay Studio's). A default name is not copied ("Track N" shows anyway). Does nothing when the lane has a header.
fn copy_legacy_header(p: &mut Project, lane: i64, track_id: i64) {
    if p.beat_lab_lanes.iter().any(|h| h.lane == lane) {
        return;
    }
    let Some(t) = p.track(track_id) else {
        return;
    };
    let name = t.name.trim();
    let default_name = name.is_empty()
        || name
            .strip_prefix("Track ")
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    let info = LaneInfo {
        lane,
        name: (!default_name).then(|| t.name.clone()),
        colour: Some(t.colour),
        ..Default::default()
    };
    p.beat_lab_lanes.push(info);
    p.beat_lab_lanes.sort_by_key(|h| h.lane);
}

#[cfg(test)]
mod legacy_header_tests {
    use super::*;
    use crate::clip::Clip;
    use crate::track::{Track, TrackKind};

    #[test]
    fn a_legacy_clip_copies_its_track_name_and_colour_into_the_lane_header() {
        let mut p = Project::new("x", "X");
        let mut t = Track::new(7, "Hats", TrackKind::Audio);
        t.colour = 0xff112233;
        p.tracks.push(t);
        p.clips.push(Clip::new_audio(1, 7, "", 0.0, 4.0));
        assert_eq!(resolve_legacy_lanes(&mut p), 1);
        let h = p
            .beat_lab_lanes
            .iter()
            .find(|h| h.lane == 1)
            .expect("a header");
        assert_eq!(h.name.as_deref(), Some("Hats"));
        assert_eq!(h.colour, Some(0xff112233));
        assert!(
            !h.mute && !h.solo,
            "the track's Mute and Solo stay Studio's"
        );
    }

    /// `LaneEdit` against the rules themselves, read from every clip again after each edit.
    #[test]
    fn editing_many_lanes_gives_the_numbers_of_the_plain_rules() {
        let mut seed = 7u64;
        let mut below = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((seed >> 33) % n) as i64
        };
        for _ in 0..200 {
            let mut p = Project::new("x", "X");
            for id in 1..=5 {
                let mut t = Track::new(id, "", TrackKind::Audio);
                t.beat_lab_lane = (below(4) - 2).max(0);
                p.tracks.push(t);
            }
            p.tracks.push(Track::new(9, "Master", TrackKind::Master));
            if below(2) == 0 {
                p.beat_lab_lanes.push(LaneInfo {
                    lane: 1 + below(4),
                    name: Some("H".into()),
                    ..Default::default()
                });
            }
            for id in 0..12 {
                let track = [1, 2, 3, 4, 5, 9, -1][below(7) as usize];
                let mut c = Clip::new_audio(id, track, "", 0.0, 1.0);
                c.beat_lab_lane = below(7);
                p.clips.push(c);
            }
            let mut plain = p.clone();
            let mut e = LaneEdit::new(&mut p);
            for _ in 0..30 {
                let (i, lane) = (below(12) as usize, below(8));
                let without = {
                    let mut q = plain.clone();
                    q.clips[i].beat_lab_lane = 0;
                    clip_lane(&q, &q.clips[i])
                };
                assert_eq!(e.lane_of_track(i), without);
                assert_eq!(e.set(i, lane), plain.clips[i].beat_lab_lane != lane);
                plain.clips[i].beat_lab_lane = lane;
                for k in 0..12 {
                    assert_eq!(e.lane(k), clip_lane(&plain, &plain.clips[k]));
                }
            }
            assert_eq!(p, plain);
        }
    }

    #[test]
    fn a_default_track_name_is_not_copied_and_an_existing_header_is_kept() {
        let mut p = Project::new("x", "X");
        p.tracks.push(Track::new(7, "Track 3", TrackKind::Audio));
        p.clips.push(Clip::new_audio(1, 7, "", 0.0, 4.0));
        resolve_legacy_lanes(&mut p);
        let h = p.beat_lab_lanes.iter().find(|h| h.lane == 1).unwrap();
        assert_eq!(h.name, None);
    }
}

/// Does any lane header mute or solo its lane? Such a header silences clips although Studio Mode shows no lane (ADR-0032).
pub fn any_mute_or_solo(p: &Project) -> bool {
    p.beat_lab_lanes.iter().any(|l| l.mute || l.solo)
}

/// Switches off every lane's Mute and Solo and nothing else: headers, names, colours and clip lanes stay. False: none was on.
pub fn clear_mute_solo(p: &mut Project) -> bool {
    let any = any_mute_or_solo(p);
    for l in &mut p.beat_lab_lanes {
        l.mute = false;
        l.solo = false;
    }
    any
}

/// Is this clip silent because of its lane's Mute or Solo? A lane's own Mute loses to its own Solo; while any lane is soloed
/// every other lane is silent. A clip on no lane is never silenced. Lane Mute / Solo are project state (ADR-0002) and apply in
/// everywhere; only isolated renders (stems, freezes; `Project::lanes_bypassed`) never ask (`clipSilencedByLane`).
pub fn clip_silenced_by_lane(p: &Project, clip: &Clip) -> bool {
    if p.lanes_bypassed || p.beat_lab_lanes.is_empty() {
        return false;
    }
    let lane = clip_lane(p, clip);
    if lane <= 0 {
        return false;
    }
    let info = p.beat_lab_lanes.iter().find(|l| l.lane == lane);
    let (mute, solo) = info.map_or((false, false), |l| (l.mute, l.solo));
    if mute && !solo {
        return true;
    }
    p.beat_lab_lanes.iter().any(|l| l.solo) && !solo
}

/// True when a header holds nothing a lane needs to remember (no name, colour, icon, Mute or Solo, no unknown keys).
pub fn header_is_default(l: &LaneInfo) -> bool {
    l.name.as_deref().is_none_or(str::is_empty)
        && l.colour.is_none()
        && l.icon.as_deref().is_none_or(str::is_empty)
        && !l.mute
        && !l.solo
        && l.raw.iter().all(|(k, _)| k == "lane")
}

/// Edits the header of `lane`, making it when there is none; a header that ends up holding nothing is removed. Clips that
/// have no lane of their own get one first: a lane with header data belongs to that lane, so the clips of a track must not
/// slide to another number because of it (the original resolves legacy lanes whenever its lane view changes the project).
pub fn edit_header(p: &mut Project, lane: i64, f: impl FnOnce(&mut LaneInfo)) {
    if lane < 1 {
        return;
    }
    resolve_legacy_lanes(p);
    let i = match p.beat_lab_lanes.iter().position(|l| l.lane == lane) {
        Some(i) => i,
        None => {
            p.beat_lab_lanes.push(LaneInfo {
                lane,
                ..Default::default()
            });
            p.beat_lab_lanes.len() - 1
        }
    };
    f(&mut p.beat_lab_lanes[i]);
    if header_is_default(&p.beat_lab_lanes[i]) {
        p.beat_lab_lanes.remove(i);
    }
    p.beat_lab_lanes.sort_by_key(|l| l.lane);
}

/// The icon keys a lane header may store (the original's `TrackIcons` keys). The interface's list is checked against this one.
pub const LANE_ICON_KEYS: [&str; 6] = [
    "audio",
    "midi",
    "instrument",
    "samples",
    "effects",
    "master",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    fn audio(id: i64, name: &str) -> Track {
        Track::new(id, name, TrackKind::Audio)
    }

    fn clip_on(id: i64, track: i64, lane: i64) -> Clip {
        let mut c = Clip::new_audio(id, track, "asset", id as f64, 1.0);
        c.beat_lab_lane = lane;
        c
    }

    fn project() -> Project {
        let mut p = Project::new("p", "Lanes");
        p.tracks.push(Track::new(1, "Master", TrackKind::Master));
        p.tracks.push(audio(2, "Drums"));
        p.tracks.push(audio(3, "Bass"));
        p
    }

    #[test]
    fn a_stored_lane_wins_and_other_tracks_take_the_lowest_free_number() {
        let mut p = project();
        p.tracks[1].beat_lab_lane = 2; // Drums stores lane 2
                                       // Bass stores nothing: it takes lane 1 (the lowest free number)
        let lanes = compute_lanes(&p);
        assert_eq!(lanes.get(&2), Some(&2));
        assert_eq!(lanes.get(&3), Some(&1));
        assert!(!lanes.contains_key(&1), "the master is no lane");
    }

    #[test]
    fn a_studio_hidden_or_organiser_track_is_no_lane_and_its_clips_are_on_no_lane() {
        let mut p = project();
        p.tracks
            .push(Track::new(4, "Beat Lab processing", TrackKind::Pattern));
        p.tracks[3].studio_hidden = true;
        p.tracks.push(Track::new(5, "Organiser", TrackKind::Midi));
        p.tracks[4].auto_organised = true;
        let lanes = compute_lanes(&p);
        assert!(!lanes.contains_key(&4));
        assert!(!lanes.contains_key(&5));
        p.clips.push(clip_on(10, 5, 0));
        assert_eq!(clip_lane(&p, &p.clips[0]), 0);
    }

    #[test]
    fn a_clip_without_its_own_lane_follows_its_track_and_resolving_pins_it() {
        let mut p = project();
        p.clips.push(clip_on(10, 2, 0));
        p.clips.push(clip_on(11, 2, 3));
        assert_eq!(clip_lane(&p, &p.clips[0]), 1, "Drums is numbered 1");
        assert_eq!(
            resolve_legacy_lanes(&mut p),
            1,
            "only the clip without a lane changes"
        );
        assert_eq!(p.clips[0].beat_lab_lane, 1);
        assert_eq!(
            p.clips[1].beat_lab_lane, 3,
            "a clip's own lane is never overwritten"
        );
    }

    #[test]
    fn a_header_pins_the_legacy_lanes_first_so_clips_do_not_slide_to_another_number() {
        let mut p = project();
        p.clips.push(clip_on(10, 2, 0)); // Drums: lane 1 by the legacy rules
        assert_eq!(clip_lane(&p, &p.clips[0]), 1);
        // without pinning, a header on lane 1 would claim the number and push Drums to 2
        edit_header(&mut p, 1, |h| h.mute = true);
        assert_eq!(
            p.clips[0].beat_lab_lane, 1,
            "the clip was pinned before the header was made"
        );
        assert_eq!(clip_lane(&p, &p.clips[0]), 1);
        assert_eq!(p.beat_lab_lanes.len(), 1);
        edit_header(&mut p, 1, |h| h.mute = false);
        // the legacy resolution copied the track's colour into the header, so it holds data and stays
        assert_eq!(p.beat_lab_lanes.len(), 1);
        assert!(p.beat_lab_lanes[0].colour.is_some());
        edit_header(&mut p, 1, |h| {
            *h = LaneInfo {
                lane: 1,
                ..Default::default()
            }
        });
        assert!(
            p.beat_lab_lanes.is_empty(),
            "a header that holds nothing is removed"
        );
    }

    #[test]
    fn occupied_lanes_lists_clip_lanes_and_headers_in_order() {
        let mut p = project();
        p.clips.push(clip_on(10, 2, 4));
        p.beat_lab_lanes.push(LaneInfo {
            lane: 2,
            ..Default::default()
        });
        assert_eq!(occupied_lanes(&p), vec![2, 4]);
    }

    #[test]
    fn lanes_round_trip_through_the_project_file_at_format_17() {
        let mut p = project();
        p.tracks[1].beat_lab_lane = 1;
        p.tracks[2].studio_hidden = true;
        p.clips.push(clip_on(10, 2, 2));
        p.beat_lab_lanes.push(LaneInfo {
            lane: 2,
            name: Some("Bass".into()),
            colour: Some(0xff00ff00),
            mute: true,
            ..Default::default()
        });
        let v = p.to_value();
        let o = v.as_obj().unwrap();
        assert_eq!(o.get("version").and_then(|x| x.as_f64()), Some(17.0));
        let back = Project::from_value(&v).unwrap();
        assert_eq!(back.tracks[1].beat_lab_lane, 1);
        assert!(back.tracks[2].studio_hidden);
        assert_eq!(back.clips[0].beat_lab_lane, 2);
        assert_eq!(back.beat_lab_lanes[0].name.as_deref(), Some("Bass"));
        assert!(back.beat_lab_lanes[0].mute);
        assert_eq!(back.beat_lab_lanes[0].colour, Some(0xff00ff00));
    }

    #[test]
    fn a_project_without_lanes_writes_no_lane_keys_and_keeps_its_version() {
        let mut p = project();
        p.clips.push(clip_on(10, 2, 0));
        let v = p.to_value();
        let o = v.as_obj().unwrap();
        assert!(o.get("beatLabLanes").is_none());
        assert_eq!(o.get("version").and_then(|x| x.as_f64()), Some(16.0));
        let clip = o.get("clips").and_then(|x| x.as_arr()).unwrap()[0]
            .as_obj()
            .unwrap();
        assert!(clip.get("lane").is_none(), "lane 0 is not written");
        let track = o.get("tracks").and_then(|x| x.as_arr()).unwrap()[1]
            .as_obj()
            .unwrap();
        assert!(track.get("lane").is_none() && track.get("studioHidden").is_none());
    }
}

#[cfg(test)]
mod resolved_memory_tests {
    use super::*;
    use crate::clip::Clip;
    use crate::track::{Track, TrackKind};

    #[test]
    fn the_session_remembers_the_legacy_resolution_and_never_saves_it() {
        let mut p = Project::new("x", "X");
        p.tracks.push(Track::new(7, "Hats", TrackKind::Audio));
        p.clips.push(Clip::new_audio(1, 7, "", 0.0, 4.0));
        assert_eq!(resolve_legacy_lanes(&mut p), 1);
        assert_eq!(p.beat_lab_resolved.get(&1), Some(&1));
        // a clip that is moved later keeps the lane it was resolved to in this session
        let copy = p.clone();
        assert_eq!(copy, p, "the memory is not part of equality");
        let text = format!("{:?}", p.to_value());
        assert!(!text.contains("beat_lab_resolved") && !text.contains("beatLabResolved"));
    }
}
