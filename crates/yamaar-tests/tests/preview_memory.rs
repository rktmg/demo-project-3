//! E8 / waveform and Browser-preview memory: a long PCM file is not decoded into RAM for its length, its waveform or its
//! preview. A counting allocator (all threads, peak above the starting level) measures each step; the control shows that the
//! full decode of the same file costs the whole file. One test only: the counters are process-wide.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use yamaar_audio_io::manual::ManualBackend;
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

fn peak_during<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = CUR.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    (r, PEAK.load(Ordering::Relaxed).saturating_sub(base))
}

const FRAMES: usize = 3_000_000;

#[test]
fn length_waveform_and_preview_of_a_long_file_cost_megabytes_not_the_file() {
    let dir = std::env::temp_dir().join(format!("yamaar-preview-mem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.wav");
    {
        let mut b = AudioBuffer::new(48000, 2, FRAMES);
        for f in 0..FRAMES {
            b.channels[0][f] = ((f % 2003) as f32 / 1001.5 - 1.0) * 0.2;
            b.channels[1][f] = ((f % 1009) as f32 / 504.5 - 1.0) * 0.2;
        }
        std::fs::write(&path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    }
    let file_bytes = std::fs::metadata(&path).unwrap().len() as usize;
    assert!(file_bytes > 24_000_000);
    let limit = 3 * 1024 * 1024;

    let (info, used) = peak_during(|| yamaar_app::assets::audio_info(&path).unwrap());
    assert_eq!(
        (info.frames, info.sample_rate, info.channels),
        (FRAMES, 48000, 2)
    );
    assert!(used < 64 * 1024, "audio_info used {used} bytes");

    let (pk, used) = peak_during(|| {
        yamaar_media::peaks::peaks_of_file(&path, yamaar_media::peaks::PEAKS).unwrap()
    });
    assert_eq!(pk.peaks.len(), yamaar_media::peaks::PEAKS);
    assert!(used < limit, "the waveform scan used {used} bytes");

    // the Browser preview: header, project, engine and the streamed clip (the live renderer is built with a stream)
    let be = ManualBackend::default();
    let (prev, used) = peak_during(|| {
        yamaar_app::preview::Preview::start_on(&be, None, 48000, 256, path.to_str().unwrap(), 1.0)
    });
    let _prev = prev.expect("the preview starts");
    assert!(
        used < limit,
        "starting the preview used {used} bytes for a {file_bytes}-byte file"
    );

    // control: the full decode holds the whole file
    let (_, full) = peak_during(|| yamaar_app::assets::read_audio(&path).unwrap());
    eprintln!("peak extra bytes: info/peaks/preview all under {limit}; full decode {full}; file {file_bytes}");
    assert!(
        full > 20_000_000,
        "the measurement must see a full decode ({full})"
    );
    drop(_prev);
    let _ = std::fs::remove_dir_all(&dir);
}
