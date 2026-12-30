//! Notices an output that no longer asks for audio although it is started and reports no error (a CoreAudio queue can stop like
//! that). Only the control thread uses it; the audio thread just counts its calls.

use std::time::{Duration, Instant};

pub(crate) struct Watchdog {
    limit: Duration,
    last: Option<(u64, Instant)>,
}

impl Watchdog {
    /// `buffered` = how long the queued audio lasts: a healthy device can be quiet for that long.
    pub fn new(buffered: Duration) -> Watchdog {
        Watchdog {
            limit: Duration::from_secs(2).max(buffered * 2),
            last: None,
        }
    }

    /// The stream was started or stopped: what was counted before says nothing any more.
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `calls` = how often the device has asked so far. True when it stopped asking.
    pub fn stalled(&mut self, calls: u64, now: Instant) -> bool {
        match self.last {
            Some((n, since)) if n == calls => now.saturating_duration_since(since) >= self.limit,
            _ => {
                self.last = Some((calls, now));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_is_seen_after_the_limit_and_only_then() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut w = Watchdog::new(Duration::from_millis(32));
        assert!(!w.stalled(3, at(0)));
        assert!(!w.stalled(3, at(1999)));
        assert!(!w.stalled(4, at(2100)), "it asked again");
        assert!(!w.stalled(4, at(4000)));
        assert!(w.stalled(4, at(4100)));
        w.reset();
        assert!(!w.stalled(4, at(9000)), "a new start counts from here");
        // the window was busy for long, but the device went on
        assert!(!w.stalled(900, at(60_000)));
        // long buffers are given their time
        let mut w = Watchdog::new(Duration::from_secs(3));
        w.stalled(1, at(0));
        assert!(!w.stalled(1, at(5900)));
        assert!(w.stalled(1, at(6000)));
    }
}
