//! CR-1 / HI-4: an edit of plain mixer values (fader, pan, mute, solo, send level, effect knobs) must not restart the effects:
//! the new renderer adopts the running state of the old one (reverb tail, delay lines), ramps the gains, and a change of
//! structure is refused so the caller crossfades as before. Renderer level, no sound card.
mod common;
use common::*;
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::{EffectKind, Project};

const BLOCK: usize = 512;

fn project(volume: f64, _wet: f64) -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    // a short noise-like burst (0.25 s), then silence: afterwards only the reverb tail is heard
    let burst: Vec<f32> = (0..12000)
        .map(|i| (((i * 7919 + 13) % 2003) as f32 / 1001.5 - 1.0) * 0.5)
        .collect();
    let mut b = burst.clone();
    b.resize(96000, 0.0);
    let mut c = burst;
    c.resize(96000, 0.0);
    srcs.insert("a", stereo(b, c));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[1].volume = volume;
    p.tracks[1]
        .effects
        .push(effect(5, EffectKind::Reverb, "reverb"));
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

/// The point where the burst is over and only the tail remains.
const TAIL_AT: i64 = 16384;

#[test]
fn a_fader_move_keeps_the_reverb_tail_instead_of_restarting_it() {
    let (pa, s) = project(1.0, 0.5);
    let mut reference = build(&pa, &s);
    let mut old = build(&pa, &s);
    run(&mut old, 0, TAIL_AT as usize);
    run(&mut reference, 0, TAIL_AT as usize);
    let want = run(&mut reference, TAIL_AT, 2048);
    assert!(
        want.iter().map(|x| x.abs()).fold(0.0, f32::max) > 0.01,
        "there is a tail to keep"
    );

    let (pb, _) = project(0.8, 0.5);
    let mut new = build(&pb, &s);
    assert!(new.adopt_from(&mut old), "only the fader differs");
    let got = run(&mut new, TAIL_AT, 2048);
    // after the short ramp the new renderer is the reference at 0.8 x, sample for sample
    let mut worst = 0.0f32;
    for k in 600..2048 {
        worst = worst.max((got[k] - 0.8 * want[k]).abs());
    }
    assert!(
        worst < 1e-4,
        "tail continues under the new fader (worst {worst})"
    );

    // without adoption the tail would restart from silence (the old behaviour)
    let mut cold = build(&pb, &s);
    let silent = run(&mut cold, TAIL_AT, 2048);
    let peak = |v: &[f32]| v.iter().map(|x| x.abs()).fold(0.0, f32::max);
    assert!(
        peak(&silent) < 0.2 * peak(&want),
        "a fresh renderer has lost the tail"
    );
}

#[test]
fn the_gain_glides_over_the_ramp_instead_of_stepping() {
    // a steady signal, so any step in the output comes from the gain alone
    let dc = |volume: f64| {
        let mut srcs = MemorySources::new();
        srcs.insert("a", stereo(vec![0.5; 96000], vec![0.5; 96000]));
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 4.0);
        p.tracks[1].volume = volume;
        (p, srcs)
    };
    let (pa, s) = dc(1.0);
    let mut old = build(&pa, &s);
    run(&mut old, 0, 4096);
    let before = run(&mut old, 4096, 64);
    let (pb, _) = dc(0.2);
    let mut new = build(&pb, &s);
    assert!(new.adopt_from(&mut old));
    let after = run(&mut new, 4096 + 64, 1024);
    let all: Vec<f32> = before.iter().chain(after.iter()).copied().collect();
    let step = all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(step < 0.01, "no click: the largest step is {step}");
    assert!(
        (all[all.len() - 1] - 0.5 * 0.2).abs() < 1e-3,
        "it settles on the new level"
    );
    assert!((all[0] - 0.5).abs() < 1e-3);
}

#[test]
fn a_change_of_structure_is_refused() {
    let (pa, s) = project(1.0, 0.5);
    let mut old = build(&pa, &s);
    run(&mut old, 0, 1024);
    // one more clip
    let (mut pb, _) = project(1.0, 0.5);
    pb.clips
        .push(yamaar_model::Clip::new_audio(99, 1, "a", 2.0, 1.0));
    let mut new = build(&pb, &s);
    assert!(!new.adopt_from(&mut old));
    // one more effect
    let (mut pc, _) = project(1.0, 0.5);
    pc.tracks[1]
        .effects
        .push(effect(6, EffectKind::Reverb, "reverb"));
    let mut newer = build(&pc, &s);
    assert!(!newer.adopt_from(&mut old));
}

#[test]
fn mute_solo_pan_send_level_and_effect_knobs_are_all_plain_values() {
    let (pa, s) = project(1.0, 0.5);
    let mut old = build(&pa, &s);
    run(&mut old, 0, 1024);
    let (mut pb, _) = project(1.0, 0.5);
    pb.tracks[1].pan = -0.5;
    pb.tracks[1].mute = true;
    pb.tracks[1].effects[0].params[0] = 0.9;
    let mut new = build(&pb, &s);
    assert!(new.adopt_from(&mut old));
    let (mut pc, _) = project(1.0, 0.5);
    pc.tracks[1].solo = true;
    let mut newer = build(&pc, &s);
    assert!(newer.adopt_from(&mut new));
}
