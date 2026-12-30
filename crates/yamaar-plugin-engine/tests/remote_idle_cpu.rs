//! CP09q: what an idle plug-in worker costs. A worker that waits for work (futex) uses no CPU while nothing is published; one
//! that polls every 100 us does. Measured from /proc (utime + stime of the worker process), Linux only, this machine.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::time::Duration;
use yamaar_plugin_engine::{RemoteProcessor, RemoteSettings};

/// utime + stime of `pid` in clock ticks (100 per second on Linux).
fn ticks(pid: u32) -> u64 {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    // the command name is in parentheses and may hold spaces: fields count from after the last ')'
    let rest = &s[s.rfind(')').unwrap() + 2..];
    let f: Vec<&str> = rest.split(' ').collect();
    f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
}

#[test]
fn an_idle_worker_uses_almost_no_cpu() {
    let b = bundle(&test_dir("idle-b"), "Fixture");
    let rp = RemoteProcessor::create(
        RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024),
        "Gain",
        false,
    )
    .unwrap();
    let pid = rp.worker_pid();
    std::thread::sleep(Duration::from_millis(500)); // start-up work is over
    let (t0, w0) = (ticks(pid), std::time::Instant::now());
    std::thread::sleep(Duration::from_secs(4));
    let used = ticks(pid) - t0;
    let secs = w0.elapsed().as_secs_f64();
    let pct = used as f64 / 100.0 / secs * 100.0;
    eprintln!("IDLE-CPU worker pid {pid}: {used} ticks in {secs:.2} s = {pct:.2} % of one core");
    assert!(pct < 1.0, "an idle worker must not poll: {pct:.2} %");
}
