//! Callback → blocking-reader hand-off for capture back-ends whose API *pushes* audio from its own thread (macOS AudioQueue).
//! `CaptureStream` wants a blocking `Source`; the device thread calls `push`, the capture thread calls `pop_exact`.
//!
//! LOCK-FREE (Campaign 8; the earlier version took a `Mutex` the reader also took, a priority-inversion risk on a real-time
//! audio thread): a bounded single-producer / single-consumer ring of `f32` stored as `AtomicU32` bits, indexed by two
//! monotonic counters. `push` (the device thread) never locks, never allocates, never waits for the reader, never wakes it
//! (no condition variable): it writes the samples that fit (Relaxed), publishes them with one `Release` store of the tail,
//! and counts what did not fit as an over-run. The reader (a normal thread) polls with short sleeps up to its timeout.
//! `clear` is consumer-side: it advances the head with a compare-and-swap, and a `pop_exact` whose head moved under it
//! (a clear, or a producer that reused the cells) discards what it copied and tries again, so a restarted stream never
//! delivers old samples and a torn copy is never returned.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Handoff {
    cells: Box<[AtomicU32]>,
    /// Samples published by the producer (monotonic); only the producer stores it.
    tail: AtomicU64,
    /// Samples consumed or discarded (monotonic); advanced by the reader and by `clear`, always by compare-and-swap.
    head: AtomicU64,
    dropped: AtomicU64,
}

/// What `pop_exact` reports besides the audio.
#[derive(Debug, PartialEq, Eq)]
pub enum Popped {
    /// Filled; `dropped` samples were lost to over-runs since the previous successful pop.
    Filled { dropped: u64 },
    /// The device delivered nothing in time.
    TimedOut,
}

/// How long the reader sleeps between looks at the ring (it is not a real-time thread; one look costs two atomic loads).
const POLL: Duration = Duration::from_micros(250);

impl Handoff {
    pub fn new(capacity_samples: usize) -> Handoff {
        Handoff {
            cells: (0..capacity_samples).map(|_| AtomicU32::new(0)).collect(),
            tail: AtomicU64::new(0),
            head: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    fn cap(&self) -> u64 {
        self.cells.len() as u64
    }

    /// Device side (ONE producer). Keeps what fits, counts the rest as dropped. Wait-free: no lock, no allocation, no wake-up.
    pub fn push(&self, samples: &[f32]) {
        let cap = self.cap();
        let tail = self.tail.load(Ordering::Relaxed); // only this thread stores it
        let head = self.head.load(Ordering::Acquire);
        let room = cap.saturating_sub(tail.wrapping_sub(head).min(cap));
        let n = (room as usize).min(samples.len());
        for (i, v) in samples[..n].iter().enumerate() {
            self.cells[((tail + i as u64) % cap.max(1)) as usize]
                .store(v.to_bits(), Ordering::Relaxed);
        }
        if n > 0 {
            self.tail.store(tail + n as u64, Ordering::Release);
        }
        if n < samples.len() {
            self.dropped
                .fetch_add((samples.len() - n) as u64, Ordering::Relaxed);
        }
    }

    /// Reader side (ONE reader thread). Waits up to `timeout` for `out.len()` samples, then fills `out` completely.
    pub fn pop_exact(&self, out: &mut [f32], timeout: Duration) -> Popped {
        let want = out.len() as u64;
        let cap = self.cap();
        let end = Instant::now() + timeout;
        loop {
            let head = self.head.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if want <= tail.wrapping_sub(head) && want <= cap {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = f32::from_bits(
                        self.cells[((head + i as u64) % cap.max(1)) as usize]
                            .load(Ordering::Relaxed),
                    );
                }
                // a clear (or anything that moved the head) between the look and now: the copy may be old or torn
                if self
                    .head
                    .compare_exchange(head, head + want, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
                {
                    return Popped::Filled {
                        dropped: self.dropped.swap(0, Ordering::Relaxed),
                    };
                }
                continue;
            }
            let now = Instant::now();
            if now >= end {
                return Popped::TimedOut;
            }
            std::thread::sleep(POLL.min(end - now));
        }
    }

    /// Throws away queued audio and the over-run count (a restarted stream must not deliver old samples).
    pub fn clear(&self) {
        loop {
            let head = self.head.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if self
                .head
                .compare_exchange(head, tail, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                break;
            }
        }
        self.dropped.store(0, Ordering::Relaxed);
    }

    /// Samples waiting for the reader.
    pub fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        tail.saturating_sub(head) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const T: Duration = Duration::from_millis(200);

    #[test]
    fn pops_what_was_pushed_in_order() {
        let h = Handoff::new(16);
        h.push(&[1.0, 2.0, 3.0]);
        h.push(&[4.0, 5.0]);
        let mut out = [0.0; 4];
        assert_eq!(h.pop_exact(&mut out, T), Popped::Filled { dropped: 0 });
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn times_out_without_consuming_a_short_queue() {
        let h = Handoff::new(16);
        h.push(&[1.0, 2.0]);
        let mut out = [0.0; 4];
        assert_eq!(
            h.pop_exact(&mut out, Duration::from_millis(10)),
            Popped::TimedOut
        );
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn overflow_is_dropped_and_counted_once() {
        let h = Handoff::new(4);
        h.push(&[1.0, 2.0, 3.0]);
        h.push(&[4.0, 5.0, 6.0]);
        let mut out = [0.0; 4];
        assert_eq!(h.pop_exact(&mut out, T), Popped::Filled { dropped: 2 });
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        h.push(&[7.0; 4]);
        assert_eq!(h.pop_exact(&mut out, T), Popped::Filled { dropped: 0 });
    }

    #[test]
    fn clear_forgets_audio_and_the_overrun_count() {
        let h = Handoff::new(2);
        h.push(&[1.0, 2.0, 3.0]);
        h.clear();
        assert!(h.is_empty());
        h.push(&[9.0, 8.0]);
        let mut out = [0.0; 2];
        assert_eq!(h.pop_exact(&mut out, T), Popped::Filled { dropped: 0 });
        assert_eq!(out, [9.0, 8.0]);
    }

    #[test]
    fn a_reader_waits_for_a_pushing_thread() {
        let h = Arc::new(Handoff::new(64));
        let h2 = h.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            h2.push(&[0.5; 8]);
        });
        let mut out = [0.0; 8];
        assert_eq!(
            h.pop_exact(&mut out, Duration::from_secs(5)),
            Popped::Filled { dropped: 0 }
        );
        assert_eq!(out, [0.5; 8]);
        t.join().unwrap();
    }

    /// The reader sees every sample once, in order, whatever the relative speed of producer and reader, and a block is never torn.
    #[test]
    fn a_fast_producer_and_a_slow_reader_never_tear_or_reorder_a_block() {
        let h = Arc::new(Handoff::new(256));
        let p = h.clone();
        // C11.1: how many blocks the reader has taken. The producer is fast enough to finish all 20 000 blocks before a late-
        // scheduled reader has taken 100 (one full-suite run saw 98), so "the reader saw more than 100" was a claim about thread
        // scheduling, not about the ring. From block 10 000 on the producer hands over one block at a time until the reader has made that progress;
        // the first 10 000 blocks still over-run the ring against the slow reader exactly as before.
        let progress = Arc::new(AtomicUsize::new(0));
        let pr = progress.clone();
        let producer = std::thread::spawn(move || {
            // blocks of 16 identical values counting up: a torn block would mix two values
            for k in 0..20_000u32 {
                p.push(&[k as f32; 16]);
                if k >= 10_000 && pr.load(Ordering::Acquire) <= 100 {
                    // paced phase: hand over one block, wait until the reader took it (bounded), so progress is guaranteed
                    let seen_now = pr.load(Ordering::Acquire);
                    let wait_end = Instant::now() + Duration::from_secs(5);
                    while pr.load(Ordering::Acquire) == seen_now && Instant::now() < wait_end {
                        std::thread::sleep(Duration::from_micros(100));
                    }
                }
                if k.is_multiple_of(7) {
                    std::thread::yield_now();
                }
            }
        });
        let mut last = -1.0f32;
        let mut seen = 0usize;
        let mut dropped_total = 0u64;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let mut out = [0.0f32; 16];
            match h.pop_exact(&mut out, Duration::from_millis(50)) {
                Popped::Filled { dropped } => {
                    dropped_total += dropped;
                    assert!(out.iter().all(|v| *v == out[0]), "a torn block: {out:?}");
                    assert!(
                        out[0] > last,
                        "out of order or repeated: {} after {last}",
                        out[0]
                    );
                    last = out[0];
                    seen += 1;
                    progress.store(seen, Ordering::Release);
                }
                Popped::TimedOut => {
                    if producer.is_finished() {
                        break;
                    }
                }
            }
            if seen.is_multiple_of(50) {
                std::thread::sleep(Duration::from_micros(300)); // a slow reader: the ring over-runs
            }
        }
        producer.join().unwrap();
        assert!(seen > 100, "the reader saw only {seen} blocks");
        // what the reader did not get was counted, never silently lost (blocks are 16 samples; over-runs drop whole tails)
        assert!(
            dropped_total > 0 || seen == 20_000,
            "{dropped_total} {seen}"
        );
    }

    /// C11.1: the schedule that made the test above fail once (98 blocks seen): the producer finishes everything before the reader
    /// takes a single block. Nothing may be torn or reordered and every sample must be accounted for: taken or counted as dropped.
    #[test]
    fn a_reader_that_starts_after_the_producer_finished_gets_the_ring_and_every_other_sample_is_counted(
    ) {
        let h = Handoff::new(256);
        for k in 0..20_000u32 {
            h.push(&[k as f32; 16]);
        }
        let (mut taken, mut dropped, mut last) = (0u64, 0u64, -1.0f32);
        loop {
            let mut out = [0.0f32; 16];
            match h.pop_exact(&mut out, Duration::from_millis(20)) {
                Popped::Filled { dropped: d } => {
                    dropped += d;
                    assert!(out.iter().all(|v| *v == out[0]), "torn: {out:?}");
                    assert!(out[0] > last, "order: {} after {last}", out[0]);
                    last = out[0];
                    taken += 16;
                }
                Popped::TimedOut => break,
            }
        }
        assert_eq!(taken, 256, "exactly the ring's content");
        assert_eq!(
            taken + dropped,
            20_000 * 16,
            "every sample is taken or counted"
        );
    }

    /// A `clear` in the middle of a stream (a restart) never lets an old or half-old block through.
    #[test]
    fn clear_while_pushing_never_delivers_a_torn_or_stale_block() {
        let h = Arc::new(Handoff::new(128));
        let p = h.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s2 = stop.clone();
        let producer = std::thread::spawn(move || {
            let mut k = 0u32;
            while !s2.load(Ordering::Relaxed) {
                p.push(&[k as f32; 8]);
                k += 1;
                std::thread::yield_now();
            }
        });
        let c = h.clone();
        let stop2 = stop.clone();
        let clearer = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                c.clear();
                std::thread::sleep(Duration::from_micros(200));
            }
        });
        let mut got = 0;
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            let mut out = [0.0f32; 8];
            if let Popped::Filled { .. } = h.pop_exact(&mut out, Duration::from_millis(5)) {
                assert!(out.iter().all(|v| *v == out[0]), "a torn block: {out:?}");
                got += 1;
            }
        }
        stop.store(true, Ordering::Relaxed);
        producer.join().unwrap();
        clearer.join().unwrap();
        assert!(got > 0);
    }

    #[test]
    fn an_empty_ring_of_zero_capacity_is_safe() {
        let h = Handoff::new(0);
        h.push(&[1.0, 2.0]);
        let mut out = [0.0; 1];
        assert_eq!(
            h.pop_exact(&mut out, Duration::from_millis(5)),
            Popped::TimedOut
        );
        h.clear();
        assert!(h.is_empty());
    }
}
