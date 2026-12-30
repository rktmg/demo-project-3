//! CP02: sample-rate conversion in the render path, and clip segments / reverse / gain / fades from `audioEdit`.
mod common;
use common::*;
use yamaar_core::{Obj, Value};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        ..Default::default()
    }
}

fn num(v: f64) -> Value {
    Value::Num(v)
}

fn edit(f: impl Fn(&mut Obj)) -> Value {
    let mut o = Obj::new();
    f(&mut o);
    Value::Obj(o)
}

fn seg(a: f64, b: f64) -> Value {
    let mut o = Obj::new();
    o.set("start", num(a));
    o.set("end", num(b));
    Value::Obj(o)
}

/// Ramp 0..1 over `frames`, so position and gain are visible in the output.
fn ramp(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (i + 1) as f32 / frames as f32)
        .collect()
}

fn project_with(src: Vec<f32>, e: Value) -> (yamaar_model::Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0); // 1 s at 120 bpm
    p.clips[0].raw.set("audioEdit", e);
    (p, srcs)
}

#[test]
fn a_44k_asset_is_converted_to_the_render_rate() {
    let src = sine(1000.0, 0.5, 44100, 44100);
    let mut srcs = MemorySources::new();
    srcs.insert(
        "a",
        AudioBuffer {
            sample_rate: 44100,
            channels: vec![src.clone(), src],
        },
    );
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.audio.frames(), 48000);
    let want = sine(1000.0, 0.5, 48000, FS);
    let worst = (3000..45000)
        .map(|i| (r.audio.channels[0][i] - want[i]).abs())
        .fold(0.0, f32::max);
    assert!(worst < 2e-3, "worst {worst}");
}

#[test]
fn reverse_gain_and_fades_are_applied_in_order() {
    // segment = whole file, reversed, +6.0206 dB (x2), 0.1 s linear fade-in
    let n = 48000;
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.0, 1.0)]));
        o.set("reverse", Value::Bool(true));
        o.set("gainDb", num(20.0 * 2f64.log10()));
        o.set("fadeInSeconds", num(0.1));
    });
    let (p, srcs) = project_with(ramp(n).iter().map(|x| x * 0.25).collect(), e);
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let src: Vec<f32> = ramp(n).iter().map(|x| x * 0.25).collect();
    for i in [4800usize, 10000, 30000, 47999] {
        let want = src[n - 1 - i] * 2.0;
        assert!((r.audio.channels[0][i] - want).abs() < 1e-5, "i={i}");
    }
    // fade-in: frame 2400 is halfway through 4800 frames → x0.5
    let want = src[n - 1 - 2400] * 2.0 * 0.5;
    assert!((r.audio.channels[1][2400] - want).abs() < 1e-5);
    assert_eq!(r.audio.channels[0][0], 0.0);
}

#[test]
fn segments_are_joined_and_fade_out_reaches_silence() {
    let n = 48000;
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.5, 0.75), seg(0.0, 0.25)]));
        o.set("fadeOutSeconds", num(0.05));
    });
    let src = ramp(n);
    let (p, srcs) = project_with(src.clone(), e);
    let r = render_project(&p, &srcs, &settings());
    let out = &r.audio.channels[0];
    assert_eq!(out[0], src[24000]);
    assert_eq!(out[11999], src[35999]);
    assert_eq!(out[12000], src[0]); // second segment starts
                                    // total edited length is 24000 frames; last frame has fade gain 0, 2400 frames before the end gain is 1
    assert_eq!(out[23999], 0.0);
    assert_eq!(out[24000 - 2401], src[24000 - 2401 - 12000]);
    assert!(out[24000..].iter().all(|x| *x == 0.0));
}

#[test]
fn gain_is_clamped_and_empty_edits_are_silent_with_a_warning() {
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.0, 1.0)]));
        o.set("gainDb", num(500.0));
    });
    let (p, srcs) = project_with(vec![0.001; 48000], e);
    let r = render_project(&p, &srcs, &settings());
    assert!((r.audio.channels[0][100] - 0.001 * 10f32.powf(24.0 / 20.0)).abs() < 1e-5);

    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![]));
    });
    let (p, srcs) = project_with(vec![0.5; 48000], e);
    let r = render_project(&p, &srcs, &settings());
    assert!(
        r.warnings.iter().any(|w| w.contains("no playable segment")),
        "{:?}",
        r.warnings
    );
    assert!(r.audio.channels[0].iter().all(|x| *x == 0.0));
}

#[test]
fn only_the_rust_only_stretch_ratio_key_is_still_reported_not_faked() {
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.0, 1.0)]));
        o.set("pitchSemitones", num(3.0));
        o.set("stretchRatio", num(2.0));
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(100.0));
    });
    let (p, srcs) = project_with(vec![0.5; 48000], e);
    let w = render_project(&p, &srcs, &settings()).warnings.join("\n");
    // pitch shift and tempo sync are applied now (tests/warp_reference.rs in yamaar-engine); `stretchRatio` is not a key of
    // the original's project file, so it stays reported
    assert!(w.contains("time stretch"), "{w}");
    assert!(
        !w.contains("pitch shift") && !w.contains("tempo sync"),
        "{w}"
    );
}

#[test]
fn edit_survives_project_save_and_load_unchanged() {
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.0, 0.5)]));
        o.set("gainDb", num(-3.5));
        o.set("futureKey", Value::Bool(true));
    });
    let (p, _) = project_with(vec![0.0; 10], e);
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        back.clips[0].raw.get("audioEdit"),
        p.clips[0].raw.get("audioEdit")
    );
}
