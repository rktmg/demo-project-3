//! E8 end to end: the real `LiveEngine` (transport commands, fades, loop, renderer swap) driven through the software back-end,
//! once with a long WAV streamed from disk and once with the same audio in memory. The two must agree sample for sample
//! wherever the streamed engine is not (legitimately, and visibly) in the middle of a seek.
mod common;
use common::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{AudioBackend, Command, LiveSession, StreamConfig};
use yamaar_engine::{MemorySources, RenderSettings, Renderer, StreamAsset, StreamingSources};
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::Project;

const FRAMES: usize = 420_000;

fn tmp() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-stream-live-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d.join("long.wav")
}

fn audio() -> AudioBuffer {
    let mut b = AudioBuffer::new(FS, 2, FRAMES);
    for f in 0..FRAMES {
        b.channels[0][f] = (((f * 7919) % 20011) as f32 / 10005.5 - 1.0) * 0.25;
        b.channels[1][f] = (((f * 104729 + 17) % 19997) as f32 / 9998.5 - 1.0) * 0.25;
    }
    b
}

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

struct Rig {
    be: ManualBackend,
    s: LiveSession,
}

fn open(r: Renderer<'static>) -> Rig {
    let be = ManualBackend::default();
    let cfg = StreamConfig {
        sample_rate: FS,
        channels: 2,
        period_frames: 256,
    };
    let mut s = LiveSession::open(&be as &dyn AudioBackend, None, cfg, Some(r)).unwrap();
    s.start().unwrap();
    Rig { be, s }
}

fn pull(be: &ManualBackend, frames: usize) -> Vec<f32> {
    let cb = be.last.lock().unwrap().clone().unwrap();
    let mut cb = cb.lock().unwrap();
    let mut all = vec![0.0f32; frames * 2];
    let mut done = 0;
    while done < frames {
        let n = 256.min(frames - done);
        cb.process(&mut all[done * 2..(done + n) * 2], 2);
        done += n;
    }
    all
}

struct Pair {
    streamed: Rig,
    memory: Rig,
    project: Project,
    stream_src: StreamingSources,
}

fn pair() -> Pair {
    let path = tmp();
    let b = audio();
    std::fs::write(&path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let mut m = MemorySources::new();
    m.insert("a", b);
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", FRAMES as f64 / 24000.0);
    let rs = Renderer::new_shared(&p, &s, &settings());
    assert_eq!((rs.streamed_clips(), rs.warnings.len()), (1, 0));
    Pair {
        streamed: open(rs),
        memory: open(Renderer::new_shared(&p, &m, &settings())),
        project: p,
        stream_src: s,
    }
}

impl Pair {
    fn both(&self, c: Command) {
        assert!(self.streamed.s.control.transport.send(c));
        assert!(self.memory.s.control.transport.send(c));
    }
    /// Pull `frames` from both engines in lockstep. The streamed one is paced (1024 frames, then 3 ms: about 7x real time) the
    /// way a sound card paces it, instead of draining the ring at CPU speed.
    fn run(&self, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut a, mut m) = (Vec::new(), Vec::new());
        let mut done = 0;
        while done < frames {
            let n = 1024.min(frames - done);
            a.extend(pull(&self.streamed.be, n));
            m.extend(pull(&self.memory.be, n));
            std::thread::sleep(Duration::from_millis(3));
            done += n;
        }
        (a, m)
    }
    /// Let a stopped / paused transport sit for a while so the streams get positioned and buffered at the playhead.
    fn settle(&self) {
        for _ in 0..15 {
            pull(&self.streamed.be, 256);
            pull(&self.memory.be, 256);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn assert_equal(&self, what: &str, frames: usize) {
        let (a, m) = self.run(frames);
        let first = a.iter().zip(&m).position(|(x, y)| x != y);
        assert!(
            first.is_none(),
            "{what}: streamed differs from memory at output frame {:?}",
            first.map(|i| i / 2)
        );
    }
}

#[test]
fn play_pause_resume_stop_seek_play_are_identical_to_in_memory_playback() {
    let p = pair();
    p.settle(); // stopped at 0: the stream is parked there
    p.both(Command::Play);
    p.assert_equal("play from the start", 60_000);
    p.both(Command::Pause);
    p.assert_equal("pause (fade out, then silence)", 6_000);
    p.settle(); // paused: parked at the pause position
    p.both(Command::Play);
    p.assert_equal("resume", 40_000);
    p.both(Command::Stop);
    p.assert_equal("stop", 4_000);
    p.both(Command::Seek(300_000)); // stopped: the playhead moves at once
    p.settle();
    p.both(Command::Play);
    p.assert_equal("play after seeking while stopped", 50_000);
}

#[test]
fn looping_a_streamed_clip_is_identical_to_in_memory_looping_for_many_wraps() {
    let p = pair();
    p.both(Command::LoopStart(100_000));
    p.both(Command::LoopEnd(220_000));
    p.both(Command::LoopEnabled(true));
    p.both(Command::Seek(190_000));
    p.settle();
    p.both(Command::Play);
    // 190_000 -> 220_000, then 100_000..220_000 three more times
    p.assert_equal(
        "looped playback over several wraps",
        30_000 + 3 * 120_000 + 5_000,
    );
}

#[test]
fn a_seek_during_playback_recovers_and_never_plays_wrong_audio() {
    let p = pair();
    p.settle();
    p.both(Command::Play);
    p.assert_equal("before the seek", 20_000);
    p.both(Command::Seek(350_000));
    let (a, m) = p.run(80_000);
    // while the stream repositions the streamed output may be silent; it must never be anything but the right audio or zero
    let mut silent = 0usize;
    for (i, (x, y)) in a.iter().zip(&m).enumerate() {
        assert!(
            x == y || *x == 0.0,
            "frame {}: {x} is neither {y} nor silence",
            i / 2
        );
        if x != y {
            silent += 1;
        }
    }
    assert!(
        silent / 2 < 12_000,
        "recovery took {} frames (over 250 ms)",
        silent / 2
    );
    let tail = a.len() - 2 * 30_000;
    assert!(
        a[tail..] == m[tail..],
        "after recovering the two engines agree exactly"
    );
}

#[test]
fn replacing_the_renderer_during_playback_is_seamless_when_it_is_positioned_first() {
    for drift in [0usize, 512] {
        let p = pair();
        p.settle();
        p.both(Command::Play);
        p.assert_equal("before the swap", 30_000);
        // what the app does on a project edit: build, position at the playhead, wait until buffered, hand over
        let mut r2 = Renderer::new_shared(&p.project, &p.stream_src, &settings());
        r2.park_streams(p.streamed.s.control.transport.rendered_position());
        let end = Instant::now() + Duration::from_secs(5);
        while !r2.streams_ready(4096) {
            assert!(Instant::now() < end, "new streams never became ready");
            std::thread::sleep(Duration::from_millis(1));
        }
        // the playhead moves on while the swap is queued
        let (a0, m0) = (pull(&p.streamed.be, drift), pull(&p.memory.be, drift));
        assert!(drift == 0 || a0 == m0);
        p.streamed.s.control.swap.submit(r2);
        p.assert_equal(
            &format!("after the swap (playhead drift {drift} frames)"),
            60_000,
        );
    }
}

#[test]
fn a_loop_set_before_a_renderer_swap_still_applies_to_the_new_renderer() {
    let p = pair();
    p.both(Command::LoopStart(100_000));
    p.both(Command::LoopEnd(200_000));
    p.both(Command::LoopEnabled(true));
    p.both(Command::Seek(150_000));
    p.settle();
    p.both(Command::Play);
    p.assert_equal("loop before swap", 20_000);
    let mut r2 = Renderer::new_shared(&p.project, &p.stream_src, &settings());
    r2.set_loop(Some((100_000, 200_000))); // what `EngineBridge::update_project` does before it positions the streams
    r2.park_streams(p.streamed.s.control.transport.rendered_position());
    let end = Instant::now() + Duration::from_secs(5);
    while !r2.streams_ready(4096) {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    p.streamed.s.control.swap.submit(r2);
    // the new renderer wraps seamlessly at 200_000 too: it was given the loop before it was positioned, and the engine's own
    // loop sync at swap-in then changes nothing
    p.assert_equal(
        "two more passes of the loop after the swap",
        2 * 100_000 + 10_000,
    );
}
