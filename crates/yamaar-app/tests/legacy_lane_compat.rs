//! Projects written while Beat Lab Mode existed (ADR-0032): their lanes, lane Mute / Solo, rack, Insert routing and clips
//! survive load and save in the Studio-only app, and they sound as they did. `fixtures/studio-only/audio-baseline.txt` was
//! recorded from the last build that had Beat Lab (commit 3e3ea6d); `YAMAAR_RECORD_BASELINE=1` rewrites it and must only be
//! used together with an intended sound change.

use std::path::PathBuf;
use yamaar_app::project_view::{apply_ui_to_project, studio_from_project};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{lanes, Project};

const NAMES: [&str; 3] = ["lanes-muted", "lanes-soloed", "lanes-rack-inserts"];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/studio-only")
}

/// The project as the app holds it after opening the file.
fn open(name: &str) -> Project {
    let text = std::fs::read_to_string(dir().join(format!("{name}.yamaarproject"))).unwrap();
    let mut p = yamaar_project::read_project_str(&text).unwrap();
    lanes::bind_legacy_lane_clips(&mut p);
    p
}

/// RMS of each channel in 32 equal windows.
fn fingerprint(p: &Project) -> Vec<f64> {
    let r = render_project(
        p,
        &MemorySources::new(),
        &RenderSettings {
            sample_rate: 48000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let mut out = Vec::new();
    for ch in &r.audio.channels {
        for w in ch.chunks(ch.len().div_ceil(32)) {
            out.push((w.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / w.len() as f64).sqrt());
        }
    }
    out
}

/// Open, show, write back, save, open again: what an untouched session does to a file.
fn round_trip(p: &Project) -> Project {
    let st = studio_from_project(p);
    let mut q = p.clone();
    apply_ui_to_project(&st, &mut q);
    let text = yamaar_project::write_project_string(&q);
    yamaar_project::read_project_str(&text).unwrap()
}

#[test]
fn legacy_projects_sound_as_they_did() {
    let file = dir().join("audio-baseline.txt");
    let mut now = String::new();
    for n in NAMES {
        let p = open(n);
        for (tag, p) in [("opened", p.clone()), ("saved", round_trip(&p))] {
            let v: Vec<String> = fingerprint(&p).iter().map(|x| format!("{x:.7}")).collect();
            now += &format!("{n} {tag} {}\n", v.join(" "));
        }
    }
    if std::env::var_os("YAMAAR_RECORD_BASELINE").is_some() {
        std::fs::write(&file, &now).unwrap();
    }
    let want = std::fs::read_to_string(&file).unwrap().replace('\r', "");
    for (a, b) in now.lines().zip(want.lines()) {
        let (a, b): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
        assert_eq!((a[0], a[1], a.len()), (b[0], b[1], b.len()));
        for (i, (x, y)) in a[2..].iter().zip(&b[2..]).enumerate() {
            let (x, y): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
            assert!(
                (x - y).abs() <= 1e-5 + y * 1e-4,
                "{} {} window {i}: {x} was {y}",
                a[0],
                a[1]
            );
        }
    }
    assert_eq!(now.lines().count(), want.lines().count());
}

#[test]
fn lane_data_clips_and_rack_survive_a_save() {
    for n in NAMES {
        let p = open(n);
        let q = round_trip(&p);
        assert_eq!(q.beat_lab_lanes, p.beat_lab_lanes, "{n}: lane headers");
        let clips = |p: &Project| {
            let mut v: Vec<_> = p
                .clips
                .iter()
                .map(|c| (c.id, c.track_id, c.beat_lab_lane, c.notes.len()))
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(clips(&q), clips(&p), "{n}: clips");
        assert_eq!(q.inserts, p.inserts, "{n}: inserts");
        assert_eq!(
            yamaar_model::rack::Rack::read(&q.raw),
            yamaar_model::rack::Rack::read(&p.raw),
            "{n}: rack"
        );
    }
}
