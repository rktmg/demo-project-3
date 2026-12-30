//! Reproducible performance measurements (phase I). Run: `cargo run --release -p yamaar-tests --example bench`.
//! Prints one line per measurement: name, size, wall time (median of 5 runs) and, where relevant, resident-memory growth.
//! Numbers depend on the machine; compare runs on the same machine only.
use std::time::Instant;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::ids::{ClipId, InsertNo};
use yamaar_model::{Clip, Project, Track, TrackKind};

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse().ok()))
        })
        .unwrap_or(0)
}

fn median<F: FnMut() -> f64>(mut f: F) -> f64 {
    let mut v: Vec<f64> = (0..5).map(|_| f()).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    v[2]
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn big(tracks: i64, clips_per_track: i64, inserts: i64) -> Project {
    let mut p = Project::new("b", "Bench");
    for t in 1..=tracks {
        p.tracks
            .push(Track::new(t, &format!("T{t}"), TrackKind::Audio));
    }
    p.tracks
        .push(Track::new(100_000, "Master", TrackKind::Master));
    let mut id = 1;
    for t in 1..=tracks {
        for k in 0..clips_per_track {
            let mut c = Clip::new_audio(id, t, "a", k as f64 * 2.0, 1.0);
            if inserts > 0 {
                c.insert_index = 0;
            }
            p.clips.push(c);
            id += 1;
        }
    }
    for n in 1..=inserts {
        let _ = yamaar_model::inserts::set_insert_settings(
            &mut p,
            n,
            yamaar_model::inserts::InsertSettings {
                volume: 0.5,
                pan: 0.0,
                mute: false,
                solo: false,
            },
        );
    }
    p
}

/// Time every live audio callback block (256 frames at 48 kHz = 5333 us of budget) while a 32-track project plays and the control
/// side swaps in a rebuilt renderer every 400 blocks. Prints the distribution: the number that matters for dropouts is the maximum.
fn callback_jitter() {
    use yamaar_audio_io::{AudioCallback, Command as TCmd, LiveEngine};
    let fs = 48_000u32;
    let mut s = MemorySources::new();
    let v: Vec<f32> = (0..fs as usize * 30)
        .map(|i| 0.1 * (i as f32 * 0.05).sin())
        .collect();
    s.insert(
        "a",
        AudioBuffer {
            sample_rate: fs,
            channels: vec![v.clone(), v],
        },
    );
    let mk = |vol: f64| {
        let mut p = Project::new("j", "J");
        p.settings.bpm = 120.0;
        for t in 1..=32 {
            let mut tr = Track::new(t, "T", TrackKind::Audio);
            tr.volume = vol;
            p.tracks.push(tr);
            p.clips.push(Clip::new_audio(t, t, "a", 0.0, 60.0));
        }
        p.tracks.push(Track::new(1000, "Master", TrackKind::Master));
        yamaar_engine::Renderer::new_shared(
            &p,
            &s,
            &RenderSettings {
                sample_rate: fs,
                tail_seconds: 0.0,
                ..Default::default()
            },
        )
    };
    let (mut eng, ctl) = LiveEngine::new(Some(mk(1.0)), fs);
    let mut buf = vec![0.0f32; 256 * 2];
    ctl.transport.send(TCmd::Play);
    let mut times: Vec<f64> = Vec::with_capacity(4000);
    let (mut first, mut swap_block, mut steady_max) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..4000 {
        if i % 400 == 399 {
            ctl.swap.submit(mk(0.5 + (i % 3) as f64 * 0.1));
        }
        let t = Instant::now();
        eng.process(&mut buf, 2);
        let us = t.elapsed().as_secs_f64() * 1e6;
        if i == 0 {
            first = us;
        } else if i % 400 == 0 {
            swap_block = swap_block.max(us);
        } else {
            steady_max = steady_max.max(us);
        }
        times.push(us);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f64| times[((times.len() - 1) as f64 * f) as usize];
    println!(
        "callback | 32 tracks, 256-frame blocks (budget 5333 us), swap every 400 blocks | median {:.0} us | p99 {:.0} us | p99.9 {:.0} us | max {:.0} us",
        q(0.5),
        q(0.99),
        q(0.999),
        times[times.len() - 1]
    );
    println!(
        "callback | the first block {first:.0} us | the block that takes a swapped-in renderer (worst) {swap_block:.0} us | every other block (worst) {steady_max:.0} us"
    );
}
fn main() {
    println!("# YamAarStudio bench (release). median of 5, ms unless stated");
    for (tracks, cpt, ins) in [(16, 64, 128), (128, 64, 1_000), (512, 128, 10_000)] {
        let p = big(tracks, cpt, ins);
        let label = format!(
            "{tracks} tracks x {cpt} clips, {ins} inserts ({} clips)",
            p.clips.len()
        );
        let text = yamaar_project::write_project_string(&p);
        let w = median(|| {
            let t = Instant::now();
            let s = yamaar_project::write_project_string(&p);
            std::hint::black_box(&s);
            ms(t)
        });
        let r = median(|| {
            let t = Instant::now();
            let q = yamaar_project::read_project_str(&text).unwrap();
            std::hint::black_box(&q);
            ms(t)
        });
        let m = median(|| {
            let t = Instant::now();
            let q = yamaar_project::migrate::migrate(&p).unwrap();
            std::hint::black_box(&q);
            ms(t)
        });
        println!(
            "save   | {label} | {:.2} ms | file {} KB",
            w,
            text.len() / 1024
        );
        println!("load   | {label} | {r:.2} ms");
        println!("migrate| {label} | {m:.2} ms");
        let mut mgr = ProjectManager::new(p.clone());
        let snap = median(|| {
            mgr.apply(C::Track(Command::SetVolume {
                track: 1,
                value: 0.5,
            }))
            .unwrap();
            let t = Instant::now();
            let s = mgr.snapshot();
            std::hint::black_box(&s);
            ms(t)
        });
        println!("snapshot | {label} | {snap:.3} ms (clone of the project per revision)");
        let t = Instant::now();
        let before = rss_kb();
        let mut m2 = ProjectManager::new(p.clone());
        let nclip = p.clips.len() as i64;
        for i in 0..60 {
            let clip = ClipId::new(1 + (i * 7) % nclip);
            let n = InsertNo::new(1 + (i % 50)).unwrap();
            let _ = m2.apply(C::AssignClipInsert { clip, insert: n });
        }
        let grow = rss_kb().saturating_sub(before);
        println!(
            "undo-60 | {label} | {:.1} ms for 60 whole-project steps | RSS +{} MB (pre-image per step)",
            ms(t),
            grow / 1024
        );
    }
    // offline render: N tracks of one clip each, 30 s at 120 bpm
    for tracks in [8, 64] {
        let mut p = Project::new("r", "R");
        p.settings.bpm = 120.0;
        for t in 1..=tracks {
            p.tracks.push(Track::new(t, "T", TrackKind::Audio));
            p.clips.push(Clip::new_audio(t, t, "a", 0.0, 60.0));
        }
        p.tracks.push(Track::new(1000, "Master", TrackKind::Master));
        let mut s = MemorySources::new();
        let fs = 48_000u32;
        let v: Vec<f32> = (0..fs as usize * 30)
            .map(|i| 0.1 * (i as f32 * 0.05).sin())
            .collect();
        s.insert(
            "a",
            AudioBuffer {
                sample_rate: fs,
                channels: vec![v.clone(), v],
            },
        );
        let t = Instant::now();
        let r = render_project(
            &p,
            &s,
            &RenderSettings {
                sample_rate: fs,
                tail_seconds: 0.0,
                ..Default::default()
            },
        );
        let wall = t.elapsed().as_secs_f64();
        let secs = r.audio.channels[0].len() as f64 / fs as f64;
        println!(
            "render | {tracks} tracks, {secs:.0} s of audio | {:.0} ms | {:.1}x realtime",
            wall * 1000.0,
            secs / wall
        );
    }
    callback_jitter();
}
