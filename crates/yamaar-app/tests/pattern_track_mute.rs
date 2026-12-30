//! The M of a pattern track silences the pattern clips on it (checkpoint 08cb). Unit-level test of the Channel Rack plan.

use yamaar_model::TrackKind;

#[test]
fn a_muted_pattern_track_plays_no_hits_and_an_unmuted_one_does() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let loud = yamaar_engine::rack::plan(&p, 120.0, 48_000.0).hits.len();
    assert!(loud > 0, "the template's pattern clip makes hits");
    let t = p
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Pattern)
        .expect("the template has a pattern track");
    t.mute = true;
    assert_eq!(yamaar_engine::rack::plan(&p, 120.0, 48_000.0).hits.len(), 0);
}

#[test]
fn a_pattern_clip_on_no_track_is_unassigned_and_still_plays() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    for c in &mut p.clips {
        c.track_id = -99;
    }
    // O-1 / ADR-0004: Unassigned content is never silent; it plays through its channel routing to the Master
    assert!(!yamaar_engine::rack::plan(&p, 120.0, 48_000.0)
        .hits
        .is_empty());
}
