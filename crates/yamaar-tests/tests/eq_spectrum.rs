//! #1: an EQ insert on a playing track reports a live spectrum through `Renderer::drain_fx_spectra`; other effects and
//! a renderer that has not played report none or silence.
mod common;
use common::*;
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::EffectKind;

fn sine(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            0.5 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(FS)).sin() as f32
        })
        .collect()
}

#[test]
fn an_eq_reports_the_spectrum_of_what_it_plays() {
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(sine(96000), sine(96000)));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[1]
        .effects
        .push(effect(5, EffectKind::Equalizer, "eq"));
    p.tracks[1]
        .effects
        .push(effect(6, EffectKind::Reverb, "reverb"));
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let mut r = Renderer::new_shared(&p, &srcs, &rs);
    let mut seen = Vec::new();
    r.drain_fx_spectra(|t, i, b| seen.push((t, i, b.iter().cloned().fold(0.0, f32::max))));
    assert_eq!(seen.len(), 1, "only the EQ has a spectrum");
    assert_eq!(seen[0].2, 0.0, "nothing played yet");

    let mut pos = 0i64;
    for _ in 0..16 {
        let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        r.render_live(pos, 512, &[], true, &mut l, &mut rr);
        pos += 512;
    }
    seen.clear();
    r.drain_fx_spectra(|t, i, b| seen.push((t, i, b.iter().cloned().fold(0.0, f32::max))));
    assert_eq!((seen[0].0, seen[0].1), (1, 0), "track 1, first GUI insert");
    assert!(seen[0].2 > 0.8, "a 0.5 sine shows: {}", seen[0].2);
}
