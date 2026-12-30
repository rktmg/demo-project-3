//! Eight inserts on one track all render, in order (G06). AUTOMATED offline renders.

use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{Clip, Effect, EffectKind, Project, Track, TrackKind};

const FS: u32 = 48000;
const CHAIN: [&str; 8] = [
    "compressor",
    "delay",
    "reverb",
    "compressor",
    "delay",
    "reverb",
    "compressor",
    "delay",
];

fn project(tags: &[&str]) -> (Project, MemorySources) {
    let mut p = Project::new("chain", "Chain");
    p.settings.bpm = 120.0;
    let mut tr = Track::new(1, "Vox", TrackKind::Audio);
    for (i, tag) in tags.iter().enumerate() {
        let params = yamaar_dsp::params::default_params(tag)
            .unwrap()
            .into_iter()
            .map(f64::from)
            .collect();
        tr.effects
            .push(Effect::new(i as i64 + 1, EffectKind::from_tag(tag), params));
    }
    p.tracks = vec![tr, Track::new(2, "Master", TrackKind::Master)];
    p.clips.push(Clip::new_audio(1, 1, "v", 0.0, 2.0)); // 1 s
    let mut m = MemorySources::new();
    // a decaying burst followed by silence, so delays and reverbs leave a tail that depends on every stage
    let x: Vec<f32> = (0..FS as usize)
        .map(|i| {
            let t = i as f32 / FS as f32;
            if t < 0.2 {
                (t * 330.0 * std::f32::consts::TAU).sin() * 0.7 * (1.0 - t / 0.2)
            } else {
                0.0
            }
        })
        .collect();
    m.insert(
        "v",
        yamaar_media::AudioBuffer {
            sample_rate: FS,
            channels: vec![x],
        },
    );
    (p, m)
}

fn render(tags: &[&str]) -> Vec<f32> {
    let (p, m) = project(tags);
    render_project(
        &p,
        &m,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    )
    .audio
    .channels[0]
        .clone()
}

fn diff(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| ((x - y) as f64).abs())
        .sum::<f64>()
}

#[test]
fn all_eight_inserts_render_and_each_one_changes_the_sound() {
    let full = render(&CHAIN);
    assert!(full.iter().any(|v| v.abs() > 0.01));
    // dropping any single stage changes the output: every stage of the chain is active
    for i in 0..CHAIN.len() {
        let mut less: Vec<&str> = CHAIN.to_vec();
        less.remove(i);
        let d = diff(&full, &render(&less));
        assert!(d > 1e-3, "stage {i} ({}) has no effect: {d}", CHAIN[i]);
    }
}

#[test]
fn the_order_of_the_chain_matters_and_is_kept() {
    let a = render(&CHAIN);
    let mut swapped = CHAIN.to_vec();
    swapped.swap(0, 2); // a compressor and a reverb trade places
    assert!(
        diff(&a, &render(&swapped)) > 1e-3,
        "order changes the sound"
    );
    assert_eq!(a, render(&CHAIN), "the same chain renders the same");
    // the chain survives save and load and renders identically
    let (p, m) = project(&CHAIN);
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.tracks[0].effects.len(), 8);
    let r = |p: &Project| {
        render_project(
            p,
            &m,
            &RenderSettings {
                sample_rate: FS,
                tail_seconds: 1.0,
                ..Default::default()
            },
        )
        .audio
        .channels[0]
            .clone()
    };
    assert_eq!(r(&p), r(&back));
}
