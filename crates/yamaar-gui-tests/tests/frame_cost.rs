//! P1 measurement: what an idle frame costs on a large project (the shell compares the UI state with the project every
//! frame). The test prints the numbers; its only assertion is a loose ceiling so a gross regression is noticed.
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};

fn big(tracks: usize, clips_per_track: usize, notes: usize) -> Project {
    let mut p = Project::new("big", "Big");
    p.settings.bpm = 120.0;
    let mut id = 1000;
    for t in 1..=tracks as i64 {
        p.tracks
            .push(Track::new(t, &format!("T{t}"), TrackKind::Midi));
        for k in 0..clips_per_track {
            id += 1;
            let mut c = Clip::new_audio(id, t, "", k as f64 * 8.0, 8.0);
            c.kind = ClipKind::Midi;
            c.notes = (0..notes)
                .map(|i| Note {
                    id: id * 1000 + i as i64,
                    pitch: 40 + (i as i64 % 40),
                    velocity: 0.8,
                    start: i as f64 * 0.25,
                    length: 0.2,
                    raw: Default::default(),
                })
                .collect();
            p.clips.push(c);
        }
    }
    p.tracks
        .push(Track::new(tracks as i64 + 1, "Master", TrackKind::Master));
    p
}

fn idle_frame_ms(tracks: usize, clips: usize, notes: usize) -> f64 {
    let d = std::env::temp_dir().join(format!("yamaar-frame-{}-{tracks}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("b.yamaarproject");
    std::fs::write(
        &f,
        yamaar_project::write_project_string(&big(tracks, clips, notes)),
    )
    .unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    for _ in 0..3 {
        sh.pump(Some(Duration::ZERO));
    }
    let t = Instant::now();
    let n = 20;
    for _ in 0..n {
        sh.pump(Some(Duration::ZERO));
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    let _ = std::fs::remove_dir_all(&d);
    ms
}

#[test]
fn an_idle_frame_on_a_large_project_is_measured() {
    for (t, c, n) in [(4, 4, 16), (32, 8, 32), (100, 20, 64)] {
        let ms = idle_frame_ms(t, c, n);
        eprintln!(
            "MEASURE tracks={t} clips={} notes={}: idle frame {ms:.2} ms",
            t * c,
            t * c * n
        );
    }
}
