//! Studio UI state -> project: the write-back entry points (`apply_ui_to_project*`) and track identity.

use super::*;
use std::collections::{HashMap, HashSet};

/// Project track ids in the order `studio_from_project` lists them (Master last; -1 for a synthetic Master).
pub fn ui_track_ids(p: &Project) -> Vec<i64> {
    let mut ids: Vec<i64> = p
        .tracks
        .iter()
        .filter(|t| t.kind != TrackKind::Master)
        .map(|t| t.id)
        .collect();
    ids.push(
        p.tracks
            .iter()
            .find(|t| t.kind == TrackKind::Master)
            .map_or(-1, |t| t.id),
    );
    ids
}

/// Copies mute / solo / arm / volume / pan from the UI rows into the project. Returns true when anything changed.
pub fn apply_ui_to_project(st: &StudioState, p: &mut Project) -> bool {
    apply_ui_to_project_keeping(st, p, &mut Vec::new())
}

/// Transient key of a removed clip: its index in the project's clip list.
const AT_KEY: &str = "__removedAt";

/// Most clips kept for undo (the oldest go first).
pub(super) const REMOVED_CLIPS_KEPT: usize = 512;

/// [`apply_ui_to_project`] that keeps the clips an edit removed from the project in `removed`, so that undoing the edit
/// brings the very same clip back (with its audio, name and notes). The Studio only remembers what it draws; without
/// this an undone delete (or an undone recording that replaced a clip) would come back as an empty clip.
pub fn apply_ui_to_project_keeping(
    st: &StudioState,
    p: &mut Project,
    removed: &mut Vec<yamaar_model::Clip>,
) -> bool {
    apply_ui_to_project_keeping_all(st, p, removed, &mut Vec::new())
}

/// Writes what the Studio shows into the project. True when the project, or what the engine must play, changed. Legacy lane
/// headers (older projects) are not part of the view and stay as the project holds them (ADR-0032).
pub fn apply_ui_shown(
    st: &mut StudioState,
    p: &mut Project,
    removed: &mut Vec<yamaar_model::Clip>,
    removed_tracks: &mut Vec<yamaar_model::Track>,
) -> bool {
    apply_ui_shown_assets(st, p, removed, removed_tracks, &mut Vec::new())
}

/// Where each clip id is in `clips` (the first, when an id repeats). Looking a clip up by scanning the list, once per clip,
/// makes the write-back's cost grow with the square of the clip count, and it runs after every event.
pub(super) fn clip_places(clips: &[yamaar_model::Clip]) -> HashMap<i64, usize> {
    let mut places = HashMap::with_capacity(clips.len());
    for (i, c) in clips.iter().enumerate() {
        places.entry(c.id).or_insert(i);
    }
    places
}

/// What the Studio shows, written into the project (the bridge the ProjectManager's owner installs, ADR-0007). Whatever the
/// write removes is not kept anywhere: the manager's history holds the exact earlier project, so undo brings it back whole.
pub fn sync_ui_to_project(st: &mut StudioState, p: &mut Project) -> bool {
    apply_ui_shown_assets(st, p, &mut Vec::new(), &mut Vec::new(), &mut Vec::new())
}

/// Most pruned assets kept for undo.
pub(super) const REMOVED_ASSETS_KEPT: usize = 64;

/// [`apply_ui_shown`] that also keeps the asset records pruned with their last clip (`removed_assets`): undoing the delete
/// brings the clip back, and with it the asset it plays, exactly as it was (id, path, storage, rate), so the undone project is
/// the project before the delete and the clip is never left pointing at an asset the project no longer has.
pub fn apply_ui_shown_assets(
    st: &mut StudioState,
    p: &mut Project,
    removed: &mut Vec<yamaar_model::Clip>,
    removed_tracks: &mut Vec<yamaar_model::Track>,
    removed_assets: &mut Vec<(usize, yamaar_model::Asset)>,
) -> bool {
    // an undone removal is about to bring clips back: their assets come back first
    if !removed.is_empty() {
        let have = clip_places(&p.clips);
        let shown = st.clips.iter().chain(st.parked_clips.iter());
        for u in shown.filter(|u| !have.contains_key(&u.id)) {
            let Some(c) = removed.iter().find(|c| c.id == u.id) else {
                continue;
            };
            if !c.asset_id.is_empty() && p.asset(&c.asset_id).is_none() {
                if let Some(k) = removed_assets.iter().position(|(_, a)| a.id == c.asset_id) {
                    let (at, a) = removed_assets.remove(k);
                    p.assets.insert(at.min(p.assets.len()), a);
                }
            }
        }
    }
    let mut changed = apply_ui_to_project_keeping_all(st, p, removed, removed_tracks);
    if st.project_backed {
        changed |= apply_inserts(st, p);
        // an asset that no clip (or frozen track) uses any more goes with its last clip (JUCE keeps only used assets)
        let gone = yamaar_model::assets::take_unused_assets(p);
        changed |= !gone.is_empty();
        removed_assets.extend(gone);
        if removed_assets.len() > REMOVED_ASSETS_KEPT {
            removed_assets.drain(..removed_assets.len() - REMOVED_ASSETS_KEPT);
        }
    }
    changed
}

/// Most tracks kept for undo.
pub(super) const REMOVED_TRACKS_KEPT: usize = 64;

/// [`apply_ui_to_project_keeping`] that also keeps the tracks the user deleted (with their effects, sends, automation and
/// every other key), so an undone delete brings the very same track back instead of an empty one.
pub fn apply_ui_to_project_keeping_all(
    st: &StudioState,
    p: &mut Project,
    removed: &mut Vec<yamaar_model::Clip>,
    removed_tracks: &mut Vec<yamaar_model::Track>,
) -> bool {
    // the vertical navigation bar's track height zoom is saved with the project (and restored on open)
    p.settings.track_height_zoom = f64::from(st.track_zoom).clamp(
        yamaar_model::TRACK_HEIGHT_ZOOM_MIN,
        yamaar_model::TRACK_HEIGHT_ZOOM_MAX,
    );
    let ids: Vec<i64> = st.tracks.iter().map(|t| t.id).collect();
    let master_was_last = p.tracks.last().is_none_or(|t| t.kind == TrackKind::Master);
    let mut changed = false;
    // the tempo typed in the header is the project's tempo (the header shows two decimals, so only a real change counts);
    // the project validator accepts 20..300
    if let Ok(v) = st.header.bpm.parse::<f64>() {
        if (20.0..=300.0).contains(&v) && (v - p.settings.bpm).abs() >= 0.005 {
            p.settings.bpm = (v * 100.0).round() / 100.0;
            changed = true;
        }
    }
    // the header's metronome button and the Record menu's count-in bars are project settings
    if p.settings.metronome_on != st.header.metronome_on
        || p.settings.count_in_bars != st.header.count_in_bars
        || p.settings.midi_replace != st.header.midi_replace
    {
        p.settings.metronome_on = st.header.metronome_on;
        p.settings.count_in_bars = st.header.count_in_bars.clamp(0, 2);
        p.settings.midi_replace = st.header.midi_replace;
        changed = true;
    }
    changed |= super::key::key_from_ui(&st.piano, &mut p.settings);
    let tracks_before: Vec<i64> = p.tracks.iter().map(|t| t.id).collect();
    // tracks created in the UI (Duplicate track): a clone of the origin track keeps its effects / sends / raw data
    for u in &st.tracks {
        if u.kind == RowKind::Master || u.id == 0 || p.tracks.iter().any(|t| t.id == u.id) {
            continue;
        }
        let kind = match u.kind {
            RowKind::Midi => TrackKind::Midi,
            RowKind::Folder => TrackKind::Folder,
            _ if u.lane.is_return => TrackKind::Return,
            _ if u.lane.is_pattern => TrackKind::Pattern,
            _ => TrackKind::Audio,
        };
        let mut n = if let Some(k) = removed_tracks.iter().position(|t| t.id == u.id) {
            removed_tracks.remove(k) // an undone delete: the track itself comes back
        } else {
            p.tracks
                .iter()
                .find(|t| u.origin != 0 && t.id == u.origin)
                .cloned()
                .unwrap_or_else(|| yamaar_model::Track::new(u.id, &u.header.name, kind))
        };
        n.id = u.id;
        n.studio_hidden = u.studio_hidden;
        // a new track goes just before the Master, like `addTrackNoUndo`
        let at = p
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Master)
            .unwrap_or(p.tracks.len());
        p.tracks.insert(at, n);
        changed = true;
    }
    // tracks deleted in the UI (their clips go with them below)
    let before = p.tracks.len();
    // only a track the user removed goes: being absent from the UI rows (another mode, a rebuilt view) is not a deletion
    let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut p.tracks)
        .into_iter()
        .partition(|t| t.kind == TrackKind::Master || !st.deleted_tracks.contains(&t.id));
    p.tracks = keep;
    removed_tracks.extend(gone);
    if removed_tracks.len() > REMOVED_TRACKS_KEPT {
        removed_tracks.drain(..removed_tracks.len() - REMOVED_TRACKS_KEPT);
    }
    changed |= p.tracks.len() != before;
    for (row, u) in st.tracks.iter().enumerate() {
        let Some(t) = p.tracks.iter_mut().find(|t| t.id == u.id) else {
            continue;
        };
        let h = &u.header;
        let vol = h.volume as f64;
        let pan = h.pan as f64;
        changed |= write_track_icon(t, h.icon, u.kind);
        if t.studio_hidden != u.studio_hidden {
            t.studio_hidden = u.studio_hidden;
            changed = true;
        }
        if t.mute != h.mute
            || t.solo != h.solo
            || t.armed != h.armed
            || (t.volume - vol).abs() > 1e-6
            || (t.pan - pan).abs() > 1e-6
        {
            t.mute = h.mute;
            t.solo = h.solo;
            t.armed = h.armed;
            t.volume = vol;
            t.pan = pan;
            changed = true;
        }
        let inp = &u.lane.input;
        if t.kind == TrackKind::Audio
            && (t.input_channel != inp.channel
                || t.input_stereo != inp.stereo
                || t.monitor_input != inp.monitor)
        {
            t.input_channel = inp.channel;
            t.input_stereo = inp.stereo;
            t.monitor_input = inp.monitor;
            changed = true;
        }
        let m = &u.lane.midi;
        if t.kind == TrackKind::Midi
            && (t.midi_channel != m.channel
                || t.midi_input != m.input
                || t.midi_input_channel != m.input_channel
                || t.midi_output != m.output
                || t.monitor_input != inp.monitor)
        {
            t.monitor_input = inp.monitor; // "Play the MIDI input without arming"
            t.midi_channel = m.channel;
            t.midi_input = m.input.clone();
            t.midi_input_channel = m.input_channel;
            t.midi_output = m.output.clone();
            changed = true;
        }
        if t.kind != TrackKind::Master && t.name != h.name {
            t.name = h.name.clone();
            changed = true;
        }
        let col = ((h.colour.a as u32) << 24)
            | ((h.colour.r as u32) << 16)
            | ((h.colour.g as u32) << 8)
            | h.colour.b as u32;
        if t.kind != TrackKind::Master && t.colour != col {
            t.colour = col;
            changed = true;
        }
        let want = u.parent.map(|i| ids[i]).unwrap_or(-1);
        let _ = row;
        if t.kind != TrackKind::Master {
            changed |= write_points(&mut t.raw, "automation", u.lane.volume.as_slice());
            changed |= write_points(&mut t.raw, "panAutomation", u.lane.pan.as_slice());
            changed |= write_lane_view(t, &u.lane);
            if t.raw.get("freeze") != u.lane.frozen.as_ref() {
                match &u.lane.frozen {
                    Some(v) => t.raw.set("freeze", v.clone()),
                    None => {
                        t.raw.remove("freeze");
                    }
                }
                changed = true;
            }
            if t.minimized != u.lane.minimized || t.collapsed != u.lane.collapsed {
                t.minimized = u.lane.minimized;
                t.collapsed = u.lane.collapsed;
                changed = true;
            }
            changed |= write_inserts(t, &u.lane);
            changed |= write_effect_lanes(t, &u.lane);
            changed |= write_sends(t, &u.lane, &ids);
            if (t.height - u.height as f64).abs() > 0.5 {
                t.height = u.height as f64;
                changed = true;
            }
        }
        if t.kind != TrackKind::Master
            && t.parent_id != want
            && !(want == -1 && !ids.contains(&t.parent_id))
        {
            t.parent_id = want;
            changed = true;
        }
    }
    // track order (Move up / down, Duplicate): the project follows the UI order of the non-Master tracks
    let ui_order: Vec<i64> = st
        .tracks
        .iter()
        .filter(|t| t.kind != RowKind::Master)
        .map(|t| t.id)
        .collect();
    let proj_order: Vec<i64> = p
        .tracks
        .iter()
        .filter(|t| t.kind != TrackKind::Master)
        .map(|t| t.id)
        .collect();
    // (only when the UI lists every project track: rows that are merely not shown must not reorder the project)
    if ui_order != proj_order
        && ui_order.len() == proj_order.len()
        && ui_order.iter().all(|i| proj_order.contains(i))
    {
        let mut old = std::mem::take(&mut p.tracks);
        let master_at = old.iter().position(|t| t.kind == TrackKind::Master);
        let master = master_at.map(|i| old.remove(i));
        for id in &ui_order {
            if let Some(i) = old.iter().position(|t| t.id == *id) {
                p.tracks.push(old.remove(i));
            }
        }
        p.tracks.extend(old);
        if let (Some(m), Some(at)) = (master, master_at) {
            let at = if master_was_last {
                p.tracks.len()
            } else {
                at.min(p.tracks.len())
            };
            p.tracks.insert(at, m);
        }
        changed = true;
    }
    // clips: moved / re-assigned / deleted / created (split, duplicate)
    let bpm = p.settings.bpm.max(1.0);
    let mut have: HashSet<i64> = p.clips.iter().map(|c| c.id).collect();
    for u in st.clips.iter().chain(st.parked_clips.iter()) {
        if u.id == 0 || have.contains(&u.id) {
            continue;
        }
        // an undone removal: the clip itself comes back
        if let Some(k) = removed.iter().position(|c| c.id == u.id) {
            let mut c = removed.remove(k);
            let at = c.raw.remove(AT_KEY).and_then(|v| v.as_f64());
            let at = at.map_or(p.clips.len(), |i| (i as usize).min(p.clips.len()));
            p.clips.insert(at, c);
            have.insert(u.id);
            changed = true;
            continue;
        }
        // a clip pasted after a Cut has its source among the removed clips (kept for undo)
        let src_found = p
            .clips
            .iter()
            .find(|c| c.id == u.origin)
            .or_else(|| removed.iter().find(|c| u.origin != 0 && c.id == u.origin))
            .cloned();
        let src = match src_found {
            Some(src) => src,
            None if u.origin == 0 => {
                // a brand-new clip (context menu "Add audio / MIDI clip here"): empty, kind from its track
                let track = ids.get(u.row).copied().unwrap_or(-1); // no Studio row: Unassigned
                let midi = p
                    .tracks
                    .iter()
                    .find(|t| t.id == track)
                    .is_some_and(|t| t.kind == yamaar_model::TrackKind::Midi);
                let mut c = yamaar_model::Clip::new_audio(u.id, track, "", u.start, u.length);
                if let Some(path) = u.source.as_deref().filter(|_| !midi) {
                    match ensure_asset(p, path) {
                        Ok(id) => {
                            c.asset_id = id;
                            c.name = u.name.clone();
                        }
                        Err(e) => eprintln!("import {path}: {e}"),
                    }
                }
                if midi {
                    c.kind = ClipKind::Midi;
                }
                if u.pattern > 0 {
                    c.kind = ClipKind::Pattern;
                    c.name = u.name.clone();
                    c.source_length = c.length;
                    c.raw
                        .set("patternId", yamaar_core::Value::Num(u.pattern as f64));
                }
                c
            }
            None => continue,
        };
        let mut n = src.clone();
        n.raw.remove(AT_KEY);
        n.id = u.id;
        n.start = u.start;
        n.length = u.length;
        n.track_id = ids.get(u.row).copied().unwrap_or(if u.row == usize::MAX {
            -1
        } else {
            src.track_id
        });
        if matches!(n.kind, ClipKind::Pattern | ClipKind::Automation) {
            write_pattern_offset(&mut n, u.trim_beats);
        } else {
            n.source_offset_seconds = u.trim_beats * 60.0 / bpm;
        }
        if n.kind == ClipKind::Midi {
            n.notes = u
                .notes
                .iter()
                .enumerate()
                .map(|(k, m)| notes_from_ui(&src, k, m, u.id))
                .collect();
            n.controls = controls_from_ui(&src, &u.controls).into();
        }
        // a copy made together with a new track (Duplicate track) stays on its source's lane, so a lane Mute / Solo of an older
        // project silences the copy as it silences the original (ADR-0032)
        if !tracks_before.contains(&n.track_id) && u.origin != 0 {
            let lane = yamaar_model::lanes::clip_lane(p, &src);
            if lane > 0 {
                n.beat_lab_lane = lane;
            }
        }
        p.clips.push(n);
        have.insert(u.id);
        changed = true;
    }
    // Every loop below compares first and writes only what differs: `p` shares its clip list with the project it is a copy of, and a
    // write, even of the same value, would make a copy of that list on every frame (ADR-0029).
    let places = clip_places(&p.clips);
    // MIDI clips whose notes changed (a split trims / moves them)
    for u in st.clips.iter().chain(st.parked_clips.iter()) {
        let Some(&at) = places.get(&u.id) else {
            continue;
        };
        let c = &p.clips[at];
        // Make Unique re-points one pattern clip at its own clone of the pattern (and the clip's name follows the pattern)
        if c.kind == ClipKind::Pattern && u.pattern > 0 {
            let now = c.raw.get("patternId").map_or(-1.0, |v| v.f64_or(-1.0)) as i64;
            if now != u.pattern {
                let c = &mut p.clips[at];
                c.raw
                    .set("patternId", yamaar_core::Value::Num(u.pattern as f64));
                c.name = u.name.clone();
                changed = true;
            }
        }
        let c = &p.clips[at];
        if c.kind != ClipKind::Midi {
            continue;
        }
        if !same_controls(&c.controls, &u.controls) {
            let controls = controls_from_ui(c, &u.controls);
            p.clips[at].controls = controls.into();
            changed = true;
        }
        let c = &p.clips[at];
        let same = c.notes.len() == u.notes.len()
            && c.notes.iter().zip(&u.notes).all(|(n, m)| {
                n.pitch == m.pitch as i64
                    && (n.start - m.start).abs() < 1e-9
                    && (n.length - m.length).abs() < 1e-9
            });
        if !same {
            let notes = u.notes.iter().enumerate();
            let notes = notes.map(|(k, m)| notes_from_ui(c, k, m, u.id)).collect();
            p.clips[at].notes = notes;
            changed = true;
        }
    }
    // ADR-0004: a clip with no Studio row is Unassigned content (a deleted track's clips are parked by the UI): it stays in the
    // project with no track (-1), so a new track can never take its id; the engine plays it to the Master. An Undo of the
    // deletion puts it back on the restored track (the reassignment loop below follows the clip's row).
    for u in st.parked_clips.iter().filter(|u| u.row == usize::MAX) {
        if let Some(&at) = places.get(&u.id) {
            if p.clips[at].track_id != -1 {
                let c = &mut p.clips[at];
                c.track_id = -1;
                c.raw.set(
                    yamaar_model::lanes::KEPT_UNASSIGNED,
                    yamaar_core::Value::Bool(true),
                );
                changed = true;
            }
        }
    }
    let shown: HashSet<i64> = st
        .clips
        .iter()
        .chain(st.parked_clips.iter())
        .map(|u| u.id)
        .collect();
    let stays = |c: &yamaar_model::Clip| {
        shown.contains(&c.id)
            // a clip on a real track the UI does not show (another mode) was not deleted by the user; an Unassigned clip
            // is always in the UI (`to_ui` parks it), so one the UI no longer has was removed (or its creation undone)
            || (p.tracks.iter().any(|t| t.id == c.track_id)
                && !(ids.contains(&c.track_id) || st.deleted_tracks.contains(&c.track_id)))
    };
    let mut places = places;
    if !p.clips.iter().all(stays) {
        // the place each clip had in the list goes with it (a transient key, stripped when the clip comes back), so an undone delete
        // puts it back where it was and the project is the one before the delete
        let gone = p.clips.iter().enumerate().filter(|(_, c)| !stays(c));
        removed.extend(gone.map(|(i, c)| {
            let mut c = c.clone();
            c.raw.set(AT_KEY, yamaar_core::Value::Num(i as f64));
            c
        }));
        if removed.len() > REMOVED_CLIPS_KEPT {
            removed.drain(..removed.len() - REMOVED_CLIPS_KEPT);
        }
        let keep = p.clips.iter().filter(|c| stays(c)).cloned().collect();
        p.clips = keep;
        changed = true;
        places = clip_places(&p.clips);
    }
    for u in st.clips.iter().chain(st.parked_clips.iter()) {
        let Some(&at) = places.get(&u.id) else {
            continue;
        };
        let c = &p.clips[at];
        let track = ids.get(u.row).copied().unwrap_or(c.track_id);
        // (an automation clip counts its trimmed start in beats, as a pattern clip does)
        let is_pattern = matches!(c.kind, ClipKind::Pattern | ClipKind::Automation);
        let trimmed = is_pattern && pattern_offset_differs(c, u.trim_beats);
        let off = if is_pattern {
            c.source_offset_seconds
        } else {
            u.trim_beats * 60.0 / bpm
        };
        if trimmed {
            changed |= write_pattern_offset(&mut p.clips[at], u.trim_beats);
        }
        let c = &p.clips[at];
        if c.name != u.name && !(c.name.is_empty() && u.name == "Clip") {
            p.clips[at].name = u.name.clone();
            changed = true;
        }
        let c = &p.clips[at];
        if (c.start - u.start).abs() > 1e-9
            || (c.length - u.length).abs() > 1e-9
            || c.track_id != track
            || (c.source_offset_seconds - off).abs() > 1e-9
        {
            let c = &mut p.clips[at];
            c.source_offset_seconds = off;
            c.start = u.start;
            c.length = u.length;
            c.track_id = track;
            changed = true;
        }
    }
    for u in st.clips.iter().chain(st.parked_clips.iter()) {
        let Some(&at) = places.get(&u.id) else {
            continue;
        };
        if let Some(raw) = audio_edit_from_ui(&p.clips[at], u.audio_edit.as_ref()) {
            p.clips[at].raw = raw;
            changed = true;
        }
    }
    changed |= crate::rack_io::write_rack(&mut p.raw, &st.rack);
    changed
}
