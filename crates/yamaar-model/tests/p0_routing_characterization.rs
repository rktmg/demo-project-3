//! P0 characterization tests T0-T4 (Master Architecture planning package, `P0_CHARACTERIZATION_TESTS.md`).
//!
//! These pin TODAY's routing behaviour of `yamaar_model::inserts` through its public API, before any architecture change.
//! They are test-only: no production code is touched. Naming rule: `current_*` pins behaviour that stays or merely moves;
//! `known_*` pins behaviour an accepted ADR will change, and carries a `// CHANGES IN: ADR-000x / phase` comment. A `known_`
//! test is rewritten (not deleted) when its phase lands.
//!
//! T0 lives here (an integration test) and not in the `inserts.rs` test module, because adding it there would edit a
//! production source file.

use yamaar_model::inserts::{
    assign_clip_insert, mapped_track_of_insert, route_inserts, set_track_out_insert,
    standalone_strip_id, MAX_INSERT,
};
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

/// Two audio tracks (1 "A", 2 "B"), one audio clip on each (ids 10 and 11).
fn project() -> Project {
    let mut p = Project::new("p0", "P0");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "B", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
    p.clips.push(Clip::new_audio(11, 2, "b", 4.0, 4.0));
    p
}

/// T0 (inverted in P1.7, ADR-0003): a shared Insert keeps its strip while any clip - on any track - still uses it.
/// This was `known_shared_insert_strip_is_freed_while_another_track_still_uses_it`, which pinned the defect.
#[test]
fn shared_insert_keeps_strip() {
    let mut p = project();
    p.tracks[0].insert_number = 5; // saved before ADR-0020: track 1 is the strip of Insert 5
    assign_clip_insert(&mut p, 10, 5).unwrap();
    p.tracks[0].volume = 0.5; // the strip carries a fader setting
    assign_clip_insert(&mut p, 11, 5).unwrap(); // the clip on track 2 shares Insert 5
    assert_eq!(mapped_track_of_insert(&p, 5), Some(1));
    assert_eq!(route_inserts(&p).unwrap().clips[1].track_id, 1);
    assign_clip_insert(&mut p, 10, 0).unwrap(); // the first clip leaves
    assert_eq!(
        p.tracks[0].insert_number, 5,
        "the strip stays while clip 11 still uses Insert 5"
    );
    assert_eq!(mapped_track_of_insert(&p, 5), Some(1));
    assert_eq!(p.clips[1].insert_index, 5);
    assert_eq!(
        route_inserts(&p).unwrap().clips[1].track_id,
        1,
        "clip 11 still plays on the strip, with its 0.5 fader"
    );
    // and the strip is freed when the LAST user leaves
    assign_clip_insert(&mut p, 11, 0).unwrap();
    assert_eq!(p.tracks[0].insert_number, 0);
    assert_eq!(mapped_track_of_insert(&p, 5), None);
}

/// T1
#[test]
fn current_insert_zero_means_own_track_strip() {
    let mut p = project();
    assert!(p.clips.iter().all(|c| c.insert_index == 0));
    assert!(
        route_inserts(&p).is_none(),
        "no clip uses an Insert: the project renders as it is"
    );
    // an explicit 0 is the same as the default
    assign_clip_insert(&mut p, 10, 0).unwrap();
    assert!(route_inserts(&p).is_none());
    assert_eq!(p.clips[0].track_id, 1, "the clip keeps its own track");
    assert_eq!(mapped_track_of_insert(&p, 0), None, "0 is never a strip");
    // one clip on an Insert routes only that clip; the other keeps its own track
    assign_clip_insert(&mut p, 10, 5).unwrap();
    let routed = route_inserts(&p).unwrap();
    assert_eq!(
        routed.clips[0].track_id,
        standalone_strip_id(&p, 5),
        "Insert 5 is a channel of its own, not the clip's track (ADR-0020)"
    );
    assert_eq!(routed.clips[1].track_id, 2, "an insert-0 clip is not moved");
}

/// T2
#[test]
fn current_audio_only_clips_can_route() {
    let mut p = project();
    p.clips[0].kind = ClipKind::Pattern;
    let before = p.clips[0].insert_index;
    let err = assign_clip_insert(&mut p, 10, 2).unwrap_err();
    assert!(err.contains("Only an audio clip"), "{err}");
    assert_eq!(p.clips[0].insert_index, before, "nothing changed");
    assert_eq!(p.tracks[0].insert_number, 0);
    p.clips[0].kind = ClipKind::Midi;
    assert!(assign_clip_insert(&mut p, 10, 2).is_err());
    // an unknown clip is refused too
    assert!(assign_clip_insert(&mut p, 999, 2).is_err());
    // the audio clip next to them still routes
    assign_clip_insert(&mut p, 11, 2).unwrap();
    assert_eq!(p.clips[1].insert_index, 2);
}

/// T3
#[test]
fn current_insert_numbers_are_sparse_up_to_max() {
    assert_eq!(MAX_INSERT, 1_000_000_000);
    let mut p = project();
    assign_clip_insert(&mut p, 10, MAX_INSERT).unwrap();
    assert_eq!(p.clips[0].insert_index, MAX_INSERT);
    assert_eq!(mapped_track_of_insert(&p, MAX_INSERT), None);
    let before = p.clone();
    assert!(assign_clip_insert(&mut p, 11, MAX_INSERT + 1).is_err());
    assert!(assign_clip_insert(&mut p, 11, -1).is_err());
    assert_eq!(p.clips[1].insert_index, before.clips[1].insert_index);
    // there is no count cap: 300 clips use 300 different, far apart insert numbers
    let mut q = Project::new("many", "Many");
    for i in 0..300i64 {
        q.tracks
            .push(Track::new(100 + i, &format!("T{i}"), TrackKind::Audio));
        q.clips
            .push(Clip::new_audio(1000 + i, 100 + i, "a", 0.0, 1.0));
    }
    for i in 0..300i64 {
        assign_clip_insert(&mut q, 1000 + i, 1 + i * 3_000_000).unwrap();
    }
    let routed = route_inserts(&q).unwrap();
    assert_eq!(
        routed.tracks.iter().filter(|t| t.insert_number > 0).count(),
        300,
        "one channel for each Insert"
    );
    assert!(q.tracks.iter().all(|t| t.insert_number == 0));
}

/// T4
#[test]
fn current_out_insert_only_to_return() {
    let mut p = project();
    p.tracks.push(Track::new(3, "Verb", TrackKind::Return));
    p.tracks.push(Track::new(4, "Folder", TrackKind::Folder));
    p.tracks.push(Track::new(5, "Midi", TrackKind::Midi));
    p.tracks.push(Track::new(6, "Master", TrackKind::Master));
    // an audio and a MIDI track may output to a Return
    assert!(set_track_out_insert(&mut p, 1, 3));
    assert_eq!(p.tracks[0].out_insert, 3);
    assert!(set_track_out_insert(&mut p, 5, 3));
    // never to a non-Return track, a missing one, or from a Return / Folder / Master
    assert!(!set_track_out_insert(&mut p, 2, 1));
    assert!(!set_track_out_insert(&mut p, 2, 99));
    assert!(!set_track_out_insert(&mut p, 3, 3));
    assert!(!set_track_out_insert(&mut p, 4, 3));
    assert!(!set_track_out_insert(&mut p, 6, 3));
    assert_eq!(
        p.track(2).unwrap().out_insert,
        -1,
        "a refused route changes nothing"
    );
    // a track inside a folder cannot route
    p.tracks[1].parent_id = 4;
    assert!(!set_track_out_insert(&mut p, 2, 3));
    // a negative value sends it back to the Master, always allowed
    assert!(set_track_out_insert(&mut p, 1, -1));
    assert_eq!(p.tracks[0].out_insert, -1);
    assert!(set_track_out_insert(&mut p, 1, -7));
    assert_eq!(
        p.tracks[0].out_insert, -1,
        "any negative number means the Master"
    );
}
