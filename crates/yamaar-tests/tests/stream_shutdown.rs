//! E8: closing the project (dropping the live session and every renderer it held) leaves no stream running in the disk-stream
//! pool. CHANGED ON PURPOSE (P3 / ME-5): the streams are served by a fixed pool of 4 threads instead of one thread per clip, so
//! "workers" are now the streams the pool serves and the number of threads stays 4.
//! Linux only (threads are counted through /proc); one test, so no other test's workers are in the count.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::time::{Duration, Instant};
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{AudioBackend, Command, LiveSession, StreamConfig};
use yamaar_engine::{RenderSettings, Renderer, StreamAsset, StreamingSources};
use yamaar_media::{wav, AudioBuffer, SampleFormat};

fn workers() -> usize {
    yamaar_engine::stream_pool_stats().0
}

fn pool_threads() -> usize {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|e| std::fs::read_to_string(e.unwrap().path().join("comm")).ok())
        .filter(|name| name.starts_with("yamaar-disk-str"))
        .count()
}

#[test]
fn closing_the_project_stops_every_stream_worker() {
    assert_eq!(workers(), 0);
    let dir = std::env::temp_dir().join(format!("yamaar-stream-shut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.wav");
    let mut b = AudioBuffer::new(FS, 2, 200_000);
    for f in 0..200_000 {
        b.channels[0][f] = (f % 100) as f32 / 400.0;
        b.channels[1][f] = (f % 70) as f32 / 300.0;
    }
    std::fs::write(&path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let mut p = base_project();
    for id in 1..=4 {
        add_audio_track(&mut p, id, "a", 8.0);
    }
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let r = Renderer::new_shared(&p, &s, &rs);
    assert_eq!(r.streamed_clips(), 4);
    assert_eq!(workers(), 4, "one served stream per streamed clip");
    assert_eq!(pool_threads(), 4, "served by the fixed pool");

    let be = ManualBackend::default();
    let cfg = StreamConfig {
        sample_rate: FS,
        channels: 2,
        period_frames: 256,
    };
    let mut session = LiveSession::open(&be as &dyn AudioBackend, None, cfg, Some(r)).unwrap();
    session.start().unwrap();
    session.control.transport.send(Command::Play);
    {
        let cb = be.last.lock().unwrap().clone().unwrap();
        let mut cb = cb.lock().unwrap();
        let mut out = vec![0.0f32; 512];
        for _ in 0..40 {
            cb.process(&mut out, 2);
        }
    }
    // an edit while playing: the old renderer is parked, the new one takes over (4 more workers for a while)
    session
        .control
        .swap
        .submit(Renderer::new_shared(&p, &s, &rs));
    {
        let cb = be.last.lock().unwrap().clone().unwrap();
        cb.lock().unwrap().process(&mut vec![0.0f32; 512], 2);
    }
    assert!(workers() >= 4);
    assert_eq!(pool_threads(), 4, "a rebuild starts no new thread");

    // close the project
    drop(session);
    drop(be);
    let end = Instant::now() + Duration::from_secs(10);
    while workers() != 0 {
        assert!(
            Instant::now() < end,
            "{} stream workers still running after the project was closed",
            workers()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
