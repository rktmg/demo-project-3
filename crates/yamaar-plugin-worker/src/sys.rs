//! The only unsafe code of the worker, on Unix: libc calls (declared here, no crate). Windows: `sys_windows.rs`, same functions.
//! * `guard_stdout`: the protocol gets its own copy of fd 1, then fd 1 becomes fd 2 - so anything a plug-in prints (C `printf`,
//!   `write(1, ..)`) lands in stderr and cannot corrupt the frames.
//! * `kill_group_and_exit`: ends the worker's process group (the worker and anything a plug-in started) and the worker.
#![allow(unsafe_code)]
use std::fs::File;
use std::os::raw::c_int;
use std::os::unix::io::FromRawFd;

extern "C" {
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn dup2(old: c_int, new: c_int) -> c_int;
    fn getpid() -> c_int;
    fn getpgrp() -> c_int;
    fn getppid() -> c_int;
    fn kill(pid: c_int, sig: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}
const F_DUPFD_CLOEXEC: c_int = if cfg!(target_os = "macos") { 67 } else { 1030 };
const SIGKILL: c_int = 9;

/// Returns the file the protocol is written to. After this, fd 1 is stderr.
pub fn guard_stdout() -> Result<File, String> {
    // SAFETY: plain fd calls; the new fd (>= 3) is ours alone and is wrapped exactly once.
    unsafe {
        let fd = fcntl(1, F_DUPFD_CLOEXEC, 3);
        if fd < 0 {
            return Err("could not copy the protocol descriptor".into());
        }
        if dup2(2, 1) < 0 {
            return Err("could not redirect standard output".into());
        }
        Ok(File::from_raw_fd(fd))
    }
}

/// Ends everything: the group (only if it is ours) and then this process. Never returns.
pub fn kill_group_and_exit(code: i32) -> ! {
    // SAFETY: kill(-pgid) only when we lead the group, so the application's own group is never targeted.
    unsafe {
        if getpgrp() == getpid() {
            kill(-getpid(), SIGKILL);
        }
        _exit(code)
    }
}

/// Ends this process at once (no destructors, no plug-in code runs).
pub fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` has no preconditions.
    unsafe { _exit(code) }
}

/// The process that started this one. When it dies this process gets another parent (1 or a subreaper).
pub struct Parent(c_int);
impl Parent {
    pub fn now() -> Parent {
        // SAFETY: no preconditions.
        Parent(unsafe { getppid() })
    }
    pub fn is_gone(&self) -> bool {
        // On macOS an orphan belongs to `launchd`: a parent of 1 from the start means the application ended before this process
        // looked. (On Linux it could not have opened the shared memory then, and 1 may be the application in a container.)
        // SAFETY: no preconditions.
        cfg!(target_os = "macos") && self.0 == 1 || unsafe { getppid() != self.0 }
    }
}

/// Nothing to do before plug-ins are loaded.
pub fn prepare_main_thread() {}

/// Called by the thread that runs the audio when that is not the main one. macOS: the highest class of ordinary threads, so
/// that Apple Silicon keeps it on the fast cores. NOT RUN on a Mac.
pub fn prepare_audio_thread() {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative: c_int) -> c_int;
        }
        const USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: a documented value; a refusal leaves the thread as it is.
        unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
    }
}
