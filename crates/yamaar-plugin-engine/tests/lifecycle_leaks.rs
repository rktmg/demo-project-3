//! Campaign 10, Phase 5: create / use / drop a hosted plug-in many times. Nothing may accumulate: open file descriptors (the sealed
//! shared blocks, pipes), threads of the host, worker processes (no zombies), or shared-memory names. Real worker process, fixture
//! plug-in (NOT a third-party plug-in); Linux only (it reads /proc). One test per file so the counters are not disturbed.
#![cfg(target_os = "linux")]
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::time::Duration;
use yamaar_plugin_engine::{PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::vst3::process::Transport;

fn count(dir: &str) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.count())
}

fn children_of_this_process() -> usize {
    let me = std::process::id().to_string();
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter(|e| {
            std::fs::read_to_string(e.path().join("stat"))
                .ok()
                .and_then(|s| {
                    let after = s.rsplit(')').next()?.to_string();
                    let f: Vec<&str> = after.split_whitespace().collect();
                    Some(f.get(1).copied() == Some(me.as_str()))
                })
                .unwrap_or(false)
        })
        .count()
}

fn one_cycle(name: &str, blocks: usize) {
    let b = bundle(&test_dir(&format!("{name}-b")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024);
    s.hang_timeout = Duration::from_millis(600);
    let mut rp = RemoteProcessor::create(s, "Gain", false).unwrap();
    let sig = vec![0.25f32; 256];
    for _ in 0..blocks {
        let (mut l, mut r) = (sig.clone(), sig.clone());
        let _ = rp.process(&mut l, &mut r, Transport::default(), &[], &[]);
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(rp);
}

#[test]
fn twenty_create_use_drop_cycles_leave_no_descriptor_thread_process_or_shared_block_behind() {
    one_cycle("warm", 4); // warm-up: lazily created process-wide state is not a leak
    let (fd0, th0) = (count("/proc/self/fd"), count("/proc/self/task"));
    for i in 0..20 {
        one_cycle(&format!("c{}", i % 3), if i % 2 == 0 { 3 } else { 12 });
    }
    // give the reaper a moment
    std::thread::sleep(Duration::from_millis(300));
    let (fd1, th1) = (count("/proc/self/fd"), count("/proc/self/task"));
    eprintln!("lifecycle: fds {fd0} -> {fd1}, threads {th0} -> {th1}");
    assert!(fd1 <= fd0, "descriptors leaked: {fd0} -> {fd1}");
    assert!(th1 <= th0, "threads leaked: {th0} -> {th1}");
    assert_eq!(
        children_of_this_process(),
        0,
        "worker processes (or zombies) remain"
    );
    let named: usize = std::fs::read_dir("/dev/shm")
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("yamaar-link-"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(named, 0, "named shared-memory files remain");
}
