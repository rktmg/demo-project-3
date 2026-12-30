//! P4 / P6 smoothing: an edit made while playing replaces the live renderer. The output must glide from the old sound to the
//! new one over about 5 ms instead of stepping (a step is a click), must settle exactly on the new renderer, and a swap while
//! stopped must stay immediate. Driven through the real LiveEngine with the manual back-end (no sound card involved).
mod common;
use common::*;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{AudioBackend, Command, LiveSession, StreamConfig};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::Project;

const PERIOD: usize = 128;

fn project(volume: f64) -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 96000], vec![0.5; 96000]));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[1].volume = volume;
    (p, srcs)
}

fn renderer(volume: f64) -> Renderer<'static> {
    let (p, s) = project(volume);
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    Renderer::new_shared(&p, &s, &rs)
}

fn pull(be: &ManualBackend, blocks: usize) -> Vec<f32> {
    let cb = be.last.lock().unwrap().clone().unwrap();
    let mut cb = cb.lock().unwrap();
    let mut all = Vec::new();
    for _ in 0..blocks {
        let mut out = vec![0.0f32; PERIOD * 2];
        cb.process(&mut out, 2);
        all.extend(out.chunks(2).map(|f| f[0]));
    }
    all
}

fn session(vol: f64) -> (ManualBackend, LiveSession) {
    let be = ManualBackend::default();
    let cfg = StreamConfig {
        sample_rate: FS,
        channels: 2,
        period_frames: PERIOD as u32,
    };
    let mut s =
        LiveSession::open(&be as &dyn AudioBackend, None, cfg, Some(renderer(vol))).unwrap();
    s.start().unwrap();
    (be, s)
}

#[test]
fn an_edit_while_playing_glides_to_the_new_sound_without_a_step() {
    let (be, s) = session(1.0); // DC 0.5 x volume 1.0 = 0.5
    s.control.transport.send(Command::Play);
    let before = pull(&be, 12); // past the start fade
    let level_a = *before.last().unwrap();
    assert!(level_a > 0.45, "the old renderer plays ({level_a})");
    s.control.swap.submit(renderer(0.4));
    let after = pull(&be, 12);
    let level_b = *after.last().unwrap();
    assert!(
        (level_a - level_b).abs() > 0.2,
        "the two renderers differ ({level_a} vs {level_b})"
    );
    // the largest sample-to-sample step across the whole swap
    let all: Vec<f32> = before[before.len() - 4..]
        .iter()
        .chain(after.iter())
        .copied()
        .collect();
    let step = all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let jump = (level_a - level_b).abs();
    assert!(
        step < jump / 20.0,
        "a step of {step} in a change of {jump}: the swap is not smoothed"
    );
    // it settles exactly on the new sound
    let settled = &after[after.len() - 64..];
    assert!(
        settled.iter().all(|x| (x - level_b).abs() < 1e-6),
        "not settled: {settled:?}"
    );
    // and the glide really spans several milliseconds (about 240 frames at 48 kHz), not one sample
    let moving = after
        .windows(2)
        .filter(|w| (w[1] - w[0]).abs() > 1e-7)
        .count();
    assert!((100..=400).contains(&moving), "{moving} frames of glide");
    // the replaced renderer was handed back for the control thread to free (nothing leaks, nothing is dropped here)
    s.control.swap.submit(renderer(0.8));
    pull(&be, 6);
}

#[test]
fn a_swap_while_stopped_is_immediate_and_a_swap_during_a_swap_is_safe() {
    let (be, s) = session(0.8);
    s.control.swap.submit(renderer(0.4));
    pull(&be, 2); // stopped: the new renderer is in
    s.control.transport.send(Command::Play);
    let a = pull(&be, 12);
    // the sound is the NEW renderer's from the first audible frame
    assert!(
        (a.last().unwrap() - 0.5 * 0.4).abs() < 1e-5,
        "{}",
        a.last().unwrap()
    );
    // many edits in a row while playing (a fader drag): never a panic, always settles on the last one
    for v in [0.9, 0.2, 0.7, 0.1, 0.6] {
        s.control.swap.submit(renderer(v));
        pull(&be, 1);
    }
    let end = pull(&be, 16);
    assert!(
        (end.last().unwrap() - 0.5 * 0.6).abs() < 1e-5,
        "{}",
        end.last().unwrap()
    );
}
