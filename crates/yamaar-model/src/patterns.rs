//! Pattern sharing (Master Architecture section 7, phase E): *Linked Copy* and *Make Unique* of a Pattern clip.
//!
//! A Pattern clip plays the pattern named by its `patternId`; the pattern lives in the project's Channel Rack. A **Linked Copy** is
//! a new clip with the same `patternId` (editing the pattern changes both). **Make Unique** clones the clip's pattern into a new
//! pattern and re-points only that clip at it; the clip keeps its place (track, lane, start, length). Deleting a clip never deletes
//! a pattern, and reference counts are derived ([`clips_using`]), never stored.

use crate::{Clip, ClipKind, Project};
use yamaar_core::{Obj, Value};

/// The most patterns a project keeps (the same cap as the Channel Rack in the UI).
pub const MAX_PATTERNS: usize = 64;

fn patterns_mut(p: &mut Project) -> Option<&mut Vec<Value>> {
    match p.raw.get_mut("rack")? {
        Value::Obj(r) => match r.get_mut("patterns")? {
            Value::Arr(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

fn pid_of(o: &Obj) -> i64 {
    o.get("id").map_or(-1.0, |v| v.f64_or(-1.0)) as i64
}

/// The pattern a Pattern clip plays (`None` for any other clip or a clip without a pattern).
pub fn pattern_of(c: &Clip) -> Option<i64> {
    (c.kind == ClipKind::Pattern)
        .then(|| c.raw.get("patternId").map_or(-1.0, |v| v.f64_or(-1.0)) as i64)
        .filter(|id| *id > 0)
}

/// The ids of the clips that play pattern `pattern` (derived, never stored).
pub fn clips_using(p: &Project, pattern: i64) -> Vec<i64> {
    p.clips
        .iter()
        .filter(|c| pattern_of(c) == Some(pattern))
        .map(|c| c.id)
        .collect()
}

/// A new clip that plays the same pattern as clip `clip`, placed right after it (same track, lane and length). Returns the new
/// clip's id. `Err` (nothing changed) when `clip` is not a Pattern clip.
pub fn linked_copy(p: &mut Project, clip: i64) -> Result<i64, String> {
    let src = p
        .clips
        .iter()
        .find(|c| c.id == clip)
        .cloned()
        .ok_or_else(|| "The clip is not in the project.".to_string())?;
    if pattern_of(&src).is_none() {
        return Err("Only a pattern clip can be copied as a linked copy.".into());
    }
    let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    let mut n = src.clone();
    n.id = id;
    n.start = src.start + src.length;
    p.clips.push(n);
    Ok(id)
}

/// Clones clip `clip`'s pattern into a new pattern (named "<name> (unique)") and re-points only that clip at it. Returns the new
/// pattern's id. `Err` (nothing changed) when the clip is not a Pattern clip, its pattern does not exist, or the cap is reached.
pub fn make_unique(p: &mut Project, clip: i64) -> Result<i64, String> {
    let c = p
        .clips
        .iter()
        .find(|c| c.id == clip)
        .ok_or_else(|| "The clip is not in the project.".to_string())?;
    let Some(old) = pattern_of(c) else {
        return Err("Only a pattern clip can be made unique.".into());
    };
    let list = patterns_mut(p).ok_or_else(|| "The project has no patterns.".to_string())?;
    if list.len() >= MAX_PATTERNS {
        return Err(format!("A project keeps at most {MAX_PATTERNS} patterns."));
    }
    let mut copy = list
        .iter()
        .filter_map(Value::as_obj)
        .find(|o| pid_of(o) == old)
        .cloned()
        .ok_or_else(|| format!("Pattern {old} does not exist."))?;
    let new_id = list
        .iter()
        .filter_map(Value::as_obj)
        .map(pid_of)
        .max()
        .unwrap_or(0)
        + 1;
    let name = format!(
        "{} (unique)",
        copy.get("name")
            .and_then(Value::as_str)
            .unwrap_or("Pattern")
    );
    copy.set("id", Value::Num(new_id as f64));
    copy.set("name", Value::Str(name.clone()));
    list.push(Value::Obj(copy));
    if let Some(c) = p.clips.iter_mut().find(|c| c.id == clip) {
        c.raw.set("patternId", Value::Num(new_id as f64));
        c.name = name;
    }
    Ok(new_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Track, TrackKind};

    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.tracks.push(Track::new(1, "P", TrackKind::Audio));
        let mut pat = Obj::new();
        pat.set("id", Value::Num(1.0));
        pat.set("name", Value::Str("Drums".into()));
        pat.set("steps", Value::Num(16.0));
        let mut rack = Obj::new();
        rack.set("patterns", Value::Arr(vec![Value::Obj(pat)]));
        p.raw.set("rack", Value::Obj(rack));
        for (id, start) in [(10, 0.0), (11, 8.0)] {
            let mut c = Clip::new_audio(id, 1, "", start, 4.0);
            c.kind = ClipKind::Pattern;
            c.name = "Drums".into();
            c.beat_lab_lane = 2;
            c.raw.set("patternId", Value::Num(1.0));
            p.clips.push(c);
        }
        p
    }

    #[test]
    fn a_linked_copy_shares_the_pattern_and_keeps_placement() {
        let mut p = project();
        let id = linked_copy(&mut p, 10).unwrap();
        let c = p.clips.iter().find(|c| c.id == id).unwrap();
        assert_eq!(pattern_of(c), Some(1));
        assert_eq!(
            (c.track_id, c.beat_lab_lane, c.start, c.length),
            (1, 2, 4.0, 4.0)
        );
        assert_eq!(clips_using(&p, 1), vec![10, 11, id]);
        assert_eq!(
            patterns_mut(&mut p).unwrap().len(),
            1,
            "no pattern was made"
        );
    }

    #[test]
    fn make_unique_clones_the_pattern_for_the_selected_clip_only() {
        let mut p = project();
        let new = make_unique(&mut p, 10).unwrap();
        assert_eq!(new, 2);
        assert_eq!(
            clips_using(&p, 1),
            vec![11],
            "the other clip still plays the original"
        );
        assert_eq!(clips_using(&p, 2), vec![10]);
        let c = p.clips.iter().find(|c| c.id == 10).unwrap();
        assert_eq!(
            (c.track_id, c.beat_lab_lane, c.start, c.length),
            (1, 2, 0.0, 4.0),
            "placement preserved"
        );
        let list = patterns_mut(&mut p).unwrap();
        let o = list[1].as_obj().unwrap();
        assert_eq!(o.get("steps").unwrap().f64_or(0.0), 16.0, "content cloned");
        assert_eq!(o.get("name").unwrap().as_str(), Some("Drums (unique)"));
        // the original pattern is untouched
        assert_eq!(
            list[0].as_obj().unwrap().get("name").unwrap().as_str(),
            Some("Drums")
        );
        // deleting the clip never deletes a pattern: reference counts are derived
        p.clips.retain(|c| c.id != 10);
        assert_eq!(patterns_mut(&mut p).unwrap().len(), 2);
    }

    #[test]
    fn non_pattern_and_missing_clips_are_refused_and_change_nothing() {
        let mut p = project();
        p.clips.push(Clip::new_audio(12, 1, "a", 0.0, 1.0));
        let before = p.clone();
        assert!(linked_copy(&mut p, 12).is_err());
        assert!(make_unique(&mut p, 12).is_err());
        assert!(make_unique(&mut p, 99).is_err());
        let mut q = project();
        q.clips[0].raw.set("patternId", Value::Num(77.0));
        let q0 = q.clone();
        assert!(
            make_unique(&mut q, 10).is_err(),
            "a clip whose pattern is missing"
        );
        assert_eq!(q, q0);
        assert_eq!(p, before);
    }
}
