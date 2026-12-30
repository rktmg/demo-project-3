//! A plain top-level X11 window for a plug-in editor to embed itself in (`X11EmbedWindowID`). Xlib is loaded at run time with
//! `dlopen("libX11.so.6")` (no build-time dependency, no crate), the same way `yamaar-window` does it. One window, one
//! connection, used by one thread (the editor thread); the plug-in opens its own connection to the same server.
//! Unsafe: calls through function pointers resolved by `dlsym` (the library is never unloaded) and reads of the `XEvent` union.
#![allow(unsafe_code)]
#![allow(non_snake_case)]

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
const RTLD_NOW: c_int = 2;

const CLIENT_MESSAGE: c_int = 33;
const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;

type Display = c_void;
type Window = c_ulong;
type Atom = c_ulong;

struct Xlib {
    open_display: unsafe extern "C" fn(*const c_char) -> *mut Display,
    close_display: unsafe extern "C" fn(*mut Display) -> c_int,
    default_root: unsafe extern "C" fn(*mut Display) -> Window,
    create_simple_window: unsafe extern "C" fn(
        *mut Display,
        Window,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> Window,
    destroy_window: unsafe extern "C" fn(*mut Display, Window) -> c_int,
    map_window: unsafe extern "C" fn(*mut Display, Window) -> c_int,
    resize_window: unsafe extern "C" fn(*mut Display, Window, c_uint, c_uint) -> c_int,
    select_input: unsafe extern "C" fn(*mut Display, Window, c_long) -> c_int,
    store_name: unsafe extern "C" fn(*mut Display, Window, *const c_char) -> c_int,
    intern_atom: unsafe extern "C" fn(*mut Display, *const c_char, c_int) -> Atom,
    set_wm_protocols: unsafe extern "C" fn(*mut Display, Window, *mut Atom, c_int) -> c_int,
    flush: unsafe extern "C" fn(*mut Display) -> c_int,
    pending: unsafe extern "C" fn(*mut Display) -> c_int,
    next_event: unsafe extern "C" fn(*mut Display, *mut [c_long; 24]) -> c_int,
    connection_number: unsafe extern "C" fn(*mut Display) -> c_int,
    get_geometry: unsafe extern "C" fn(
        *mut Display,
        Window,
        *mut Window,
        *mut c_int,
        *mut c_int,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
    ) -> c_int,
}

fn xlib() -> Result<&'static Xlib, String> {
    use std::sync::OnceLock;
    static X: OnceLock<Result<Xlib, String>> = OnceLock::new();
    X.get_or_init(|| {
        // SAFETY: dlopen / dlsym with NUL-terminated names; each symbol is cast to the signature <X11/Xlib.h> declares.
        unsafe {
            let h = dlopen(c"libX11.so.6".as_ptr(), RTLD_NOW);
            if h.is_null() {
                return Err("libX11.so.6 is not installed".into());
            }
            macro_rules! sym {
                ($n:literal) => {{
                    let p = dlsym(h, concat!($n, "\0").as_ptr().cast());
                    if p.is_null() {
                        return Err(format!("libX11 has no {}", $n));
                    }
                    std::mem::transmute(p)
                }};
            }
            Ok(Xlib {
                open_display: sym!("XOpenDisplay"),
                close_display: sym!("XCloseDisplay"),
                default_root: sym!("XDefaultRootWindow"),
                create_simple_window: sym!("XCreateSimpleWindow"),
                destroy_window: sym!("XDestroyWindow"),
                map_window: sym!("XMapWindow"),
                resize_window: sym!("XResizeWindow"),
                select_input: sym!("XSelectInput"),
                store_name: sym!("XStoreName"),
                intern_atom: sym!("XInternAtom"),
                set_wm_protocols: sym!("XSetWMProtocols"),
                flush: sym!("XFlush"),
                pending: sym!("XPending"),
                next_event: sym!("XNextEvent"),
                connection_number: sym!("XConnectionNumber"),
                get_geometry: sym!("XGetGeometry"),
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The size of a window another connection made (a plug-in's view that did not say how large it is).
pub fn window_size(id: u64) -> Option<(i32, i32)> {
    let x = xlib().ok()?;
    // SAFETY: a display opened and closed here; every out pointer is valid. The caller names a window that exists.
    unsafe {
        let dpy = (x.open_display)(std::ptr::null());
        if dpy.is_null() {
            return None;
        }
        let (mut root, mut px, mut py) = (0, 0, 0);
        let (mut w, mut h, mut b, mut d) = (0, 0, 0, 0);
        let ok = (x.get_geometry)(
            dpy,
            id as Window,
            &mut root,
            &mut px,
            &mut py,
            &mut w,
            &mut h,
            &mut b,
            &mut d,
        );
        (x.close_display)(dpy);
        (ok != 0).then_some((w as i32, h as i32))
    }
}

pub struct HostWindow {
    x: &'static Xlib,
    dpy: *mut Display,
    win: Window,
    wm_delete: Atom,
    closed: bool,
}

impl HostWindow {
    /// Opens the display (`DISPLAY`) and a mapped window of `w` x `h` pixels.
    pub fn open(title: &str, w: u32, h: u32) -> Result<HostWindow, String> {
        let x = xlib()?;
        // SAFETY: Xlib calls on the display this function opened; every pointer passed is valid for the call.
        unsafe {
            let dpy = (x.open_display)(std::ptr::null());
            if dpy.is_null() {
                return Err("cannot open the X display (is DISPLAY set?)".into());
            }
            let root = (x.default_root)(dpy);
            let win =
                (x.create_simple_window)(dpy, root, 80, 80, w.max(1), h.max(1), 0, 0, 0x202020);
            (x.select_input)(dpy, win, STRUCTURE_NOTIFY_MASK);
            let t = CString::new(title.replace('\0', " ")).unwrap_or_default();
            (x.store_name)(dpy, win, t.as_ptr());
            let mut wm_delete = (x.intern_atom)(dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
            (x.set_wm_protocols)(dpy, win, &mut wm_delete, 1);
            (x.map_window)(dpy, win);
            (x.flush)(dpy);
            Ok(HostWindow {
                x,
                dpy,
                win,
                wm_delete,
                closed: false,
            })
        }
    }

    /// The window id to give a plug-in as the parent (`X11EmbedWindowID`).
    pub fn id(&self) -> u64 {
        self.win
    }

    pub fn resize(&self, w: u32, h: u32) {
        // SAFETY: our display and window.
        unsafe {
            (self.x.resize_window)(self.dpy, self.win, w.max(1), h.max(1));
            (self.x.flush)(self.dpy);
        }
    }

    /// Reads pending events; true once the user closed the window (the window manager's close request).
    pub fn closed(&mut self) -> bool {
        // SAFETY: our display; the event buffer is large enough for any XEvent; the union is read by its type.
        unsafe {
            while (self.x.pending)(self.dpy) > 0 {
                let mut ev = [0 as c_long; 24];
                (self.x.next_event)(self.dpy, &mut ev);
                let ty = *(ev.as_ptr().cast::<c_int>());
                if ty == CLIENT_MESSAGE {
                    // XClientMessageEvent: data.l[0] sits after type, serial, send_event, display, window, message_type, format
                    let first = ev[7];
                    if first as c_ulong == self.wm_delete {
                        self.closed = true;
                    }
                }
            }
        }
        self.closed
    }

    /// The connection's file descriptor (for `poll`).
    pub fn fd(&self) -> i32 {
        // SAFETY: our display.
        unsafe { (self.x.connection_number)(self.dpy) }
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: our display and window, closed exactly once.
        unsafe {
            (self.x.destroy_window)(self.dpy, self.win);
            (self.x.flush)(self.dpy);
            (self.x.close_display)(self.dpy);
        }
    }
}
