//! E8 rule 3: a long file must not be loaded into RAM. A counting allocator (all threads, current and peak bytes) measures
//! what playing a 3-million-frame stereo file (24 MB decoded) costs when it streams, and proves the measurement by
//! showing the in-memory path costs the whole file. One test only: the counters are process-wide.
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_engine::{MemorySources, RenderSettings, Renderer, StreamAsset, StreamingSources};
use yamaar_media::{wav, AudioBuffer, SampleFormat};

struct Tracking;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn grow(by: usize) {
    let now = CUR.fetch_add(by, Ordering::Relaxed) + by;
    PEAK.fetch_max(now, Ordering::Relaxed);
}
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        grow(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        CUR.fetch_sub(l.size(), Ordering::Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n >= l.size() {
            grow(n - l.size());
        } else {
            CUR.fetch_sub(l.size() - n, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Tracking = Tracking;

/// Peak bytes above the starting level while `f` runs.
fn peak_during<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = CUR.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    (r, PEAK.load(Ordering::Relaxed).saturating_sub(base))
}

const FRAMES: usize = 3_000_000;

#[test]
fn streaming_a_long_file_costs_a_few_megabytes_not_the_file() {
    let dir = std::env::temp_dir().join(format!("yamaar-stream-mem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.wav");
    {
        let mut b = AudioBuffer::new(FS, 2, FRAMES);
        for f in 0..FRAMES {
            b.channels[0][f] = ((f % 2003) as f32 / 1001.5 - 1.0) * 0.2;
            b.channels[1][f] = ((f % 1009) as f32 / 504.5 - 1.0) * 0.2;
        }
        std::fs::write(&path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    } // the 24 MB buffer and the 24 MB file image are freed here
    let file_bytes = std::fs::metadata(&path).unwrap().len() as usize;
    assert!(file_bytes > 24_000_000);

    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", FRAMES as f64 / 24000.0);
    let rs = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };

    // streamed: header only, ring + chunk buffers, then play from the start and from near the end
    let (_, streamed) = peak_during(|| {
        let mut s = StreamingSources::new();
        s.insert_stream("a", StreamAsset::probe(&path).unwrap());
        let mut r = Renderer::new_shared(&p, &s, &rs);
        assert_eq!(r.streamed_clips(), 1);
        let (mut l, mut rr) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
        for start in [0i64, 2_900_000] {
            r.park_streams(start);
            let end = Instant::now() + Duration::from_secs(10);
            while !r.streams_ready(4096) {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_micros(200));
            }
            let mut pos = start;
            let mut heard = false;
            for _ in 0..120 {
                while !r.streams_ready(CHUNK_FRAMES) {
                    std::thread::sleep(Duration::from_micros(100));
                }
                r.render_live(pos, CHUNK_FRAMES, &[], true, &mut l, &mut rr);
                heard |= l.iter().any(|x| *x != 0.0);
                pos += CHUNK_FRAMES as i64;
            }
            // (the second pass runs off the end of the file: its last blocks are legitimately silent)
            assert!(heard, "nothing was heard when playing from frame {start}");
        }
        assert_eq!(r.stream_health(), (0, None));
    });

    // control: the same project from memory holds the whole decoded file
    let (_, in_memory) = peak_during(|| {
        let mut m = MemorySources::new();
        m.insert("a", wav::read(&std::fs::read(&path).unwrap()).unwrap());
        let _r = Renderer::new_shared(&p, &m, &rs);
    });

    eprintln!("peak extra bytes: streamed {streamed}, in memory {in_memory}, file {file_bytes}");
    assert!(
        in_memory > 20_000_000,
        "the measurement must see the whole file when it is loaded ({in_memory})"
    );
    assert!(
        streamed < 3 * 1024 * 1024,
        "streaming used {streamed} bytes for a {file_bytes}-byte file (ring 1 MiB + buffers expected)"
    );
    assert!(streamed * 8 < in_memory);
    let _ = std::fs::remove_dir_all(&dir);
}
