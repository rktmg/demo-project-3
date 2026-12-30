//! Mixer, routing and offline-render tests on synthetic projects.
mod common;
use common::*;
use yamaar_dsp::{Effect as _, ProcessContext};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{EffectKind, Track, TrackKind};

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        ..Default::default()
    }
}

fn one_track(frames: usize) -> (yamaar_model::Project, MemorySources, Vec<f32>) {
    let src = sine(440.0, 0.5, frames, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", frames as f64 / FS as f64 * 2.0);
    (p, srcs, src)
}

#[test]
fn unity_path_is_bit_exact() {
    let (p, srcs, src) = one_track(4800);
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.audio.frames(), 4800);
    assert_eq!(r.audio.channels[0], src);
    assert_eq!(r.audio.channels[1], src);
}

#[test]
fn fader_and_pan_follow_the_law() {
    let (mut p, srcs, src) = one_track(4800);
    p.tracks[1].volume = 0.5;
    p.tracks[1].pan = 0.5;
    let r = render_project(&p, &srcs, &settings());
    let far = (0.5f32 * std::f32::consts::FRAC_PI_2).cos() * 0.5;
    for i in (0..4800).step_by(97) {
        assert!((r.audio.channels[0][i] - src[i] * far).abs() < 1e-7);
        assert!((r.audio.channels[1][i] - src[i] * 0.5).abs() < 1e-7);
    }
}

#[test]
fn master_volume_pan_and_mute_apply_to_the_sum() {
    let (mut p, srcs, src) = one_track(2400);
    p.tracks[0].volume = 0.25;
    let r = render_project(&p, &srcs, &settings());
    assert!(
        max_abs_diff(
            &r.audio.channels[0],
            &src.iter().map(|x| x * 0.25).collect::<Vec<_>>()
        ) < 1e-7
    );
    p.tracks[0].mute = true;
    assert!(render_project(&p, &srcs, &settings()).audio.channels[0]
        .iter()
        .all(|x| *x == 0.0));
}

#[test]
fn mute_solo_rules_reach_the_audio() {
    let a = sine(300.0, 0.4, 2400, FS);
    let b = sine(900.0, 0.3, 2400, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(a.clone(), a.clone()));
    srcs.insert("b", stereo(b.clone(), b.clone()));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 0.1);
    add_audio_track(&mut p, 2, "b", 0.1);
    let mix: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
    assert!(
        max_abs_diff(
            &render_project(&p, &srcs, &settings()).audio.channels[0],
            &mix
        ) < 1e-7
    );
    p.tracks[1].mute = true; // track 1 muted → only b
    assert!(
        max_abs_diff(
            &render_project(&p, &srcs, &settings()).audio.channels[0],
            &b
        ) < 1e-7
    );
    p.tracks[2].solo = true; // b soloed, a muted anyway
    p.tracks[1].mute = false; // a unmuted but not soloed → silent
    assert!(
        max_abs_diff(
            &render_project(&p, &srcs, &settings()).audio.channels[0],
            &b
        ) < 1e-7
    );
    p.tracks[1].mute = true;
    p.tracks[1].solo = true; // solo wins over mute → both soloed
    assert!(
        max_abs_diff(
            &render_project(&p, &srcs, &settings()).audio.channels[0],
            &mix
        ) < 1e-7
    );
}

#[test]
fn stems_sum_to_the_mix_when_processing_is_linear() {
    let n = 9600;
    let mut srcs = MemorySources::new();
    let mut p = base_project();
    for (i, f) in [220.0, 330.0, 550.0].iter().enumerate() {
        let s = sine(*f, 0.2, n, FS);
        srcs.insert(
            &format!("s{i}"),
            stereo(s.clone(), s.iter().map(|x| x * 0.7).collect()),
        );
        add_audio_track(
            &mut p,
            i as i64 + 1,
            &format!("s{i}"),
            2.0 * n as f64 / FS as f64,
        );
        p.tracks.last_mut().unwrap().pan = [-0.6, 0.0, 0.8][i];
        p.tracks.last_mut().unwrap().volume = [0.9, 0.6, 1.0][i];
    }
    p.tracks[0].volume = 0.8;
    let mix = render_project(&p, &srcs, &settings());
    let mut sum = vec![vec![0.0f32; n]; 2];
    for solo in 1..=3 {
        let mut q = p.clone();
        q.tracks.iter_mut().find(|t| t.id == solo).unwrap().solo = true;
        let stem = render_project(&q, &srcs, &settings());
        for c in 0..2 {
            for i in 0..n {
                sum[c][i] += stem.audio.channels[c][i];
            }
        }
    }
    for c in 0..2 {
        assert!(
            max_abs_diff(&sum[c], &mix.audio.channels[c]) < 1e-6,
            "channel {c}"
        );
    }
}

#[test]
fn track_insert_chain_equals_running_the_dsp_by_hand() {
    let n = 9600;
    let src = sine(1000.0, 0.5, n, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0 * n as f64 / FS as f64);
    let eq = eq_effect(1, |v| {
        v[3] = yamaar_core::units::log_unmap(1000.0, 20.0, 20000.0);
        v[4] = yamaar_core::units::lin_unmap(9.0, -18.0, 18.0);
    });
    let comp = effect(2, EffectKind::Compressor, "compressor");
    p.tracks[1].effects = vec![eq.clone(), comp.clone()];
    let r = render_project(&p, &srcs, &settings());
    // by hand
    let (mut l, mut rr) = (src.clone(), src.clone());
    let mut e = yamaar_dsp::ParametricEq::new();
    e.prepare(FS as f64);
    let ep: Vec<f32> = eq.params.iter().map(|x| *x as f32).collect();
    let mut c = yamaar_dsp::Compressor::new();
    c.prepare(FS as f64);
    let cp: Vec<f32> = comp.params.iter().map(|x| *x as f32).collect();
    let ctx = ProcessContext { bpm: 120.0 };
    // the renderer works in 1024-frame chunks; the eq refresh grid (16) divides 1024, so chunked == whole
    for (cl, cr) in l.chunks_mut(1024).zip(rr.chunks_mut(1024)) {
        e.process(cl, cr, &ep, &ctx, None);
        c.process(cl, cr, &cp, &ctx, None);
    }
    assert_eq!(r.audio.channels[0], l);
    assert_eq!(r.audio.channels[1], rr);
    assert_ne!(l, src, "the chain really changed the signal");
}

#[test]
fn bypassed_and_disabled_effects_are_skipped() {
    let (mut p, srcs, src) = one_track(4800);
    let mut e = effect(1, EffectKind::Reverb, "reverb");
    e.bypassed = true;
    let mut d = effect(2, EffectKind::Delay, "delay");
    d.enabled = false;
    p.tracks[1].effects = vec![e, d];
    assert_eq!(
        render_project(&p, &srcs, &settings()).audio.channels[0],
        src
    );
}

#[test]
fn folder_bus_sums_children_then_applies_its_own_fader() {
    let a = sine(300.0, 0.4, 2400, FS);
    let b = sine(500.0, 0.3, 2400, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(a.clone(), a.clone()));
    srcs.insert("b", stereo(b.clone(), b.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(50, "Bus", TrackKind::Folder));
    add_audio_track(&mut p, 1, "a", 0.1);
    add_audio_track(&mut p, 2, "b", 0.1);
    p.tracks[2].parent_id = 50;
    p.tracks[3].parent_id = 50;
    p.tracks[1].volume = 0.5; // the folder
    let r = render_project(&p, &srcs, &settings());
    let want: Vec<f32> = a.iter().zip(&b).map(|(x, y)| (x + y) * 0.5).collect();
    assert!(max_abs_diff(&r.audio.channels[0], &want) < 1e-7);
    // muting the folder silences the group
    p.tracks[1].mute = true;
    assert!(render_project(&p, &srcs, &settings()).audio.channels[0]
        .iter()
        .all(|x| *x == 0.0));
}

#[test]
fn nested_folders_route_deepest_first() {
    let a = sine(300.0, 0.4, 2400, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(a.clone(), a.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(50, "Outer", TrackKind::Folder));
    let mut inner = Track::new(51, "Inner", TrackKind::Folder);
    inner.parent_id = 50;
    inner.volume = 0.5;
    p.tracks.push(inner);
    add_audio_track(&mut p, 1, "a", 0.1);
    p.tracks[3].parent_id = 51;
    p.tracks[1].volume = 0.5; // outer
    let r = render_project(&p, &srcs, &settings());
    assert!(
        max_abs_diff(
            &r.audio.channels[0],
            &a.iter().map(|x| x * 0.25).collect::<Vec<_>>()
        ) < 1e-7
    );
}

fn send_project(
    pre: bool,
    fader: f64,
    level: f64,
) -> (yamaar_model::Project, MemorySources, Vec<f32>) {
    let n = 4800;
    let src = sine(440.0, 0.5, n, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    add_audio_track(&mut p, 1, "a", 2.0 * n as f64 / FS as f64);
    p.tracks[2].volume = fader;
    p.tracks[2].sends.push(send(1, 60, level, pre));
    (p, srcs, src)
}

#[test]
fn send_to_empty_return_is_added_at_the_send_level() {
    // return has no effects → output = dry + send, post-fader follows the fader, pre-fader does not
    let (p, srcs, src) = send_project(false, 0.5, 0.4);
    let r = render_project(&p, &srcs, &settings());
    for i in (0..4800).step_by(53) {
        assert!(
            (r.audio.channels[0][i] - src[i] * (0.5 + 0.5 * 0.4)).abs() < 1e-7,
            "post-fader {i}"
        );
    }
    let (p, srcs, src) = send_project(true, 0.5, 0.4);
    let r = render_project(&p, &srcs, &settings());
    for i in (0..4800).step_by(53) {
        assert!(
            (r.audio.channels[0][i] - src[i] * (0.5 + 0.4)).abs() < 1e-7,
            "pre-fader {i}"
        );
    }
}

#[test]
fn muted_track_silences_its_sends_and_disabled_send_is_silent() {
    let (mut p, srcs, _) = send_project(false, 1.0, 1.0);
    p.tracks[2].mute = true;
    assert!(render_project(&p, &srcs, &settings()).audio.channels[0]
        .iter()
        .all(|x| *x == 0.0));
    let (mut p, srcs, src) = send_project(false, 1.0, 1.0);
    p.tracks[2].sends[0].enabled = false;
    assert_eq!(
        render_project(&p, &srcs, &settings()).audio.channels[0],
        src
    );
}

#[test]
fn return_with_delay_produces_a_wet_only_echo_and_its_tail() {
    let n = 2400;
    let mut imp = vec![0.0f32; n];
    imp[0] = 1.0;
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(imp.clone(), imp));
    let mut p = base_project();
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    let mut d = effect(1, EffectKind::Delay, "delay");
    // free-running 10 ms, no feedback, wet 1, dry 0 on the return
    d.params[yamaar_dsp::params::DELAY_SYNC] = 0.0;
    d.params[yamaar_dsp::params::DELAY_TIME] = yamaar_core::units::log_unmap(10.0, 1.0, 2000.0);
    d.params[yamaar_dsp::params::DELAY_FEEDBACK] = 0.0;
    d.params[yamaar_dsp::params::DELAY_WET] = 1.0;
    d.params[yamaar_dsp::params::DELAY_DRY] = 0.0;
    p.tracks[1].effects.push(d);
    add_audio_track(&mut p, 1, "a", 0.01);
    p.tracks[2].volume = 0.0; // dry silent: only the send is heard
    p.tracks[2].sends.push(send(1, 60, 1.0, true));
    let mut s = settings();
    s.tail_seconds = 0.2;
    let r = render_project(&p, &srcs, &s);
    assert_eq!(
        r.audio.frames(),
        240 + 9600,
        "render ends at the clip end (0.01 beat = 240 frames) plus the 0.2 s tail"
    );
    // the echo of the impulse sits 10 ms (480 frames) after it, wet-only (the track itself is faded to silence)
    let echo = r.audio.channels[0]
        .iter()
        .position(|x| x.abs() > 0.5)
        .expect("echo present");
    assert_eq!(echo, 480);
    assert!(r.audio.channels[0][..480].iter().all(|x| *x == 0.0));
}

#[test]
fn rendering_is_deterministic_and_chunk_boundaries_are_invisible() {
    let n = 5000;
    let s1 = sine(200.0, 0.3, n, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(s1.clone(), s1));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0 * n as f64 / FS as f64);
    p.tracks[1].effects = vec![
        effect(1, EffectKind::Reverb, "reverb"),
        effect(2, EffectKind::Delay, "delay"),
    ];
    let mut s = settings();
    s.tail_seconds = 1.0;
    let a = render_project(&p, &srcs, &s);
    let b = render_project(&p, &srcs, &s);
    assert_eq!(a.audio, b.audio, "same input, same output, bit for bit");
    assert!(a.audio.channels[0].iter().all(|x| x.is_finite()));
    assert!(
        a.audio.channels[0][n..].iter().any(|x| x.abs() > 1e-6),
        "tail is rendered"
    );
}

#[test]
fn unsupported_things_are_reported_not_faked() {
    let (mut p, srcs, _) = one_track(1000);
    p.tracks[1].effects.push(yamaar_model::Effect::new(
        9,
        EffectKind::Plugin,
        vec![0.5; 16],
    ));
    p.clips[0].stretched = true;
    p.clips
        .push(yamaar_model::Clip::new_audio(99, 1, "missing", 0.0, 1.0));
    let r = render_project(&p, &srcs, &settings());
    let w = r.warnings.join("\n");
    assert!(w.contains("not implemented in this build"), "{w}");
    assert!(w.contains("`stretched` flag"), "{w}");
    assert!(w.contains("'missing' is not available"), "{w}");
    let mut other = MemorySources::new();
    other.insert(
        "a",
        yamaar_media::AudioBuffer {
            sample_rate: 44100,
            channels: vec![vec![0.1; 1000]; 2],
        },
    );
    let r = render_project(&p, &other, &settings());
    assert!(
        !r.warnings
            .iter()
            .any(|w| w.contains("resampling is not implemented") || w.contains("clip skipped")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn the_legacy_reversed_flag_plays_the_file_backwards() {
    let n = 48000;
    let ramp: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(ramp.clone(), ramp.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(1, "T", TrackKind::Audio));
    // a clip as long as the file (1 s = 2 beats at 120 BPM)
    p.clips
        .push(yamaar_model::Clip::new_audio(1, 1, "a", 0.0, 2.0));
    let normal = render_project(&p, &srcs, &settings());
    p.clips[0].reversed = true;
    let rev = render_project(&p, &srcs, &settings());
    assert!(
        !rev.warnings.iter().any(|w| w.contains("reversed")),
        "{:?}",
        rev.warnings
    );
    let (a, b) = (&normal.audio.channels[0], &rev.audio.channels[0]);
    assert!(a[100].abs() > 1e-6 || a[n - 100] > 1e-6);
    for i in (0..n).step_by(251) {
        assert!(
            (b[i] - a[n - 1 - i]).abs() < 1e-6,
            "frame {i}: {} vs {}",
            b[i],
            a[n - 1 - i]
        );
    }
}

#[test]
fn clip_offset_start_and_length_are_honoured() {
    let n = 48000;
    let ramp: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(ramp.clone(), ramp.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(1, "T", TrackKind::Audio));
    // clip starts at beat 1 (0.5 s), is 0.5 beat (0.25 s) long, source offset 0.1 s
    let mut c = yamaar_model::Clip::new_audio(1, 1, "a", 1.0, 0.5);
    c.source_offset_seconds = 0.1;
    p.clips.push(c);
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            end_beat: Some(2.0),
            ..settings()
        },
    );
    assert_eq!(r.audio.frames(), 48000);
    assert!(r.audio.channels[0][..24000].iter().all(|x| *x == 0.0));
    assert_eq!(r.audio.channels[0][24000], ramp[4800]);
    assert_eq!(r.audio.channels[0][24000 + 11999], ramp[4800 + 11999]);
    assert!(r.audio.channels[0][36000..].iter().all(|x| *x == 0.0));
}

#[test]
fn mono_source_feeds_both_channels() {
    let s = sine(440.0, 0.5, 1000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert(
        "a",
        yamaar_media::AudioBuffer {
            sample_rate: FS,
            channels: vec![s.clone()],
        },
    );
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1000.0 / FS as f64 * 2.0);
    let r = render_project(&p, &srcs, &settings());
    assert_eq!(r.audio.channels[0], s);
    assert_eq!(r.audio.channels[1], s);
}

#[test]
fn over_full_scale_is_counted_not_clipped() {
    let s = vec![0.9f32; 1000];
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(s.clone(), s.clone()));
    srcs.insert("b", stereo(s.clone(), s));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1000.0 / FS as f64 * 2.0);
    add_audio_track(&mut p, 2, "b", 1000.0 / FS as f64 * 2.0);
    let r = render_project(&p, &srcs, &settings());
    assert_eq!(r.over_samples, 2000);
    assert!((r.audio.channels[0][0] - 1.8).abs() < 1e-6);
}

#[test]
fn export_roundtrip_through_wav_and_aiff() {
    let (p, srcs, _) = one_track(4800);
    let r = render_project(&p, &srcs, &settings());
    for fmt in [
        yamaar_media::SampleFormat::Pcm16,
        yamaar_media::SampleFormat::Pcm24,
        yamaar_media::SampleFormat::Float32,
    ] {
        let w = yamaar_media::wav::write(&r.audio, fmt, None).unwrap();
        let back = yamaar_media::wav::read(&w).unwrap();
        assert!(
            max_abs_diff(&back.channels[0], &r.audio.channels[0]) < 1e-3,
            "{fmt:?}"
        );
    }
    let a = yamaar_media::aiff::write(&r.audio, yamaar_media::SampleFormat::Pcm24, None).unwrap();
    assert!(
        max_abs_diff(
            &yamaar_media::aiff::read(&a).unwrap().channels[1],
            &r.audio.channels[1]
        ) < 1e-5
    );
}

#[test]
fn project_without_master_still_renders() {
    let (mut p, srcs, src) = one_track(1000);
    p.tracks.remove(0);
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.iter().any(|w| w.contains("no master")));
    assert_eq!(r.audio.channels[0], src);
}
