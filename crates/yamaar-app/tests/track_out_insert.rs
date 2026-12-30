//! D5: Beat Lab "Output to Insert N" – track_out_insert UI roundtrip.
//!
//! An audio track in the Studio has an OUT menu that, in Beat Lab mode, lists the project's Return tracks.
//! Choosing one sets `StudioState::inserts::track_out_insert[track_id] = return_id`, which
//! `apply_ui_to_project` writes to `Track::out_insert` via `inserts::set_track_out_insert`.
//! `studio_from_project` / `fill_inserts` then reads it back into `track_out_insert`.
//! This test covers the full roundtrip.

use yamaar_app::project_view::{apply_ui_shown, fill_inserts, studio_from_project};
use yamaar_model::inserts::set_track_out_insert;
use yamaar_model::{Clip, Project, Track, TrackKind};

/// A minimal project: audio track 1 and Return track 9, plus the Master.
fn project() -> Project {
    let mut p = Project::new("test", "D5 test");
    p.settings.bpm = 120.0;
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p.tracks.push(Track::new(1, "Audio", TrackKind::Audio));
    p.tracks.push(Track::new(9, "Return A", TrackKind::Return));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 2.0));
    p
}

/// The low-level model function sets out_insert and can_route_to_insert validates it.
#[test]
fn model_set_track_out_insert_round_trips() {
    let mut p = project();
    // valid: audio track 1 → Return track 9
    assert!(set_track_out_insert(&mut p, 1, 9));
    assert_eq!(p.track(1).unwrap().out_insert, 9);
    // reset to Master
    assert!(set_track_out_insert(&mut p, 1, -1));
    assert_eq!(p.track(1).unwrap().out_insert, -1);
    // invalid: Return track cannot route to itself
    assert!(!set_track_out_insert(&mut p, 9, 9));
    // invalid: Master track cannot be routed
    assert!(!set_track_out_insert(&mut p, 100, 9));
}

/// Setting track_out_insert in the Studio UI flows into the project via apply_ui_shown.
/// Note: apply_inserts (which processes track_out_insert) is only reached through apply_ui_shown,
/// not through apply_ui_to_project. The production flow always uses apply_ui_shown.
#[test]
fn ui_track_out_insert_applies_to_project() {
    let p = project();
    let mut st = studio_from_project(&p);
    let mut p = p;

    // No routing by default
    assert!(st.inserts.track_out_insert.is_empty());
    let changed = apply_ui_shown(&mut st, &mut p, &mut vec![], &mut vec![]);
    assert!(!changed, "no edit means no change");
    assert_eq!(p.track(1).unwrap().out_insert, -1);

    // Set track 1 → Return track 9 in the UI
    st.inserts.track_out_insert.insert(1, 9);
    let changed = apply_ui_shown(&mut st, &mut p, &mut vec![], &mut vec![]);
    assert!(changed, "routing change must be detected");
    assert_eq!(
        p.track(1).unwrap().out_insert,
        9,
        "project should reflect the UI routing"
    );
}

/// fill_inserts reads out_insert from the project back into track_out_insert.
#[test]
fn fill_inserts_reads_out_insert_from_project() {
    let mut p = project();
    // Set the routing directly in the project
    assert!(set_track_out_insert(&mut p, 1, 9));

    // Build UI state from that project
    let mut st = studio_from_project(&p);

    // fill_inserts (non-full pass) must populate track_out_insert
    fill_inserts(&mut st, &p, false);
    assert_eq!(
        st.inserts.track_out_insert.get(&1).copied(),
        Some(9),
        "fill_inserts should populate track_out_insert[1] = 9"
    );
    assert!(
        !st.inserts.track_out_insert.contains_key(&9),
        "the Return track itself should not appear in track_out_insert"
    );
}

/// A route that the model refuses (not a Return track as destination) is rejected and the status message is set.
#[test]
fn invalid_route_is_refused_and_project_unchanged() {
    let p = project();
    let mut st = studio_from_project(&p);
    let mut p = p;

    // Try routing to the Master (id 100) — not a Return track → model refuses
    st.inserts.track_out_insert.insert(1, 100);
    apply_ui_shown(&mut st, &mut p, &mut vec![], &mut vec![]);
    // The model refused: out_insert stays -1 (or was unchanged)
    assert_eq!(
        p.track(1).unwrap().out_insert,
        -1,
        "invalid route must leave the project unchanged"
    );
}

/// The routing persists across a save/load round-trip via the project file.
#[test]
fn routing_survives_save_and_reload() {
    let mut p = project();
    assert!(set_track_out_insert(&mut p, 1, 9));
    let text = yamaar_project::write_project_string(&p);
    let p2 = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        p2.track(1).unwrap().out_insert,
        9,
        "routing survives save/load"
    );

    let st = studio_from_project(&p2);
    assert_eq!(
        st.inserts.track_out_insert.get(&1).copied(),
        Some(9),
        "Studio state reflects the loaded routing"
    );
}
