//! ADR-0018 migration: Beat Lab lane clips an older project left Unassigned are bound to a category Studio track.

use yamaar_model::lanes::{bind_legacy_lane_clips, KEPT_UNASSIGNED};
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

fn clip(id: i64, kind: ClipKind, lane: i64) -> Clip {
    let mut c = Clip::new_audio(id, -1, "", 0.0, 4.0);
    c.kind = kind;
    c.beat_lab_lane = lane;
    c
}

fn base() -> Project {
    let mut p = Project::new("1", "legacy");
    p.tracks.push(Track::new(1, "Master", TrackKind::Master));
    p
}

#[test]
fn lane_clips_are_bound_by_category_with_the_same_ids_and_lanes() {
    let mut p = base();
    p.tracks.insert(0, Track::new(7, "Keys", TrackKind::Midi));
    p.clips.push(clip(10, ClipKind::Audio, 2));
    p.clips.push(clip(11, ClipKind::Midi, 3));
    p.clips.push(clip(12, ClipKind::Pattern, 4));
    p.clips.push(clip(13, ClipKind::Audio, 5));
    let ids: Vec<i64> = p.clips.iter().map(|c| c.id).collect();
    assert_eq!(bind_legacy_lane_clips(&mut p), 4);
    // no copy: same ids, same count, same lanes
    assert_eq!(p.clips.iter().map(|c| c.id).collect::<Vec<_>>(), ids);
    assert_eq!(
        p.clips.iter().map(|c| c.beat_lab_lane).collect::<Vec<_>>(),
        [2, 3, 4, 5]
    );
    // the existing MIDI track is reused; one Audio and one Pattern track are made, before the Master
    let kind_of = |id: i64| {
        p.track(p.clips.iter().find(|c| c.id == id).unwrap().track_id)
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(p.clips[1].track_id, 7);
    assert_eq!(kind_of(10), TrackKind::Audio);
    assert_eq!(kind_of(12), TrackKind::Pattern);
    assert_eq!(
        p.clips[0].track_id, p.clips[3].track_id,
        "one Audio track serves both audio clips"
    );
    assert_eq!(p.tracks.len(), 4, "MIDI + new Audio + new Pattern + Master");
    assert_eq!(p.tracks.last().unwrap().kind, TrackKind::Master);
    // idempotent
    assert_eq!(bind_legacy_lane_clips(&mut p), 0);
    assert_eq!(p.tracks.len(), 4);
}

#[test]
fn clips_never_placed_on_a_lane_or_kept_unassigned_by_a_deletion_stay_unassigned() {
    let mut p = base();
    p.clips.push(clip(20, ClipKind::Audio, 0)); // never on a lane
    let mut kept = clip(21, ClipKind::Pattern, 3); // a track deletion left it Unassigned
    kept.raw
        .set(KEPT_UNASSIGNED, yamaar_core::Value::Bool(true));
    p.clips.push(kept);
    p.clips.push(clip(22, ClipKind::Other("video".into()), 2));
    assert_eq!(bind_legacy_lane_clips(&mut p), 0);
    assert!(p.clips.iter().all(|c| c.track_id == -1));
    assert_eq!(p.tracks.len(), 1, "no track was made");
}

#[test]
fn deleting_a_track_marks_its_clips_so_the_migration_leaves_them_alone() {
    let mut p = base();
    p.tracks.insert(0, Track::new(5, "Drums", TrackKind::Audio));
    let mut c = clip(30, ClipKind::Audio, 2);
    c.track_id = 5;
    p.clips.push(c);
    yamaar_model::delete::delete_track(&mut p, 5).unwrap();
    assert_eq!(p.clips[0].track_id, -1);
    assert_eq!(
        bind_legacy_lane_clips(&mut p),
        0,
        "kept Unassigned, as ADR-0004 says"
    );
    assert_eq!(p.clips[0].track_id, -1);
}
