//! CP09q: the futex wake / wait on the shared-memory link. Two mappings of one file in two threads stand in for the two
//! processes (a futex on a shared mapping works the same way across processes; the real worker is exercised by the
//! plug-in engine tests). Linux only. The timing numbers are measurements of THIS machine and are printed, not asserted tightly.
use std::sync::atomic::Ordering::*;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_shm::link::*;

const CFG: Config = Config {
    slots: 2,
    max_frames: 64,
    max_events: 4,
    max_points: 4,
};

fn pair(tag: &str) -> (Arc<Link>, Arc<Link>) {
    let p = std::env::temp_dir().join(format!("yamaar-futex-{}-{tag}", std::process::id()));
    let a = Link::create(&p, CFG).unwrap();
    let b = Link::open(a.path()).unwrap();
    a.unlink();
    (Arc::new(a), Arc::new(b))
}

/// Worker thread: waits for `W_CMD_SEQ` to move (as the real worker does), answers through `W_ACK_SEQ` and wakes the host.
fn worker(link: Arc<Link>, futex: bool) -> std::thread::JoinHandle<u32> {
    std::thread::spawn(move || {
        let mut answered = 0u32;
        loop {
            let bell = link.word(W_BELL).load(Acquire);
            if link.word(W_STOP).load(Acquire) != 0 {
                return answered;
            }
            let seq = link.word(W_CMD_SEQ).load(Acquire);
            if seq != link.word(W_ACK_SEQ).load(Relaxed) {
                link.word(W_ACK_SEQ).store(seq, Release);
                if futex {
                    link.wake_word(W_ACK_SEQ);
                }
                answered += 1;
                continue;
            }
            if futex {
                link.wait_bell(bell, Duration::from_millis(5));
            } else {
                std::thread::sleep(Duration::from_micros(100)); // what the worker did before CP09q
            }
        }
    })
}

/// One command and its answer, the way `RemoteProcessor::command_ref` does it.
fn round_trip(host: &Link, seq: u32, futex: bool) -> Duration {
    let t = Instant::now();
    host.word(W_CMD_SEQ).store(seq, Release);
    if futex {
        host.ring_bell();
    }
    loop {
        let ack = host.word(W_ACK_SEQ).load(Acquire);
        if ack == seq {
            return t.elapsed();
        }
        if futex {
            host.wait_word(W_ACK_SEQ, ack, Duration::from_millis(2));
        } else {
            std::thread::sleep(Duration::from_micros(200));
        }
        assert!(t.elapsed() < Duration::from_secs(5), "no answer");
    }
}

fn stats(mut v: Vec<Duration>) -> (f64, f64, f64) {
    v.sort();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    (
        us(v[v.len() / 2]),
        us(v[v.len() * 99 / 100]),
        us(*v.last().unwrap()),
    )
}

#[test]
fn wake_latency_is_measured_for_the_old_polling_and_the_futex() {
    let mut report = Vec::new();
    for futex in [false, true] {
        let (host, w) = pair(if futex { "lat-f" } else { "lat-p" });
        let t = worker(w.clone(), futex);
        let mut times = Vec::new();
        for i in 1..=1500u32 {
            times.push(round_trip(&host, i, futex));
            std::thread::sleep(Duration::from_micros(300)); // let the worker go back to sleep
        }
        host.word(W_STOP).store(1, Release);
        host.ring_bell();
        assert_eq!(t.join().unwrap(), 1500);
        let (p50, p99, max) = stats(times);
        report.push((futex, p50, p99, max));
        eprintln!(
            "WAKE-LATENCY {}: p50 {p50:.1} us, p99 {p99:.1} us, max {max:.1} us (1500 command round trips)",
            if futex { "futex  " } else { "polling" }
        );
    }
    // the futex path answers faster in the middle of the distribution than 100 us polling plus 200 us polling
    assert!(report[1].1 < report[0].1, "{report:?}");
}

#[test]
fn no_wakeup_is_lost_under_a_hard_stress_of_back_to_back_commands() {
    let (host, w) = pair("stress");
    let t = worker(w, true);
    let t0 = Instant::now();
    let n = 20_000u32;
    for i in 1..=n {
        // no pause at all: the worker is sometimes awake, sometimes just going to sleep
        round_trip(&host, i, true);
    }
    assert!(
        t0.elapsed() < Duration::from_secs(20),
        "{:?} for {n} commands: a lost wakeup would cost a 5 ms timeout each",
        t0.elapsed()
    );
    host.word(W_STOP).store(1, Release);
    host.ring_bell();
    assert_eq!(t.join().unwrap(), n);
}

#[test]
fn a_sleeping_worker_stops_at_once_on_shutdown_and_a_wait_without_a_bell_is_bounded() {
    let (host, w) = pair("stop");
    let t = worker(w.clone(), true);
    std::thread::sleep(Duration::from_millis(50)); // it is asleep now
    let t0 = Instant::now();
    host.word(W_STOP).store(1, Release);
    host.ring_bell();
    t.join().unwrap();
    assert!(
        t0.elapsed() < Duration::from_millis(40),
        "the shutdown woke the sleeper: {:?}",
        t0.elapsed()
    );
    // with nobody ringing, a wait ends at its timeout (never unbounded) and does not return at once
    let seen = w.word(W_BELL).load(Acquire);
    let t1 = Instant::now();
    w.wait_bell(seen, Duration::from_millis(20));
    let waited = t1.elapsed();
    assert!(
        waited >= Duration::from_millis(15) && waited < Duration::from_millis(200),
        "{waited:?}"
    );
    // a bell that rang after `seen` was read ends the wait immediately
    host.ring_bell();
    let t2 = Instant::now();
    w.wait_bell(seen, Duration::from_secs(5));
    assert!(t2.elapsed() < Duration::from_millis(100));
}

#[test]
fn the_host_makes_no_wake_call_while_the_worker_is_awake() {
    let (host, _w) = pair("nowake");
    // W_WAITING is 0: the bell only counts (an atomic add), nothing is woken
    let b0 = host.word(W_BELL).load(Acquire);
    for _ in 0..1000 {
        host.ring_bell();
    }
    assert_eq!(host.word(W_BELL).load(Acquire), b0.wrapping_add(1000));
    assert_eq!(host.word(W_WAITING).load(Acquire), 0);
}
