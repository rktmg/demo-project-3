//! Test support only (never shipped, no dependencies): a private Xvfb server and a probe that reads pixels, finds windows by title and sends events - what a person would
//! see and do at an editor window. Without `Xvfb` the tests that use it FAIL (set YAMAAR_ALLOW_NO_XVFB=1 to skip knowingly).
//! Empty on Windows and macOS: a test that runs there too leaves its X11 steps out with `#[cfg(target_os = "linux")]`.
#![cfg(target_os = "linux")]

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr};
use std::time::{Duration, Instant};

#[link(name = "dl")]
extern "C" {
    fn dlopen(f: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, s: *const c_char) -> *mut c_void;
}

pub struct Xvfb(
    std::process::Child,
    // Held, never read: keeps the display-number lock for as long as the server runs.
    #[allow(dead_code)] std::sync::MutexGuard<'static, ()>,
);
extern "C" {
    fn kill(pid: c_int, sig: c_int) -> c_int;
}
/// Stops a server the way Xvfb expects (SIGTERM: it removes its `/tmp/.X<d>-lock` and socket); only a server that ignores that for
/// two seconds is killed. SIGKILL alone leaves the lock behind, and 497 such stale locks had piled up (C11.1 root cause).
fn stop(child: &mut std::process::Child) {
    // SAFETY: plain kill(2) on the pid of a child this process spawned and has not yet waited for.
    unsafe { kill(child.id() as c_int, 15) };
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
}
impl Drop for Xvfb {
    fn drop(&mut self) {
        stop(&mut self.0);
    }
}

/// One X server at a time per test binary (`DISPLAY` is process-wide): tests that use it run one after the other.
static X_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The process named by display `d`'s lock file, if there is a lock file with a pid in it.
fn lock_pid(d: usize) -> Option<u32> {
    std::fs::read_to_string(format!("/tmp/.X{d}-lock"))
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
}

/// Display `d` cannot be used: its lock file names a process that is alive (Xvfb then refuses it with "Server is already active"),
/// or a socket exists that no lock accounts for (owner unknown, so it is left alone). A lock whose process is dead is NOT a reason
/// to skip the display: it and its socket are what a killed server leaves behind, see `clear_stale`.
fn display_unusable(d: usize) -> bool {
    let socket = std::path::Path::new(&format!("/tmp/.X11-unix/X{d}")).exists();
    match lock_pid(d) {
        Some(pid) => std::path::Path::new(&format!("/proc/{pid}")).exists(),
        None => socket,
    }
}

/// Removes the lock and socket that a dead server left on display `d`. Without this a stale socket would make the "server is up"
/// check below succeed before the new server has even started.
fn clear_stale(d: usize) {
    if lock_pid(d).is_some() {
        let _ = std::fs::remove_file(format!("/tmp/.X{d}-lock"));
        let _ = std::fs::remove_file(format!("/tmp/.X11-unix/X{d}"));
    }
}

/// Starts Xvfb and points `DISPLAY` at it; `None` (after the explicit opt-out) when it is not installed.
pub fn xvfb() -> Option<Xvfb> {
    xvfb_at(300 + (std::process::id() as usize % 500))
}

/// `xvfb` trying display numbers from `first` upwards. A candidate that Xvfb refuses or that dies early is dropped at once (not
/// waited for) and the next one is tried; the process-wide lock is held across all attempts.
pub fn xvfb_at(first: usize) -> Option<Xvfb> {
    let guard = X_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut last = String::from("no display number was free");
    for n in 0..40 {
        let d = first + n;
        if display_unusable(d) {
            last = format!(":{d} is in use (socket, or a lock of a live process)");
            continue;
        }
        clear_stale(d);
        let spawned = std::process::Command::new("Xvfb")
            .args([
                &format!(":{d}"),
                "-screen",
                "0",
                "800x600x24",
                "-nolisten",
                "tcp",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else { break };
        let end = Instant::now() + Duration::from_secs(10);
        let mut up = false;
        while Instant::now() < end {
            if std::path::Path::new(&format!("/tmp/.X11-unix/X{d}")).exists() {
                up = true;
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                last = format!(":{d}: Xvfb exited at once ({status})");
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if up {
            std::env::set_var("DISPLAY", format!(":{d}"));
            return Some(Xvfb(child, guard));
        }
        if last.is_empty() || !last.starts_with(&format!(":{d}")) {
            last = format!(":{d}: no socket within 10 s");
        }
        stop(&mut child);
    }
    if std::env::var("YAMAAR_ALLOW_NO_XVFB").is_ok() {
        eprintln!("NOT RUN: no Xvfb");
        return None;
    }
    panic!("Xvfb could not be started ({last}; set YAMAAR_ALLOW_NO_XVFB=1 to skip this test knowingly)");
}

pub struct Probe {
    dpy: *mut c_void,
    root: c_ulong,
    get_image: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_ulong,
        c_int,
    ) -> *mut c_void,
    get_pixel: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_ulong,
    send_event:
        unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut [c_long; 24]) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    intern: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    sync: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    query_tree: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut c_ulong,
        *mut c_uint,
    ) -> c_int,
    fetch_name: unsafe extern "C" fn(*mut c_void, c_ulong, *mut *mut c_char) -> c_int,
    free: unsafe extern "C" fn(*mut c_void) -> c_int,
}

impl Default for Probe {
    fn default() -> Self {
        Probe::new()
    }
}

impl Probe {
    pub fn new() -> Probe {
        // SAFETY: Xlib loaded with dlopen; each symbol is cast to its documented signature.
        unsafe {
            let h = dlopen(c"libX11.so.6".as_ptr(), 2);
            assert!(!h.is_null(), "libX11 is not installed");
            macro_rules! s {
                ($n:literal) => {
                    std::mem::transmute(dlsym(h, concat!($n, "\0").as_ptr().cast()))
                };
            }
            let open: unsafe extern "C" fn(*const c_char) -> *mut c_void = s!("XOpenDisplay");
            let root_of: unsafe extern "C" fn(*mut c_void) -> c_ulong = s!("XDefaultRootWindow");
            let dpy = open(std::ptr::null());
            assert!(!dpy.is_null(), "cannot open the X display");
            Probe {
                dpy,
                root: root_of(dpy),
                get_image: s!("XGetImage"),
                get_pixel: s!("XGetPixel"),
                send_event: s!("XSendEvent"),
                flush: s!("XFlush"),
                intern: s!("XInternAtom"),
                sync: s!("XSync"),
                query_tree: s!("XQueryTree"),
                fetch_name: s!("XFetchName"),
                free: s!("XFree"),
            }
        }
    }

    fn children(&self, win: c_ulong) -> Vec<c_ulong> {
        let (mut root, mut parent) = (0, 0);
        let mut kids: *mut c_ulong = std::ptr::null_mut();
        let mut n: c_uint = 0;
        // SAFETY: valid out pointers; the child list is copied and freed with XFree.
        unsafe {
            (self.sync)(self.dpy, 0);
            if (self.query_tree)(self.dpy, win, &mut root, &mut parent, &mut kids, &mut n) == 0
                || kids.is_null()
            {
                return vec![];
            }
            let v = std::slice::from_raw_parts(kids, n as usize).to_vec();
            (self.free)(kids.cast());
            v
        }
    }

    /// A top-level window with this title.
    pub fn find_window(&self, title: &str) -> Option<u64> {
        for w in self.children(self.root) {
            let mut name: *mut c_char = std::ptr::null_mut();
            // SAFETY: valid out pointer; the name is copied and freed with XFree.
            unsafe {
                if (self.fetch_name)(self.dpy, w, &mut name) != 0 && !name.is_null() {
                    let t = CStr::from_ptr(name).to_string_lossy().into_owned();
                    (self.free)(name.cast());
                    if t == title {
                        #[allow(clippy::unnecessary_cast)]
                        // c_ulong is 32 bits on Windows, 64 on Linux
                        return Some(w as u64);
                    }
                }
            }
        }
        None
    }

    /// The first child window of `win` (where an embedded editor lives).
    pub fn first_child(&self, win: u64) -> Option<u64> {
        #[allow(clippy::unnecessary_cast)] // c_ulong is 32 bits on Windows, 64 on Linux
        self.children(win as c_ulong).first().map(|w| *w as u64)
    }

    /// Colour (0xRRGGBB) of pixel (x, y) of `win`; `None` when the window is gone.
    pub fn pixel(&self, win: u64, x: i32, y: i32) -> Option<u32> {
        // SAFETY: Xlib calls on our display; the image is read once.
        unsafe {
            (self.sync)(self.dpy, 0);
            let img = (self.get_image)(self.dpy, win as c_ulong, x, y, 1, 1, !0, 2);
            if img.is_null() {
                return None;
            }
            #[allow(clippy::unnecessary_cast)] // as in `first_child`
            Some(((self.get_pixel)(img, 0, 0) & 0xFF_FFFF) as u32)
        }
    }

    pub fn click(&self, win: u64, x: i32) {
        // SAFETY: a zeroed XEvent buffer filled with a ButtonPress at the documented offsets.
        unsafe {
            let mut ev = [0 as c_long; 24];
            let p = ev.as_mut_ptr().cast::<u8>();
            *p.cast::<c_int>() = 4;
            *p.add(16).cast::<c_int>() = 1;
            *p.add(24).cast::<*mut c_void>() = self.dpy;
            *p.add(32).cast::<c_ulong>() = win as c_ulong;
            *p.add(64).cast::<c_int>() = x;
            *p.add(68).cast::<c_int>() = 10;
            *p.add(76).cast::<u32>() = 1;
            (self.send_event)(self.dpy, win as c_ulong, 0, 1 << 2, &mut ev);
            (self.flush)(self.dpy);
        }
    }

    /// The window manager's "close" request.
    pub fn close_request(&self, win: u64) {
        // SAFETY: a ClientMessage (WM_PROTOCOLS / WM_DELETE_WINDOW) at the documented offsets.
        unsafe {
            let mut ev = [0 as c_long; 24];
            let p = ev.as_mut_ptr().cast::<u8>();
            *p.cast::<c_int>() = 33;
            *p.add(16).cast::<c_int>() = 1;
            *p.add(24).cast::<*mut c_void>() = self.dpy;
            *p.add(32).cast::<c_ulong>() = win as c_ulong;
            *p.add(40).cast::<c_ulong>() = (self.intern)(self.dpy, c"WM_PROTOCOLS".as_ptr(), 0);
            *p.add(48).cast::<c_int>() = 32;
            *p.add(56).cast::<c_long>() =
                (self.intern)(self.dpy, c"WM_DELETE_WINDOW".as_ptr(), 0) as c_long;
            (self.send_event)(self.dpy, win as c_ulong, 0, 0, &mut ev);
            (self.flush)(self.dpy);
        }
    }
}

pub fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}
