//! HI-5: real-time scheduling for the audio threads (`yamaar-audio` output pump, `yamaar-capture`).
//!
//! * Linux: `SCHED_FIFO` (priority 10, with `SCHED_RESET_ON_FORK`). Without the right (root, `CAP_SYS_NICE`, or an
//!   `RLIMIT_RTPRIO` allowance) the kernel refuses with `EPERM`: the thread then keeps normal scheduling and the status says
//!   so. Asking `rtkit` over D-Bus is NOT implemented (it needs a D-Bus client).
//! * Windows: MMCSS task "Pro Audio" (`AvSetMmThreadCharacteristicsW`) and `THREAD_PRIORITY_TIME_CRITICAL`.
//! * macOS: `THREAD_TIME_CONSTRAINT_POLICY` sized from the period.
//!
//! Only the Linux code is compiled and run here. The Windows and macOS code is WRITTEN and type-checked on Linux with the
//! `check-foreign-backends` feature; it has never been linked or run.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicU8, Ordering};

/// What the last attempt to raise a thread's priority came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RtStatus {
    /// The calling thread now has real-time scheduling.
    Elevated,
    /// The system refused (missing privilege or limit); the thread keeps normal scheduling.
    Denied,
    /// This platform has no implementation.
    Unsupported,
}

static LAST: AtomicU8 = AtomicU8::new(0);

fn store(s: RtStatus) -> RtStatus {
    LAST.store(
        match s {
            RtStatus::Elevated => 1,
            RtStatus::Denied => 2,
            RtStatus::Unsupported => 3,
        },
        Ordering::Relaxed,
    );
    s
}

/// The result of the most recent [`elevate_current_thread`] call in this process (`None` before the first).
pub fn last_status() -> Option<RtStatus> {
    match LAST.load(Ordering::Relaxed) {
        1 => Some(RtStatus::Elevated),
        2 => Some(RtStatus::Denied),
        3 => Some(RtStatus::Unsupported),
        _ => None,
    }
}

/// Raises the calling thread to real-time scheduling, sized for a period of `period_frames` at `sample_rate`. Never fails
/// the caller: a refusal is reported through the return value (and once on stderr), and the thread simply runs as before.
///
/// Setting the environment variable `YAMAAR_RT_PRIORITY=0` turns this off (the thread keeps normal priority and the result is
/// `Unsupported`). Used by the ALSA null-device test: that device is not paced by a clock, so a real-time thread runs it at
/// a different speed than the test's timing assumes.
pub fn elevate_current_thread(period_frames: u32, sample_rate: u32) -> RtStatus {
    if std::env::var("YAMAAR_RT_PRIORITY").is_ok_and(|v| v == "0") {
        return store(RtStatus::Unsupported);
    }
    let s = elevate(period_frames, sample_rate);
    if s == RtStatus::Denied {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            eprintln!(
                "audio: real-time scheduling was refused; the audio thread runs at normal priority (dropouts are more likely under load)"
            );
        });
    }
    store(s)
}

#[cfg(target_os = "linux")]
fn elevate(_period_frames: u32, _sample_rate: u32) -> RtStatus {
    linux::elevate()
}

#[cfg(target_os = "windows")]
fn elevate(period_frames: u32, sample_rate: u32) -> RtStatus {
    windows::elevate(period_frames, sample_rate)
}

#[cfg(target_os = "macos")]
fn elevate(period_frames: u32, sample_rate: u32) -> RtStatus {
    macos::elevate(period_frames, sample_rate)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn elevate(_period_frames: u32, _sample_rate: u32) -> RtStatus {
    RtStatus::Unsupported
}

#[cfg(target_os = "linux")]
pub mod linux {
    use super::RtStatus;
    use std::os::raw::c_int;

    #[repr(C)]
    struct SchedParam {
        sched_priority: c_int,
    }
    extern "C" {
        fn sched_setscheduler(pid: c_int, policy: c_int, param: *const SchedParam) -> c_int;
        fn sched_getscheduler(pid: c_int) -> c_int;
    }
    const SCHED_FIFO: c_int = 1;
    const SCHED_RESET_ON_FORK: c_int = 0x4000_0000;
    /// Modest on purpose: above normal threads, below the kernel's own real-time work.
    const PRIORITY: c_int = 10;

    pub fn elevate() -> RtStatus {
        let p = SchedParam {
            sched_priority: PRIORITY,
        };
        // SAFETY: pid 0 is the calling thread; `p` outlives the call and the kernel only reads it.
        let r = unsafe { sched_setscheduler(0, SCHED_FIFO | SCHED_RESET_ON_FORK, &p) };
        if r == 0 {
            RtStatus::Elevated
        } else {
            RtStatus::Denied
        }
    }

    /// True while the calling thread runs under `SCHED_FIFO` (tests).
    pub fn is_fifo() -> bool {
        // SAFETY: plain query of the calling thread.
        let p = unsafe { sched_getscheduler(0) };
        p >= 0 && (p & !SCHED_RESET_ON_FORK) == SCHED_FIFO
    }
}

#[cfg(any(target_os = "windows", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub mod windows {
    use super::RtStatus;
    use std::ffi::c_void;

    #[link(name = "avrt")]
    extern "system" {
        fn AvSetMmThreadCharacteristicsW(task: *const u16, index: *mut u32) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;

    pub fn elevate(_period_frames: u32, _sample_rate: u32) -> RtStatus {
        let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        let mut index = 0u32;
        // SAFETY: `task` is NUL terminated and outlives the call; `index` is a valid out pointer.
        let mmcss = unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index) };
        // SAFETY: the pseudo handle of the calling thread is always valid.
        let prio = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        if !mmcss.is_null() || prio != 0 {
            RtStatus::Elevated
        } else {
            RtStatus::Denied
        }
    }
}

#[cfg(any(target_os = "macos", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod macos {
    use super::RtStatus;
    use std::os::raw::{c_int, c_uint};

    #[repr(C)]
    struct TimebaseInfo {
        numer: u32,
        denom: u32,
    }
    #[repr(C)]
    struct TimeConstraintPolicy {
        period: u32,
        computation: u32,
        constraint: u32,
        preemptible: c_int,
    }
    extern "C" {
        fn mach_thread_self() -> c_uint;
        fn mach_timebase_info(info: *mut TimebaseInfo) -> c_int;
        fn thread_policy_set(
            thread: c_uint,
            flavor: c_uint,
            policy_info: *const TimeConstraintPolicy,
            count: c_uint,
        ) -> c_int;
    }
    const THREAD_TIME_CONSTRAINT_POLICY: c_uint = 2;
    const POLICY_COUNT: c_uint = 4;

    pub fn elevate(period_frames: u32, sample_rate: u32) -> RtStatus {
        let mut tb = TimebaseInfo { numer: 0, denom: 0 };
        // SAFETY: `tb` is a valid out pointer.
        if unsafe { mach_timebase_info(&mut tb) } != 0 || tb.numer == 0 {
            return RtStatus::Denied;
        }
        // nanoseconds to mach absolute time units
        let to_mach = |ns: f64| (ns * f64::from(tb.denom) / f64::from(tb.numer)) as u32;
        let period_ns = f64::from(period_frames) / f64::from(sample_rate.max(1)) * 1.0e9;
        let policy = TimeConstraintPolicy {
            period: to_mach(period_ns),
            computation: to_mach(period_ns * 0.5),
            constraint: to_mach(period_ns * 0.9),
            preemptible: 1,
        };
        // SAFETY: the calling thread's port; `policy` is a 4-word structure as `count` says.
        let r = unsafe {
            thread_policy_set(
                mach_thread_self(),
                THREAD_TIME_CONSTRAINT_POLICY,
                &policy,
                POLICY_COUNT,
            )
        };
        if r == 0 {
            RtStatus::Elevated
        } else {
            RtStatus::Denied
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// The outcome and the thread's real scheduling policy agree: elevated means `SCHED_FIFO`, denied means it is not.
    #[test]
    fn the_status_matches_the_threads_real_scheduling_policy() {
        let (status, fifo) = std::thread::spawn(|| {
            let s = elevate_current_thread(512, 48_000);
            (s, linux::is_fifo())
        })
        .join()
        .unwrap();
        match status {
            RtStatus::Elevated => assert!(fifo, "elevated but not SCHED_FIFO"),
            RtStatus::Denied => assert!(!fifo, "denied but SCHED_FIFO"),
            RtStatus::Unsupported => panic!("Linux has an implementation"),
        }
        assert_eq!(last_status(), Some(status));
    }
}
