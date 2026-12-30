//! Compressor sidechain: the key track's signal (after its inserts, before its fader) drives the detector.
mod common;
use common::*;
use yamaar_core::Value;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::EffectKind;

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        ..Default::default()
    }
}

/// Track 1: quiet pad. Track 2: silent for the first half, then a loud tone. A compressor on track 1 may listen to track 2.
fn project(sidechain: Option<(i64, bool)>) -> (yamaar_model::Project, MemorySources) {
    let n = 9600;
    let pad = sine(220.0, 0.2, n, FS);
    let mut key = vec![0.0f32; n];
    for (i, v) in sine(80.0, 0.9, n / 2, FS).into_iter().enumerate() {
        key[n / 2 + i] = v;
    }
    let mut srcs = MemorySources::new();
    srcs.insert("pad", stereo(pad.clone(), pad));
    srcs.insert("key", stereo(key.clone(), key));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "pad", n as f64 / FS as f64 * 2.0);
    add_audio_track(&mut p, 2, "key", n as f64 / FS as f64 * 2.0);
    let mut fx = effect(5, EffectKind::Compressor, "compressor");
    fx.params = vec![0.85, 1.0, 0.0, 0.3, 0.0, 0.0]; // -9 dB threshold: the pad alone stays below it, 20:1, fastest attack
    if let Some((track, enabled)) = sidechain {
        let mut o = yamaar_core::Obj::new();
        o.set("track", Value::Num(track as f64));
        o.set("enabled", Value::Bool(enabled));
        fx.raw.set("sidechain", Value::Obj(o));
    }
    p.tracks[1].effects = vec![fx];
    (p, srcs)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn a_loud_key_track_ducks_the_listening_track() {
    // listen to the pad alone: the pad stays under threshold, so no ducking; the key track is added to the mix as well
    let (p, srcs) = project(None);
    let plain = render_project(&p, &srcs, &settings());
    let (p, srcs) = project(Some((2, true)));
    let keyed = render_project(&p, &srcs, &settings());
    assert!(keyed.warnings.is_empty(), "{:?}", keyed.warnings);
    // mute the key in the mix to hear only the pad
    let (mut p2, srcs2) = project(Some((2, true)));
    p2.tracks[2].mute = true;
    let pad_keyed = render_project(&p2, &srcs2, &settings());
    let (mut p3, srcs3) = project(None);
    p3.tracks[2].mute = true;
    let pad_plain = render_project(&p3, &srcs3, &settings());
    let half = 4800;
    let before_keyed = rms(&pad_keyed.audio.channels[0][1000..half - 200]);
    let before_plain = rms(&pad_plain.audio.channels[0][1000..half - 200]);
    assert!(
        (before_keyed - before_plain).abs() < 0.01 * before_plain.max(1e-6) + 1e-4,
        "no key signal yet: {before_keyed} vs {before_plain}"
    );
    let after_keyed = rms(&pad_keyed.audio.channels[0][half + 1500..]);
    let after_plain = rms(&pad_plain.audio.channels[0][half + 1500..]);
    assert!(
        after_keyed < 0.5 * after_plain,
        "ducked: {after_keyed} vs {after_plain}"
    );
    let _ = plain;
}

#[test]
fn a_disabled_sidechain_detects_its_own_input_and_loops_are_refused() {
    let (mut p, srcs) = project(Some((2, false)));
    p.tracks[2].mute = true;
    let off = render_project(&p, &srcs, &settings());
    let (mut q, srcs_q) = project(None);
    q.tracks[2].mute = true;
    let plain = render_project(&q, &srcs_q, &settings());
    assert_eq!(
        off.audio, plain.audio,
        "a disabled sidechain changes nothing"
    );
    // track 2 listens to track 1 and track 1 listens to track 2: the second edge is ignored with a warning
    let (mut p, srcs) = project(Some((2, true)));
    let mut fx = effect(6, EffectKind::Compressor, "compressor");
    let mut o = yamaar_core::Obj::new();
    o.set("track", Value::Num(1.0));
    o.set("enabled", Value::Bool(true));
    fx.raw.set("sidechain", Value::Obj(o));
    p.tracks[2].effects = vec![fx];
    let r = render_project(&p, &srcs, &settings());
    assert!(
        r.warnings.iter().any(|w| w.contains("loop")),
        "{:?}",
        r.warnings
    );
    assert!(r.audio.channels[0].iter().all(|v| v.is_finite()));
}
