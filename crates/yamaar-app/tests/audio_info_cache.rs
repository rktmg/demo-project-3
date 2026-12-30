//! The audio metadata cache (`assets::audio_info`): one placement asks for a file's rate, length and channel count
//! several times, and a compressed file has to be decoded before any of that is known. The answer is therefore worked
//! out once per file and kept, and `prewarm_audio_info` fills the same cache from a background thread so a drag does not
//! make the interface wait. AUTOMATED unit tests (no audio hardware).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use yamaar_app::assets;

/// The cache belongs to the whole process and every test here starts by emptying it. Run side by side they emptied it for each
/// other in the middle of a test, so each one holds this until it ends (also when another one failed).
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn fixture(n: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yamaar-media/tests/fixtures/codec")
        .join(n)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-infocache-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_same_file_is_read_once_and_then_answered_from_the_cache() {
    let _alone = alone();
    let p = fixture("m44s.mp3");
    assert!(p.is_file(), "the fixture exists");
    assets::clear_audio_info_cache();
    let first = assets::audio_info(&p).expect("decodes");
    assert!(first.sample_rate > 0 && first.frames > 0);
    assert!(assets::audio_info_ready(&p), "the answer is now known");
    let t = Instant::now();
    for _ in 0..50 {
        let again = assets::audio_info(&p).expect("decodes");
        assert_eq!(
            (again.sample_rate, again.frames, again.channels),
            (first.sample_rate, first.frames, first.channels),
            "the cached answer is the same answer"
        );
    }
    // 50 cached answers are a map lookup each: far below one decode of the same file
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(ms < 50.0, "50 cached answers took {ms:.1} ms");
}

#[test]
fn a_file_that_cannot_be_read_is_refused_every_time_and_is_not_decoded_again() {
    let _alone = alone();
    let d = tmp("bad");
    let p = d.join("broken.mp3");
    std::fs::write(&p, b"this is not audio").unwrap();
    assets::clear_audio_info_cache();
    assert!(assets::audio_info(&p).is_err(), "refused");
    assert!(assets::audio_info(&p).is_err(), "refused again");
    assert!(
        assets::audio_info_ready(&p),
        "the refusal is remembered too, so the file is not read again"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn replacing_the_file_gives_the_new_files_answer() {
    let _alone = alone();
    let d = tmp("changed");
    let p = d.join("a.wav");
    std::fs::copy(fixture("w_s16.wav"), &p).unwrap();
    assets::clear_audio_info_cache();
    let first = assets::audio_info(&p).expect("reads");
    let stereo = assets::audio_info(&fixture("w_s16.wav")).expect("reads");
    assert_eq!(first.channels, stereo.channels);
    // a different file under the same name: its length and modification time differ, so the cache key differs
    std::thread::sleep(std::time::Duration::from_millis(10));
    std::fs::copy(fixture("w_s24_mono.wav"), &p).unwrap();
    let mono = assets::audio_info(&fixture("w_s24_mono.wav")).expect("reads");
    assert_ne!(mono.channels, stereo.channels, "the fixtures differ");
    let second = assets::audio_info(&p).expect("reads the replacement");
    assert_eq!(
        second.channels, mono.channels,
        "a replaced file is read again, not answered from the old key"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn prewarming_fills_the_cache_in_the_background_and_starts_one_job_per_file() {
    let _alone = alone();
    let p = fixture("m44s.mp3");
    assets::clear_audio_info_cache();
    // several asks while it is running do not start several decodes
    for _ in 0..8 {
        assets::prewarm_audio_info(&p);
    }
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    while !assets::audio_info_ready(&p) && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        assets::audio_info_ready(&p),
        "the background probe filled the cache"
    );
    assert!(
        !assets::audio_info_pending(&p),
        "and it is no longer running"
    );
    // the interface's own call now costs nothing
    let t = Instant::now();
    assets::audio_info(&p).expect("decodes");
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(ms < 20.0, "the prepared answer took {ms:.1} ms");
}

#[test]
fn prewarming_a_file_that_does_not_exist_does_nothing_and_never_blocks() {
    let _alone = alone();
    let p = tmp("missing").join("nope.wav");
    assets::clear_audio_info_cache();
    assets::prewarm_audio_info(&p);
    assert!(!assets::audio_info_pending(&p));
    assert!(assets::audio_info(&p).is_err());
}
