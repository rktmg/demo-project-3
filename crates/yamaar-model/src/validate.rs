//! Validation: reports problems, never changes the project (repairing/sanitising like the original is NOT STARTED).
use crate::project::Project;
use crate::track::TrackKind;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub path: String,
    pub message: String,
}

pub fn validate(p: &Project) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut add = |path: String, message: String| out.push(Issue { path, message });
    if !(20.0..=300.0).contains(&p.settings.bpm) {
        add(
            "settings.bpm".into(),
            format!("tempo {} outside 20..300", p.settings.bpm),
        );
    }
    if !(1..=16).contains(&p.settings.sig_num) || ![2, 4, 8, 16].contains(&p.settings.sig_den) {
        add(
            "settings".into(),
            format!(
                "time signature {}/{} not supported",
                p.settings.sig_num, p.settings.sig_den
            ),
        );
    }
    let mut ids = HashSet::new();
    for (i, t) in p.tracks.iter().enumerate() {
        if !ids.insert(t.id) {
            add(
                format!("tracks[{i}]"),
                format!("duplicate track id {}", t.id),
            );
        }
        if !(0.0..=2.0).contains(&t.volume) || !t.volume.is_finite() {
            add(
                format!("tracks[{i}].volume"),
                format!("volume {} outside 0..2", t.volume),
            );
        }
        if !(-1.0..=1.0).contains(&t.pan) || !t.pan.is_finite() {
            add(
                format!("tracks[{i}].pan"),
                format!("pan {} outside -1..1", t.pan),
            );
        }
    }
    for (i, t) in p.tracks.iter().enumerate() {
        if t.parent_id >= 0
            && !p
                .tracks
                .iter()
                .any(|x| x.id == t.parent_id && x.kind == TrackKind::Folder)
        {
            add(
                format!("tracks[{i}].parentId"),
                format!("parent {} is not a folder track", t.parent_id),
            );
        }
        for (j, s) in t.sends.iter().enumerate() {
            if !p
                .tracks
                .iter()
                .any(|x| x.id == s.return_id && x.kind == TrackKind::Return)
            {
                add(
                    format!("tracks[{i}].sends[{j}]"),
                    format!("returnId {} is not a return track", s.return_id),
                );
            }
        }
    }
    if p.tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Master)
        .count()
        > 1
    {
        add("tracks".into(), "more than one master track".into());
    }
    let mut clip_ids = HashSet::new();
    for (i, c) in p.clips.iter().enumerate() {
        if !clip_ids.insert(c.id) {
            add(format!("clips[{i}]"), format!("duplicate clip id {}", c.id));
        }
        if p.track(c.track_id).is_none() {
            add(
                format!("clips[{i}].trackId"),
                format!("track {} does not exist", c.track_id),
            );
        }
        if !(c.length >= 0.0) || !c.start.is_finite() {
            add(format!("clips[{i}]"), "invalid start or length".into());
        }
        if !c.asset_id.is_empty() && p.asset(&c.asset_id).is_none() {
            add(
                format!("clips[{i}].assetId"),
                format!("asset {} is not listed", c.asset_id),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, Track};

    #[test]
    fn reports_without_modifying() {
        let mut p = Project::new("x", "X");
        p.tracks.push(Track::new(1, "a", TrackKind::Audio));
        p.tracks.push(Track::new(1, "dup", TrackKind::Audio));
        p.clips.push(Clip::new_audio(5, 99, "nope", 0.0, 4.0));
        let before = p.clone();
        let issues = validate(&p);
        assert_eq!(p, before);
        assert!(issues
            .iter()
            .any(|i| i.message.contains("duplicate track id")));
        assert!(issues.iter().any(|i| i.path.ends_with("trackId")));
        assert!(issues.iter().any(|i| i.path.ends_with("assetId")));
    }

    #[test]
    fn clean_project_has_no_issues() {
        let mut p = Project::new("x", "X");
        p.tracks.push(Track::new(1, "a", TrackKind::Audio));
        p.tracks.push(Track::new(2, "Master", TrackKind::Master));
        assert!(validate(&p).is_empty());
    }
}
