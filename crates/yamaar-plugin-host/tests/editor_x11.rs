#![cfg(target_os = "linux")]
//! CP09i step 1: the plug-in's own editor in an X11 window, against the fixture Gain plug-in (our own code) on a private
//! Xvfb server. Checks what a real host must do: IPlugView lifecycle (setFrame, attached, removed), the IRunLoop (a file
//! descriptor handler and a timer the plug-in registers), pixels in the window, a mouse click that becomes a parameter edit,
//! the user closing the window, and a plug-in without an editor.
//! Needs `Xvfb`; without it the test FAILS (set YAMAAR_ALLOW_NO_XVFB=1 to skip knowingly).
#![allow(unsafe_code)]
mod common;
use common::*;
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use std::time::{Duration, Instant};
use yamaar_plugin_host::vst3::editor::EditorHandle;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

#[link(name = "dl")]
extern "C" {
    fn dlopen(f: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, s: *const c_char) -> *mut c_void;
}

/// The shared harness (C11.1): skips displays Xvfb would refuse, never waits on a dead server, stops it with SIGTERM so no lock is left.
fn start_xvfb() -> Option<yamaar_test_x11::Xvfb> {
    std::panic::catch_unwind(yamaar_test_x11::xvfb)
        .ok()
        .flatten()
}

/// The test's own view of the server: read a pixel, send events.
struct Probe {
    dpy: *mut c_void,
    get_image: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        u32,
        u32,
        c_ulong,
        c_int,
    ) -> *mut c_void,
    get_pixel: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_ulong,
    send_event:
        unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut [c_long; 24]) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    intern: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    sync: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
}
impl Probe {
    fn new() -> Probe {
        unsafe {
            let h = dlopen(c"libX11.so.6".as_ptr(), 2);
            assert!(!h.is_null());
            macro_rules! s {
                ($n:literal) => {
                    std::mem::transmute(dlsym(h, concat!($n, "\0").as_ptr().cast()))
                };
            }
            let open: unsafe extern "C" fn(*const c_char) -> *mut c_void = s!("XOpenDisplay");
            let dpy = open(std::ptr::null());
            assert!(!dpy.is_null());
            Probe {
                dpy,
                get_image: s!("XGetImage"),
                get_pixel: s!("XGetPixel"),
                send_event: s!("XSendEvent"),
                flush: s!("XFlush"),
                intern: s!("XInternAtom"),
                sync: s!("XSync"),
            }
        }
    }
    /// Colour (0xRRGGBB) of pixel (x, y) of `win`.
    fn pixel(&self, win: u64, x: i32, y: i32) -> u32 {
        unsafe {
            (self.sync)(self.dpy, 0);
            let img = (self.get_image)(self.dpy, win as c_ulong, x, y, 1, 1, !0, 2);
            assert!(!img.is_null(), "XGetImage failed (window gone?)");
            ((self.get_pixel)(img, 0, 0) & 0xFF_FFFF) as u32
        }
    }
    fn click(&self, win: u64, x: i32) {
        unsafe {
            let mut ev = [0 as c_long; 24];
            let p = ev.as_mut_ptr().cast::<u8>();
            *p.cast::<c_int>() = 4; // ButtonPress
            *p.add(16).cast::<c_int>() = 1; // send_event
            *p.add(24).cast::<*mut c_void>() = self.dpy;
            *p.add(32).cast::<c_ulong>() = win as c_ulong;
            *p.add(64).cast::<c_int>() = x;
            *p.add(68).cast::<c_int>() = 10;
            *p.add(76).cast::<u32>() = 1; // button1
            (self.send_event)(self.dpy, win as c_ulong, 0, 1 << 2, &mut ev);
            (self.flush)(self.dpy);
        }
    }
    /// The window manager's "close" request.
    fn close_request(&self, win: u64) {
        unsafe {
            let mut ev = [0 as c_long; 24];
            let p = ev.as_mut_ptr().cast::<u8>();
            *p.cast::<c_int>() = 33; // ClientMessage
            *p.add(16).cast::<c_int>() = 1;
            *p.add(24).cast::<*mut c_void>() = self.dpy;
            *p.add(32).cast::<c_ulong>() = win as c_ulong;
            let proto = (self.intern)(self.dpy, c"WM_PROTOCOLS".as_ptr(), 0);
            let del = (self.intern)(self.dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
            *p.add(40).cast::<c_ulong>() = proto;
            *p.add(48).cast::<c_int>() = 32;
            *p.add(56).cast::<c_long>() = del as c_long;
            (self.send_event)(self.dpy, win as c_ulong, 0, 0, &mut ev);
            (self.flush)(self.dpy);
        }
    }
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn block(i: &mut Instance, x: f32, n: usize) -> f32 {
    let input = vec![x; n];
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    i.process(&mut Block {
        input: &[&input, &input],
        output: &mut outs,
        transport: Transport::default(),
    })
    .unwrap();
    l[n - 1]
}

#[test]
fn a_plugin_without_an_editor_says_so() {
    let f = Fixture::new("ed_none");
    let i = Instance::create(&f.module, &f.cid("YamAar Test Latency")).unwrap();
    let e = EditorHandle::open(i.editor_factory().unwrap(), "x")
        .err()
        .unwrap();
    assert!(e.contains("no editor"), "{e}");
}

#[test]
fn the_editor_opens_runs_its_run_loop_takes_clicks_and_closes() {
    let Some(_x) = start_xvfb() else {
        if std::env::var("YAMAAR_ALLOW_NO_XVFB").is_ok() {
            eprintln!("NOT RUN: no Xvfb");
            return;
        }
        panic!("Xvfb is not available (set YAMAAR_ALLOW_NO_XVFB=1 to skip this test knowingly)");
    };
    let probe = Probe::new();
    let f = Fixture::new("ed_x11");
    let mut inst = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    inst.prepare(&settings()).unwrap();
    let before = block(&mut inst, 1.0, 64);

    let mut ed =
        EditorHandle::open(inst.editor_factory().unwrap(), "Gain editor").expect("editor opens");
    assert_eq!(ed.size, (320, 200));
    assert_eq!(
        (f.editor_stat(0), f.editor_stat(1)),
        (1, 0),
        "attached once, not removed"
    );
    assert_eq!(
        f.editor_stat(4),
        2,
        "the plug-in registered a file descriptor handler and a timer"
    );
    assert!(ed.is_open());

    // the timer runs through the host's run loop, and the child window shows the gain colour (default 0.25 -> red 63)
    wait_for("timer ticks", || f.editor_stat(2) >= 3);
    wait_for("the first paint", || {
        probe.pixel(ed.window, 10, 10) == 0x3F6020
    });

    // a click at the middle of the window = gain 0.5: reaches the host as a parameter edit and changes the audio
    probe.click(f.editor_stat(6) as u64, 160);
    wait_for("the click", || f.editor_stat(3) == 1);
    let mut edits = Vec::new();
    wait_for("the edit", || {
        inst.poll_plugin_edits(|id, v| edits.push((id, v)));
        !edits.is_empty()
    });
    assert_eq!(edits[0].0, 100);
    assert!((edits[0].1 - 0.5).abs() < 0.01, "{edits:?}");
    let after = block(&mut inst, 1.0, 64);
    assert!(
        (after - before).abs() > 0.01,
        "the edit changed the audio: {before} -> {after}"
    );
    wait_for("the repaint", || probe.pixel(ed.window, 10, 10) == 0x7F6020);

    // closing: removed once, registrations gone, window gone
    ed.close();
    assert_eq!((f.editor_stat(0), f.editor_stat(1)), (1, 1));
    assert_eq!(f.editor_stat(4), 0, "the plug-in unregistered its handlers");
    assert!(!ed.is_open());
    let ticks = f.editor_stat(2);
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(
        f.editor_stat(2),
        ticks,
        "no timer ticks after the editor closed"
    );

    // open again (a second session), then the user closes the window with the window manager's close button
    let mut ed2 =
        EditorHandle::open(inst.editor_factory().unwrap(), "Gain editor").expect("reopens");
    assert_eq!(f.editor_stat(0), 2);
    probe.close_request(ed2.window);
    wait_for("the window closing", || !ed2.is_open());
    ed2.close();
    assert_eq!(f.editor_stat(1), 2);
    drop(inst); // the instance can shut down after the editor
}
