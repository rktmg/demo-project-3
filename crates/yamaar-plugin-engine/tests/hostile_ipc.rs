//! Campaign 10 (security, S-3): a hostile plug-in worker. The real worker runs the real fixture plug-in; meanwhile this test plays the
//! part of a compromised worker and scribbles over the shared block (every header word, slot, audio buffer and blob) with nasty values
//! while the host keeps processing audio. The host must neither crash nor hang, must keep every `process` call short, must not
//! pass NaN / infinity on to the mixer, and must still shut the worker down in bounded time. REAL worker process, REAL shared memory,
//! fixture plug-in (not a third-party plug-in); Linux only (it finds the sealed block through /proc/self/fd).
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_plugin_engine::{PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::vst3::process::Transport;
use yamaar_shm::Mapping;

const BLOCK: usize = 256;

fn shared_block() -> std::path::PathBuf {
    for e in std::fs::read_dir("/proc/self/fd").unwrap().flatten() {
        if let Ok(t) = std::fs::read_link(e.path()) {
            if t.to_string_lossy().contains("memfd:yamaar-link") {
                return e.path();
            }
        }
    }
    panic!("the host has no shared block open");
}

/// Each of these tests looks for the shared block of this process.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The size of one of the 8 slots, as `link.rs` lays them out for a live plug-in (1024 frames, 1024 events, 512 points).
fn slot_bytes(total: usize) -> usize {
    let one = 64 + 4 * 4 * 1024 + 16 * (1024 + 512 + yamaar_shm::link::OUT_EVENT_CAP);
    let one = one.next_multiple_of(64);
    let rest = 4096 + yamaar_shm::link::EDIT_RECORDS * 16 + yamaar_shm::link::BLOB_BYTES;
    assert_eq!(
        (rest + 8 * one).next_multiple_of(16 << 10),
        total,
        "the layout changed"
    );
    one
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Only the audio is spoiled, so nothing else gives the worker away: every block of it has to become silence and be reported.
#[test]
fn audio_that_is_spoiled_in_the_shared_memory_becomes_silence() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let b = bundle(&test_dir("spoiled-b"), "Fixture");
    let s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024);
    let mut rp = RemoteProcessor::create(s, "Gain", false).unwrap();
    let map = Mapping::open(&shared_block()).unwrap();
    for (n, nasty) in [f32::NAN, f32::INFINITY, f32::MAX, -1.0e7]
        .into_iter()
        .enumerate()
    {
        let (mut loud, mut reported) = (0, false);
        for _ in 0..40 {
            let (mut l, mut r) = (vec![0.5; BLOCK], vec![0.5; BLOCK]);
            let _ = rp.process(&mut l, &mut r, Transport::default(), &[], &[]);
            std::thread::sleep(Duration::from_millis(3)); // the worker is done with the block
                                                          // the slots' audio: after the header and each slot's 64 bytes, two channels of 1024 frames
            for slot in 0..8 {
                for ch in 0..2 {
                    let at = 4096 + slot * slot_bytes(map.len()) + 64 + ch * 4096;
                    map.write_f32s(at + 40, &[nasty]);
                }
            }
            let all = l.iter().chain(&r);
            loud += all.filter(|v| !v.is_finite() || v.abs() > 1.0e6).count();
            reported |= rp.take_problem();
        }
        assert_eq!(loud, 0, "case {n}: {nasty} reached the mixer");
        assert!(reported, "case {n}: nobody was told");
    }
}

#[test]
fn a_worker_that_scribbles_over_the_shared_memory_cannot_crash_hang_or_poison_the_host() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let b = bundle(&test_dir("hostile-ipc-b"), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024);
    s.hang_timeout = Duration::from_millis(400);
    s.command_timeout = Duration::from_secs(5);
    let mut rp = RemoteProcessor::create(s, "Gain", false).unwrap();
    // healthy first
    let sig: Vec<f32> = (0..BLOCK).map(|i| (i as f32 * 0.02).sin() * 0.5).collect();
    for _ in 0..8 {
        let (mut l, mut r) = (sig.clone(), sig.clone());
        let _ = rp.process(&mut l, &mut r, Transport::default(), &[], &[]);
        std::thread::sleep(Duration::from_millis(3));
    }
    let map = Mapping::open(&shared_block()).unwrap();
    let words = map.len() / 4;
    let stop = Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    let vandal = std::thread::spawn(move || {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let nasty = [
            0u32,
            1,
            2,
            0x7fc0_0000,
            0x7f80_0000,
            0xff80_0000,
            0x7fff_ffff,
            0x8000_0000,
            u32::MAX,
        ];
        let mut writes = 0u64;
        while !st.load(Relaxed) {
            let w = (rng.next() as usize) % words;
            let v = if rng.next().is_multiple_of(2) {
                nasty[(rng.next() as usize) % nasty.len()]
            } else {
                rng.next() as u32
            };
            map.u32_at(w * 4).store(v, Relaxed);
            writes += 1;
            if writes.is_multiple_of(64) {
                std::thread::yield_now();
            }
        }
        writes
    });
    let mut worst = Duration::ZERO;
    let mut bad_samples = 0usize;
    let mut times = Vec::new();
    let t_end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < t_end {
        let (mut l, mut r) = (sig.clone(), sig.clone());
        let t = Instant::now();
        let _ = rp.process(&mut l, &mut r, Transport::default(), &[], &[]);
        let d = t.elapsed();
        times.push(d);
        worst = worst.max(d);
        bad_samples += l
            .iter()
            .chain(r.iter())
            .filter(|v| !v.is_finite() || v.abs() > 1.0e6)
            .count();
        std::thread::sleep(Duration::from_millis(2));
    }
    stop.store(true, Relaxed);
    let writes = vandal.join().unwrap();
    times.sort();
    let p = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    eprintln!(
        "hostile ipc: {} blocks, {writes} hostile writes, p50 {:?} p99 {:?} max {worst:?}, bad samples {bad_samples}",
        times.len(),
        p(0.5),
        p(0.99)
    );
    assert!(
        worst < Duration::from_millis(100),
        "one process call took {worst:?}: the audio thread can be stalled by the worker"
    );
    assert_eq!(
        bad_samples, 0,
        "NaN / infinity / huge samples reached the mixer"
    );
    let t = Instant::now();
    drop(rp);
    assert!(
        t.elapsed() < Duration::from_secs(4),
        "shutdown took {:?}",
        t.elapsed()
    );
}
