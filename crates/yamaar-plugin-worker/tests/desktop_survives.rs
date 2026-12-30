//! A worker must not take the desktop with it when it ends.
//!
//! Under Wine the desktop is a process (`explorer.exe /desktop`), started by whoever needs it first. A worker ends everything
//! it started through its job; a desktop started from inside that job died with the worker, and every other plug-in window
//! then failed with an X11 `BadWindow`. This needs a desktop that nothing has started yet, so this program makes one of its
//! own and starts the worker on it. On real Windows the desktop is not such a process and the test only checks that it is
//! still there.
#![cfg(windows)]
#![allow(unsafe_code)] // the few system calls that make a desktop of its own
mod common;
use common::*;
use std::ffi::c_void;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Acquire;
use std::time::{Duration, Instant};
use yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID;
use yamaar_shm::link::*;

type Handle = *mut c_void;
const GENERIC_ALL: u32 = 0x1000_0000;

#[link(name = "user32")]
extern "system" {
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const c_void,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> Handle;
    fn SetThreadDesktop(desktop: Handle) -> i32;
    fn GetDesktopWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
}

#[test]
fn the_desktop_outlives_the_worker_that_needed_it_first() {
    let d = test_dir("desktop-worker");
    let module = bundle(&d, "Fixture");
    let name: Vec<u16> = format!("yamaar-test-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    // SAFETY: a terminated name that outlives the calls. This thread has no window, so it may change its desktop; what it
    // starts from here on starts on that desktop. The handle lives as long as the program.
    unsafe {
        let desktop = CreateDesktopW(
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            GENERIC_ALL,
            std::ptr::null(),
        );
        assert!(!desktop.is_null(), "no desktop of its own");
        assert_ne!(SetThreadDesktop(desktop), 0, "not on the new desktop");
    }
    let link = Link::create(
        &d.join("link"),
        Config {
            slots: 4,
            max_frames: 256,
            max_events: 16,
            max_points: 16,
        },
    )
    .unwrap();
    link.set_build(W_HOST_BUILD, WORKER_BUILD_ID);
    let uid: String = b"YamAarTestGain01"
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut worker = Command::new(worker_path())
        .arg("audio")
        .arg(link.path())
        .arg(&module)
        .args([&uid, "48000"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    while link.word(W_STATE).load(Acquire) != STATE_READY {
        assert!(worker.try_wait().unwrap().is_none(), "the worker ended");
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the worker is not ready"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut owner = 0u32;
    // SAFETY: no preconditions; `owner` is a valid place for the answer.
    unsafe { GetWindowThreadProcessId(GetDesktopWindow(), &mut owner) };
    assert_ne!(owner, 0, "nobody owns the desktop");
    worker.kill().unwrap();
    worker.wait().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !is_dead(owner),
        "the desktop ({owner}) ended with the worker"
    );
}
