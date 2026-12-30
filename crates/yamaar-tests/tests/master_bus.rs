//! Master bus: fader, pan and mute on the sum, the master's own automation, its insert chain (order, bypass), its peak
//! meter from the real mixed signal, and the same result live and offline. Real renderer, real DSP, no fake data.
mod common;
use common::*;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{LiveSession, StreamConfig};
use yamaar_core::{Obj, Value};
use yamaar_engine::{render_project, MemorySources, RenderSettings, Renderer};
use yamaar_model::{EffectKind, Project};

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

fn pt(beat: f64, value: f64) -> Value {
    let mut o = Obj::new();
    o.set("beat", Value::Num(beat));
    o.set("value", Value::Num(value));
    o.set("curve", Value::Str("linear".into()));
    Value::Obj(o)
}

fn tone() -> (Project, MemorySources) {
    let s = sine(300.0, 0.5, 48000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(s.clone(), s));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    (p, srcs)
}

fn energy(v: &[f32]) -> f64 {
    v.iter().map(|x| (*x as f64).powi(2)).sum()
}

#[test]
fn the_masters_own_volume_automation_ramps_the_whole_mix() {
    let (mut p, srcs) = tone();
    let plain = render_project(&p, &srcs, &settings());
    // 0.8 * 1.25 = 1.0 at beat 0, 0.4 * 1.25 = 0.5 at beat 2
    p.tracks[0]
        .raw
        .set("automation", Value::Arr(vec![pt(0.0, 0.8), pt(2.0, 0.4)]));
    let r = render_project(&p, &srcs, &settings());
    for i in [0usize, 12000, 24000, 47000] {
        let gain = 1.0 - 0.5 * (i as f32 / 48000.0);
        assert!(
            (r.audio.channels[0][i] - plain.audio.channels[0][i] * gain).abs() < 2e-4,
            "i={i}"
        );
    }
}

#[test]
fn the_masters_pan_moves_the_sum_and_its_mute_silences_it() {
    let (mut p, srcs) = tone();
    p.tracks[0].pan = 1.0;
    let r = render_project(&p, &srcs, &settings());
    assert!(energy(&r.audio.channels[1]) > 1.0 && energy(&r.audio.channels[0]) < 1e-6);
    p.tracks[0].pan = 0.0;
    p.tracks[0].mute = true;
    let r = render_project(&p, &srcs, &settings());
    assert!(r.audio.channels.iter().all(|c| c.iter().all(|x| *x == 0.0)));
}

#[test]
fn the_master_insert_chain_changes_the_sound_obeys_bypass_and_depends_on_its_order() {
    let (mut p, srcs) = tone();
    let dry = render_project(&p, &srcs, &settings());
    let boost = eq_effect(7, |v| {
        // raise every band's gain parameter a lot
        for x in v.iter_mut() {
            *x = (*x + 0.3).min(1.0);
        }
    });
    let comp = effect(8, EffectKind::Compressor, "compressor");
    p.tracks[0].effects = vec![boost.clone(), comp.clone()];
    let a = render_project(&p, &srcs, &settings());
    assert!(
        max_abs_diff(&a.audio.channels[0], &dry.audio.channels[0]) > 1e-3,
        "the chain is heard"
    );
    // bypass and power-off both take an effect out
    let mut off = p.clone();
    for e in &mut off.tracks[0].effects {
        e.bypassed = true;
    }
    let b = render_project(&off, &srcs, &settings());
    assert!(max_abs_diff(&b.audio.channels[0], &dry.audio.channels[0]) < 1e-7);
    let mut disabled = p.clone();
    for e in &mut disabled.tracks[0].effects {
        e.enabled = false;
    }
    let c = render_project(&disabled, &srcs, &settings());
    assert!(max_abs_diff(&c.audio.channels[0], &dry.audio.channels[0]) < 1e-7);
    // the order is the processing order
    let mut swapped = p.clone();
    swapped.tracks[0].effects.reverse();
    let d = render_project(&swapped, &srcs, &settings());
    assert!(
        max_abs_diff(&d.audio.channels[0], &a.audio.channels[0]) > 1e-5,
        "order matters"
    );
}

#[test]
fn the_master_fader_comes_after_its_inserts_like_on_every_strip() {
    let (mut p, srcs) = tone();
    let dry = render_project(&p, &srcs, &settings());
    let mut comp = effect(8, EffectKind::Compressor, "compressor");
    comp.params[0] = 0.1; // a low threshold: it works on the signal
    p.tracks[0].effects = vec![comp];
    let loud = render_project(&p, &srcs, &settings());
    assert!(
        max_abs_diff(&loud.audio.channels[0], &dry.audio.channels[0]) > 1e-3,
        "the compressor acts"
    );
    p.tracks[0].volume = 0.5;
    let half = render_project(&p, &srcs, &settings());
    // the chain sees the same level whatever the fader says, so the fader scales its output exactly
    let want: Vec<f32> = loud.audio.channels[0].iter().map(|x| x * 0.5).collect();
    assert!(max_abs_diff(&half.audio.channels[0], &want) < 1e-6);
}

#[test]
fn the_master_meter_reports_the_real_mix_and_goes_quiet_with_nothing_playing() {
    let (p, srcs) = tone();
    let r = Renderer::new_shared(&p, &srcs, &settings());
    let cfg = StreamConfig {
        sample_rate: FS,
        channels: 2,
        period_frames: 256,
    };
    let be = ManualBackend::default();
    let mut s = LiveSession::open(&be, None, cfg, Some(r)).unwrap();
    s.start().unwrap();
    let pull = |n: usize| {
        let cb = be.last.lock().unwrap().clone().unwrap();
        let mut cb = cb.lock().unwrap();
        let mut out = vec![0.0f32; n * 2];
        cb.process(&mut out, 2);
        out
    };
    let mut peaks = Vec::new();
    s.control.transport.take_track_peaks(&mut peaks);
    s.control.transport.play();
    let out = pull(12000);
    s.control.transport.take_track_peaks(&mut peaks);
    let m = peaks
        .iter()
        .find(|p| p.0 == 100)
        .expect("the master is metered");
    let real = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(
        m.1 > 0.3 && (m.1 - real).abs() < 0.02,
        "meter {} vs output {real}",
        m.1
    );
    s.control.transport.stop();
    pull(48000);
    s.control.transport.take_track_peaks(&mut peaks);
    pull(2000);
    s.control.transport.take_track_peaks(&mut peaks);
    assert!(peaks.iter().all(|p| p.1 == 0.0 && p.2 == 0.0), "{peaks:?}");
}

#[test]
fn live_playback_through_a_master_chain_equals_the_offline_render() {
    let (mut p, srcs) = tone();
    p.tracks[0].volume = 0.7;
    p.tracks[0].effects = vec![
        eq_effect(7, |v| v[0] = 0.9),
        effect(8, EffectKind::Reverb, "reverb"),
    ];
    let want = render_project(&p, &srcs, &settings()).audio.channels[0].clone();
    let r = Renderer::new_shared(&p, &srcs, &settings());
    let cfg = StreamConfig {
        sample_rate: FS,
        channels: 2,
        period_frames: 256,
    };
    let be = ManualBackend::default();
    let mut s = LiveSession::open(&be, None, cfg, Some(r)).unwrap();
    s.start().unwrap();
    s.control.transport.play();
    let cb = be.last.lock().unwrap().clone().unwrap();
    let mut cb = cb.lock().unwrap();
    let mut got = Vec::new();
    for _ in 0..(48000 / 333) {
        let mut o = vec![0.0f32; 333 * 2];
        cb.process(&mut o, 2);
        got.extend(o.chunks(2).map(|f| f[0]));
    }
    let worst = (240..got.len())
        .map(|k| (got[k] - want[k]).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-5, "worst {worst}");
}

#[test]
fn a_master_effect_is_part_of_the_export_and_the_master_fader_scales_it() {
    use yamaar_engine::export::{run_export, ExportControl, ExportSettings};
    let (mut p, srcs) = tone();
    let dir = std::env::temp_dir().join(format!("yamaar-master-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let go = |p: &Project, name: &str| {
        let mut s = ExportSettings::new(dir.join(name));
        s.sample_format = yamaar_media::SampleFormat::Float32;
        s.normalise = false;
        s.include_tail = false;
        s.overwrite = true;
        let o = run_export(p, &srcs, &s, &ExportControl::new()).unwrap();
        o.peak
    };
    let dry = go(&p, "dry.wav");
    p.tracks[0].volume = 0.5;
    let half = go(&p, "half.wav");
    assert!((half / dry - 0.5).abs() < 0.01, "{dry} {half}");
    p.tracks[0].volume = 1.0;
    p.tracks[0].effects = vec![eq_effect(7, |v| {
        for x in v.iter_mut() {
            *x = (*x + 0.3).min(1.0);
        }
    })];
    let eq = go(&p, "eq.wav");
    assert!(
        (eq - dry).abs() > 1e-3,
        "the master EQ is in the file: {dry} {eq}"
    );
}
