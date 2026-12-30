//! CP09f real-time measurements of the out-of-process audio path (the application side). Fixture plug-in, this machine, a
//! busy test process: numbers are evidence for THIS run, not a guarantee for other machines or plug-ins.
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};
use yamaar_plugin_engine::{PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::midi::MidiEvent;
use yamaar_plugin_host::vst3::process::Transport;

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

#[test]
fn the_audio_path_allocates_nothing_and_its_time_is_measured() {
    let b = bundle(&test_dir("rt-b"), "Fixture");
    let mut rp = RemoteProcessor::create(
        RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024),
        "Gain",
        false,
    )
    .unwrap();
    let ev = [
        MidiEvent::note_on(10, 0, 60, 100),
        MidiEvent::control_change(20, 0, 1, 64),
    ];
    let (mut l, mut r) = (vec![0.1f32; 512], vec![0.1f32; 512]);
    for _ in 0..50 {
        let _ = rp.process(&mut l, &mut r, Transport::default(), &ev, &[]); // warm up
        std::thread::sleep(Duration::from_millis(2));
    }
    let n = 3000;
    let mut times = Vec::with_capacity(n);
    let mut allocs = 0u64;
    for i in 0..n {
        let t = Instant::now();
        COUNT.with(|c| c.set(0));
        ARMED.with(|a| a.set(true));
        let _ = rp.process(
            &mut l,
            &mut r,
            Transport::default(),
            if i % 7 == 0 { &ev } else { &[] },
            &[],
        );
        ARMED.with(|a| a.set(false));
        allocs += COUNT.with(|c| c.get());
        times.push(t.elapsed().as_nanos() as u64);
        if i % 4 == 0 {
            std::thread::sleep(Duration::from_millis(1)); // the worker keeps up at this cadence
        }
    }
    assert_eq!(allocs, 0, "the audio thread allocated");
    times.sort_unstable();
    let p = |q: f64| times[((times.len() - 1) as f64 * q) as usize] as f64 / 1000.0;
    let st = rp.backend_stats().unwrap();
    let report = format!(
        "blocks={n} frames/block=512 rate={FS}\nprocess() time us: p50={:.1} p99={:.1} p99.9={:.1} max={:.1}\nblock budget at {FS} Hz: {:.0} us\nunderruns={} saturated={} allocations_on_audio_thread={allocs}\n",
        p(0.5),
        p(0.99),
        p(0.999),
        p(1.0),
        512.0 / FS as f64 * 1e6,
        st.underruns,
        st.saturated,
    );
    eprintln!("{report}");
    if let Ok(dir) = std::env::var("YAMAAR_EVIDENCE_DIR") {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(std::path::Path::new(&dir).join("remote-rt.txt"), &report);
    }
    // loose bound: the audio side only copies and publishes; a median far above a block would mean it waits on the worker
    assert!(
        p(0.5) < 512.0 / FS as f64 * 1e6 / 2.0,
        "median process() time is above half a block: {}",
        p(0.5)
    );
}
