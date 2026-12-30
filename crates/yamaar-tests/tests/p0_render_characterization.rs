//! P0 characterization tests T8 and T12 (Master Architecture planning package, `P0_CHARACTERIZATION_TESTS.md`), rendered through
//! the real offline renderer (`render_project`, the same engine the live path and the export use). Test-only: nothing in the
//! production code is touched.
//!
//! * T8 pinned the behaviour ADR-0002 changed (a lane Mute reached the render only in Beat Lab); inverted in P1.8 to
//!   `mode_audible_parity`: lane Mute / Solo are project state and the workspace never changes what is heard.
//! * T12 is the render oracle for the later format change: the same sound made by equivalent routings is sample-identical, and a
//!   render is deterministic. It pins relationships, not a stored checksum, so it is portable across platforms.
mod common;
use common::*;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::inserts::{assign_clip_insert, set_insert_settings, InsertSettings};
use yamaar_model::lanes::edit_header;
use yamaar_model::{Clip, Project, Track, TrackKind};

const FRAMES: usize = 24000; // half a second at 48 kHz

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

fn sources() -> MemorySources {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.5, FRAMES, FS);
    let b = sine(660.0, 0.4, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    s.insert("b", stereo(b.clone(), b));
    s
}

fn render(p: &Project) -> (Vec<f32>, Vec<f32>) {
    let r = render_project(p, &sources(), &settings());
    (r.audio.channels[0].clone(), r.audio.channels[1].clone())
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

/// Master, audio track 1 playing "a" and audio track 2 playing "b" from beat 0 (a beat is half a second at 120 bpm).
fn two_clips() -> Project {
    let mut p = base_project();
    p.tracks.push(Track::new(1, "T1", TrackKind::Audio));
    p.tracks.push(Track::new(2, "T2", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips.push(Clip::new_audio(20, 2, "b", 0.0, 1.0));
    p
}

/// T8 (inverted in P1.8, ADR-0002; was `known_workspace_switch_changes_audible_result_with_lane_mute`): a lane's Mute / Solo are
/// project state, so the render is the same whatever workspace is shown - there is no workspace input to the engine any more.
#[test]
fn mode_audible_parity() {
    let mut p = two_clips();
    p.clips.retain(|c| c.id == 10);
    p.clips[0].beat_lab_lane = 1; // the clip sits on Beat Lab lane 1
    let open = render(&p);
    assert!(rms(&open.0) > 0.01, "the clip is audible");
    edit_header(&mut p, 1, |l| l.mute = true); // mute lane 1
    assert!(p.beat_lab_lanes.iter().any(|l| l.lane == 1 && l.mute));
    let muted = render(&p);
    assert!(rms(&muted.0) < 1e-9, "the muted lane is silent");
    assert!(rms(&muted.1) < 1e-9);
    assert!(p.tracks.iter().all(|t| !t.mute), "no track Mute was set");
    // the same project, rendered again, is the same sound: nothing about a workspace is left to change it
    assert_eq!(render(&p), muted);
    // a solo on another lane silences this one as well
    edit_header(&mut p, 1, |l| l.mute = false);
    edit_header(&mut p, 2, |l| l.solo = true);
    assert!(rms(&render(&p).0) < 1e-9);
    // an isolated render (a stem) still ignores lanes
    let mut stem = p.clone();
    stem.lanes_bypassed = true;
    assert_eq!(render(&stem), open);
}

/// T12 (part 1): a render is deterministic.
#[test]
fn current_render_is_deterministic() {
    let mut p = two_clips();
    p.tracks[1].volume = 0.7;
    p.tracks[2].pan = -0.4;
    assert_eq!(render(&p), render(&p));
    assert!(rms(&render(&p).0) > 0.01);
}

/// T12 (part 2): the same sound made through equivalent routings is sample-identical, whichever way it is described.
#[test]
fn current_render_is_identical_for_equivalent_routings() {
    // the reference: clip "a" alone on track 1 with this strip, no Insert involved
    let mut reference = two_clips();
    reference.clips.retain(|c| c.id == 10);
    reference.tracks[1].volume = 0.5;
    reference.tracks[1].pan = 0.5;
    let want = render(&reference);
    assert!(rms(&want.0) > 0.01);

    // (a) the same clip routed to Insert 5, which its own track carries (a project saved before ADR-0020): the strip IS Insert 5
    let mut own = reference.clone();
    own.tracks[1].insert_number = 5;
    assign_clip_insert(&mut own, 10, 5).unwrap();
    assert_eq!(own.tracks[1].insert_number, 5, "track 1 carries Insert 5");
    assert_eq!(render(&own), want, "own-strip Insert 5 == plain track");

    // (b) the clip on a plain track at unity, routed to a stand-alone Insert 5 holding the same fader and pan
    let mut standalone = two_clips();
    standalone.clips.retain(|c| c.id == 10);
    standalone.clips[0].insert_index = 5;
    set_insert_settings(
        &mut standalone,
        5,
        InsertSettings {
            volume: 0.5,
            pan: 0.5,
            mute: false,
            solo: false,
        },
    )
    .unwrap();
    assert_eq!(
        render(&standalone),
        want,
        "stand-alone Insert 5 == plain track with the same settings"
    );

    // (c) a clip routed to an Insert that has no strip and no record plays at the defaults, i.e. as a unity track
    let mut bare = two_clips();
    bare.clips.retain(|c| c.id == 10);
    bare.clips[0].insert_index = 6;
    let mut unity = two_clips();
    unity.clips.retain(|c| c.id == 10);
    assert_eq!(render(&bare), render(&unity));
}
