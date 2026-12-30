//! Small conversions between model clips / effects and their UI forms: edits, controls, notes, pattern offsets, sidechains.

use super::*;

/// `ProjectDocument` (original): a sidechain whose source track is missing - or is the compressor's own track - is dropped on load
/// (the compressor then reacts to its own input).
pub(super) fn clear_dangling_sidechains(tracks: &mut [StudioTrack]) {
    let ids: std::collections::HashSet<i64> = tracks.iter().map(|t| t.id).collect();
    for t in tracks.iter_mut() {
        let own = t.id;
        for sc in &mut t.lane.insert_sc {
            if sc.0 >= 0 && (sc.0 == own || !ids.contains(&sc.0)) {
                *sc = (-1, true);
            }
        }
    }
}

/// (source track id, enabled) of a compressor's sidechain; (-1, true) = none.
pub(super) fn sidechain_of(e: &yamaar_model::Effect) -> (i64, bool) {
    match e.raw.get("sidechain").and_then(|v| v.as_obj()) {
        Some(o) => (
            o.get("track").map_or(-1.0, |v| v.f64_or(-1.0)) as i64,
            o.get("enabled").is_none_or(|v| v.bool_or(true)),
        ),
        None => (-1, true),
    }
}

/// Pattern id of a pattern clip (0 for any other clip).
/// `patternOffset` of a pattern clip: beats into the pattern where the clip starts (never negative).
pub(super) fn pattern_offset(c: &yamaar_model::Clip) -> f64 {
    c.raw
        .get("patternOffset")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0)
}

/// Whether writing `beats` would change the clip's stored `patternOffset`.
pub(super) fn pattern_offset_differs(c: &yamaar_model::Clip, beats: f64) -> bool {
    (pattern_offset(c) - beats).abs() > 1e-9
        || (beats == 0.0 && c.raw.get("patternOffset").is_some())
}

/// Writes `patternOffset` into a pattern clip; true if the stored value changed.
pub(super) fn write_pattern_offset(c: &mut yamaar_model::Clip, beats: f64) -> bool {
    if !pattern_offset_differs(c, beats) {
        return false;
    }
    c.raw
        .set("patternOffset", yamaar_core::Value::Num(beats.max(0.0)));
    true
}

pub(super) fn pattern_of(c: &yamaar_model::Clip) -> i64 {
    if c.kind == ClipKind::Pattern {
        c.raw
            .get("patternId")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as i64
    } else {
        0
    }
}

/// The Audio Editor's view of a clip's `audioEdit` (`None` for a clip without one and for non-audio clips).
pub fn audio_edit_to_ui(c: &yamaar_model::Clip) -> Option<yamaar_ui::arrangement::AudioEdit> {
    if c.kind != ClipKind::Audio {
        return None;
    }
    let e = yamaar_engine::clip_edit::ClipEdit::from_clip_raw(&c.raw)?;
    Some(edit_to_ui(&e))
}

pub fn edit_to_ui(e: &yamaar_engine::clip_edit::ClipEdit) -> yamaar_ui::arrangement::AudioEdit {
    yamaar_ui::arrangement::AudioEdit {
        locked: e.tempo_sync
            || !e.warp_markers.is_empty()
            || (e.stretch_ratio - 1.0).abs() > 1e-9
            || e.warp_active(),
        segments: e.segments.clone(),
        reverse: e.reverse,
        tempo_sync: e.tempo_sync,
        source_bpm: e.source_bpm,
        warp_markers: e.warp_markers.clone(),
        downbeat: e.downbeat_seconds,
        pitch: e.pitch_semitones,
        gain_db: e.gain_db,
        fade_in: e.fade_in_seconds,
        fade_out: e.fade_out_seconds,
        fade_in_curve: e.fade_in_curve,
        fade_out_curve: e.fade_out_curve,
        hq_pitch: e.anti_alias_pitch,
    }
}

/// `base` (the clip's edit, or an identity edit) with the fields the UI mirror carries.
pub fn edit_from_ui(
    u: &yamaar_ui::arrangement::AudioEdit,
    base: Option<yamaar_engine::clip_edit::ClipEdit>,
) -> yamaar_engine::clip_edit::ClipEdit {
    let mut e =
        base.unwrap_or_else(|| yamaar_engine::clip_edit_region::make_clip_edit(0.0, 0.0, 0.0));
    e.segments = u.segments.clone();
    e.reverse = u.reverse;
    e.tempo_sync = u.tempo_sync;
    e.source_bpm = u.source_bpm;
    e.warp_markers = u.warp_markers.clone();
    e.downbeat_seconds = u.downbeat;
    e.pitch_semitones = u.pitch;
    e.gain_db = u.gain_db;
    e.fade_in_seconds = u.fade_in;
    e.fade_out_seconds = u.fade_out;
    e.fade_in_curve = u.fade_in_curve;
    e.fade_out_curve = u.fade_out_curve;
    e.anti_alias_pitch = u.hq_pitch;
    e
}

/// Writes the Audio Editor's edit into the clip (other `audioEdit` keys stay). `None` removes the edit. Returns the clip's
/// open data as it is then, or `None` when nothing changes.
pub(super) fn audio_edit_from_ui(
    c: &yamaar_model::Clip,
    ui: Option<&yamaar_ui::arrangement::AudioEdit>,
) -> Option<yamaar_core::Obj> {
    use yamaar_engine::clip_edit::ClipEdit;
    if c.kind != ClipKind::Audio {
        return None;
    }
    let cur = ClipEdit::from_clip_raw(&c.raw);
    let mut raw = c.raw.clone();
    match (cur, ui) {
        (None, None) => return None,
        (Some(_), None) => {
            raw.remove("audioEdit")?;
        }
        (cur, Some(u)) => {
            let e = edit_from_ui(u, cur.clone());
            if cur.as_ref() == Some(&e) {
                return None;
            }
            e.write_to_clip_raw(&mut raw);
        }
    }
    Some(raw)
}

/// A model note for UI note `m`: keeps velocity / raw data of the closest source note (same pitch), else defaults.
/// The controller events of a MIDI clip as the arrangement carries them.
pub(super) fn controls_to_ui(c: &yamaar_model::Clip) -> Vec<ControlPoint> {
    if c.kind != ClipKind::Midi {
        return Vec::new();
    }
    c.controls
        .iter()
        .map(|e| ControlPoint {
            id: e.id,
            kind: e.kind,
            number: e.number,
            beat: e.beat,
            value: e.value,
        })
        .collect()
}

/// Back into the project: an event that still exists keeps the keys of the file it came from.
pub(super) fn controls_from_ui(
    src: &yamaar_model::Clip,
    ui: &[ControlPoint],
) -> Vec<yamaar_model::ControlEvent> {
    ui.iter()
        .map(|e| yamaar_model::ControlEvent {
            id: e.id,
            kind: e.kind,
            number: e.number,
            beat: e.beat,
            value: e.value,
            raw: src
                .controls
                .iter()
                .find(|o| o.id == e.id)
                .map(|o| o.raw.clone())
                .unwrap_or_default(),
        })
        .collect()
}

pub(super) fn same_controls(a: &[yamaar_model::ControlEvent], b: &[ControlPoint]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.id == y.id
                && x.kind == y.kind
                && x.number == y.number
                && x.value == y.value
                && (x.beat - y.beat).abs() < 1e-9
        })
}

pub(super) fn notes_from_ui(
    src: &yamaar_model::Clip,
    k: usize,
    m: &MidiNote,
    clip_id: i64,
) -> yamaar_model::Note {
    let near = src.notes.iter().find(|n| n.pitch == m.pitch as i64);
    yamaar_model::Note {
        id: clip_id * 1000 + k as i64,
        pitch: m.pitch as i64,
        velocity: if (m.velocity - near.map_or(0.8, |n| n.velocity as f32)).abs() > 1e-6 {
            m.velocity as f64
        } else {
            near.map_or(0.8, |n| n.velocity)
        },
        start: m.start,
        length: m.length,
        raw: near.map(|n| n.raw.clone()).unwrap_or_default(),
    }
}
