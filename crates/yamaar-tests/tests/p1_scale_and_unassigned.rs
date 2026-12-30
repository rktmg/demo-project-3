//! P1 / ADR-0005 / ADR-0004 through the real offline renderer: Mixer Inserts are not capped at a small fixed number, and Unassigned
//! audio is never silent by accident (O-1: it plays to the Master with no strip processing).
mod common;
use common::*;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::inserts::{set_insert_settings, InsertSettings};
use yamaar_model::{Clip, Project, Track, TrackKind};

const FRAMES: usize = 4800;

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

fn sources() -> MemorySources {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.01, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    s
}

fn render(p: &Project) -> (Vec<f32>, Vec<f32>) {
    let r = render_project(p, &sources(), &settings());
    (r.audio.channels[0].clone(), r.audio.channels[1].clone())
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

#[test]
fn unassigned_audio_plays_to_the_master_like_a_unity_track() {
    // a clip whose track is gone (deleted, or never existed)
    let mut orphan = base_project();
    orphan.clips.push(Clip::new_audio(10, -1, "a", 0.0, 1.0));
    // the same sound on a plain unity track
    let mut plain = base_project();
    plain.tracks.insert(0, Track::new(1, "T", TrackKind::Audio));
    plain.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    let (o, p) = (render(&orphan), render(&plain));
    assert!(rms(&o.0) > 1e-4, "an Unassigned clip is not silent");
    assert_eq!(
        o, p,
        "it sounds exactly like the same clip on a unity track"
    );
    // and the saved project is not touched by the render
    assert_eq!(orphan.clips[0].track_id, -1);
}

#[test]
fn the_number_of_mixer_inserts_is_not_capped_at_128() {
    // 300 stand-alone Inserts, each with its own clip and its own fader: far above the old 128 strips
    let n = 300i64;
    let mut p = base_project();
    for i in 0..n {
        p.tracks.insert(
            (i as usize).min(p.tracks.len() - 1),
            Track::new(1000 + i, &format!("T{i}"), TrackKind::Audio),
        );
        let mut c = Clip::new_audio(2000 + i, 1000 + i, "a", 0.0, 1.0);
        c.insert_index = 1 + i * 1_000; // sparse numbers, none carried by a track
        p.clips.push(c);
        set_insert_settings(
            &mut p,
            1 + i * 1_000,
            InsertSettings {
                volume: 0.5,
                pan: 0.0,
                mute: false,
                solo: false,
            },
        )
        .unwrap();
    }
    let routed = yamaar_model::inserts::route_inserts(&p).expect("inserts are used");
    let strips = routed
        .tracks
        .iter()
        .filter(|t| t.name.starts_with("Insert "))
        .count();
    assert_eq!(strips, n as usize, "every Insert got its own strip");
    let r = render_project(&p, &sources(), &settings());
    assert!(
        !r.warnings
            .iter()
            .any(|w| w.to_lowercase().contains("insert")),
        "{:?}",
        r.warnings
    );
    // each clip plays once through its own 0.5 fader: the sum is n * 0.5 * one clip
    let mut one = base_project();
    one.tracks.insert(0, Track::new(1, "T", TrackKind::Audio));
    one.clips.push(Clip::new_audio(1, 1, "a", 0.0, 1.0));
    let single = render(&one);
    let all = (r.audio.channels[0].clone(), r.audio.channels[1].clone());
    let want = rms(&single.0) * 0.5 * n as f64;
    let got = rms(&all.0);
    assert!(
        (got - want).abs() < want * 1e-3,
        "300 Inserts must all sound: got {got}, want {want}"
    );
}
