//! Keeps a stream alive while its device is replaced under it (the default output changed, the device was reset, the computer
//! slept). The control thread opens the next device; the audio thread takes it between two periods. Pure logic over any kind
//! of client, so it is tested on every system; WASAPI uses it (`wasapi.rs`).
//!
//! The audio thread never opens or closes a device and never waits for a lock.

use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often opening is tried again.
const AGAIN: Duration = Duration::from_millis(200);
/// A device that is not listed for this long is gone (after sleep a USB device needs a moment to be found again).
const ABSENT: Duration = Duration::from_millis(1500);
/// A device that is listed but does not open for this long has failed.
const REFUSES: Duration = Duration::from_secs(8);
/// The audio thread gives up after this in any case (the control thread may be blocked).
const LIMIT: Duration = Duration::from_secs(12);

struct Swap<C> {
    /// Opened by the control thread, waiting for the audio thread.
    next: Option<C>,
    /// Given back by the audio thread; closed by the control thread.
    old: Option<C>,
}

/// Only the control thread uses this.
struct Place {
    /// The device opened last, and the one before it (which plays until the audio thread has taken the new one).
    current: String,
    previous: String,
    broken_since: Option<Instant>,
    next_try: Option<Instant>,
}

pub(crate) struct Relay<C> {
    ready: AtomicBool,
    /// The audio thread's device failed; it waits for the next one.
    broken: AtomicBool,
    /// There will be no next one.
    gone: AtomicBool,
    /// The stream is being closed.
    cancel: Arc<AtomicBool>,
    swap: Mutex<Swap<C>>,
    place: Mutex<Place>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<C> Relay<C> {
    pub fn new(device: &str, cancel: Arc<AtomicBool>) -> Relay<C> {
        Relay {
            ready: AtomicBool::new(false),
            broken: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            cancel,
            swap: Mutex::new(Swap {
                next: None,
                old: None,
            }),
            place: Mutex::new(Place {
                current: device.into(),
                previous: device.into(),
                broken_since: None,
                next_try: None,
            }),
        }
    }

    pub fn is_broken(&self) -> bool {
        self.broken.load(Acquire)
    }

    /// The device the audio thread uses now (not the one that is only prepared).
    pub fn active(&self) -> String {
        let p = lock(&self.place);
        if self.ready.load(Acquire) {
            p.previous.clone()
        } else {
            p.current.clone()
        }
    }

    /// Control thread, regularly: `target` is the device the stream belongs on now (`None` = it is not there). `open` opens it.
    /// A device that does not open leaves the stream where it is, and `active` keeps saying so.
    pub fn tend(&self, now: Instant, target: Option<&str>, open: impl FnOnce(&str) -> Option<C>) {
        // closing a device can take long: outside the lock the audio thread tries
        let old = lock(&self.swap).old.take();
        drop(old);
        if self.cancel.load(Acquire) {
            return;
        }
        let mut p = lock(&self.place);
        let broken = self.is_broken();
        let waited = if broken {
            now.saturating_duration_since(*p.broken_since.get_or_insert(now))
        } else {
            p.broken_since = None;
            Duration::ZERO
        };
        let Some(target) = target else {
            if waited >= ABSENT {
                self.gone.store(true, Release);
            }
            return;
        };
        if (target == p.current && !broken) || p.next_try.is_some_and(|t| now < t) {
            return;
        }
        let Some(c) = open(target) else {
            p.next_try = Some(now + AGAIN);
            if waited >= REFUSES {
                self.gone.store(true, Release);
            }
            return;
        };
        if !self.ready.load(Acquire) {
            p.previous = std::mem::take(&mut p.current);
        }
        p.current = target.to_string();
        p.next_try = None;
        p.broken_since = None;
        let stale = lock(&self.swap).next.replace(c);
        self.broken.store(false, Release);
        self.ready.store(true, Release);
        drop(stale);
    }

    /// Audio thread: takes the next device if one is ready. Never waits: a lock that is held means "at the next period".
    /// `retire` stops the old one (it is closed by the control thread).
    pub fn take(&self, client: &mut C, retire: impl FnOnce(&C)) -> bool {
        if !self.ready.load(Acquire) {
            return false;
        }
        let Ok(mut s) = self.swap.try_lock() else {
            return false;
        };
        // the control thread has not yet closed the one before
        if s.old.is_some() {
            return false;
        }
        let Some(next) = s.next.take() else {
            return false;
        };
        self.ready.store(false, Release);
        let old = std::mem::replace(client, next);
        retire(&old);
        s.old = Some(old);
        true
    }

    /// Audio thread: its device failed. Waits until the control thread has brought another one (true), or says that there is
    /// none, or the stream is closed (false).
    pub fn await_next(&self, client: &mut C, mut retire: impl FnMut(&C)) -> bool {
        self.broken.store(true, Release);
        let end = Instant::now() + LIMIT;
        while Instant::now() < end && !self.cancel.load(Acquire) && !self.gone.load(Acquire) {
            if self.take(client, &mut retire) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Name = String;
    fn relay() -> Arc<Relay<Name>> {
        Arc::new(Relay::new("a", Arc::default()))
    }
    fn after(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    #[test]
    fn the_active_device_is_the_one_in_use_not_the_one_prepared() {
        let r = relay();
        let mut c = Name::from("a");
        r.tend(after(0), Some("a"), |_| panic!("already there"));
        r.tend(after(0), Some("b"), |t| Some(t.into()));
        assert_eq!(r.active(), "a", "not taken yet");
        assert!(r.take(&mut c, |old| assert_eq!(old, "a")));
        assert_eq!((c.as_str(), r.active().as_str()), ("b", "b"));
        assert!(!r.ready.load(Relaxed), "taken by the audio thread");
        assert_eq!(lock(&r.swap).old.as_deref(), Some("a"), "not closed there");
        r.tend(after(0), Some("b"), |_| panic!("already there"));
        assert!(lock(&r.swap).old.is_none(), "the old one is closed");
        assert!(!r.take(&mut c, |_| ()));
        // two changes before the audio thread looks: it goes straight to the last one
        r.tend(after(0), Some("c"), |t| Some(t.into()));
        r.tend(after(0), Some("d"), |t| Some(t.into()));
        assert_eq!(r.active(), "b");
        assert!(r.take(&mut c, |_| ()));
        assert_eq!(r.active(), "d");
    }

    #[test]
    fn a_new_default_that_does_not_open_leaves_the_stream_where_it_is_and_says_so() {
        let r = relay();
        let mut c = Name::from("a");
        r.tend(after(0), Some("b"), |_| None);
        assert!(!r.take(&mut c, |_| ()));
        assert_eq!(r.active(), "a");
        r.tend(after(10), Some("b"), |_| panic!("not at once again"));
        r.tend(after(1000), Some("b"), |t| Some(t.into()));
        assert!(r.take(&mut c, |_| ()));
        assert_eq!(r.active(), "b");
    }

    /// Runs the audio thread's wait and the control thread's care against each other.
    fn wait(r: &Arc<Relay<Name>>, control: impl Fn(&Relay<Name>)) -> (bool, Name) {
        let r2 = r.clone();
        let t = std::thread::spawn(move || {
            let mut c = Name::from("dead");
            let ok = r2.await_next(&mut c, |_| ());
            (ok, c)
        });
        while !t.is_finished() {
            control(r);
            std::thread::sleep(Duration::from_millis(2));
        }
        t.join().unwrap()
    }

    /// Sleep and wake, or another format chosen in the system's settings: the same device has to be opened again.
    #[test]
    fn the_same_device_is_opened_again_when_it_was_reset() {
        let r = relay();
        let tries = std::cell::Cell::new(0);
        let (ok, c) = wait(&r, |r| {
            if r.is_broken() {
                r.tend(Instant::now(), Some("a"), |t| {
                    tries.set(tries.get() + 1);
                    // the first two attempts come too early
                    (tries.get() > 2).then(|| format!("{t} again"))
                });
            }
        });
        assert!(ok);
        assert_eq!(c, "a again");
        assert_eq!((r.active().as_str(), tries.get()), ("a", 3));
        assert!(!r.is_broken());
    }

    #[test]
    fn a_device_that_is_gone_ends_the_wait() {
        let r = relay();
        let t = Instant::now();
        assert!(!wait(&r, |r| r.tend(Instant::now(), None, |_| None)).0);
        assert!(
            t.elapsed() >= ABSENT && t.elapsed() < REFUSES,
            "{:?}",
            t.elapsed()
        );
    }

    #[test]
    fn closing_the_stream_ends_the_wait_at_once() {
        let r = relay();
        let t = Instant::now();
        let (ok, _) = wait(&r, |r| {
            if r.is_broken() {
                r.cancel.store(true, Release);
            }
        });
        assert!(!ok);
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        r.tend(after(0), Some("b"), |_| {
            panic!("a closed stream gets no device")
        });
    }
}
