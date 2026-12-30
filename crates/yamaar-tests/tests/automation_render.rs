//! CP03: automation of track volume/pan, send level and effect parameters in the offline render.
mod common;
use common::*;
use yamaar_core::{Obj, Value};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::EffectKind;

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        ..Default::default()
    }
}

fn pt(beat: f64, value: f64, curve: &str) -> Value {
    let mut o = Obj::new();
    o.set("beat", Value::Num(beat));
    o.set("value", Value::Num(value));
    o.set("curve", Value::Str(curve.into()));
    Value::Obj(o)
}

fn pts(v: Vec<Value>) -> Value {
    Value::Arr(v)
}

/// DC source (0.5) on one track, 2 beats = 1 s at 120 bpm.
fn dc_project() -> (yamaar_model::Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 48000], vec![0.5; 48000]));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    (p, srcs)
}

#[test]
fn volume_automation_ramps_linearly() {
    let (mut p, srcs) = dc_project();
    // 0.8 × 1.25 = 1.0 at beat 0; 0.4 × 1.25 = 0.5 at beat 2 (= 48000 frames)
    p.tracks[1].raw.set(
        "automation",
        pts(vec![pt(0.0, 0.8, "linear"), pt(2.0, 0.4, "linear")]),
    );
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    for i in [0usize, 100, 12000, 24000, 47999] {
        let gain = 1.0 - 0.5 * (i as f32 / 48000.0);
        assert!(
            (r.audio.channels[0][i] - 0.5 * gain).abs() < 1e-4,
            "i={i} {}",
            r.audio.channels[0][i]
        );
    }
}

#[test]
fn automation_read_off_ignores_the_lanes() {
    let (mut p, srcs) = dc_project();
    p.tracks[1]
        .raw
        .set("automation", pts(vec![pt(0.0, 0.0, "linear")]));
    p.settings.automation_read = false;
    let r = render_project(&p, &srcs, &settings());
    assert_eq!(r.audio.channels[0][1000], 0.5);
}

#[test]
fn mute_still_wins_over_automated_volume() {
    let (mut p, srcs) = dc_project();
    p.tracks[1]
        .raw
        .set("automation", pts(vec![pt(0.0, 0.8, "linear")]));
    p.tracks[1].mute = true;
    let r = render_project(&p, &srcs, &settings());
    assert!(r.audio.channels[0].iter().all(|x| *x == 0.0));
}

#[test]
fn pan_automation_hold_and_static_volume() {
    let (mut p, srcs) = dc_project();
    p.tracks[1].volume = 0.5;
    // hold hard-left (0.0 → -1) until beat 1, then hard-right (1.0 → +1)
    p.tracks[1].raw.set(
        "panAutomation",
        pts(vec![pt(0.0, 0.0, "hold"), pt(1.0, 1.0, "linear")]),
    );
    let r = render_project(&p, &srcs, &settings());
    // first half: pan -1 → right channel is cos(pi/2)≈0, left untouched; static volume 0.5 applies
    assert!((r.audio.channels[0][10000] - 0.25).abs() < 1e-5);
    assert!(r.audio.channels[1][10000].abs() < 1e-5);
    // after beat 1 (frame 24000) the value stays +1: left silent, right 0.25
    assert!(r.audio.channels[0][40000].abs() < 1e-5);
    assert!((r.audio.channels[1][40000] - 0.25).abs() < 1e-5);
}

#[test]
fn send_level_automation_drives_the_return() {
    let (mut p, srcs) = dc_project();
    p.tracks.push(yamaar_model::Track::new(
        50,
        "Ret",
        yamaar_model::TrackKind::Return,
    ));
    let mut s = send(7, 50, 1.0, false);
    // 0 → 0.8 (×1.25 = 1.0) over beat 0..2 ; track fader muted from the master? no: track stays audible
    s.raw.set(
        "automation",
        pts(vec![pt(0.0, 0.0, "linear"), pt(2.0, 0.8, "linear")]),
    );
    p.tracks[1].sends.push(s);
    let r = render_project(&p, &srcs, &settings());
    // master = track (0.5) + return (track post-fader 0.5 × send gain) → 0.5 + 0.5 × g
    for i in [0usize, 12000, 24000, 47999] {
        let g = i as f32 / 48000.0;
        assert!(
            (r.audio.channels[0][i] - (0.5 + 0.5 * g)).abs() < 1e-3,
            "i={i}"
        );
    }
}

#[test]
fn effect_parameter_automation_matches_the_static_parameter() {
    const WET: usize = 2; // delay wet level (yamaar_dsp::params::DELAY_WET)
    let mut srcs = MemorySources::new();
    let tone = sine(1000.0, 0.5, 48000, FS);
    srcs.insert("a", stereo(tone.clone(), tone));
    let build = |static_wet: f64, lane: Option<f64>| {
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 2.0);
        let mut fx = effect(5, EffectKind::Delay, "delay");
        fx.params[WET] = static_wet;
        if let Some(v) = lane {
            let mut l = Obj::new();
            l.set("param", Value::Num(WET as f64));
            l.set("points", pts(vec![pt(0.0, v, "linear")]));
            fx.raw.set("automation", Value::Arr(vec![Value::Obj(l)]));
        }
        p.tracks[1].effects.push(fx);
        render_project(&p, &srcs, &settings()).audio
    };
    let half = build(0.5, None);
    let zero = build(0.0, None);
    assert_ne!(
        half.channels[0], zero.channels[0],
        "wet must matter for this test to mean anything"
    );
    // a constant lane overrides the (different) static value
    assert_eq!(build(0.0, Some(0.5)), half);
    assert_eq!(build(0.5, Some(0.0)), zero);
    // a moving lane differs from both and is deterministic
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    let mut fx = effect(5, EffectKind::Delay, "delay");
    let mut l = Obj::new();
    l.set("param", Value::Num(WET as f64));
    l.set(
        "points",
        pts(vec![pt(0.0, 0.0, "linear"), pt(2.0, 1.0, "linear")]),
    );
    fx.raw.set("automation", Value::Arr(vec![Value::Obj(l)]));
    p.tracks[1].effects.push(fx);
    let moving = render_project(&p, &srcs, &settings()).audio;
    assert_ne!(moving, half);
    assert_ne!(moving, zero);
    assert_eq!(moving, render_project(&p, &srcs, &settings()).audio);
}

#[test]
fn automation_survives_project_round_trip() {
    let (mut p, _) = dc_project();
    p.tracks[1]
        .raw
        .set("automation", pts(vec![pt(0.0, 0.8, "smooth")]));
    let back = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert_eq!(
        back.tracks[1].raw.get("automation"),
        p.tracks[1].raw.get("automation")
    );
}

/// E7: the offline render is NOT smoothed. A hold step changes the gain within one automation grid (32 frames), exactly;
/// a 5 ms smoother (240 frames at 48 kHz) would still be far from the target there.
#[test]
fn offline_hold_step_is_exact_and_not_smoothed() {
    let (mut p, srcs) = dc_project();
    // 0.4 × 1.25 = 0.5 gain until beat 1 (frame 24000), then 0.8 × 1.25 = 1.0
    p.tracks[1].raw.set(
        "automation",
        pts(vec![pt(0.0, 0.4, "hold"), pt(1.0, 0.8, "hold")]),
    );
    let r = render_project(&p, &srcs, &settings());
    let c = &r.audio.channels[0];
    assert!(
        (c[23000] - 0.25).abs() < 1e-5,
        "before the step: {}",
        c[23000]
    );
    assert!(
        (c[24000 + 32] - 0.5).abs() < 1e-5,
        "32 frames after the step it must be at the target: {}",
        c[24056]
    );
    assert!((c[30000] - 0.5).abs() < 1e-5);
    // and the transition itself stays inside one grid
    let first_target = (23990..24100).find(|i| (c[*i] - 0.5).abs() < 1e-5).unwrap();
    assert!(first_target <= 24000 + 32, "settled at {first_target}");
}
