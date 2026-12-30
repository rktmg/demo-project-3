//! P2 parameter lane: a value-only edit (fader, pan, send level, effect knob) is written into the running renderer with
//! `apply_mix` instead of building a new one. Gains ramp, effect parameters glide, the effects keep running, and values
//! made for another structure (or another mute / solo) are refused. Renderer level, no sound card.
mod common;
use common::*;
use yamaar_engine::{lane_fingerprint, MemorySources, MixValues, RenderSettings, Renderer};
use yamaar_model::{EffectKind, Project};

const BLOCK: usize = 512;

fn dc_project(volume: f64) -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 96000], vec![0.5; 96000]));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[1].volume = volume;
    (p, srcs)
}

fn build(p: &Project, s: &MemorySources) -> Renderer<'static> {
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    Renderer::new_shared(p, s, &rs)
}

fn run(r: &mut Renderer<'static>, from: i64, frames: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let mut pos = from;
    while out.len() < frames {
        let n = BLOCK.min(frames - out.len());
        let (mut l, mut rr) = (vec![0.0f32; n], vec![0.0f32; n]);
        r.render_live(pos, n, &[], true, &mut l, &mut rr);
        out.extend(l);
        pos += n as i64;
    }
    out
}

#[test]
fn a_fader_move_reaches_the_running_renderer_without_a_rebuild_and_ramps() {
    let (pa, s) = dc_project(1.0);
    let mut r = build(&pa, &s);
    run(&mut r, 0, 4096);
    let before = run(&mut r, 4096, 64);
    let (pb, _) = dc_project(0.2);
    assert!(r.apply_mix(&MixValues::of(&pb)), "only the fader differs");
    let after = run(&mut r, 4096 + 64, 2048);
    let all: Vec<f32> = before.iter().chain(after.iter()).copied().collect();
    let step = all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(step < 0.01, "no click: the largest step is {step}");
    // a renderer built from the new project plays the same once the ramp is over
    let mut fresh = build(&pb, &s);
    let want = run(&mut fresh, 4096 + 64, 2048);
    for k in 1024..2048 {
        assert!(
            (after[k] - want[k]).abs() < 1e-5,
            "frame {k}: {} vs {}",
            after[k],
            want[k]
        );
    }
}

#[test]
fn mute_solo_and_structure_are_not_lane_values() {
    let (pa, s) = dc_project(1.0);
    let mut r = build(&pa, &s);
    // the same project: accepted, nothing changes
    assert!(r.apply_mix(&MixValues::of(&pa)));
    let mut muted = pa.clone();
    muted.tracks[1].mute = true;
    assert_ne!(lane_fingerprint(&muted), lane_fingerprint(&pa));
    assert!(!r.apply_mix(&MixValues::of(&muted)), "mute is rebuilt");
    let mut soloed = pa.clone();
    soloed.tracks[1].solo = true;
    assert!(!r.apply_mix(&MixValues::of(&soloed)), "solo is rebuilt");
    let mut moved = pa.clone();
    moved.clips[0].start += 1.0;
    assert!(
        !r.apply_mix(&MixValues::of(&moved)),
        "a moved clip is structure"
    );
    // pan, send level and effect knobs are lane values
    let mut panned = pa.clone();
    panned.tracks[1].pan = -0.5;
    assert_eq!(lane_fingerprint(&panned), lane_fingerprint(&pa));
}

#[test]
fn an_effect_knob_glides_and_the_reverb_keeps_its_tail() {
    let mut srcs = MemorySources::new();
    let burst: Vec<f32> = (0..12000)
        .map(|i| (((i * 7919 + 13) % 2003) as f32 / 1001.5 - 1.0) * 0.5)
        .collect();
    let mut b = burst.clone();
    b.resize(96000, 0.0);
    srcs.insert("a", stereo(b.clone(), b));
    let mut pa = base_project();
    add_audio_track(&mut pa, 1, "a", 4.0);
    pa.tracks[1]
        .effects
        .push(effect(5, EffectKind::Reverb, "reverb"));
    let mut r = build(&pa, &srcs);
    let mut reference = build(&pa, &srcs);
    run(&mut r, 0, 16384);
    run(&mut reference, 0, 16384);
    let keep = run(&mut reference, 16384, 512);
    // the wet level (index 2) goes to 0: the tail fades over the glide instead of vanishing in one block
    let mut pb = pa.clone();
    pb.tracks[1].effects[0].params = vec![0.5, 0.5, 0.0, 1.0, 1.0];
    assert!(r.apply_mix(&MixValues::of(&pb)));
    let got = run(&mut r, 16384, 512 * 40);
    let peak = |v: &[f32]| v.iter().map(|x| x.abs()).fold(0.0, f32::max);
    assert!(peak(&keep) > 0.01, "there is a tail");
    // first 256 frames: still close to the old sound (glide just started)
    assert!(
        peak(&got[..256]) > 0.3 * peak(&keep[..256]),
        "no jump to silence"
    );
    // after 30 blocks (0.32 s, about 16 glide times) the wet signal is gone
    assert!(
        peak(&got[512 * 30..]) < 0.02 * peak(&keep),
        "the knob arrived"
    );
}
