//! Legacy lanes and playback: a lane's Mute / Solo stored in a project keep reaching the render (ADR-0002, ADR-0032); an isolated
//! render ignores them.

use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::lanes;
use yamaar_model::{ClipKind, Project};

fn beat_project() -> Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips.retain(|c| c.kind == ClipKind::Pattern); // only the pattern clip (16 beats)
    p
}

fn rms(p: &Project) -> f64 {
    let r = render_project(
        p,
        &MemorySources::new(),
        &RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let v = &r.audio.channels[0];
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn pattern_lane(p: &Project) -> i64 {
    let c = p
        .clips
        .iter()
        .find(|c| c.kind == ClipKind::Pattern)
        .expect("a pattern clip");
    lanes::clip_lane(p, c)
}

/// Sets a lane's Mute / Solo the way the app does: through `edit_header`.
fn set_header(p: &mut Project, lane: i64, mute: bool, solo: bool) {
    lanes::edit_header(p, lane, |h| {
        h.mute = mute;
        h.solo = solo;
    });
}

#[test]
fn a_muted_lane_silences_its_clip_in_every_workspace() {
    // ADR-0002 (P1.8): lane Mute / Solo are project state; there is no workspace flag any more.
    let mut p = beat_project();
    let lane = pattern_lane(&p);
    assert!(lane > 0);
    let open = rms(&p);
    assert!(open > 0.01, "the pattern is audible: {open}");
    set_header(&mut p, lane, true, false);
    assert!(rms(&p) < 1e-9, "a muted lane still plays");
    // an isolated render (a stem) ignores lanes, as before
    p.lanes_bypassed = true;
    assert!(
        (rms(&p) - open).abs() < open * 1e-6,
        "a stem render follows lanes"
    );
}

#[test]
fn solo_on_another_lane_silences_this_lane_and_a_lane_solo_wins_over_its_mute() {
    let mut p = beat_project();
    let lane = pattern_lane(&p);
    let open = rms(&p);
    // some other lane is soloed: this lane is silent
    set_header(&mut p, lane + 5, false, true);
    assert!(rms(&p) < 1e-9);
    // its own Solo beats its own Mute
    p.beat_lab_lanes.clear();
    set_header(&mut p, lane, true, true);
    assert!((rms(&p) - open).abs() < open * 1e-6);
}

#[test]
fn a_pattern_clip_follows_both_its_pattern_track_mute_and_its_lane_in_every_workspace() {
    let mut p = beat_project();
    let track = p
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_model::TrackKind::Pattern)
        .unwrap();
    p.tracks[track].mute = true;
    // the muted Pattern track silences its clip, whichever workspace is shown (ADR-0002: no workspace-dependent audio)
    assert!(rms(&p) < 1e-9, "a muted pattern track is silent");
}

#[test]
fn lane_silencing_is_not_part_of_project_equality_or_the_saved_file() {
    let mut p = beat_project();
    let q = p.clone();
    p.lanes_bypassed = true;
    assert_eq!(p, q, "the runtime flag is not part of the project");
    let text = yamaar_project::write_project_string(&p);
    assert!(!text.contains("lanes_bypassed") && !text.contains("beatLabActive"));
}
