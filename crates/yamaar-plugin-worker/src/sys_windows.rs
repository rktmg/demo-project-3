//! The only unsafe code of the worker, on Windows (`sys.rs` on Unix has the same functions).
//! * `guard_stdout`: the protocol gets its own handle; then the standard output handle and the C runtime's descriptor 1 are
//!   those of standard error, so anything a plug-in prints cannot corrupt the frames.
//! * The worker puts itself into a job whose processes end when its last handle closes, which is when the worker ends however
//!   it ends: nothing a plug-in started is left behind.
#![allow(unsafe_code)]
use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::FromRawHandle;

type Handle = *mut c_void;
const INVALID: Handle = -1isize as Handle;
const STD_OUTPUT: u32 = -11i32 as u32;
const STD_ERROR: u32 = -12i32 as u32;
const DUPLICATE_SAME_ACCESS: u32 = 2;
const SYNCHRONIZE: u32 = 0x0010_0000;
const TH32CS_SNAPPROCESS: u32 = 2;
const KILL_ON_JOB_CLOSE: u32 = 0x2000;
const JOB_EXTENDED_LIMITS: i32 = 9;
/// No dialog for a missing disk, a crash or a missing file: nobody would see it, and it would stop the worker.
const NO_DIALOGS: u32 = 1 | 2 | 0x8000;

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    file: [u16; 260],
}
/// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`.
#[repr(C)]
#[derive(Default)]
struct JobLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    min_set: usize,
    max_set: usize,
    processes: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
    io: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process: usize,
    peak_job: usize,
}

/// `EXCEPTION_POINTERS`; of the record only its first field is read, the code.
#[repr(C)]
struct ExceptionPointers {
    record: *const u32,
    context: *const c_void,
}

/// The last word on a crash: the worker ends at once with the exception as its exit code, which is how the application knows
/// what happened. Without this Windows would first collect a report, or start a debugger, while a render waits.
unsafe extern "system" fn on_crash(p: *const ExceptionPointers) -> i32 {
    // SAFETY: the system passes valid pointers; nothing else is touched in a process that is already broken.
    unsafe {
        let code = p
            .as_ref()
            .and_then(|p| p.record.as_ref())
            .copied()
            .unwrap_or(0xC000_0005);
        TerminateProcess(GetCurrentProcess(), code);
    }
    0
}

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn SetStdHandle(which: u32, h: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn DuplicateHandle(
        from: Handle,
        h: Handle,
        to: Handle,
        out: *mut Handle,
        access: u32,
        inherit: i32,
        options: u32,
    ) -> i32;
    fn TerminateProcess(p: Handle, code: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn CloseHandle(h: Handle) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(s: Handle, e: *mut ProcessEntry) -> i32;
    fn Process32NextW(s: Handle, e: *mut ProcessEntry) -> i32;
    fn CreateJobObjectW(security: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(j: Handle, class: i32, info: *const c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(j: Handle, p: Handle) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
    fn SetUnhandledExceptionFilter(
        f: unsafe extern "system" fn(*const ExceptionPointers) -> i32,
    ) -> *mut c_void;
}
#[link(name = "ole32")]
extern "system" {
    fn OleInitialize(reserved: *mut c_void) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn GetDesktopWindow() -> Handle;
}
extern "C" {
    // the C runtime every Rust program on Windows is linked with
    fn _dup2(old: i32, new: i32) -> i32;
}

/// Returns the file the protocol is written to. After this, standard output is standard error.
pub fn guard_stdout() -> Result<File, String> {
    contain();
    // SAFETY: the handles of this process; the copy is ours alone and is wrapped exactly once.
    unsafe {
        let mut copy: Handle = std::ptr::null_mut();
        let me = GetCurrentProcess();
        let out = GetStdHandle(STD_OUTPUT);
        if out.is_null()
            || out == INVALID
            || DuplicateHandle(me, out, me, &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) == 0
        {
            return Err("could not copy the protocol handle".into());
        }
        // descriptor 1 first: closing it would otherwise close the handle just put in its place
        let runtime = _dup2(2, 1);
        if SetStdHandle(STD_OUTPUT, GetStdHandle(STD_ERROR)) == 0 && runtime != 0 {
            return Err("could not redirect standard output".into());
        }
        Ok(File::from_raw_handle(copy))
    }
}

/// Puts this process into a job of its own. The handle is kept open for as long as the process runs.
fn contain() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: a fresh job; a structure of the stated size. If the system refuses, the worker runs without it.
        unsafe {
            SetErrorMode(NO_DIALOGS);
            SetUnhandledExceptionFilter(on_crash);
            // The desktop first, outside the job. Under Wine it is a process (`explorer.exe`) started by whoever needs it
            // first; started from inside the job it would be ended with this worker, and every other window on it would
            // fail (X11 `BadWindow`). The answer is not used.
            GetDesktopWindow();
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if j.is_null() {
                return;
            }
            let limits = JobLimits {
                flags: KILL_ON_JOB_CLOSE,
                ..JobLimits::default()
            };
            let size = size_of::<JobLimits>() as u32;
            let p = (&limits as *const JobLimits).cast();
            if SetInformationJobObject(j, JOB_EXTENDED_LIMITS, p, size) == 0
                || AssignProcessToJobObject(j, GetCurrentProcess()) == 0
            {
                CloseHandle(j);
            }
        }
    });
}

/// Ends this process, and by its job everything the plug-in started. No destructor and no plug-in code runs.
pub fn kill_group_and_exit(code: i32) -> ! {
    exit_now(code)
}

/// Ends this process at once.
pub fn exit_now(code: i32) -> ! {
    // SAFETY: no preconditions.
    unsafe {
        TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::abort()
}

/// The process that started this one, held open so that its number cannot come to mean another.
pub struct Parent(Handle);
// SAFETY: a kernel handle may be used from any thread.
unsafe impl Send for Parent {}
impl Parent {
    pub fn now() -> Parent {
        // SAFETY: a snapshot we own; the entry has the size it states.
        unsafe {
            let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if s == INVALID {
                return Parent(std::ptr::null_mut());
            }
            let mut e: ProcessEntry = std::mem::zeroed();
            e.size = size_of::<ProcessEntry>() as u32;
            let mut parent = 0;
            let mut more = Process32FirstW(s, &mut e);
            while more != 0 && parent == 0 {
                if e.pid == std::process::id() {
                    parent = e.parent;
                }
                more = Process32NextW(s, &mut e);
            }
            CloseHandle(s);
            Parent(OpenProcess(SYNCHRONIZE, 0, parent))
        }
    }
    pub fn is_gone(&self) -> bool {
        // SAFETY: null (it was gone already) or a live handle.
        self.0.is_null() || unsafe { WaitForSingleObject(self.0, 0) } == 0
    }
}
impl Drop for Parent {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: our handle, closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// Called by the thread that runs the audio when that is not the main one: nothing to do here.
pub fn prepare_audio_thread() {}

/// Plug-in windows use drag and drop, which wants this on the thread they live on; and the job, in audio mode.
pub fn prepare_main_thread() {
    contain();
    // SAFETY: the reserved argument is null; the thread is the one that runs the message loop.
    unsafe {
        OleInitialize(std::ptr::null_mut());
    }
}
