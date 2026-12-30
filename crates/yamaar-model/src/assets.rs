//! Project audio assets and their lifecycle.
//!
//! The original (`ProjectDocument.cpp`, the repair pass) keeps an asset only while a clip uses it. Here the same rule runs after
//! every edit: when the last clip that uses a file is deleted, its asset entry goes too. An asset still used by any clip (on a
//! track, in a frozen track's own clips, or as a frozen track's render) is kept, whatever else changed.

use std::collections::BTreeSet;

use crate::Project;

/// Asset ids that something in the project still plays: every clip, and the clips a frozen track keeps.
pub fn referenced_assets(p: &Project) -> BTreeSet<String> {
    let mut used: BTreeSet<String> = p
        .clips
        .iter()
        .filter(|c| !c.asset_id.is_empty())
        .map(|c| c.asset_id.clone())
        .collect();
    for t in &p.tracks {
        for c in t.freeze_clips() {
            if !c.asset_id.is_empty() {
                used.insert(c.asset_id);
            }
        }
    }
    // a sample channel (ADR-0016) keeps its asset exactly like a clip does, even while no clip plays it
    used.extend(sample_channel_assets(p));
    // every take can be chosen again (ADR-0027)
    used.extend(crate::takes::assets(p));
    used
}

/// Asset ids the Channel Rack's sample channels (ADR-0016) play, whether or not any clip uses them. A loader that decodes "the
/// assets the project plays" must take these as well as the clips' assets, or a sample channel's file is never read and the
/// channel renders silent. (This is deliberately NOT [`referenced_assets`]: that also keeps a frozen track's own clips, which a
/// loader has never decoded.)
pub fn sample_channel_assets(p: &Project) -> BTreeSet<String> {
    crate::rack::Rack::read(&p.raw)
        .map(|r| {
            r.channels
                .iter()
                .filter(|c| !c.sample.is_empty())
                .map(|c| c.sample.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Removes the asset entries nothing references. Returns the ids removed (empty = nothing changed).
pub fn prune_unused_assets(p: &mut Project) -> Vec<String> {
    take_unused_assets(p)
        .into_iter()
        .map(|(_, a)| a.id)
        .collect()
}

/// [`prune_unused_assets`] that hands the removed records back with the place each had in the list, so an undone delete can bring
/// the asset back exactly where it was.
pub fn take_unused_assets(p: &mut Project) -> Vec<(usize, crate::Asset)> {
    let used = referenced_assets(p);
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    for (i, a) in std::mem::take(&mut p.assets).into_iter().enumerate() {
        if used.contains(&a.id) {
            kept.push(a);
        } else {
            removed.push((i, a));
        }
    }
    p.assets = kept;
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, Clip, Track, TrackKind};

    fn asset(id: &str) -> Asset {
        Asset {
            id: id.into(),
            path: format!("/a/{id}.wav"),
            ..Default::default()
        }
    }

    fn project() -> Project {
        let mut p = Project::new("a", "Assets");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(2, "B", TrackKind::Audio));
        p.assets.push(asset("one"));
        p.assets.push(asset("two"));
        p.clips.push(Clip::new_audio(10, 1, "one", 0.0, 4.0));
        p.clips.push(Clip::new_audio(11, 2, "two", 0.0, 4.0));
        p
    }

    #[test]
    fn deleting_the_last_clip_of_an_asset_prunes_it_and_keeps_the_others() {
        let mut p = project();
        p.clips.retain(|c| c.id != 11); // delete the clip that uses "two"
        assert_eq!(prune_unused_assets(&mut p), vec!["two".to_string()]);
        assert_eq!(p.assets.len(), 1);
        assert_eq!(p.assets[0].id, "one");
    }

    #[test]
    fn an_asset_used_by_another_clip_is_kept_when_one_clip_goes() {
        let mut p = project();
        p.clips.push(Clip::new_audio(12, 2, "one", 8.0, 4.0));
        p.clips.retain(|c| c.id != 10);
        assert!(prune_unused_assets(&mut p).is_empty());
        assert_eq!(p.assets.len(), 2);
    }

    #[test]
    fn a_deleted_track_takes_its_clips_and_their_unused_assets() {
        let mut p = project();
        p.tracks.retain(|t| t.id != 2);
        p.clips.retain(|c| c.track_id != 2);
        assert_eq!(prune_unused_assets(&mut p), vec!["two".to_string()]);
    }

    #[test]
    fn nothing_to_prune_changes_nothing() {
        let mut p = project();
        let before = p.clone();
        assert!(prune_unused_assets(&mut p).is_empty());
        assert_eq!(p, before);
    }
}
