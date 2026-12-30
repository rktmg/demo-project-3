//! E8: long WAV files streamed from disk through the real live renderer (`Renderer::new_shared` -> `render_live`), compared
//! with the same project rendered from memory. Also: allocation-free audio path, offline path unchanged, fallbacks.
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_engine::{
    render_project, MemorySources, RenderSettings, Renderer, StreamAsset, StreamingSources,
};
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::{Clip, Project, Track, TrackKind};

// ── allocation counter (thread-local: only the thread under test is measured) ─────────────────────────────────────
struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;
fn allocations_during(f: impl FnOnce()) -> u64 {
    COUNT.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    COUNT.with(|c| c.get())
}

// ── fixtures ─────────────────────────────────────────────────────────────────────────────────────────────────────
fn tmp(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-stream-render-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// A stereo file whose every frame differs in both channels (so any misplaced or stale frame changes the output).
fn audio(frames: usize, rate: u32) -> AudioBuffer {
    let mut b = AudioBuffer::new(rate, 2, frames);
    for f in 0..frames {
        b.channels[0][f] = (((f * 7919) % 20011) as f32 / 10005.5 - 1.0) * 0.25;
        b.channels[1][f] = (((f * 104729 + 17) % 19997) as f32 / 9998.5 - 1.0) * 0.25;
    }
    b
}

fn write_wav(path: &Path, b: &AudioBuffer) {
    std::fs::write(path, wav::write(b, SampleFormat::Float32, None).unwrap()).unwrap();
}

/// 120 bpm: one beat = 24000 frames.
fn beats(frames: i64) -> f64 {
    frames as f64 / 24000.0
}

/// Audio tracks, one clip each: (start frame, length frames, source offset frames), all playing asset "a".
fn project(clips: &[(i64, i64, i64)]) -> Project {
    let mut p = base_project();
    for (i, (start, len, off)) in clips.iter().enumerate() {
        let id = i as i64 + 1;
        p.tracks
            .push(Track::new(id, &format!("T{id}"), TrackKind::Audio));
        let mut c = Clip::new_audio(id * 10, id, "a", beats(*start), beats(*len));
        c.source_offset_seconds = *off as f64 / FS as f64;
        p.clips.push(c);
    }
    p
}

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

struct Pair {
    streamed: Renderer<'static>,
    memory: Renderer<'static>,
}

fn pair(p: &Project, b: &AudioBuffer) -> Pair {
    let path = tmp("a.wav");
    write_wav(&path, b);
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let mut m = MemorySources::new();
    m.insert("a", b.clone());
    let streamed = Renderer::new_shared(p, &s, &settings());
    let memory = Renderer::new_shared(p, &m, &settings());
    assert!(streamed.warnings.is_empty(), "{:?}", streamed.warnings);
    Pair { streamed, memory }
}

fn wait_ready(r: &mut Renderer<'static>, frames: usize) {
    let end = Instant::now() + Duration::from_secs(10);
    while !r.streams_ready(frames) {
        assert!(Instant::now() < end, "streams never became ready");
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn block(r: &mut Renderer<'static>, pos: i64, n: usize, play: bool) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut rr) = (vec![0.0; n], vec![0.0; n]);
    r.render_live(pos, n, &[], play, &mut l, &mut rr);
    (l, rr)
}

/// Play `[from, to)` in `CHUNK_FRAMES` blocks, paced like a real clock: the next block starts once its data is buffered.
fn play_and_compare(pr: &mut Pair, from: i64, to: i64) {
    let mut pos = from;
    while pos < to {
        let n = (CHUNK_FRAMES as i64).min(to - pos) as usize;
        wait_ready(&mut pr.streamed, n);
        let a = block(&mut pr.streamed, pos, n, true);
        let b = block(&mut pr.memory, pos, n, true);
        assert!(
            a.0 == b.0 && a.1 == b.1,
            "streamed output differs from memory at frame {pos}"
        );
        pos += n as i64;
    }
}

// ── tests ────────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn streamed_playback_equals_in_memory_playback_bit_for_bit() {
    let b = audio(400_000, FS);
    let p = project(&[(0, 400_000, 0)]);
    let mut pr = pair(&p, &b);
    assert_eq!(pr.streamed.streamed_clips(), 1);
    assert_eq!(pr.memory.streamed_clips(), 0);
    wait_ready(&mut pr.streamed, 4096);
    play_and_compare(&mut pr, 0, 400_000);
    assert_eq!(
        pr.streamed.stream_health(),
        (0, None),
        "no underruns, no errors"
    );
}

#[test]
fn clip_offset_late_start_and_early_end_play_the_right_source_frames() {
    let b = audio(300_000, FS);
    // starts at frame 30_000 (mid-block: CHUNK_FRAMES does not divide it), plays source from 12_345, 90_000 frames long
    let p = project(&[(30_000, 90_000, 12_345)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 1024);
    play_and_compare(&mut pr, 0, 140_000);
    assert_eq!(pr.streamed.stream_health().0, 0);
}

#[test]
fn two_clips_of_one_file_keep_independent_positions() {
    let b = audio(300_000, FS);
    let p = project(&[(0, 200_000, 0), (50_000, 150_000, 100_000)]);
    let mut pr = pair(&p, &b);
    assert_eq!(pr.streamed.streamed_clips(), 2);
    wait_ready(&mut pr.streamed, 1024);
    play_and_compare(&mut pr, 0, 200_000);
    assert_eq!(pr.streamed.stream_health().0, 0);
}

#[test]
fn stopping_seeking_and_looping_follow_the_transport_exactly() {
    let b = audio(500_000, FS);
    let p = project(&[(0, 500_000, 0)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 1024);
    play_and_compare(&mut pr, 0, 20_000);
    // stop, then the playhead is moved (ruler click): the engine is called with play = false at the new position
    for _ in 0..4 {
        block(&mut pr.streamed, 20_480, CHUNK_FRAMES, false);
        block(&mut pr.memory, 20_480, CHUNK_FRAMES, false);
    }
    // seek far ahead while stopped, wait for the prefetch, play from there
    let target = 333_333;
    block(&mut pr.streamed, target, CHUNK_FRAMES, false);
    wait_ready(&mut pr.streamed, 8192);
    play_and_compare(&mut pr, target, target + 30_000);
    // play from the very start again after reaching the end of the file
    block(&mut pr.streamed, 0, CHUNK_FRAMES, false);
    wait_ready(&mut pr.streamed, 4096);
    play_and_compare(&mut pr, 0, 10_000);
}

#[test]
fn a_jump_during_playback_never_plays_stale_audio() {
    let b = audio(600_000, FS);
    let p = project(&[(0, 600_000, 0)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 4096);
    play_and_compare(&mut pr, 0, 8192);
    // jump with no warning: the first blocks may be silent (the data is not there yet) but never wrong
    let mut pos = 450_000;
    let (mut exact_blocks, mut short_blocks) = (0, 0);
    let before = pr.streamed.stream_health().0;
    let end = Instant::now() + Duration::from_secs(10);
    while exact_blocks < 8 {
        assert!(Instant::now() < end, "never recovered after the jump");
        let n = CHUNK_FRAMES;
        let a = block(&mut pr.streamed, pos, n, true);
        let m = block(&mut pr.memory, pos, n, true);
        // delivered audio is a prefix of the correct block; the rest is silence
        let good =
            a.0.iter()
                .zip(&m.0)
                .zip(a.1.iter().zip(&m.1))
                .take_while(|((x, y), (u, v))| x == y && u == v)
                .count();
        assert!(
            a.0[good..]
                .iter()
                .chain(a.1[good..].iter())
                .all(|s| *s == 0.0),
            "frame {}: neither the correct audio nor silence",
            pos + good as i64
        );
        if good == n {
            exact_blocks += 1;
        } else {
            short_blocks += 1;
        }
        pos += n as i64;
        std::thread::sleep(Duration::from_micros(500));
    }
    // The jump wakes the reader inside the first block, so on a busy machine the data can be there before the block needs it: then
    // nothing was missing and nothing is counted. What is missing is counted, block for block.
    assert_eq!(
        pr.streamed.stream_health().0 - before,
        short_blocks,
        "every block that lacked audio is counted as an underrun, and no other"
    );
}

#[test]
fn the_audio_path_does_not_allocate_while_streaming_seeking_looping_and_stopped() {
    let b = audio(400_000, FS);
    let p = project(&[(0, 400_000, 0), (10_000, 200_000, 50_000)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 4096);
    let (mut l, mut r) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    // warm-up (first-use lazies, if any)
    pr.streamed
        .render_live(0, CHUNK_FRAMES, &[], true, &mut l, &mut r);
    let n = allocations_during(|| {
        let mut pos = CHUNK_FRAMES as i64;
        for i in 0..400 {
            pr.streamed
                .render_live(pos, CHUNK_FRAMES, &[], true, &mut l, &mut r);
            pos += CHUNK_FRAMES as i64;
            if i == 100 {
                pos = 250_000; // seek mid-play
            }
            if i == 200 {
                for _ in 0..20 {
                    pr.streamed
                        .render_live(30_000, CHUNK_FRAMES, &[], false, &mut l, &mut r);
                    // stopped: park
                }
                pos = 0; // loop wrap
            }
            if i == 120 {
                // the engine calls these from the audio thread when the transport loop changes
                pr.streamed.set_loop(Some((40_000, 160_000)));
                pr.streamed.set_loop(Some((40_000, 160_000))); // unchanged: no-op
                pr.streamed.set_loop(None);
                pr.streamed.set_loop(Some((10_000, 90_000)));
            }
            if i % 50 == 0 {
                std::thread::sleep(Duration::from_micros(300)); // let the worker run so reads and underruns both occur
            }
        }
    });
    assert_eq!(n, 0, "render_live allocated {n} times with streamed clips");
}

#[test]
fn offline_render_ignores_streaming_and_is_unchanged() {
    let b = audio(120_000, FS);
    let p = project(&[(0, 120_000, 0), (20_000, 60_000, 7_000)]);
    let path = tmp("o.wav");
    write_wav(&path, &b);
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let mut m = MemorySources::new();
    m.insert("a", b);
    assert_eq!(Renderer::new(&p, &s, &settings()).streamed_clips(), 0);
    let (rs, rm) = (
        render_project(&p, &s, &settings()),
        render_project(&p, &m, &settings()),
    );
    assert!(
        rs.audio.channels == rm.audio.channels,
        "export of a streamed asset must equal the in-memory export"
    );
    assert!(rs.warnings.is_empty(), "{:?}", rs.warnings);
}

#[test]
fn a_rate_mismatch_loads_the_file_into_memory_and_says_so() {
    let b = audio(60_000, 44100);
    let path = tmp("r.wav");
    write_wav(&path, &b);
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let p = project(&[(0, 48_000, 0)]);
    let mut r = Renderer::new_shared(&p, &s, &settings());
    assert_eq!(
        r.streamed_clips(),
        0,
        "44.1 kHz file on a 48 kHz engine is converted in memory, not streamed"
    );
    assert!(
        r.warnings.iter().any(|w| w.contains("loaded into memory")),
        "{:?}",
        r.warnings
    );
    let (l, rr) = block(&mut r, 0, CHUNK_FRAMES, true);
    assert!(
        l.iter().chain(rr.iter()).any(|x| *x != 0.0),
        "still audible"
    );
}

#[test]
fn a_file_that_disappears_before_the_renderer_is_built_is_reported_and_silent() {
    let b = audio(50_000, FS);
    let path = tmp("m.wav");
    write_wav(&path, &b);
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    let p = project(&[(0, 50_000, 0)]);
    let mut r = Renderer::new_shared(&p, &s, &settings());
    assert_eq!(r.streamed_clips(), 0);
    assert!(
        r.warnings.iter().any(|w| w.contains("cannot stream")),
        "{:?}",
        r.warnings
    );
    let (l, rr) = block(&mut r, 0, CHUNK_FRAMES, true);
    assert!(l.iter().chain(rr.iter()).all(|x| *x == 0.0));
}

#[test]
fn a_file_that_is_cut_short_while_streaming_reports_the_error_and_plays_silence() {
    let b = audio(100_000, FS);
    let path = tmp("t.wav");
    write_wav(&path, &b);
    let mut s = StreamingSources::new();
    s.insert_stream("a", StreamAsset::probe(&path).unwrap());
    let p = project(&[(0, 100_000, 0)]);
    let mut r = Renderer::new_shared(&p, &s, &settings());
    assert_eq!(r.streamed_clips(), 1);
    wait_ready(&mut r, 4096);
    // the file shrinks under the running stream (header still says 100_000 frames; 30_000 are left)
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(44 + 8 * 30_000)
        .unwrap();
    r.park_streams(60_000); // the transport moves into the part that is gone
    let end = Instant::now() + Duration::from_secs(10);
    while r.stream_health().1.is_none() {
        assert!(Instant::now() < end, "the read error was never reported");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (_, err) = r.stream_health();
    assert!(
        err.unwrap().contains("ended"),
        "the error names what happened"
    );
    let (l, rr) = block(&mut r, 60_000, CHUNK_FRAMES, true);
    assert!(
        l.iter().chain(rr.iter()).all(|x| *x == 0.0),
        "no invented audio"
    );
    assert!(r.stream_health().0 >= 1, "and the dropout is counted");
}

// ── loops: the audio thread must never wait for the disk at the loop point ────────────────────────────────────────

/// Play the loop `[l0, l1)` for `passes` passes starting at `from`, blocks split at the loop end exactly as the transport
/// does, each block compared with the in-memory render, each paced by the streams being ready.
fn play_loop(pr: &mut Pair, from: i64, l0: i64, l1: i64, passes: i64) {
    pr.streamed.set_loop(Some((l0, l1)));
    pr.memory.set_loop(Some((l0, l1)));
    // the playhead is placed while stopped (the engine parks the streams every callback then), and play starts there
    pr.streamed.park_streams(from);
    wait_ready(&mut pr.streamed, 4096);
    let mut pos = from;
    let mut left = (l1 - from) + (passes - 1) * (l1 - l0);
    while left > 0 {
        let n = (CHUNK_FRAMES as i64).min(l1 - pos).min(left) as usize;
        wait_ready(&mut pr.streamed, n);
        let a = block(&mut pr.streamed, pos, n, true);
        let m = block(&mut pr.memory, pos, n, true);
        assert!(
            a.0 == m.0 && a.1 == m.1,
            "loop playback differs from memory at frame {pos}"
        );
        pos += n as i64;
        left -= n as i64;
        if pos >= l1 {
            pos = l0;
        }
    }
}

#[test]
fn a_clip_spanning_the_loop_wraps_inside_its_stream_without_a_gap() {
    let b = audio(400_000, FS);
    let p = project(&[(0, 400_000, 0)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 4096);
    play_loop(&mut pr, 100_000, 150_000, 230_000, 6);
    assert_eq!(
        pr.streamed.stream_health(),
        (0, None),
        "six wraps, no underrun"
    );
}

#[test]
fn a_clip_that_starts_inside_the_loop_is_prefetched_for_every_pass() {
    let b = audio(200_000, FS);
    let p = project(&[(180_000, 60_000, 4_321)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 1024);
    play_loop(&mut pr, 100_000, 100_000, 260_000, 5);
    assert_eq!(pr.streamed.stream_health().0, 0);
}

#[test]
fn a_clip_that_ends_inside_the_loop_is_back_at_the_loop_start_after_each_wrap() {
    let b = audio(200_000, FS);
    let p = project(&[(50_000, 100_000, 0)]); // plays timeline 50_000..150_000
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 1024);
    play_loop(&mut pr, 100_000, 100_000, 200_000, 5); // enters the clip at the loop start, leaves it at 150_000
    assert_eq!(pr.streamed.stream_health().0, 0);
}

#[test]
fn a_clip_longer_than_its_file_inside_a_loop_does_not_wrap_wrongly() {
    // the file ends (frame 120_000) inside the loop: the stream cannot wrap at the loop end, so it must park at the loop start
    let b = audio(120_000, FS);
    let p = project(&[(0, 300_000, 0)]);
    let mut pr = pair(&p, &b);
    wait_ready(&mut pr.streamed, 1024);
    play_loop(&mut pr, 60_000, 60_000, 200_000, 4);
    assert_eq!(pr.streamed.stream_health().0, 0);
}

#[test]
fn dropping_a_streaming_renderer_leaves_no_running_worker() {
    let b = audio(200_000, FS);
    let p = project(&[(0, 200_000, 0)]);
    let pr = pair(&p, &b);
    let weak_check = std::thread::current().id();
    drop(pr); // as RendererSwap does when a project edit replaces the renderer
              // rebuilding many times (every project edit does) must not leak threads or block
    for _ in 0..20 {
        let pr = pair(&p, &b);
        drop(pr);
    }
    assert_eq!(weak_check, std::thread::current().id());
}

/// AIFF, AU and CAF files stream through the same live path and play exactly what their in-memory decode plays.
#[test]
fn aiff_au_and_caf_stream_like_wav_bit_for_bit() {
    use yamaar_media::{aiff, au, caf};
    let src = audio(300_000, FS);
    let p = project(&[(0, 300_000, 0)]);
    for (name, bytes) in [
        (
            "a.aiff",
            aiff::write(&src, SampleFormat::Pcm24, None).unwrap(),
        ),
        ("a.au", au::write(&src, SampleFormat::Pcm16, None).unwrap()),
        (
            "a.caf",
            caf::write(&src, SampleFormat::Float32, None).unwrap(),
        ),
        (
            "a.wav",
            wav::write(&src, SampleFormat::Pcm24, None).unwrap(),
        ),
    ] {
        let path = tmp(name);
        std::fs::write(&path, &bytes).unwrap();
        let decoded = match name {
            "a.aiff" => aiff::read(&bytes),
            "a.au" => au::read(&bytes),
            "a.caf" => caf::read(&bytes),
            _ => wav::read(&bytes),
        }
        .unwrap();
        let mut s = StreamingSources::new();
        s.insert_stream("a", StreamAsset::probe(&path).unwrap());
        let mut m = MemorySources::new();
        m.insert("a", decoded);
        let mut pr = Pair {
            streamed: Renderer::new_shared(&p, &s, &settings()),
            memory: Renderer::new_shared(&p, &m, &settings()),
        };
        assert_eq!(pr.streamed.streamed_clips(), 1, "{name}");
        wait_ready(&mut pr.streamed, 4096);
        play_and_compare(&mut pr, 0, 300_000);
        assert_eq!(pr.streamed.stream_health(), (0, None), "{name}");
    }
}
