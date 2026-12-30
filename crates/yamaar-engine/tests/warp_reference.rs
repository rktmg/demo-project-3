//! Tempo sync, warp markers, pitch shift (WSOLA), cubic resampling and tempo detection compared with the output of the
//! ORIGINAL JUCE v12 code (`tests/fixtures/warp/*.f32`, produced at development time; see that directory's README.md). AUTOMATED.
//! The numbers below say how close the
//! Rust port is; they are measured, not assumed.

use std::path::PathBuf;
use yamaar_core::{Obj, Value};
use yamaar_engine::clip_edit::{detect_tempo, ClipEdit};
use yamaar_media::AudioBuffer;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/warp")
}
fn load(name: &str) -> Vec<f32> {
    let b = std::fs::read(dir().join(format!("{name}.f32"))).unwrap();
    b.as_chunks()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}
fn stereo(name: &str) -> AudioBuffer {
    let all = load(name);
    let n = all.len() / 2;
    AudioBuffer {
        sample_rate: 8000,
        channels: vec![all[..n].to_vec(), all[n..].to_vec()],
    }
}
fn num(v: f64) -> Value {
    Value::Num(v)
}
fn marker(s: f64, b: f64) -> Value {
    let mut o = Obj::new();
    o.set("sourceSeconds", num(s));
    o.set("beat", num(b));
    Value::Obj(o)
}
fn seg(a: f64, b: f64) -> Value {
    let mut o = Obj::new();
    o.set("start", num(a));
    o.set("end", num(b));
    Value::Obj(o)
}
fn edit(f: impl FnOnce(&mut Obj)) -> ClipEdit {
    let mut o = Obj::new();
    o.set("segments", Value::Arr(vec![seg(0.0, 1.5)]));
    f(&mut o);
    let mut raw = Obj::new();
    raw.set("audioEdit", Value::Obj(o));
    ClipEdit::from_clip_raw(&raw).unwrap()
}

/// (frames equal, largest absolute difference)
fn compare(name: &str, e: &ClipEdit, bpm: f64) -> (bool, f32) {
    let input = stereo("input");
    let got = e.apply(&input, bpm).expect("renders");
    let want = stereo(name);
    assert_eq!(got.channels.len(), 2, "{name}");
    assert_eq!(
        got.channels[0].len(),
        want.channels[0].len(),
        "{name}: frame count"
    );
    let mut worst = 0.0f32;
    for c in 0..2 {
        for (a, b) in got.channels[c].iter().zip(&want.channels[c]) {
            worst = worst.max((a - b).abs());
        }
    }
    eprintln!("{name}: max abs difference to the JUCE output = {worst:e}");
    (true, worst)
}

const TOL: f32 = 2e-5;

#[test]
fn tempo_sync_slower_source_to_faster_project() {
    let e = edit(|o| {
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(100.0));
    });
    let (_, w) = compare("sync_100_to_120", &e, 120.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn tempo_sync_faster_source_to_slower_project() {
    let e = edit(|o| {
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(140.0));
    });
    let (_, w) = compare("sync_140_to_90", &e, 90.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn pitch_shift_up_keeps_the_length() {
    let e = edit(|o| o.set("pitchSemitones", num(5.0)));
    let (_, w) = compare("pitch_up5", &e, 120.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn pitch_down_with_reverse_gain_and_curved_fades() {
    let e = edit(|o| {
        o.set("pitchSemitones", num(-7.0));
        o.set("reverse", Value::Bool(true));
        o.set("gainDb", num(-6.0));
        o.set("fadeInSeconds", num(0.1));
        o.set("fadeOutSeconds", num(0.2));
        o.set("fadeInCurve", num(0.5));
        o.set("fadeOutCurve", num(-0.4));
    });
    let (_, w) = compare("pitch_dn7_rev_fades", &e, 120.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn warp_markers_move_the_audio_to_their_beats() {
    let e = edit(|o| {
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(120.0));
        o.set(
            "warpMarkers",
            Value::Arr(vec![marker(0.5, 1.5), marker(1.0, 2.2)]),
        );
    });
    let (_, w) = compare("warp_markers", &e, 100.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn pieces_tempo_sync_and_pitch_together() {
    let e = edit(|o| {
        o.set("segments", Value::Arr(vec![seg(0.1, 0.5), seg(0.9, 1.4)]));
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(80.0));
        o.set("pitchSemitones", num(2.5));
    });
    let (_, w) = compare("segments_sync_pitch", &e, 110.0);
    assert!(w < TOL, "max diff {w}");
}

#[test]
fn the_warp_map_matches_the_original_numbers() {
    let e = edit(|o| {
        o.set("tempoSync", Value::Bool(true));
        o.set("sourceBpm", num(120.0));
        o.set(
            "warpMarkers",
            Value::Arr(vec![marker(0.5, 1.5), marker(1.0, 2.2)]),
        );
    });
    let m = e.sanitize_markers();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-11;
    assert!(close(e.beat_at_assembled(&m, 0.25), 0.75));
    assert!(close(e.beat_at_assembled(&m, 0.75), 1.85));
    assert!(close(e.beat_at_assembled(&m, 1.4), 3.0));
    assert!(close(e.assembled_at_beat(&m, 1.0), 0.333333333333));
    assert!(close(e.assembled_at_beat(&m, 3.0), 1.4));
    assert!(close(e.output_length(100.0), 1.92));
}

#[test]
fn cubic_resampling_matches_the_original() {
    let all = load("input");
    let ch0 = &all[..12000];
    for (name, dst) in [("resample_up", 11025.0), ("resample_dn", 6000.0)] {
        let got = yamaar_dsp::resample::resample_cubic(ch0, 8000.0, dst);
        let want = load(name);
        assert_eq!(got.len(), want.len(), "{name}");
        let worst = got
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < TOL, "{name}: max diff {worst}");
    }
}

#[test]
fn tempo_detection_matches_the_original_on_a_click_track() {
    let rate = 8000usize;
    let n = rate * 8;
    let mut c = vec![0.0f32; n];
    let period = 60.0 / 126.0 * 8000.0;
    let mut p = 1234.0f64;
    while p < (n - 400) as f64 {
        for k in 0..300usize {
            c[p as usize + k] += ((k as f64 * 0.9).sin() * (-(k as f64) / 60.0).exp()) as f32;
        }
        p += period;
    }
    let t = detect_tempo(
        &AudioBuffer {
            sample_rate: 8000,
            channels: vec![c],
        },
        60.0,
        200.0,
    );
    assert!(t.ok);
    assert_eq!(t.bpm, 126.06);
    assert!(
        (t.first_beat_seconds - 0.155).abs() < 1e-9,
        "{}",
        t.first_beat_seconds
    );
    assert!(
        (t.confidence - 63.787682798).abs() < 1e-4,
        "{}",
        t.confidence
    );
}
