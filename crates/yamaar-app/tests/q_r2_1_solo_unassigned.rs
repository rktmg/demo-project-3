//! Q-R2-1 (approved): a Studio track Solo mutes Unassigned clips (audio AND pattern); clearing it restores them. Beat Lab lane
//! Solo / Mute stays independent; the two rules combine as "audible only if BOTH allow it". Offline render.
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::lanes;
use yamaar_model::{ClipKind, Project, TrackKind};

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

fn unassigned_pattern_project() -> Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips.retain(|c| c.kind == ClipKind::Pattern);
    for c in &mut p.clips {
        c.track_id = -1; // Unassigned
        c.beat_lab_lane = 2; // and with a lane of its own, as a clip placed in Beat Lab has
    }
    p
}

fn a_studio_track(p: &Project) -> usize {
    p.tracks
        .iter()
        .position(|t| t.kind != TrackKind::Master)
        .expect("a Studio track")
}

#[test]
fn a_studio_track_solo_mutes_an_unassigned_pattern_clip_and_clearing_it_restores_it() {
    let mut p = unassigned_pattern_project();
    let open = rms(&p);
    assert!(open > 0.01, "the Unassigned pattern plays: {open}");
    let i = a_studio_track(&p);
    p.tracks[i].solo = true;
    assert!(
        rms(&p) < 1e-9,
        "a Studio track Solo mutes Unassigned content"
    );
    p.tracks[i].solo = false;
    assert!(
        (rms(&p) - open).abs() < open * 1e-6,
        "clearing the Solo restores it exactly"
    );
}

#[test]
fn studio_solo_and_lane_rules_combine_consistently() {
    let mut p = unassigned_pattern_project();
    let lane = lanes::clip_lane(
        &p,
        p.clips
            .iter()
            .find(|c| c.kind == ClipKind::Pattern)
            .unwrap(),
    );
    let open = rms(&p);
    // lane Solo on the clip's own lane keeps it audible; a Studio Solo still mutes it (both rules must allow it)
    lanes::edit_header(&mut p, lane, |h| h.solo = true);
    assert!((rms(&p) - open).abs() < open * 1e-6);
    let i = a_studio_track(&p);
    p.tracks[i].solo = true;
    assert!(
        rms(&p) < 1e-9,
        "Studio Solo wins over a lane Solo for an Unassigned clip"
    );
    p.tracks[i].solo = false;
    // lane Mute silences it with no Studio Solo; clearing the lane Mute brings it back
    lanes::edit_header(&mut p, lane, |h| {
        h.solo = false;
        h.mute = true;
    });
    assert!(rms(&p) < 1e-9);
    lanes::edit_header(&mut p, lane, |h| h.mute = false);
    assert!((rms(&p) - open).abs() < open * 1e-6);
}
