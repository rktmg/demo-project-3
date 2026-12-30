//! Safe deletion with an exact inverse (Master Architecture phase E). Every delete returns a record that `restore_*` turns back
//! into the same project, so the caller can make it one undo step and nothing is lost silently:
//!
//! * [`delete_insert`] removes a Mixer Insert. Clips routed to it are NOT deleted: they go back to "no Insert" and keep their
//!   track (or stay Unassigned). A Studio track that carries the Insert as its strip keeps being a track; it only gives the
//!   number up. A stand-alone Insert's record or channel (fader, pan, effects, sends, automation) is returned in the record.
//! * [`delete_clip`] removes one clip. Its audio asset is not touched here (the app's asset repair runs after the edit and
//!   `restore_clip` brings the clip back with its `asset_id`).
//!
//! Playlist Tracks (legacy lanes) are not Mixer entities: deleting a lane never reaches this module and no function here
//! creates, deletes or renumbers a lane or a track.

use crate::inserts::{self, InsertRec};
use crate::{Clip, Project, Track};

/// What [`delete_insert`] removed.
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedInsert {
    pub number: i64,
    /// The plain record of a stand-alone Insert.
    pub record: Option<InsertRec>,
    /// The channel record of a stand-alone Insert (effects, sends, automation live in it).
    pub channel: Option<Track>,
    /// The Studio track that carried the Insert as its strip (it was not deleted, only un-numbered).
    pub strip_track: Option<i64>,
    /// The clips that were routed to the Insert (now routed to no Insert).
    pub rerouted_clips: Vec<i64>,
    /// Indices (in the project's Channel Rack) of the channels that played into the Insert; they now play into no Insert.
    pub rerouted_rack_channels: Vec<usize>,
}

/// The `"channels"` array of the project's Channel Rack, when there is one.
fn rack_channels_mut(p: &mut Project) -> Option<&mut Vec<yamaar_core::Value>> {
    match p.raw.get_mut("rack")? {
        yamaar_core::Value::Obj(r) => match r.get_mut("channels")? {
            yamaar_core::Value::Arr(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

impl DeletedInsert {
    /// True when something with content of its own (effects, sends, automation) was removed with the Insert.
    pub fn had_chain(&self) -> bool {
        self.channel.is_some()
    }
}

/// Deletes Mixer Insert `n`. `Err` (nothing changed) when `n` is out of range, does not exist, or belongs to a frozen track.
pub fn delete_insert(p: &mut Project, n: i64) -> Result<DeletedInsert, String> {
    if !(1..=inserts::MAX_INSERT).contains(&n) {
        return Err("That Insert number is out of range.".into());
    }
    let strip_track = inserts::mapped_track_of_insert(p, n);
    if let Some(id) = strip_track {
        if p.tracks.iter().any(|t| t.id == id && t.is_frozen()) {
            return Err(format!(
                "Insert {n} belongs to a frozen track. Unfreeze the track first. Nothing changed."
            ));
        }
    }
    let has_record = p.inserts.iter().any(|r| r.index == n);
    let has_channel = p.insert_channels.iter().any(|c| c.id == n);
    let routed: Vec<i64> = p
        .clips
        .iter()
        .filter(|c| c.insert_index == n)
        .map(|c| c.id)
        .collect();
    let rack_routed = rack_channels_mut(p).is_some_and(|chs| {
        chs.iter().any(
            |c| matches!(c, yamaar_core::Value::Obj(o) if inserts::rack_channel_insert(o) == n),
        )
    });
    if strip_track.is_none() && !has_record && !has_channel && routed.is_empty() && !rack_routed {
        return Err(format!("Insert {n} does not exist. Nothing changed."));
    }
    let mut rack = Vec::new();
    if let Some(chs) = rack_channels_mut(p) {
        for (i, c) in chs.iter_mut().enumerate() {
            if let yamaar_core::Value::Obj(o) = c {
                if inserts::rack_channel_insert(o) == n {
                    o.remove("insert");
                    rack.push(i);
                }
            }
        }
    }
    let record = p
        .inserts
        .iter()
        .position(|r| r.index == n)
        .map(|i| p.inserts.remove(i));
    let channel = p
        .insert_channels
        .iter()
        .position(|c| c.id == n)
        .map(|i| p.insert_channels.remove(i));
    if let Some(id) = strip_track {
        if let Some(t) = p.track_mut(id) {
            t.insert_number = 0;
        }
    }
    for c in p.clips.iter_mut().filter(|c| c.insert_index == n) {
        c.insert_index = 0;
    }
    Ok(DeletedInsert {
        number: n,
        record,
        channel,
        strip_track,
        rerouted_clips: routed,
        rerouted_rack_channels: rack,
    })
}

/// The exact inverse of [`delete_insert`].
pub fn restore_insert(p: &mut Project, d: &DeletedInsert) {
    if let Some(r) = &d.record {
        p.inserts.retain(|x| x.index != r.index);
        p.inserts.push(r.clone());
        p.inserts.sort_by_key(|x| x.index);
    }
    if let Some(c) = &d.channel {
        p.insert_channels.retain(|x| x.id != c.id);
        p.insert_channels.push(c.clone());
        p.insert_channels.sort_by_key(|x| x.id);
    }
    if let Some(id) = d.strip_track {
        if let Some(t) = p.track_mut(id) {
            t.insert_number = d.number;
        }
    }
    if let Some(chs) = rack_channels_mut(p) {
        for i in &d.rerouted_rack_channels {
            if let Some(yamaar_core::Value::Obj(o)) = chs.get_mut(*i) {
                o.set("insert", yamaar_core::Value::Num(d.number as f64));
            }
        }
    }
    for id in &d.rerouted_clips {
        if let Some(c) = p.clips.iter_mut().find(|c| c.id == *id) {
            c.insert_index = d.number;
        }
    }
}

/// What [`delete_clip`] removed.
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedClip {
    pub clip: Clip,
    /// Its position in `Project::clips`, so the restore puts it back in the same place.
    pub index: usize,
    /// Asset records that no clip (or frozen track) uses any more once the clip is gone: the project keeps only assets in use,
    /// so they go with it; each with its place in the list so the restore brings it back exactly.
    pub assets: Vec<(usize, crate::Asset)>,
}

/// Deletes clip `id` (and the assets only it used); `None` when there is no such clip.
pub fn delete_clip(p: &mut Project, id: i64) -> Option<DeletedClip> {
    let index = p.clips.iter().position(|c| c.id == id)?;
    let clip = p.clips.remove(index);
    let assets = crate::assets::take_unused_assets(p);
    Some(DeletedClip {
        clip,
        index,
        assets,
    })
}

/// The exact inverse of [`delete_clip`].
pub fn restore_clip(p: &mut Project, d: &DeletedClip) {
    for (at, a) in &d.assets {
        if p.assets.iter().all(|x| x.id != a.id) {
            p.assets.insert((*at).min(p.assets.len()), a.clone());
        }
    }
    if p.clips.iter().all(|c| c.id != d.clip.id) {
        let at = d.index.min(p.clips.len());
        p.clips.insert(at, d.clip.clone());
    }
}

/// Deletes track `id` (ADR-0004): the track goes and nothing else of the user's content does.
/// - its clips are kept as Unassigned content (`track_id = -1`) on their legacy lane, also those a frozen track holds back; audio
///   and pattern clips still play to the Master ([`crate::unassigned`]);
/// - sends into it (it is a Return) and track output routes to it are removed;
/// - child tracks of a folder leave the folder (`parent_id = -1`);
/// - compressors / plug-ins of OTHER tracks that listened to it as their side-chain key lose the key (they react to their own
///   input again) and stay otherwise as they were.
///
/// Refused for the Master, an Insert's organiser track (delete the Insert instead) and an unknown id. The caller keeps the
/// pre-image for undo (the project manager records an exact delta).
pub fn delete_track(p: &mut Project, id: i64) -> Result<(), String> {
    let Some(i) = p.tracks.iter().position(|t| t.id == id) else {
        return Err(format!("no track {id}"));
    };
    if p.tracks[i].kind == crate::TrackKind::Master {
        return Err("the Master track cannot be deleted".into());
    }
    if p.tracks[i].auto_organised {
        return Err("an Insert's organiser track goes with its Insert".into());
    }
    let frozen = p.tracks[i].is_frozen();
    crate::unassigned::release(p, id);
    p.tracks.remove(i);
    if frozen {
        // the render of a frozen audio track went with it
        let _ = crate::assets::take_unused_assets(p);
    }
    for t in &mut p.tracks {
        t.sends.retain(|s| s.return_id != id);
        if t.parent_id == id {
            t.parent_id = -1;
        }
        if t.out_insert == id {
            t.out_insert = -1;
        }
        for e in &mut t.effects {
            if e.sidechain_source() == Some(id) {
                if let Some(yamaar_core::Value::Obj(o)) = e.raw.get_mut("sidechain") {
                    o.set("track", yamaar_core::Value::Num(-1.0));
                }
            }
        }
    }
    Ok(())
}

/// The explicit, separate command of ADR-0004: deletes track `id` AND the clips that play on it (and the assets only those
/// clips used). Everything [`delete_track`] cleans up is cleaned up the same way. Nothing else is touched.
pub fn delete_track_and_clips(p: &mut Project, id: i64) -> Result<usize, String> {
    let others: std::collections::HashSet<i64> = p
        .clips
        .iter()
        .filter(|c| c.track_id != id)
        .map(|c| c.id)
        .collect();
    delete_track(p, id)?;
    // (also what a frozen track held back)
    let before = p.clips.len();
    p.clips.retain(|c| others.contains(&c.id));
    let _ = crate::assets::take_unused_assets(p);
    Ok(before - p.clips.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inserts::{assign_clip_insert, set_insert_settings, InsertSettings};
    use crate::{Clip, Track, TrackKind};

    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(100, "Master", TrackKind::Master));
        p
    }
    fn unity_half() -> InsertSettings {
        InsertSettings {
            volume: 0.5,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }

    #[test]
    fn deleting_a_standalone_insert_keeps_its_clips_and_restores_exactly() {
        let mut p = project();
        p.clips.push(Clip::new_audio(10, -1, "a", 0.0, 1.0));
        p.clips.push(Clip::new_audio(11, 1, "a", 2.0, 1.0));
        set_insert_settings(&mut p, 5, unity_half()).unwrap();
        assign_clip_insert(&mut p, 10, 5).unwrap();
        assign_clip_insert(&mut p, 11, 5).unwrap();
        let before = p.clone();
        let d = delete_insert(&mut p, 5).unwrap();
        assert_eq!(d.rerouted_clips, vec![10, 11]);
        assert!(p.inserts.is_empty());
        assert_eq!(p.clips.len(), 2, "no clip was deleted");
        assert!(p.clips.iter().all(|c| c.insert_index == 0));
        assert_eq!(
            p.clips[0].track_id, -1,
            "the Unassigned clip stays Unassigned"
        );
        assert_eq!(
            p.tracks, before.tracks,
            "no track was made, changed or deleted"
        );
        restore_insert(&mut p, &d);
        assert_eq!(p, before, "the inverse restores the project exactly");
    }

    #[test]
    fn deleting_an_insert_a_track_carries_un_numbers_the_track_and_keeps_it() {
        let mut p = project();
        p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
        p.tracks[0].insert_number = 3; // saved before ADR-0020: the track carries Insert 3
        assign_clip_insert(&mut p, 10, 3).unwrap();
        let before = p.clone();
        let d = delete_insert(&mut p, 3).unwrap();
        assert_eq!(d.strip_track, Some(1));
        assert_eq!(
            p.tracks.len(),
            before.tracks.len(),
            "the track is not deleted"
        );
        assert_eq!(p.tracks[0].insert_number, 0);
        assert_eq!(p.clips[0].insert_index, 0);
        restore_insert(&mut p, &d);
        assert_eq!(p, before);
    }

    #[test]
    fn a_channel_with_its_chain_is_reported_and_restored_and_a_missing_or_bad_number_changes_nothing(
    ) {
        let mut p = project();
        let mut ch = Track::new(7, "Insert 7", TrackKind::Audio);
        ch.volume = 0.8;
        p.insert_channels.push(ch);
        let before = p.clone();
        let d = delete_insert(&mut p, 7).unwrap();
        assert!(d.had_chain());
        assert!(p.insert_channels.is_empty());
        restore_insert(&mut p, &d);
        assert_eq!(p, before);
        let snap = p.clone();
        assert!(delete_insert(&mut p, 9).is_err());
        assert!(delete_insert(&mut p, 0).is_err());
        assert!(delete_insert(&mut p, inserts::MAX_INSERT + 1).is_err());
        assert_eq!(p, snap);
    }

    #[test]
    fn rack_channels_playing_into_a_deleted_insert_are_reset_and_restored() {
        use yamaar_core::{Obj, Value};
        let mut p = project();
        let mut ch0 = Obj::new();
        ch0.set("name", Value::Str("Kick".into()));
        ch0.set("insert", Value::Num(8.0));
        let mut ch1 = Obj::new();
        ch1.set("name", Value::Str("Snare".into()));
        ch1.set("insert", Value::Num(2.0));
        let mut rack = Obj::new();
        rack.set(
            "channels",
            Value::Arr(vec![Value::Obj(ch0), Value::Obj(ch1)]),
        );
        p.raw.set("rack", Value::Obj(rack));
        let before = p.clone();
        let d = delete_insert(&mut p, 8).unwrap();
        assert_eq!(d.rerouted_rack_channels, vec![0]);
        let chs = rack_channels_mut(&mut p).unwrap();
        assert_eq!(inserts::rack_channel_insert(chs[0].as_obj().unwrap()), 0);
        assert_eq!(
            inserts::rack_channel_insert(chs[1].as_obj().unwrap()),
            2,
            "other channels keep their Insert"
        );
        restore_insert(&mut p, &d);
        assert_eq!(p, before);
    }

    #[test]
    fn delete_clip_restores_in_place() {
        let mut p = project();
        for i in 0..3 {
            p.clips.push(Clip::new_audio(10 + i, 1, "a", i as f64, 1.0));
        }
        let before = p.clone();
        let d = delete_clip(&mut p, 11).unwrap();
        assert_eq!(p.clips.len(), 2);
        assert!(delete_clip(&mut p, 99).is_none());
        restore_clip(&mut p, &d);
        assert_eq!(p, before);
        restore_clip(&mut p, &d); // idempotent
        assert_eq!(p, before);
    }
}
