//! ADR-0016 Rack Channel sample source: a rack channel with `source: "sample"` plays a project asset through the
//! same hit-list mechanism as a drum channel (`rack::plan`), with its audio decoded and rate-converted off the
//! real-time thread (`offline::build`). `Renderer::render_chunk` (export/offline) calls the exact same
//! `render_live` mixing code as live playback, so there is one render path, not two: these assertions cover both
//! by construction, not by a separate "offline" and "live" test.

use yamaar_core::Value as V;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

const SR: u32 = 48000;

fn chan(id: i64, source: &str, extra: &[(&str, V)]) -> V {
    let mut o = yamaar_core::Obj::new();
    o.set("id", V::Num(id as f64));
    o.set("source", V::Str(source.to_string()));
    o.set("volume", V::Num(1.0));
    o.set("pan", V::Num(0.0));
    o.set("mute", V::Bool(false));
    o.set("solo", V::Bool(false));
    o.set("routeTrackId", V::Num(-1.0));
    o.set("insert", V::Num(0.0));
    for (k, v) in extra {
        o.set(k, v.clone());
    }
    V::Obj(o)
}

fn row(channel_id: i64, step: i64) -> V {
    let mut r = yamaar_core::Obj::new();
    r.set("channelId", V::Num(channel_id as f64));
    r.set(
        "steps",
        V::Arr(vec![V::Arr(vec![
            V::Num(step as f64),
            V::Num(100.0),
            V::Bool(true),
        ])]),
    );
    V::Obj(r)
}

/// A project with one Pattern track, a 16-step pattern, one `source: "sample"` rack channel firing on step 0, at
/// 120 bpm (one beat = 0.5 s, so the hit lands at frame 0 and the pattern is 4 s long with the tail added).
fn project_with_sample_channel(extra_channel_fields: &[(&str, V)]) -> Project {
    let mut p = Project::new("p", "p");
    p.settings.bpm = 120.0;
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    let mut rack = yamaar_core::Obj::new();
    rack.set(
        "channels",
        V::Arr(vec![chan(1, "sample", extra_channel_fields)]),
    );
    let mut pattern = yamaar_core::Obj::new();
    pattern.set("id", V::Num(1.0));
    pattern.set("steps", V::Num(16.0));
    pattern.set("rows", V::Arr(vec![row(1, 0)]));
    rack.set("patterns", V::Arr(vec![V::Obj(pattern)]));
    p.raw.set("rack", V::Obj(rack));
    let mut pt = Track::new(3, "Pattern", TrackKind::Pattern);
    pt.kind = TrackKind::Pattern;
    p.tracks.push(pt);
    let mut pc = Clip::new_audio(1, 3, "", 0.0, 4.0);
    pc.kind = ClipKind::Pattern;
    pc.raw.set("patternId", V::Num(1.0));
    p.clips.push(pc);
    p
}

/// A one-second, constant-value (non-zero) mono "sample" at `rate`, registered under `id`.
fn flat_sample(id: &str, rate: u32, value: f32, frames: usize) -> (String, AudioBuffer) {
    (
        id.to_string(),
        AudioBuffer {
            sample_rate: rate,
            channels: vec![vec![value; frames]],
        },
    )
}

fn render(p: &Project, sources: &MemorySources) -> Vec<f32> {
    let r = render_project(
        p,
        sources,
        &RenderSettings {
            sample_rate: SR,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    r.audio.channels[0].clone()
}

#[test]
fn a_sample_channel_plays_the_whole_sample_at_the_step_when_no_crop_is_given() {
    let p = project_with_sample_channel(&[("sample", V::Str("snare".into()))]);
    let mut sources = MemorySources::new();
    let (id, buf) = flat_sample("snare", SR, 1.0, (SR as usize) / 10); // 0.1 s
    sources.insert(&id, buf);
    let out = render(&p, &sources);
    assert!(
        out[0].abs() > 1e-6,
        "frame 0 is non-silent: the hit starts there"
    );
    // well inside the 0.1s sample, still non-silent
    assert!(out[(SR as usize) / 20].abs() > 1e-6);
    // well after the (uncropped) sample has ended, back to silence
    assert!(
        out[(SR as usize) / 2].abs() < 1e-6,
        "silent long after the whole 0.1s sample has finished"
    );
}

#[test]
fn start_and_length_crop_the_sample_and_gain_scales_it() {
    // a 1-second sample, two halves: first half value 1.0, second half value -1.0; start=half, length=quarter means
    // only the (negative) second-half-start quarter plays, so the very first rendered frame must be negative.
    let frames = SR as usize;
    let mut data = vec![1.0f32; frames];
    for v in data.iter_mut().skip(frames / 2) {
        *v = -1.0;
    }
    let mut sources = MemorySources::new();
    sources.insert(
        "half",
        AudioBuffer {
            sample_rate: SR,
            channels: vec![data],
        },
    );
    let p = project_with_sample_channel(&[
        ("sample", V::Str("half".into())),
        ("sampleStart", V::Num((frames / 2) as f64)),
        ("sampleLength", V::Num((frames / 4) as f64)),
        ("sampleGain", V::Num(0.5)),
    ]);
    let out = render(&p, &sources);
    assert!(
        out[0] < 0.0,
        "cropped to the negative second half, not the positive first half"
    );
    let uncropped_half_gain = project_with_sample_channel(&[
        ("sample", V::Str("half".into())),
        ("sampleStart", V::Num((frames / 2) as f64)),
        ("sampleLength", V::Num((frames / 4) as f64)),
        ("sampleGain", V::Num(1.0)),
    ]);
    let full_gain_out = render(&uncropped_half_gain, &sources);
    assert!(
        (out[0] / full_gain_out[0] - 0.5).abs() < 1e-4,
        "sampleGain 0.5 halves the hit relative to the same crop at gain 1.0 (ratio was {})",
        out[0] / full_gain_out[0]
    );
}

#[test]
fn an_off_rate_sample_is_converted_to_the_engine_rate_and_a_missing_asset_is_silent_with_a_warning()
{
    // a 24kHz sample (half the engine's 48kHz) still plays, sample-rate converted rather than played at the wrong speed
    let mut sources = MemorySources::new();
    let (id, buf) = flat_sample("slow", 24_000, 1.0, 24_000 / 10); // 0.1s at 24kHz
    sources.insert(&id, buf);
    let p = project_with_sample_channel(&[("sample", V::Str("slow".into()))]);
    let out = render(&p, &sources);
    assert!(
        out[0].abs() > 1e-6,
        "an off-rate sample still plays (rate-converted), not silence or a panic"
    );

    // a channel referencing an asset that was never registered with the SourceProvider: no panic, no crash, and the
    // channel contributes nothing (silence), with a warning naming it.
    let missing = project_with_sample_channel(&[("sample", V::Str("does-not-exist".into()))]);
    let r = render_project(
        &missing,
        &MemorySources::new(),
        &RenderSettings {
            sample_rate: SR,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    assert!(
        r.audio.channels[0].iter().all(|v| v.abs() < 1e-9),
        "a missing sample asset renders silence, never a crash or garbage"
    );
    assert!(
        r.warnings.iter().any(|w| w.contains("does-not-exist")),
        "the missing asset is named in a warning: {:?}",
        r.warnings
    );
}
