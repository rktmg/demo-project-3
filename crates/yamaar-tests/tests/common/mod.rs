#![allow(dead_code)]
use yamaar_media::AudioBuffer;
use yamaar_model::{Clip, Effect, EffectKind, Project, Send, Track, TrackKind};

pub const FS: u32 = 48000;

pub fn sine(freq: f64, amp: f32, frames: usize, fs: u32) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            (amp as f64 * (2.0 * std::f64::consts::PI * freq * i as f64 / fs as f64).sin()) as f32
        })
        .collect()
}

pub fn stereo(l: Vec<f32>, r: Vec<f32>) -> AudioBuffer {
    AudioBuffer {
        sample_rate: FS,
        channels: vec![l, r],
    }
}

/// Project at 120 bpm (2 beats = 1 s) with a master (id 100).
pub fn base_project() -> Project {
    let mut p = Project::new("t", "T");
    p.settings.bpm = 120.0;
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p
}

pub fn add_audio_track(p: &mut Project, id: i64, asset: &str, beats: f64) {
    p.tracks
        .push(Track::new(id, &format!("T{id}"), TrackKind::Audio));
    p.clips
        .push(Clip::new_audio(id * 10, id, asset, 0.0, beats));
}

pub fn eq_effect(id: i64, tweak: impl Fn(&mut Vec<f64>)) -> Effect {
    let mut params: Vec<f64> = yamaar_dsp::params::default_params("eq")
        .unwrap()
        .iter()
        .map(|x| *x as f64)
        .collect();
    tweak(&mut params);
    Effect::new(id, EffectKind::Equalizer, params)
}

pub fn effect(id: i64, kind: EffectKind, tag: &str) -> Effect {
    Effect::new(
        id,
        kind,
        yamaar_dsp::params::default_params(tag)
            .unwrap()
            .iter()
            .map(|x| *x as f64)
            .collect(),
    )
}

pub fn send(id: i64, to: i64, level: f64, pre: bool) -> Send {
    Send::new(id, to, level, pre)
}

pub fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}
