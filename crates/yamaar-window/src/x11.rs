//! Linux/BSD back-end: Xlib, loaded at run time with `dlopen("libX11.so.6")` (no build-time dependency, no crate).
//!
//! Unsafe is confined to this file: FFI calls through function pointers resolved by `dlsym` (the library is never unloaded)
//! and reads of the `XEvent` union by event type. Layouts below are the LP64 layouts from `<X11/Xlib.h>`.
#![allow(unsafe_code)]
#![allow(non_snake_case, non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::{
    Backend, CursorIcon, Key, Modifiers, MouseButton, ResizeEdge, Synthetic, WindowConfig,
    WindowError, WindowEvent,
};

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
}
#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}
const RTLD_NOW: c_int = 2;
const POLLIN: i16 = 1;

/// The X11 id of this process's first-opened window (0 until one has opened). Every window `X11Window::open` creates
/// — the main window and each floating editor alike, each on its own `XOpenDisplay` connection — advertises
/// `WM_CLIENT_LEADER` pointing at this one id (ICCCM 5.1), so a window manager groups them as one application
/// (shared taskbar entry, raised / minimised together) instead of as unrelated top-level windows. A window id is a
/// server-side resource, valid from any connection to the same server, so naming it across connections is correct.
static CLIENT_LEADER: AtomicU64 = AtomicU64::new(0);

type Display = c_void;
type Window = c_ulong;
type Atom = c_ulong;
type Cursor = c_ulong;
type GC = *mut c_void;
type KeySym = c_ulong;

#[repr(C)]
#[derive(Clone, Copy)]
struct XEvent {
    pad: [c_long; 24],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XAnyEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XKeyEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    keycode: c_uint,
    same_screen: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XButtonEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    button: c_uint,
    same_screen: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XMotionEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    is_hint: c_char,
    same_screen: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XPropertyEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    atom: Atom,
    time: c_ulong,
    state: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XConfigureEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    event: Window,
    window: Window,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border_width: c_int,
    above: Window,
    override_redirect: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct XClientMessageEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    message_type: Atom,
    format: c_int,
    data: [c_long; 5],
}
#[repr(C)]
struct XImageHead {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *mut c_char,
}
#[repr(C)]
#[derive(Default)]
struct XSizeHints {
    flags: c_long,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    min_width: c_int,
    min_height: c_int,
    max_width: c_int,
    max_height: c_int,
    width_inc: c_int,
    height_inc: c_int,
    min_aspect: [c_int; 2],
    max_aspect: [c_int; 2],
    base_width: c_int,
    base_height: c_int,
    win_gravity: c_int,
}

const KEY_PRESS: c_int = 2;
const KEY_RELEASE: c_int = 3;
const BUTTON_PRESS: c_int = 4;
const BUTTON_RELEASE: c_int = 5;
const MOTION_NOTIFY: c_int = 6;
const LEAVE_NOTIFY: c_int = 8;
const FOCUS_IN: c_int = 9;
const FOCUS_OUT: c_int = 10;
const EXPOSE: c_int = 12;
const CONFIGURE_NOTIFY: c_int = 22;
const CLIENT_MESSAGE: c_int = 33;

const MASK_KEY_PRESS: c_long = 1 << 0;
const MASK_KEY_RELEASE: c_long = 1 << 1;
const MASK_BUTTON_PRESS: c_long = 1 << 2;
const MASK_BUTTON_RELEASE: c_long = 1 << 3;
const MASK_LEAVE: c_long = 1 << 5;
const MASK_POINTER_MOTION: c_long = 1 << 6;
const MASK_BUTTON_MOTION: c_long = 1 << 13;
const MASK_EXPOSURE: c_long = 1 << 15;
const MASK_STRUCTURE: c_long = 1 << 17;
const MASK_FOCUS: c_long = 1 << 21;
const MASK_PROPERTY: c_long = 1 << 22;
const PROPERTY_NOTIFY: c_int = 28;

macro_rules! xfns {
    ($($name:ident : fn($($arg:ty),*) -> $ret:ty;)*) => {
        // Some symbols (e.g. `XGetInputFocus`) are loaded for use only by the test suite's own verification of what
        // another function (`XSetInputFocus`) did; `cfg(test)` alone does not silence `dead_code` for a non-test
        // build, since the field genuinely goes unread there.
        #[allow(dead_code)]
        struct Lib { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Lib {
            fn load() -> Result<Lib, WindowError> {
                // SAFETY: dlopen of a system library by name; the handle is intentionally never closed.
                let h = unsafe {
                    let mut h = dlopen(c"libX11.so.6".as_ptr(), RTLD_NOW);
                    if h.is_null() { h = dlopen(c"libX11.so".as_ptr(), RTLD_NOW); }
                    h
                };
                if h.is_null() {
                    return Err(WindowError::Unavailable("libX11.so.6 could not be loaded".into()));
                }
                Ok(Lib { $($name: {
                    let n = CString::new(stringify!($name)).expect("symbol name");
                    // SAFETY: dlsym on a live handle; the symbol has the C signature declared in the macro invocation.
                    let p = unsafe { dlsym(h, n.as_ptr()) };
                    if p.is_null() { return Err(WindowError::Unavailable(format!("missing Xlib symbol {}", stringify!($name)))); }
                    // SAFETY: function pointer of the declared signature (checked against <X11/Xlib.h>).
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) -> $ret>(p) }
                },)* })
            }
        }
    };
}

xfns! {
    XOpenDisplay: fn(*const c_char) -> *mut Display;
    XCloseDisplay: fn(*mut Display) -> c_int;
    XDefaultScreen: fn(*mut Display) -> c_int;
    XRootWindow: fn(*mut Display, c_int) -> Window;
    XBlackPixel: fn(*mut Display, c_int) -> c_ulong;
    XDefaultDepth: fn(*mut Display, c_int) -> c_int;
    XDefaultVisual: fn(*mut Display, c_int) -> *mut c_void;
    XCreateSimpleWindow: fn(*mut Display, Window, c_int, c_int, c_uint, c_uint, c_uint, c_ulong, c_ulong) -> Window;
    XDestroyWindow: fn(*mut Display, Window) -> c_int;
    XSelectInput: fn(*mut Display, Window, c_long) -> c_int;
    XMapWindow: fn(*mut Display, Window) -> c_int;
    XStoreName: fn(*mut Display, Window, *const c_char) -> c_int;
    XInternAtom: fn(*mut Display, *const c_char, c_int) -> Atom;
    XSetWMProtocols: fn(*mut Display, Window, *mut Atom, c_int) -> c_int;
    XSetWMNormalHints: fn(*mut Display, Window, *mut XSizeHints) -> ();
    XPending: fn(*mut Display) -> c_int;
    XNextEvent: fn(*mut Display, *mut XEvent) -> c_int;
    XFlush: fn(*mut Display) -> c_int;
    XSync: fn(*mut Display, c_int) -> c_int;
    XConnectionNumber: fn(*mut Display) -> c_int;
    XCreateGC: fn(*mut Display, Window, c_ulong, *mut c_void) -> GC;
    XFreeGC: fn(*mut Display, GC) -> c_int;
    XCreateImage: fn(*mut Display, *mut c_void, c_uint, c_int, c_int, *mut c_char, c_uint, c_uint, c_int, c_int) -> *mut c_void;
    XDestroyImage: fn(*mut c_void) -> c_int;
    XPutImage: fn(*mut Display, Window, GC, *mut c_void, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int;
    XLookupKeysym: fn(*mut XKeyEvent, c_int) -> KeySym;
    XLookupString: fn(*mut XKeyEvent, *mut c_char, c_int, *mut KeySym, *mut c_void) -> c_int;
    XKeysymToKeycode: fn(*mut Display, KeySym) -> c_uint;
    XCreateFontCursor: fn(*mut Display, c_uint) -> Cursor;
    XDefineCursor: fn(*mut Display, Window, Cursor) -> c_int;
    XResourceManagerString: fn(*mut Display) -> *mut c_char;
    XGetWindowProperty: fn(*mut Display, Window, Atom, c_long, c_long, c_int, Atom, *mut Atom, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut u8) -> c_int;
    XFree: fn(*mut c_void) -> c_int;
    XResizeWindow: fn(*mut Display, Window, c_uint, c_uint) -> c_int;
    XSendEvent: fn(*mut Display, Window, c_int, c_long, *mut XEvent) -> c_int;
    XChangeProperty: fn(*mut Display, Window, Atom, Atom, c_int, c_int, *const u8, c_int) -> c_int;
    XQueryPointer: fn(*mut Display, Window, *mut Window, *mut Window, *mut c_int, *mut c_int, *mut c_int, *mut c_int, *mut c_uint) -> c_int;
    XUngrabPointer: fn(*mut Display, c_ulong) -> c_int;
    XTranslateCoordinates: fn(*mut Display, Window, Window, c_int, c_int, *mut c_int, *mut c_int, *mut Window) -> c_int;
    XMoveWindow: fn(*mut Display, Window, c_int, c_int) -> c_int;
    XRaiseWindow: fn(*mut Display, Window) -> c_int;
    XSetInputFocus: fn(*mut Display, Window, c_int, c_ulong) -> c_int;
    XGetInputFocus: fn(*mut Display, *mut Window, *mut c_int) -> c_int;
}

pub struct X11Window {
    fullscreen: bool,
    /// No window-manager frame (`WindowConfig::custom_titlebar`): the application draws the title row.
    frameless: bool,
    lib: Lib,
    dpy: *mut Display,
    win: Window,
    gc: GC,
    depth: c_int,
    visual: *mut c_void,
    wm_delete: Atom,
    width: u32,
    height: u32,
    scale: f32,
    /// `true` when `YAMAAR_SCALE` / `scale_override` pins the scale (live DPI changes are then ignored).
    scale_fixed: bool,
    root: Window,
    rm_atom: Atom,
    min_logical: (u32, u32),
    resizable: bool,
    cursors: [Cursor; 10],
    cur_cursor: CursorIcon,
    mouse_inside: bool,
    last_mods: Modifiers,
}

/// Pull `Xft.dpi` out of an X resource database text (`RESOURCE_MANAGER`).
pub(crate) fn parse_xft_dpi(db: &str) -> Option<f32> {
    db.lines().find_map(|l| {
        l.trim()
            .strip_prefix("Xft.dpi:")
            .and_then(|v| v.trim().parse::<f32>().ok())
    })
}

/// Xft DPI -> UI scale, quantised to 0.25 steps (96 dpi = 1.0).
pub(crate) fn dpi_to_scale(dpi: f32) -> f32 {
    (((dpi / 96.0) * 4.0).round() / 4.0).clamp(0.5, 8.0)
}

fn read_xft_dpi(rm: *mut c_char) -> Option<f32> {
    if rm.is_null() {
        return None;
    }
    // SAFETY: XResourceManagerString returns a NUL-terminated string owned by the display.
    let s = unsafe { CStr::from_ptr(rm) }.to_string_lossy().into_owned();
    parse_xft_dpi(&s)
}

fn modifiers(state: c_uint) -> Modifiers {
    Modifiers {
        shift: state & 1 != 0,
        ctrl: state & 4 != 0,
        alt: state & 8 != 0,
        meta: state & 64 != 0,
    }
}

fn keysym_to_key(ks: KeySym) -> Key {
    match ks {
        0xff08 => Key::Backspace,
        0xff09 | 0xfe20 => Key::Tab,
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xffff => Key::Delete,
        0xff50 => Key::Home,
        0xff51 => Key::Left,
        0xff52 => Key::Up,
        0xff53 => Key::Right,
        0xff54 => Key::Down,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0xff57 => Key::End,
        0x20 => Key::Space,
        0xffbe..=0xffc9 => Key::F((ks - 0xffbe + 1) as u8),
        0x21..=0x7e => Key::Char((ks as u8 as char).to_ascii_lowercase()),
        _ => Key::Unknown,
    }
}

fn key_to_keysym(k: Key) -> KeySym {
    match k {
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Delete => 0xffff,
        Key::Home => 0xff50,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::Space => 0x20,
        Key::F(n) => 0xffbe + (n.clamp(1, 12) as c_ulong - 1),
        Key::Char(c) => c as c_ulong,
        Key::Unknown => 0,
    }
}

impl X11Window {
    pub fn open(cfg: &WindowConfig) -> Result<X11Window, WindowError> {
        if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
            return Err(WindowError::Unavailable("DISPLAY is not set".into()));
        }
        let lib = Lib::load()?;
        // SAFETY: all calls below use the display/window handles created here; strings are NUL-terminated CStrings that outlive the calls.
        unsafe {
            let dpy = (lib.XOpenDisplay)(std::ptr::null());
            if dpy.is_null() {
                return Err(WindowError::Unavailable(
                    "XOpenDisplay failed (cannot connect to the X server)".into(),
                ));
            }
            let screen = (lib.XDefaultScreen)(dpy);
            let root = (lib.XRootWindow)(dpy, screen);
            let depth = (lib.XDefaultDepth)(dpy, screen);
            let visual = (lib.XDefaultVisual)(dpy, screen);
            let dpi = read_xft_dpi((lib.XResourceManagerString)(dpy)).unwrap_or(96.0);
            let detected = dpi_to_scale(dpi);
            let scale = cfg.scale_override.unwrap_or(detected).clamp(0.5, 8.0);
            let w = ((cfg.width as f32) * scale).round() as u32;
            let h = ((cfg.height as f32) * scale).round() as u32;
            let black = (lib.XBlackPixel)(dpy, screen);
            let win = (lib.XCreateSimpleWindow)(dpy, root, 0, 0, w, h, 0, black, black);
            if win == 0 {
                (lib.XCloseDisplay)(dpy);
                return Err(WindowError::Failed("XCreateSimpleWindow failed".into()));
            }
            let title = CString::new(cfg.title.replace('\0', " ")).unwrap_or_default();
            (lib.XStoreName)(dpy, win, title.as_ptr());
            (lib.XSelectInput)(
                dpy,
                win,
                MASK_KEY_PRESS
                    | MASK_KEY_RELEASE
                    | MASK_BUTTON_PRESS
                    | MASK_BUTTON_RELEASE
                    | MASK_POINTER_MOTION
                    | MASK_BUTTON_MOTION
                    | MASK_LEAVE
                    | MASK_EXPOSURE
                    | MASK_STRUCTURE
                    | MASK_FOCUS,
            );
            let mut del = (lib.XInternAtom)(dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
            (lib.XSetWMProtocols)(dpy, win, &mut del, 1);
            let mut hints = XSizeHints {
                flags: 1 << 4,
                min_width: (cfg.min_width as f32 * scale) as c_int,
                min_height: (cfg.min_height as f32 * scale) as c_int,
                ..Default::default()
            };
            if !cfg.resizable {
                hints.flags |= 1 << 5;
                hints.max_width = w as c_int;
                hints.max_height = h as c_int;
                hints.min_width = w as c_int;
                hints.min_height = h as c_int;
            }
            (lib.XSetWMNormalHints)(dpy, win, &mut hints);
            // Ownership / application association: WM_CLIENT_LEADER groups every window this process opens under one
            // leader (the first one), and _NET_WM_PID (EWMH) names the owning process — together what tells a window
            // manager "this belongs to YamAarStudio", not some unrelated external window. The leader names itself
            // (standard ICCCM practice) the first time this runs.
            let leader = match CLIENT_LEADER.compare_exchange(
                0,
                win as u64,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => win as u64,
                Err(existing) => existing,
            };
            let client_leader = (lib.XInternAtom)(dpy, c"WM_CLIENT_LEADER".as_ptr(), 0);
            let window_type = (lib.XInternAtom)(dpy, c"WINDOW".as_ptr(), 0);
            let leader_prop: [c_long; 1] = [leader as c_long];
            (lib.XChangeProperty)(
                dpy,
                win,
                client_leader,
                window_type,
                32,
                0, // PropModeReplace
                leader_prop.as_ptr().cast::<u8>(),
                1,
            );
            let net_wm_pid = (lib.XInternAtom)(dpy, c"_NET_WM_PID".as_ptr(), 0);
            let cardinal = (lib.XInternAtom)(dpy, c"CARDINAL".as_ptr(), 0);
            let pid_prop: [c_long; 1] = [std::process::id() as c_long];
            (lib.XChangeProperty)(
                dpy,
                win,
                net_wm_pid,
                cardinal,
                32,
                0, // PropModeReplace
                pid_prop.as_ptr().cast::<u8>(),
                1,
            );
            if cfg.custom_titlebar {
                // Motif hints are what window managers read to drop the frame: flags MWM_HINTS_DECORATIONS, no decorations.
                let motif = (lib.XInternAtom)(dpy, c"_MOTIF_WM_HINTS".as_ptr(), 0);
                let motif_hints: [c_long; 5] = [1 << 1, 0, 0, 0, 0];
                (lib.XChangeProperty)(
                    dpy,
                    win,
                    motif,
                    motif,
                    32,
                    0, // PropModeReplace
                    motif_hints.as_ptr().cast::<u8>(),
                    5,
                );
            }
            // Live DPI: watch the root window's RESOURCE_MANAGER property (Xft.dpi changes when the user edits it with xrdb or a
            // desktop settings daemon rewrites it). XResourceManagerString is a snapshot taken at XOpenDisplay and never refreshes.
            let rm_atom = (lib.XInternAtom)(dpy, c"RESOURCE_MANAGER".as_ptr(), 0);
            if cfg.scale_override.is_none() {
                (lib.XSelectInput)(dpy, root, MASK_PROPERTY);
            }
            let gc = (lib.XCreateGC)(dpy, win, 0, std::ptr::null_mut());
            // X font cursors: arrow, hand, I-beam, left-right, up-down, move, not allowed, for the diagonal resizes the
            // bottom-right (14) and bottom-left (12) corner cursors, and crosshair (34)
            let shapes: [c_uint; 10] = [68, 60, 152, 108, 116, 52, 24, 14, 12, 34];
            let mut cursors = [0; 10];
            for (i, s) in shapes.iter().enumerate() {
                cursors[i] = (lib.XCreateFontCursor)(dpy, *s);
            }
            (lib.XMapWindow)(dpy, win);
            (lib.XFlush)(dpy);
            Ok(X11Window {
                fullscreen: false,
                frameless: cfg.custom_titlebar,
                lib,
                dpy,
                win,
                gc,
                depth,
                visual,
                wm_delete: del,
                width: w,
                height: h,
                scale,
                scale_fixed: cfg.scale_override.is_some(),
                root,
                rm_atom,
                min_logical: (cfg.min_width, cfg.min_height),
                resizable: cfg.resizable,
                cursors,
                cur_cursor: CursorIcon::Arrow,
                mouse_inside: false,
                last_mods: Modifiers::default(),
            })
        }
    }

    /// Re-read `Xft.dpi` from the root window's `RESOURCE_MANAGER` and, if the quantised scale changed, update the size hints
    /// and emit `ScaleChanged`.
    fn refresh_scale(&mut self, out: &mut Vec<WindowEvent>) {
        let Some(db) = self.read_resource_manager() else {
            return;
        };
        let Some(dpi) = parse_xft_dpi(&db) else {
            return;
        };
        let new = dpi_to_scale(dpi);
        if (new - self.scale).abs() < 1e-3 {
            return;
        }
        self.scale = new;
        if self.resizable {
            let mut hints = XSizeHints {
                flags: 1 << 4,
                min_width: (self.min_logical.0 as f32 * new) as c_int,
                min_height: (self.min_logical.1 as f32 * new) as c_int,
                ..Default::default()
            };
            // SAFETY: valid display/window; hints is a local C struct.
            unsafe { (self.lib.XSetWMNormalHints)(self.dpy, self.win, &mut hints) };
        }
        yamaar_core::diag!(
            yamaar_core::diag::Level::Info,
            "window.x11",
            "xft.dpi changed dpi={dpi} scale={new}"
        );
        out.push(WindowEvent::ScaleChanged { scale: new });
    }

    /// `_NET_WM_STATE_MAXIMIZED_HORZ` and `_VERT`.
    fn max_atoms(&self) -> (Atom, Atom) {
        // SAFETY: valid display.
        unsafe {
            (
                (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE_MAXIMIZED_HORZ".as_ptr(), 0),
                (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE_MAXIMIZED_VERT".as_ptr(), 0),
            )
        }
    }

    /// A client message about this window, sent to the root window where the window manager listens.
    ///
    /// # Safety
    /// The display and window must be valid.
    unsafe fn send_root_message(&self, message_type: Atom, data: [c_long; 5]) {
        let root = (self.lib.XRootWindow)(self.dpy, (self.lib.XDefaultScreen)(self.dpy));
        let mut ev = XEvent { pad: [0; 24] };
        *(&mut ev as *mut XEvent as *mut XClientMessageEvent) = XClientMessageEvent {
            type_: CLIENT_MESSAGE,
            serial: 0,
            send_event: 1,
            display: self.dpy,
            window: self.win,
            message_type,
            format: 32,
            data,
        };
        // SubstructureRedirectMask | SubstructureNotifyMask
        (self.lib.XSendEvent)(self.dpy, root, 0, (1 << 20) | (1 << 19), &mut ev);
        (self.lib.XSync)(self.dpy, 0);
    }

    fn read_resource_manager(&self) -> Option<String> {
        let (mut ty, mut fmt, mut n, mut after): (Atom, c_int, c_ulong, c_ulong) = (0, 0, 0, 0);
        let mut data: *mut u8 = std::ptr::null_mut();
        // SAFETY: valid display/root; out-pointers are locals; the returned buffer is freed with XFree below.
        unsafe {
            let rc = (self.lib.XGetWindowProperty)(
                self.dpy,
                self.root,
                self.rm_atom,
                0,
                65536,
                0,
                0,
                &mut ty,
                &mut fmt,
                &mut n,
                &mut after,
                &mut data,
            );
            if rc != 0 || data.is_null() {
                return None;
            }
            let text = if fmt == 8 {
                Some(
                    String::from_utf8_lossy(std::slice::from_raw_parts(data, n as usize))
                        .into_owned(),
                )
            } else {
                None
            };
            (self.lib.XFree)(data.cast());
            text
        }
    }

    fn handle(&mut self, ev: &mut XEvent, out: &mut Vec<WindowEvent>) {
        // SAFETY: XEvent is a 192-byte union whose first int is the event type; each cast below matches that type's layout.
        unsafe {
            let any = *(ev as *const XEvent as *const XAnyEvent);
            match any.type_ {
                KEY_PRESS | KEY_RELEASE => {
                    let mut k = *(ev as *const XEvent as *const XKeyEvent);
                    let mods = modifiers(k.state);
                    self.last_mods = mods;
                    let ks = (self.lib.XLookupKeysym)(&mut k, 0);
                    let key = keysym_to_key(ks);
                    if any.type_ == KEY_PRESS {
                        out.push(WindowEvent::KeyDown { key, mods });
                        if !mods.ctrl && !mods.meta {
                            let mut buf = [0 as c_char; 16];
                            let mut sym: KeySym = 0;
                            let n = (self.lib.XLookupString)(
                                &mut k,
                                buf.as_mut_ptr(),
                                16,
                                &mut sym,
                                std::ptr::null_mut(),
                            );
                            for &raw in buf.iter().take(n.max(0) as usize) {
                                let b = raw as u8;
                                let c = b as char; // Latin-1
                                if !c.is_control() {
                                    out.push(WindowEvent::Text(c));
                                }
                            }
                        }
                    } else {
                        out.push(WindowEvent::KeyUp { key, mods });
                    }
                }
                BUTTON_PRESS | BUTTON_RELEASE => {
                    let b = *(ev as *const XEvent as *const XButtonEvent);
                    self.last_mods = modifiers(b.state);
                    let (x, y) = (b.x as f32, b.y as f32);
                    let press = any.type_ == BUTTON_PRESS;
                    match b.button {
                        1..=3 => {
                            let button =
                                [MouseButton::Left, MouseButton::Middle, MouseButton::Right]
                                    [(b.button - 1) as usize];
                            out.push(if press {
                                WindowEvent::MouseDown {
                                    x,
                                    y,
                                    button,
                                    mods: self.last_mods,
                                }
                            } else {
                                WindowEvent::MouseUp { x, y, button }
                            });
                        }
                        4..=7 if press => {
                            let (dx, dy) = match b.button {
                                4 => (0.0, -1.0),
                                5 => (0.0, 1.0),
                                6 => (-1.0, 0.0),
                                _ => (1.0, 0.0),
                            };
                            out.push(WindowEvent::Wheel { x, y, dx, dy });
                        }
                        _ => {}
                    }
                }
                MOTION_NOTIFY => {
                    let m = *(ev as *const XEvent as *const XMotionEvent);
                    self.mouse_inside = true;
                    out.push(WindowEvent::MouseMove {
                        x: m.x as f32,
                        y: m.y as f32,
                    });
                }
                LEAVE_NOTIFY => {
                    self.mouse_inside = false;
                    out.push(WindowEvent::MouseLeave);
                }
                FOCUS_IN => out.push(WindowEvent::Focus(true)),
                FOCUS_OUT => out.push(WindowEvent::Focus(false)),
                EXPOSE => {
                    let e = *(ev as *const XEvent as *const [c_int; 12]);
                    // count is the last int of XExposeEvent (after serial..window, x,y,w,h,count); coalesce to the final one.
                    let _ = e;
                    out.push(WindowEvent::Expose);
                }
                CONFIGURE_NOTIFY => {
                    let c = *(ev as *const XEvent as *const XConfigureEvent);
                    let (w, h) = (c.width.max(1) as u32, c.height.max(1) as u32);
                    if (w, h) != (self.width, self.height) {
                        self.width = w;
                        self.height = h;
                        yamaar_core::diag!(
                            yamaar_core::diag::Level::Debug,
                            "window.x11",
                            "resized w={w} h={h} scale={}",
                            self.scale
                        );
                        out.push(WindowEvent::Resized {
                            width: w,
                            height: h,
                        });
                    }
                }
                PROPERTY_NOTIFY => {
                    let p = *(ev as *const XEvent as *const XPropertyEvent);
                    if p.atom == self.rm_atom && !self.scale_fixed {
                        self.refresh_scale(out);
                    }
                }
                CLIENT_MESSAGE => {
                    let m = *(ev as *const XEvent as *const XClientMessageEvent);
                    if m.data[0] as Atom == self.wm_delete {
                        out.push(WindowEvent::CloseRequested);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Backend for X11Window {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn scale_factor(&self) -> f32 {
        self.scale
    }
    fn poll_events(&mut self, out: &mut Vec<WindowEvent>) {
        // SAFETY: valid display; XNextEvent only called when XPending > 0 so it never blocks.
        unsafe {
            while (self.lib.XPending)(self.dpy) > 0 {
                let mut ev = XEvent { pad: [0; 24] };
                (self.lib.XNextEvent)(self.dpy, &mut ev);
                self.handle(&mut ev, out);
            }
        }
        // Coalesce redundant Expose events.
        let mut seen = false;
        out.retain(|e| {
            if *e == WindowEvent::Expose {
                let keep = !seen;
                seen = true;
                keep
            } else {
                true
            }
        });
    }
    fn wait_events(&mut self, out: &mut Vec<WindowEvent>, timeout: Option<Duration>) {
        // SAFETY: valid display; poll(2) on its connection fd.
        unsafe {
            if (self.lib.XPending)(self.dpy) == 0 {
                let mut fd = PollFd {
                    fd: (self.lib.XConnectionNumber)(self.dpy),
                    events: POLLIN,
                    revents: 0,
                };
                let ms = timeout.map_or(-1, |t| t.as_millis().min(i32::MAX as u128) as c_int);
                let start = Instant::now();
                poll(&mut fd, 1, ms);
                let _ = start;
            }
        }
        self.poll_events(out);
    }
    fn present(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
        dirty: Option<(i32, i32, i32, i32)>,
    ) {
        if pixels.len() < (width as usize) * (height as usize) || width == 0 || height == 0 {
            return;
        }
        let (x0, y0, x1, y1) = match dirty {
            Some((a, b, c, d)) => (
                a.clamp(0, width as i32),
                b.clamp(0, height as i32),
                c.clamp(0, width as i32),
                d.clamp(0, height as i32),
            ),
            None => (0, 0, width as i32, height as i32),
        };
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        // SAFETY: the XImage borrows `pixels` for the duration of XPutImage only; `data` is nulled before XDestroyImage so Xlib never frees our memory.
        unsafe {
            let img = (self.lib.XCreateImage)(
                self.dpy,
                self.visual,
                self.depth as c_uint,
                2,
                0,
                pixels.as_ptr() as *mut c_char,
                width,
                height,
                32,
                (width * 4) as c_int,
            );
            if img.is_null() {
                return;
            }
            (self.lib.XPutImage)(
                self.dpy,
                self.win,
                self.gc,
                img,
                x0,
                y0,
                x0,
                y0,
                (x1 - x0) as c_uint,
                (y1 - y0) as c_uint,
            );
            (*(img as *mut XImageHead)).data = std::ptr::null_mut();
            (self.lib.XDestroyImage)(img);
            (self.lib.XFlush)(self.dpy);
        }
    }
    fn set_cursor(&mut self, c: CursorIcon) {
        if c == self.cur_cursor {
            return;
        }
        self.cur_cursor = c;
        let i = match c {
            CursorIcon::Arrow => 0,
            CursorIcon::Hand => 1,
            CursorIcon::IBeam => 2,
            CursorIcon::ResizeH => 3,
            CursorIcon::ResizeV => 4,
            CursorIcon::Move => 5,
            CursorIcon::NotAllowed => 6,
            CursorIcon::ResizeNwSe => 7,
            CursorIcon::ResizeNeSw => 8,
            CursorIcon::Crosshair => 9,
        };
        // SAFETY: valid display/window/cursor handles.
        unsafe {
            (self.lib.XDefineCursor)(self.dpy, self.win, self.cursors[i]);
            (self.lib.XFlush)(self.dpy);
        }
    }
    fn set_title(&mut self, title: &str) {
        let t = CString::new(title.replace('\0', " ")).unwrap_or_default();
        // SAFETY: valid display/window; NUL-terminated string.
        unsafe {
            (self.lib.XStoreName)(self.dpy, self.win, t.as_ptr());
            (self.lib.XFlush)(self.dpy);
        }
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), WindowError> {
        // SAFETY: valid display/window.
        unsafe {
            (self.lib.XResizeWindow)(self.dpy, self.win, width.max(1), height.max(1));
            (self.lib.XSync)(self.dpy, 0);
        }
        Ok(())
    }
    fn position(&self) -> Result<(i32, i32), WindowError> {
        // SAFETY: valid display and windows; the outputs are locals that outlive the call.
        unsafe {
            let (mut x, mut y, mut child) = (0 as c_int, 0 as c_int, 0 as Window);
            (self.lib.XTranslateCoordinates)(
                self.dpy, self.win, self.root, 0, 0, &mut x, &mut y, &mut child,
            );
            Ok((x, y))
        }
    }
    fn set_position(&mut self, x: i32, y: i32) -> Result<(), WindowError> {
        // SAFETY: valid display / window.
        unsafe {
            (self.lib.XMoveWindow)(self.dpy, self.win, x as c_int, y as c_int);
            (self.lib.XFlush)(self.dpy);
        }
        Ok(())
    }
    fn raise(&mut self) -> Result<(), WindowError> {
        // SAFETY: valid display / window.
        unsafe {
            (self.lib.XRaiseWindow)(self.dpy, self.win);
            (self.lib.XFlush)(self.dpy);
        }
        Ok(())
    }
    fn focus(&mut self) -> Result<(), WindowError> {
        // RevertToParent (2): if this window later becomes invisible/unmapped, focus reverts to whatever contains
        // it, rather than to nothing (RevertToNone) or an unrelated previously-focused window (RevertToPointerRoot).
        // CurrentTime (0) is the usual, safe choice outside a specific event's own timestamp.
        // SAFETY: valid display / window.
        unsafe {
            (self.lib.XSetInputFocus)(self.dpy, self.win, 2, 0);
            (self.lib.XFlush)(self.dpy);
        }
        Ok(())
    }
    fn request_close(&mut self) -> Result<(), WindowError> {
        // SAFETY: valid display / window; the client message is fully initialised before XSendEvent. It is the message the
        // window manager sends for the close button (WM_PROTOCOLS carrying WM_DELETE_WINDOW), so the event loop reports
        // `CloseRequested` exactly as it does for the real button.
        unsafe {
            let protocols = (self.lib.XInternAtom)(self.dpy, c"WM_PROTOCOLS".as_ptr(), 0);
            let mut ev = XEvent { pad: [0; 24] };
            *(&mut ev as *mut XEvent as *mut XClientMessageEvent) = XClientMessageEvent {
                type_: CLIENT_MESSAGE,
                serial: 0,
                send_event: 1,
                display: self.dpy,
                window: self.win,
                message_type: protocols,
                format: 32,
                data: [self.wm_delete as c_long, 0, 0, 0, 0],
            };
            (self.lib.XSendEvent)(self.dpy, self.win, 0, 0, &mut ev);
            (self.lib.XFlush)(self.dpy);
        }
        Ok(())
    }
    fn set_fullscreen(&mut self, on: bool) -> Result<(), WindowError> {
        // EWMH: ask the window manager through a `_NET_WM_STATE` client message sent to the root window. Whether the
        // request is honoured (and how the window is decorated / sized) is up to the window manager; the new size
        // arrives as a ConfigureNotify -> `Resized`.
        // SAFETY: valid display / window; the event is fully initialised before XSendEvent.
        unsafe {
            let state = (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE".as_ptr(), 0);
            let fs = (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE_FULLSCREEN".as_ptr(), 0);
            if state == 0 || fs == 0 {
                return Err(WindowError::Unsupported(
                    "the window manager does not advertise _NET_WM_STATE",
                ));
            }
            let root = (self.lib.XRootWindow)(self.dpy, (self.lib.XDefaultScreen)(self.dpy));
            let mut ev = XEvent { pad: [0; 24] };
            *(&mut ev as *mut XEvent as *mut XClientMessageEvent) = XClientMessageEvent {
                type_: 33, // ClientMessage
                serial: 0,
                send_event: 1,
                display: self.dpy,
                window: self.win,
                message_type: state,
                format: 32,
                data: [on as c_long, fs as c_long, 0, 1, 0], // _NET_WM_STATE_ADD / REMOVE, source = application
            };
            // SubstructureRedirectMask | SubstructureNotifyMask
            (self.lib.XSendEvent)(self.dpy, root, 0, (1 << 20) | (1 << 19), &mut ev);
            (self.lib.XSync)(self.dpy, 0);
        }
        self.fullscreen = on;
        Ok(())
    }
    fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }
    fn custom_titlebar_active(&self) -> bool {
        self.frameless
    }
    fn begin_move(&mut self) -> Result<(), WindowError> {
        // _NET_WM_MOVERESIZE, direction 8 = move
        self.send_move_resize(8)
    }
    fn begin_resize(&mut self, edge: ResizeEdge) -> Result<(), WindowError> {
        use ResizeEdge as E;
        // EWMH directions: 0 top-left, 1 top, 2 top-right, 3 right, 4 bottom-right, 5 bottom, 6 bottom-left, 7 left
        let direction = match edge {
            E::TopLeft => 0,
            E::Top => 1,
            E::TopRight => 2,
            E::Right => 3,
            E::BottomRight => 4,
            E::Bottom => 5,
            E::BottomLeft => 6,
            E::Left => 7,
        };
        self.send_move_resize(direction)
    }
    fn can_minimize_maximize(&self) -> bool {
        true
    }
    fn minimize(&mut self) -> Result<(), WindowError> {
        // ICCCM: a `WM_CHANGE_STATE` client message (IconicState = 3) to the root window is what `XIconifyWindow` sends.
        // SAFETY: valid display / window; the event is fully initialised before XSendEvent.
        unsafe {
            let change = (self.lib.XInternAtom)(self.dpy, c"WM_CHANGE_STATE".as_ptr(), 0);
            if change == 0 {
                return Err(WindowError::Unsupported(
                    "the window manager has no WM_CHANGE_STATE",
                ));
            }
            self.send_root_message(change, [3, 0, 0, 0, 0]);
        }
        Ok(())
    }
    fn toggle_maximize(&mut self) -> Result<(), WindowError> {
        // EWMH: `_NET_WM_STATE` toggle of the horizontal and vertical maximised states.
        // SAFETY: valid display / window.
        unsafe {
            let state = (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE".as_ptr(), 0);
            let (h, v) = self.max_atoms();
            if state == 0 || h == 0 || v == 0 {
                return Err(WindowError::Unsupported(
                    "the window manager does not advertise _NET_WM_STATE",
                ));
            }
            // 0 = remove, 1 = add: explicit, so the result does not depend on our own guess of the state
            let add = !self.is_maximized() as c_long;
            self.send_root_message(state, [add, h as c_long, v as c_long, 1, 0]);
        }
        Ok(())
    }
    fn is_maximized(&self) -> bool {
        // SAFETY: valid display / window; out-pointers are locals; the buffer is freed with XFree.
        unsafe {
            let state = (self.lib.XInternAtom)(self.dpy, c"_NET_WM_STATE".as_ptr(), 0);
            let (h, v) = self.max_atoms();
            if state == 0 || h == 0 || v == 0 {
                return false;
            }
            let (mut ty, mut fmt, mut n, mut after): (Atom, c_int, c_ulong, c_ulong) = (0, 0, 0, 0);
            let mut data: *mut u8 = std::ptr::null_mut();
            let rc = (self.lib.XGetWindowProperty)(
                self.dpy, self.win, state, 0, 64, 0, 0, &mut ty, &mut fmt, &mut n, &mut after,
                &mut data,
            );
            if rc != 0 || data.is_null() {
                return false;
            }
            let mut got = (false, false);
            if fmt == 32 {
                // format 32 properties come back as an array of C longs
                let atoms = std::slice::from_raw_parts(data as *const c_long, n as usize);
                got = (
                    atoms.iter().any(|&a| a as Atom == h),
                    atoms.iter().any(|&a| a as Atom == v),
                );
            }
            (self.lib.XFree)(data.cast());
            got.0 && got.1
        }
    }
    fn synthesize(&mut self, s: Synthetic) -> Result<(), WindowError> {
        // SAFETY: events are fully initialised before XSendEvent; the XEvent union is large enough for each variant.
        unsafe {
            let mut ev = XEvent { pad: [0; 24] };
            let mask = match s {
                Synthetic::MouseMove { x, y } => {
                    *(&mut ev as *mut XEvent as *mut XMotionEvent) = XMotionEvent {
                        type_: MOTION_NOTIFY,
                        serial: 0,
                        send_event: 1,
                        display: self.dpy,
                        window: self.win,
                        root: 0,
                        subwindow: 0,
                        time: 0,
                        x,
                        y,
                        x_root: x,
                        y_root: y,
                        state: 0,
                        is_hint: 0,
                        same_screen: 1,
                    };
                    MASK_POINTER_MOTION
                }
                Synthetic::MouseDown { x, y, button } | Synthetic::MouseUp { x, y, button } => {
                    let down = matches!(s, Synthetic::MouseDown { .. });
                    let b = match button {
                        MouseButton::Left => 1,
                        MouseButton::Middle => 2,
                        MouseButton::Right => 3,
                    };
                    *(&mut ev as *mut XEvent as *mut XButtonEvent) = XButtonEvent {
                        type_: if down { BUTTON_PRESS } else { BUTTON_RELEASE },
                        serial: 0,
                        send_event: 1,
                        display: self.dpy,
                        window: self.win,
                        root: 0,
                        subwindow: 0,
                        time: 0,
                        x,
                        y,
                        x_root: x,
                        y_root: y,
                        state: 0,
                        button: b,
                        same_screen: 1,
                    };
                    if down {
                        MASK_BUTTON_PRESS
                    } else {
                        MASK_BUTTON_RELEASE
                    }
                }
                Synthetic::KeyDown { key, mods } | Synthetic::KeyUp { key, mods } => {
                    let down = matches!(s, Synthetic::KeyDown { .. });
                    let code = (self.lib.XKeysymToKeycode)(self.dpy, key_to_keysym(key));
                    if code == 0 {
                        return Err(WindowError::Failed("no keycode for key".into()));
                    }
                    let state = (mods.shift as c_uint)
                        | ((mods.ctrl as c_uint) << 2)
                        | ((mods.alt as c_uint) << 3)
                        | ((mods.meta as c_uint) << 6);
                    *(&mut ev as *mut XEvent as *mut XKeyEvent) = XKeyEvent {
                        type_: if down { KEY_PRESS } else { KEY_RELEASE },
                        serial: 0,
                        send_event: 1,
                        display: self.dpy,
                        window: self.win,
                        root: 0,
                        subwindow: 0,
                        time: 0,
                        x: 0,
                        y: 0,
                        x_root: 0,
                        y_root: 0,
                        state,
                        keycode: code,
                        same_screen: 1,
                    };
                    if down {
                        MASK_KEY_PRESS
                    } else {
                        MASK_KEY_RELEASE
                    }
                }
            };
            (self.lib.XSendEvent)(self.dpy, self.win, 0, mask, &mut ev);
            (self.lib.XSync)(self.dpy, 0);
        }
        Ok(())
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        // SAFETY: handles were created in `open` and are released exactly once.
        unsafe {
            (self.lib.XFreeGC)(self.dpy, self.gc);
            (self.lib.XDestroyWindow)(self.dpy, self.win);
            (self.lib.XCloseDisplay)(self.dpy);
        }
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// The `_MOTIF_WM_HINTS` words of a window (`None` when the property is not set).
    fn motif_hints(w: &X11Window) -> Option<Vec<c_long>> {
        // SAFETY: valid display and window; the returned property is copied out and freed.
        unsafe {
            let motif = (w.lib.XInternAtom)(w.dpy, c"_MOTIF_WM_HINTS".as_ptr(), 0);
            let (mut ty, mut format, mut n, mut after) =
                (0 as Atom, 0 as c_int, 0 as c_ulong, 0 as c_ulong);
            let mut data: *mut u8 = std::ptr::null_mut();
            (w.lib.XGetWindowProperty)(
                w.dpy,
                w.win,
                motif,
                0,
                5,
                0,
                motif,
                &mut ty,
                &mut format,
                &mut n,
                &mut after,
                &mut data,
            );
            if data.is_null() || n == 0 {
                return None;
            }
            let words = std::slice::from_raw_parts(data as *const c_long, n as usize).to_vec();
            (w.lib.XFree)(data.cast());
            Some(words)
        }
    }

    #[test]
    fn a_custom_titlebar_window_has_no_frame_and_can_start_moves_and_resizes() {
        if std::env::var_os("DISPLAY").is_none() {
            eprintln!("SKIPPED: no DISPLAY");
            return;
        }
        let cfg = WindowConfig {
            custom_titlebar: true,
            scale_override: Some(1.0),
            ..WindowConfig::default()
        };
        let Ok(w) = X11Window::open(&cfg) else {
            eprintln!("SKIPPED: cannot open a window here");
            return;
        };
        assert!(w.custom_titlebar_active());
        let hints = motif_hints(&w).expect("the Motif hints are set");
        assert_eq!(hints.len(), 5);
        assert_eq!(hints[0] & (1 << 1), 1 << 1, "the decorations flag is set");
        assert_eq!(hints[2], 0, "no decorations");
        let mut w = w;
        assert!(w.begin_move().is_ok());
        assert!(w.begin_resize(ResizeEdge::BottomRight).is_ok());
    }

    #[test]
    fn a_normal_window_keeps_its_frame() {
        if std::env::var_os("DISPLAY").is_none() {
            eprintln!("SKIPPED: no DISPLAY");
            return;
        }
        let cfg = WindowConfig {
            scale_override: Some(1.0),
            ..WindowConfig::default()
        };
        let Ok(w) = X11Window::open(&cfg) else {
            eprintln!("SKIPPED: cannot open a window here");
            return;
        };
        assert!(!w.custom_titlebar_active());
        assert!(motif_hints(&w).is_none());
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    /// A single format-32 property word of a window (`None` when it is not set).
    fn prop_u32(w: &X11Window, name: &CStr, ty: &CStr) -> Option<c_long> {
        // SAFETY: valid display and window; the returned property is copied out and freed.
        unsafe {
            let prop = (w.lib.XInternAtom)(w.dpy, name.as_ptr(), 0);
            let ty = (w.lib.XInternAtom)(w.dpy, ty.as_ptr(), 0);
            let (mut got_ty, mut format, mut n, mut after) =
                (0 as Atom, 0 as c_int, 0 as c_ulong, 0 as c_ulong);
            let mut data: *mut u8 = std::ptr::null_mut();
            (w.lib.XGetWindowProperty)(
                w.dpy,
                w.win,
                prop,
                0,
                1,
                0,
                ty,
                &mut got_ty,
                &mut format,
                &mut n,
                &mut after,
                &mut data,
            );
            if data.is_null() || n == 0 {
                return None;
            }
            let v = *(data as *const c_long);
            (w.lib.XFree)(data.cast());
            Some(v)
        }
    }

    fn open_or_skip() -> Option<X11Window> {
        if std::env::var_os("DISPLAY").is_none() {
            eprintln!("SKIPPED: no DISPLAY");
            return None;
        }
        let cfg = WindowConfig {
            scale_override: Some(1.0),
            ..WindowConfig::default()
        };
        match X11Window::open(&cfg) {
            Ok(w) => Some(w),
            Err(_) => {
                eprintln!("SKIPPED: cannot open a window here");
                None
            }
        }
    }

    #[test]
    fn every_window_advertises_the_same_client_leader_so_a_window_manager_groups_them() {
        // Each window opens its own XOpenDisplay connection (there is no shared app-level Display here), so this is
        // the one thing that must tie a floating editor's window back to the main window as "the same application":
        // without it, a window manager has no ICCCM evidence they are related at all. `CLIENT_LEADER` is a
        // process-wide static, and other tests in this binary may already have opened (and keep open) windows of
        // their own, so this does not assume `a` is the very first window of the whole process — only that whatever
        // the shared leader is, every window agrees on it.
        let Some(a) = open_or_skip() else { return };
        let Some(b) = open_or_skip() else { return };
        let leader_a =
            prop_u32(&a, c"WM_CLIENT_LEADER", c"WINDOW").expect("a sets WM_CLIENT_LEADER");
        let leader_b =
            prop_u32(&b, c"WM_CLIENT_LEADER", c"WINDOW").expect("b sets WM_CLIENT_LEADER");
        assert_eq!(
            leader_a, leader_b,
            "every window this process opens names the same leader"
        );
        assert_ne!(leader_a, 0, "the leader is a real window id, not unset");
    }

    #[test]
    fn every_window_advertises_this_process_as_its_owner() {
        let Some(w) = open_or_skip() else { return };
        let pid = prop_u32(&w, c"_NET_WM_PID", c"CARDINAL").expect("_NET_WM_PID is set");
        assert_eq!(pid as u32, std::process::id(), "names the owning process");
    }

    #[test]
    fn focus_moves_the_servers_input_focus_to_the_window() {
        // Xvfb under test may have no window manager running to apply its own click-to-focus policy, so this calls
        // `focus()` directly and checks the server's own notion of input focus, the same thing `XSetInputFocus`
        // changes and a real window manager honours when it decides which window gets keyboard input.
        let Some(mut w) = open_or_skip() else { return };
        // a second window first, so the test cannot pass merely because `w` happened to be the only / most recently
        // mapped window and some default policy already pointed focus at it
        let Some(_other) = open_or_skip() else { return };
        // SAFETY: valid display; lets the server finish mapping `w` before `focus()` asks it to become viewable's
        // input focus (`XSetInputFocus` on a window that is not yet viewable is a no-op `BadMatch`).
        unsafe {
            (w.lib.XSync)(w.dpy, 0);
        }
        assert!(w.focus().is_ok());
        // SAFETY: valid display; `focused`/`revert` are locals that outlive the call.
        let focused = unsafe {
            let (mut focused, mut revert) = (0 as Window, 0 as c_int);
            (w.lib.XGetInputFocus)(w.dpy, &mut focused, &mut revert);
            focused
        };
        assert_eq!(
            focused, w.win,
            "the server's input focus is now this window"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xft_dpi_from_resource_text() {
        let db = "*.background:\t#000\nXft.dpi:\t144\nXft.hinting: 1\n";
        assert_eq!(parse_xft_dpi(db), Some(144.0));
        assert_eq!(parse_xft_dpi("Xft.dpi: abc"), None);
        assert_eq!(parse_xft_dpi(""), None);
    }

    #[test]
    fn dpi_maps_to_quarter_step_scale() {
        assert_eq!(dpi_to_scale(96.0), 1.0);
        assert_eq!(dpi_to_scale(120.0), 1.25);
        assert_eq!(dpi_to_scale(144.0), 1.5);
        assert_eq!(dpi_to_scale(168.0), 1.75);
        assert_eq!(dpi_to_scale(192.0), 2.0);
        assert_eq!(dpi_to_scale(130.0), 1.25); // 1.354 -> nearest 0.25
        assert_eq!(dpi_to_scale(10.0), 0.5); // clamped
    }

    /// Real X server (Xvfb): a second client rewrites the root `RESOURCE_MANAGER`; the window must report `ScaleChanged`.
    /// Skips without a display. This is what `xrdb -merge` does, without needing the `xrdb` binary.
    #[test]
    fn live_xft_dpi_change_is_reported() {
        unsafe extern "C" {
            fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
            eprintln!("SKIP live_xft_dpi_change_is_reported: no DISPLAY");
            return;
        }
        let cfg = WindowConfig {
            width: 400,
            height: 300,
            ..WindowConfig::default()
        };
        let Ok(mut w) = X11Window::open(&cfg) else {
            eprintln!("SKIP: cannot open X11 window");
            return;
        };
        let start = w.scale_factor();
        let new_dpi: u32 = if (start - 2.0).abs() < 1e-3 { 144 } else { 192 };
        let expect = dpi_to_scale(new_dpi as f32);
        // SAFETY: second connection used only inside this block; symbols are cast to their documented Xlib signatures.
        unsafe {
            let h = dlopen(c"libX11.so.6".as_ptr(), RTLD_NOW);
            assert!(!h.is_null());
            type OpenFn = unsafe extern "C" fn(*const c_char) -> *mut Display;
            type RootFn = unsafe extern "C" fn(*mut Display, c_int) -> Window;
            type AtomFn = unsafe extern "C" fn(*mut Display, *const c_char, c_int) -> Atom;
            type ChangeFn = unsafe extern "C" fn(
                *mut Display,
                Window,
                Atom,
                Atom,
                c_int,
                c_int,
                *const u8,
                c_int,
            ) -> c_int;
            type SyncFn = unsafe extern "C" fn(*mut Display, c_int) -> c_int;
            type CloseFn = unsafe extern "C" fn(*mut Display) -> c_int;
            let open: OpenFn = std::mem::transmute(dlsym(h, c"XOpenDisplay".as_ptr()));
            let root: RootFn = std::mem::transmute(dlsym(h, c"XRootWindow".as_ptr()));
            let atom: AtomFn = std::mem::transmute(dlsym(h, c"XInternAtom".as_ptr()));
            let change: ChangeFn = std::mem::transmute(dlsym(h, c"XChangeProperty".as_ptr()));
            let sync: SyncFn = std::mem::transmute(dlsym(h, c"XSync".as_ptr()));
            let close: CloseFn = std::mem::transmute(dlsym(h, c"XCloseDisplay".as_ptr()));
            let d2 = open(std::ptr::null());
            assert!(!d2.is_null());
            let rm = atom(d2, c"RESOURCE_MANAGER".as_ptr(), 0);
            let string = atom(d2, c"STRING".as_ptr(), 0);
            let text = format!("Xft.dpi:\t{new_dpi}\n");
            change(
                d2,
                root(d2, 0),
                rm,
                string,
                8,
                0,
                text.as_ptr(),
                text.len() as c_int,
            );
            sync(d2, 0);
            close(d2);
        }
        let mut got = None;
        for _ in 0..50 {
            let mut ev = Vec::new();
            w.wait_events(&mut ev, Some(Duration::from_millis(100)));
            if let Some(WindowEvent::ScaleChanged { scale }) = ev
                .iter()
                .find(|e| matches!(e, WindowEvent::ScaleChanged { .. }))
            {
                got = Some(*scale);
                break;
            }
        }
        assert_eq!(
            got,
            Some(expect),
            "ScaleChanged not delivered after RESOURCE_MANAGER change"
        );
        assert_eq!(w.scale_factor(), expect);
    }
}

impl X11Window {
    /// `_NET_WM_MOVERESIZE` at the pointer's root position, after releasing the implicit button grab (EWMH: the window
    /// manager then takes over the pointer). Without a window manager nothing moves, and that is not an error.
    fn send_move_resize(&mut self, direction: c_long) -> Result<(), WindowError> {
        // SAFETY: valid display and window; the pointer query writes only to the locals below, and the event is fully
        // initialised before XSendEvent.
        unsafe {
            let (mut root_ret, mut child, mut rx, mut ry) =
                (0 as Window, 0 as Window, 0 as c_int, 0 as c_int);
            let (mut wx, mut wy, mut mask) = (0 as c_int, 0 as c_int, 0 as c_uint);
            let on_screen = (self.lib.XQueryPointer)(
                self.dpy,
                self.root,
                &mut root_ret,
                &mut child,
                &mut rx,
                &mut ry,
                &mut wx,
                &mut wy,
                &mut mask,
            );
            if on_screen == 0 {
                return Err(WindowError::Failed(
                    "the pointer is not on this screen".into(),
                ));
            }
            (self.lib.XUngrabPointer)(self.dpy, 0);
            let message_type = (self.lib.XInternAtom)(self.dpy, c"_NET_WM_MOVERESIZE".as_ptr(), 0);
            let mut ev = XEvent { pad: [0; 24] };
            *(&mut ev as *mut XEvent as *mut XClientMessageEvent) = XClientMessageEvent {
                type_: 33, // ClientMessage
                serial: 0,
                send_event: 1,
                display: self.dpy,
                window: self.win,
                message_type,
                format: 32,
                data: [rx as c_long, ry as c_long, direction, 1, 1], // button 1, source = application
            };
            // SubstructureRedirectMask | SubstructureNotifyMask
            (self.lib.XSendEvent)(self.dpy, self.root, 0, (1 << 20) | (1 << 19), &mut ev);
            (self.lib.XSync)(self.dpy, 0);
        }
        Ok(())
    }
}
