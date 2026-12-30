use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_fxparams::tune as t;
use yamaar_model::{Clip, Effect, EffectKind, Project, Track, TrackKind};

const FS: u32 = 48000;

fn voice(freq: f64, seconds: f64, from: f64) -> Vec<f32> {
    let n = (seconds * FS as f64) as usize;
    let mut ph = 0.0f64;
    (0..n)
        .map(|i| {
            let on = i as f64 / FS as f64 >= from;
            ph += std::f64::consts::TAU * freq / FS as f64;
            if !on {
                return 0.0;
            }
            ((1..=6)
                .map(|h| (ph * h as f64).sin() / h as f64)
                .sum::<f64>()
                * 0.3) as f32
        })
        .collect()
}

fn project(params: Vec<f32>, bypassed: bool, power: bool) -> (Project, MemorySources) {
    let mut p = Project::new("tune", "Tune");
    p.settings.bpm = 120.0;
    let mut tr = Track::new(1, "Vocal", TrackKind::Audio);
    let mut e = Effect::new(
        1,
        EffectKind::Tune,
        params.iter().map(|v| *v as f64).collect(),
    );
    e.bypassed = bypassed;
    e.enabled = power;
    tr.effects.push(e);
    p.tracks = vec![tr, Track::new(2, "Master", TrackKind::Master)];
    p.clips.push(Clip::new_audio(1, 1, "v", 0.0, 4.0)); // 2 s
    let mut m = MemorySources::new();
    // silence for 0.5 s, then the voice (so the onset shows whether the track is delayed)
    m.insert(
        "v",
        yamaar_media::AudioBuffer {
            sample_rate: FS,
            channels: vec![voice(450.0, 2.0, 0.5)],
        },
    );
    (p, m)
}

fn render(p: &Project, m: &MemorySources) -> Vec<f32> {
    render_project(
        p,
        m,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 0.0,
            ..Default::default()
        },
    )
    .audio
    .channels[0]
        .clone()
}

fn onset(x: &[f32]) -> usize {
    x.iter().position(|v| v.abs() > 0.02).unwrap_or(usize::MAX)
}

fn freq_of(x: &[f32]) -> f64 {
    let mut c = Vec::new();
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            c.push(i as f64 - x[i] as f64 / (x[i] - x[i - 1]) as f64);
        }
    }
    (c.len() - 1) as f64 * FS as f64 / (c[c.len() - 1] - c[0])
}

#[test]
fn tune_corrects_the_pitch_and_is_latency_compensated() {
    let mut prm = t::default_params();
    t::apply_mode(&mut prm, 2);
    let (p, m) = project(prm.clone(), false, true);
    let out = render(&p, &m);
    let dry_onset = (0.5 * FS as f64) as usize;
    let on = onset(&out);
    // aligned to within a few ms of the dry onset (grains start before the first sample of the voice)
    assert!(
        (on as i64 - dry_onset as i64).abs() < (0.01 * FS as f64) as i64,
        "onset {on} vs {dry_onset}"
    );
    let f = freq_of(&out[out.len() - 20000..]);
    assert!((f / 440.0 - 1.0).abs() < 0.006, "{f}");
    // Amount 0 leaves 450 Hz alone
    prm[t::AMOUNT] = 0.0;
    let (p, m) = project(prm.clone(), false, true);
    let f = freq_of(&render(&p, &m)[(2 * FS as usize) - 20000..]);
    assert!((f / 450.0 - 1.0).abs() < 0.006, "{f}");
}

#[test]
fn bypassed_tune_keeps_the_timing_and_powered_off_tune_is_skipped() {
    let mut prm = t::default_params();
    t::apply_mode(&mut prm, 2);
    let (p, m) = project(prm.clone(), true, true);
    let out = render(&p, &m);
    let on = onset(&out);
    assert!((on as i64 - (0.5 * FS as f64) as i64).abs() < 480, "{on}");
    assert!(
        (freq_of(&out[out.len() - 20000..]) / 450.0 - 1.0).abs() < 0.004,
        "bypass leaves the pitch"
    );
    let (p, m) = project(prm, false, false);
    let out = render(&p, &m);
    assert!((freq_of(&out[out.len() - 20000..]) / 450.0 - 1.0).abs() < 0.004);
}
