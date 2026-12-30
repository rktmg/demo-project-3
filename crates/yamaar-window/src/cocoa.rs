//! macOS back-end: Cocoa (AppKit) driven through the Objective-C runtime with hand-written FFI — no crates.
//!
//! STATUS (CP08am): NATIVE BUILD VERIFIED on GitHub runners (CI run 44076212057: compiles and links on macOS; the
//! automated tests pass there, run 44076216970). A visible window on macOS has NOT been observed by the author - runtime
//! behaviour is verified only by the owner's manual checklist (docs/PLATFORM_TESTING.md).
//! Design: no Objective-C subclasses (CP08am adds one runtime-created window delegate for live resize); the event loop pulls
//! `NSEvent`s with `nextEventMatchingMask:` and the frame is shown by assigning a `CGImage` to the content view's layer.
//! Known gaps: no menu bar (so no Cmd+Q), no IME, minimal cursor handling, no redraw *during* an edge drag
//! (AppKit runs its own tracking loop inside `sendEvent:`; the layer keeps the last frame, scaled with its aspect, until release).
//!
//! Sizing: the client size is always read back from the content view (never cached across events), the pixel size is
//! `round(points * backingScaleFactor)`, the event wait is capped so window-state changes that arrive *without* an
//! `NSEvent` (zoom / full-screen animations, restore from the Dock, display changes) are still noticed, and the
//! transitions minimise / restore / full-screen / occlusion raise `Expose` so the frame is redrawn.
#![allow(unsafe_code)]
#![allow(non_snake_case, non_camel_case_types)]

use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::time::Duration;

use crate::sizing;
use crate::{
    Backend, CursorIcon, Key, LiveRedraw, Modifiers, MouseButton, WindowConfig, WindowError,
    WindowEvent,
};

type Id = *mut c_void;
type Sel = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NSPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NSSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NSRect {
    origin: NSPoint,
    size: NSSize,
}

#[cfg_attr(target_os = "macos", link(name = "objc"))]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(cls: Id);
    fn class_addMethod(cls: Id, name: Sel, imp: *const c_void, types: *const c_char) -> bool;
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}
// one block each: clippy takes several `link` attributes on one for a repeated attribute
#[cfg_attr(target_os = "macos", link(name = "AppKit", kind = "framework"))]
extern "C" {}
#[cfg_attr(target_os = "macos", link(name = "Foundation", kind = "framework"))]
extern "C" {}
#[cfg_attr(target_os = "macos", link(name = "QuartzCore", kind = "framework"))]
extern "C" {}
#[cfg_attr(target_os = "macos", link(name = "CoreGraphics", kind = "framework"))]
extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(cs: *mut c_void);
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize)>,
    ) -> *mut c_void;
    fn CGDataProviderRelease(p: *mut c_void);
    fn CGImageCreate(
        w: usize,
        h: usize,
        bpc: usize,
        bpp: usize,
        bpr: usize,
        cs: *mut c_void,
        info: u32,
        provider: *mut c_void,
        decode: *const f64,
        interpolate: bool,
        intent: i32,
    ) -> *mut c_void;
    fn CGImageRelease(i: *mut c_void);
}

fn sel(name: &str) -> Sel {
    let c = CString::new(name).expect("selector");
    // SAFETY: registering a selector by name has no preconditions.
    unsafe { sel_registerName(c.as_ptr()) }
}
fn class(name: &str) -> Id {
    let c = CString::new(name).expect("class");
    // SAFETY: looking up an Objective-C class by name has no preconditions.
    unsafe { objc_getClass(c.as_ptr()) }
}

// Typed views of objc_msgSend. The ABI of objc_msgSend requires calling it through a pointer of the exact method signature.
unsafe fn send<R>(o: Id, s: Sel) -> R {
    let f: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const c_void);
    f(o, s)
}
unsafe fn send1<A, R>(o: Id, s: Sel, a: A) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(o, s, a)
}
unsafe fn send4<A, B, C, D, R>(o: Id, s: Sel, a: A, b: B, c: C, d: D) -> R {
    let f: unsafe extern "C" fn(Id, Sel, A, B, C, D) -> R =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(o, s, a, b, c, d)
}
/// Methods returning an `NSRect` (32 bytes) use `objc_msgSend_stret` on x86_64 and plain `objc_msgSend` on arm64.
unsafe fn send_rect(o: Id, s: Sel) -> NSRect {
    #[cfg(target_arch = "x86_64")]
    {
        let f: unsafe extern "C" fn(*mut NSRect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const c_void);
        let mut r = NSRect::default();
        f(&mut r, o, s);
        r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        send::<NSRect>(o, s)
    }
}

unsafe fn nsstring(s: &str) -> Id {
    let c = CString::new(s.replace('\0', " ")).unwrap_or_default();
    send1::<*const c_char, Id>(class("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
}
unsafe fn to_string(ns: Id) -> String {
    if ns.is_null() {
        return String::new();
    }
    let p: *const c_char = send(ns, sel("UTF8String"));
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

unsafe extern "C" fn release_pixels(info: *mut c_void, _data: *const c_void, _size: usize) {
    // `info` is a leaked Box<Vec<u32>> created in `present`.
    drop(Box::from_raw(info as *mut Vec<u32>));
}

/// Wraps `pixels` in a `CGImage` and assigns it to the view's layer (shared by `present` and the live-resize callback).
unsafe fn present_image(view: Id, window: Id, pixels: &[u32], width: u32, height: u32) {
    let n = (width as usize) * (height as usize);
    if pixels.len() < n || n == 0 {
        return;
    }
    present_owned(view, window, pixels[..n].to_vec(), width, height);
}

/// Like `present_image` but takes ownership of the pixels (no second copy; used by the live-resize path).
unsafe fn present_owned(view: Id, window: Id, mut pixels: Vec<u32>, width: u32, height: u32) {
    let n = (width as usize) * (height as usize);
    if pixels.len() < n || n == 0 {
        return;
    }
    pixels.truncate(n);
    // The pixels are owned by the CGDataProvider and freed by `release_pixels`; all CF objects are released after use.
    let copy: Box<Vec<u32>> = Box::new(pixels);
    let ptr = copy.as_ptr() as *const c_void;
    let info = Box::into_raw(copy) as *mut c_void;
    let provider = CGDataProviderCreateWithData(info, ptr, n * 4, Some(release_pixels));
    let cs = CGColorSpaceCreateDeviceRGB();
    // kCGImageAlphaPremultipliedFirst (2) | kCGBitmapByteOrder32Little (2 << 12)
    let image = CGImageCreate(
        width as usize,
        height as usize,
        8,
        32,
        width as usize * 4,
        cs,
        2 | (2 << 12),
        provider,
        std::ptr::null(),
        false,
        0,
    );
    CGColorSpaceRelease(cs);
    CGDataProviderRelease(provider);
    if image.is_null() {
        return;
    }
    let layer: Id = send(view, sel("layer"));
    let ca = class("CATransaction");
    send::<()>(ca, sel("begin"));
    send1::<bool, ()>(ca, sel("setDisableActions:"), true);
    // The layer must use the real backing scale (not a user override) so the image maps 1:1 onto device pixels.
    let backing: f64 = send(window, sel("backingScaleFactor"));
    send1::<f64, ()>(layer, sel("setContentsScale:"), backing);
    send1::<*mut c_void, ()>(layer, sel("setContents:"), image);
    send::<()>(ca, sel("commit"));
    CGImageRelease(image);
}

// ---- Live resize -------------------------------------------------------------------------------------------------------
// While the user drags a window edge AppKit runs its own tracking loop inside `[NSApp sendEvent:]`, so our pump gets no turn
// and nothing is redrawn until the mouse is released. The window delegate's `windowDidResize:` IS called during that loop;
// it renders and presents a frame through the hook installed by `events_live`.

/// State the delegate callback needs; lives on the stack of `events_live` and is reachable only while that call runs.
struct LiveCtx {
    hook: *mut LiveRedraw<'static>,
    view: Id,
    window: Id,
    scale_override: Option<f32>,
    /// Guards against re-entrancy (presenting can trigger another resize notification).
    busy: bool,
}

thread_local! {
    static LIVE: Cell<*mut LiveCtx> = const { Cell::new(std::ptr::null_mut()) };
}

struct LiveGuard;
impl LiveGuard {
    fn install(ctx: &mut LiveCtx) -> LiveGuard {
        LIVE.with(|c| c.set(ctx as *mut LiveCtx));
        LiveGuard
    }
}
impl Drop for LiveGuard {
    fn drop(&mut self) {
        LIVE.with(|c| c.set(std::ptr::null_mut()));
    }
}

/// `-[YamAarWindowDelegate windowDidResize:]`
extern "C" fn window_did_resize(_this: Id, _cmd: Sel, _note: Id) {
    // A panic must not unwind into AppKit.
    let _ = std::panic::catch_unwind(|| {
        let ctx = LIVE.with(|c| c.get());
        if ctx.is_null() {
            return;
        }
        // SAFETY: `ctx` points at the `LiveCtx` on the stack of `events_live`, valid while the guard is installed; this runs
        // on the same (main) thread, and `busy` prevents re-entrant aliasing of the hook.
        unsafe {
            let ctx = &mut *ctx;
            if ctx.busy {
                return;
            }
            ctx.busy = true;
            let backing: f64 = send(ctx.window, sel("backingScaleFactor"));
            let r = send_rect(ctx.view, sel("frame"));
            let (w, h) = pixel_size(&r, backing);
            if w > 0 && h > 0 {
                let scale = ctx.scale_override.unwrap_or(backing as f32);
                yamaar_core::diag!(
                    yamaar_core::diag::Level::Trace,
                    "window.cocoa.live",
                    "windowDidResize w={w} h={h} scale={scale}"
                );
                if let Some(f) = (*ctx.hook)(w, h, scale) {
                    present_owned(ctx.view, ctx.window, f.pixels, f.width, f.height);
                }
            }
            ctx.busy = false;
        }
    });
}

/// Creates (once) the delegate class with `windowDidResize:` and returns a new instance.
unsafe fn make_window_delegate() -> Id {
    let name = c"YamAarWindowDelegate";
    let mut cls = objc_getClass(name.as_ptr());
    if cls.is_null() {
        cls = objc_allocateClassPair(class("NSObject"), name.as_ptr(), 0);
        if cls.is_null() {
            return std::ptr::null_mut();
        }
        class_addMethod(
            cls,
            sel("windowDidResize:"),
            window_did_resize as *const c_void,
            c"v@:@".as_ptr(),
        );
        objc_registerClassPair(cls);
    }
    send::<Id>(send::<Id>(cls, sel("alloc")), sel("init"))
}

pub struct CocoaWindow {
    app: Id,
    window: Id,
    view: Id,
    width: u32,
    height: u32,
    scale: f32,
    scale_fixed: bool,
    closed_reported: bool,
    cursor: CursorIcon,
    /// Last observed (miniaturized, full screen, visible-on-screen) — a change raises `Expose`.
    last_state: (bool, bool, bool),
    /// No operating-system title bar (`WindowConfig::custom_titlebar`): the content fills the whole window, the title bar is
    /// transparent and its buttons are hidden; the application draws its own row.
    frameless: bool,
    /// The last left-button press (retained): `performWindowDragWithEvent:` needs it to start a window move.
    press_event: Id,
    /// Areas where a press is never a resize (device pixels, origin top-left), set by the application.
    exclusions: Vec<sizing::PixelRect>,
}

/// Longest time a single wait may block, so size / state polling keeps running while the app is idle.
/// Width (points) of the strip along the left / right / bottom edge that is left to the window system for resizing.
const RESIZE_BORDER_PT: f64 = 4.0;
const MAX_WAIT: Duration = Duration::from_millis(50);
const STYLE_FULLSCREEN: u64 = 1 << 14;
const OCCLUSION_VISIBLE: u64 = 1 << 1;
/// `NSWindowStyleMaskFullSizeContentView`: the content view extends under the title bar.
const STYLE_FULL_SIZE_CONTENT: u64 = 1 << 15;
/// `NSWindowTitleHidden`.
const TITLE_HIDDEN: i64 = 1;
const COLLECTION_FULLSCREEN_PRIMARY: u64 = 1 << 7;

/// Client size in physical pixels, from the content view (points) and the backing scale.
fn pixel_size(r: &NSRect, backing: f64) -> (u32, u32) {
    (
        (r.size.width * backing).round().max(0.0) as u32,
        (r.size.height * backing).round().max(0.0) as u32,
    )
}

fn mods_from(flags: u64) -> Modifiers {
    Modifiers {
        shift: flags & (1 << 17) != 0,
        ctrl: flags & (1 << 18) != 0,
        alt: flags & (1 << 19) != 0,
        meta: flags & (1 << 20) != 0,
    }
}

fn keycode_to_key(code: u16, chars: &str) -> Key {
    match code {
        51 => Key::Backspace,
        117 => Key::Delete,
        36 | 76 => Key::Enter,
        48 => Key::Tab,
        53 => Key::Escape,
        49 => Key::Space,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        122 => Key::F(1),
        120 => Key::F(2),
        99 => Key::F(3),
        118 => Key::F(4),
        96 => Key::F(5),
        97 => Key::F(6),
        98 => Key::F(7),
        100 => Key::F(8),
        101 => Key::F(9),
        109 => Key::F(10),
        103 => Key::F(11),
        111 => Key::F(12),
        _ => chars
            .chars()
            .next()
            .filter(|c| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(c))
            .map_or(Key::Unknown, |c| Key::Char(c.to_ascii_lowercase())),
    }
}

impl CocoaWindow {
    pub fn open(cfg: &WindowConfig) -> Result<CocoaWindow, WindowError> {
        // SAFETY: Objective-C runtime calls on objects created here; must run on the main thread (the caller's responsibility).
        unsafe {
            let pool = send::<Id>(
                send::<Id>(class("NSAutoreleasePool"), sel("alloc")),
                sel("init"),
            );
            let app = send::<Id>(class("NSApplication"), sel("sharedApplication"));
            if app.is_null() {
                return Err(WindowError::Unavailable(
                    "NSApplication is not available".into(),
                ));
            }
            send1::<i64, bool>(app, sel("setActivationPolicy:"), 0);
            send::<()>(app, sel("finishLaunching"));
            let (mut cw, mut ch) = (cfg.width as f64, cfg.height as f64);
            if cfg.fit_to_screen {
                // Never open larger than the usable screen area (a 1480-point window on a 1440-point laptop would be
                // clipped by AppKit and no longer match the aspect the interface was designed for).
                let screen = send::<Id>(class("NSScreen"), sel("mainScreen"));
                if !screen.is_null() {
                    let vf = send_rect(screen, sel("visibleFrame"));
                    // minus the title bar, unless the content fills the whole window (custom title bar)
                    let title_bar = if cfg.custom_titlebar { 0.0 } else { 28.0 };
                    let (w, h) = sizing::initial_content_size(
                        (cw, ch),
                        (vf.size.width, vf.size.height - title_bar),
                        0.92,
                        (cfg.min_width as f64, cfg.min_height as f64),
                    );
                    cw = w;
                    ch = h;
                }
            }
            let rect = NSRect {
                origin: NSPoint { x: 100.0, y: 100.0 },
                size: NSSize {
                    width: cw,
                    height: ch,
                },
            };
            let mut style: u64 = 1 | 2 | 4; // titled | closable | miniaturizable
            if cfg.resizable {
                style |= 8;
            }
            if cfg.custom_titlebar {
                style |= STYLE_FULL_SIZE_CONTENT;
            }
            let win_alloc = send::<Id>(class("NSWindow"), sel("alloc"));
            let window = send4::<NSRect, u64, u64, bool, Id>(
                win_alloc,
                sel("initWithContentRect:styleMask:backing:defer:"),
                rect,
                style,
                2,
                false,
            );
            if window.is_null() {
                return Err(WindowError::Failed("NSWindow creation failed".into()));
            }
            send1::<bool, ()>(window, sel("setReleasedWhenClosed:"), false);
            send1::<Id, ()>(window, sel("setTitle:"), nsstring(&cfg.title));
            if cfg.custom_titlebar {
                // The window keeps its system frame (shadow, rounded corners, edge resizing, full screen) but shows no
                // title bar: transparent, no title text, and the close / minimise / zoom buttons hidden (0, 1, 2).
                send1::<bool, ()>(window, sel("setTitlebarAppearsTransparent:"), true);
                send1::<i64, ()>(window, sel("setTitleVisibility:"), TITLE_HIDDEN);
                for kind in 0i64..3 {
                    let button: Id = send1::<i64, Id>(window, sel("standardWindowButton:"), kind);
                    if !button.is_null() {
                        send1::<bool, ()>(button, sel("setHidden:"), true);
                    }
                }
            }
            send1::<NSSize, ()>(
                window,
                sel("setContentMinSize:"),
                NSSize {
                    width: cfg.min_width as f64,
                    height: cfg.min_height as f64,
                },
            );
            if let Some((aw, ah)) = cfg.aspect {
                send1::<NSSize, ()>(
                    window,
                    sel("setContentAspectRatio:"),
                    NSSize {
                        width: aw as f64,
                        height: ah as f64,
                    },
                );
            }
            if cfg.resizable {
                // Gives the window the green full-screen button / Ctrl-Cmd-F.
                send1::<u64, ()>(
                    window,
                    sel("setCollectionBehavior:"),
                    COLLECTION_FULLSCREEN_PRIMARY,
                );
            }
            // Live-resize redraw (see `events_live`). The window keeps only a weak reference, so the delegate is intentionally leaked.
            let delegate = make_window_delegate();
            if !delegate.is_null() {
                send1::<Id, ()>(window, sel("setDelegate:"), delegate);
            }
            send1::<bool, ()>(window, sel("setAcceptsMouseMovedEvents:"), true);
            let view = send::<Id>(window, sel("contentView"));
            send1::<bool, ()>(view, sel("setWantsLayer:"), true);
            // Until the next frame arrives (resize in flight) keep the last image undistorted instead of stretching it.
            let layer0: Id = send(view, sel("layer"));
            if !layer0.is_null() {
                send1::<Id, ()>(layer0, sel("setContentsGravity:"), nsstring("resizeAspect"));
            }
            send::<()>(window, sel("center"));
            send1::<Id, ()>(window, sel("makeKeyAndOrderFront:"), std::ptr::null_mut());
            send1::<bool, ()>(app, sel("activateIgnoringOtherApps:"), true);
            let backing: f64 = send(window, sel("backingScaleFactor"));
            let scale = cfg.scale_override.unwrap_or(backing as f32);
            let r = send_rect(view, sel("frame"));
            let (pw, ph) = pixel_size(&r, backing);
            send::<()>(pool, sel("drain"));
            Ok(CocoaWindow {
                app,
                window,
                view,
                width: pw,
                height: ph,
                scale,
                scale_fixed: cfg.scale_override.is_some(),
                closed_reported: false,
                cursor: CursorIcon::Arrow,
                last_state: (false, false, true),
                frameless: cfg.custom_titlebar,
                press_event: std::ptr::null_mut(),
                exclusions: Vec::new(),
            })
        }
    }

    unsafe fn pump(&mut self, out: &mut Vec<WindowEvent>, wait: Option<Duration>) {
        let pool = send::<Id>(
            send::<Id>(class("NSAutoreleasePool"), sel("alloc")),
            sel("init"),
        );
        let mode = nsstring("kCFRunLoopDefaultMode"); // == NSDefaultRunLoopMode
        let mut first = true;
        loop {
            let date = match (first, wait) {
                (true, Some(d)) => send1::<f64, Id>(
                    class("NSDate"),
                    sel("dateWithTimeIntervalSinceNow:"),
                    d.min(MAX_WAIT).as_secs_f64(),
                ),
                _ => send::<Id>(class("NSDate"), sel("distantPast")),
            };
            let ev = send4::<u64, Id, Id, bool, Id>(
                self.app,
                sel("nextEventMatchingMask:untilDate:inMode:dequeue:"),
                u64::MAX,
                date,
                mode,
                true,
            );
            first = false;
            if ev.is_null() {
                break;
            }
            self.translate(ev, out);
        }
        // Size / scale / close polling.
        let backing: f64 = send(self.window, sel("backingScaleFactor"));
        let r = send_rect(self.view, sel("frame"));
        let (w, h) = pixel_size(&r, backing);
        if (w, h) != (self.width, self.height) && w > 0 && h > 0 {
            self.width = w;
            self.height = h;
            yamaar_core::diag!(
                yamaar_core::diag::Level::Debug,
                "window.cocoa",
                "resized w={w} h={h} backing={backing}"
            );
            out.push(WindowEvent::Resized {
                width: w,
                height: h,
            });
        }
        if !self.scale_fixed && (backing as f32 - self.scale).abs() > 0.01 {
            self.scale = backing as f32;
            out.push(WindowEvent::ScaleChanged { scale: self.scale });
        }
        let visible: bool = send(self.window, sel("isVisible"));
        let mini: bool = send(self.window, sel("isMiniaturized"));
        // Minimise / restore / full-screen / occlusion transitions: the content must be presented again.
        let style: u64 = send(self.window, sel("styleMask"));
        let occ: u64 = send(self.window, sel("occlusionState"));
        let state = (
            mini,
            style & STYLE_FULLSCREEN != 0,
            occ & OCCLUSION_VISIBLE != 0 && visible,
        );
        if state != self.last_state {
            self.last_state = state;
            out.push(WindowEvent::Expose);
        }
        if !visible && !mini && !self.closed_reported {
            self.closed_reported = true;
            out.push(WindowEvent::CloseRequested);
        }
        send::<()>(pool, sel("drain"));
    }

    /// Keeps the left-button press (retained) so `begin_move` can hand it to `performWindowDragWithEvent:` after the pump's
    /// autorelease pool is gone.
    unsafe fn remember_press(&mut self, ev: Id) {
        send::<Id>(ev, sel("retain"));
        if !self.press_event.is_null() {
            send::<()>(self.press_event, sel("release"));
        }
        self.press_event = ev;
    }

    unsafe fn translate(&mut self, ev: Id, out: &mut Vec<WindowEvent>) {
        let ty: u64 = send(ev, sel("type"));
        let ev_window: Id = send(ev, sel("window"));
        let mine = ev_window == self.window;
        let flags: u64 = send(ev, sel("modifierFlags"));
        let mods = mods_from(flags);
        // Read the live geometry: a cached height is stale while the window is being resized or zoomed.
        let scale: f64 = send(self.window, sel("backingScaleFactor"));
        let h_points = send_rect(self.view, sel("frame")).size.height;
        // Mouse position in physical pixels, origin top-left of the content view.
        let pos = |ev: Id| -> (f32, f32) {
            let p: NSPoint = send(ev, sel("locationInWindow"));
            ((p.x * scale) as f32, ((h_points - p.y) * scale) as f32)
        };
        let mut forward = true;
        match ty {
            1 | 3 | 25 if mine => {
                let (x, y) = pos(ev);
                let button = match ty {
                    1 => MouseButton::Left,
                    3 => MouseButton::Right,
                    _ => MouseButton::Middle,
                };
                // A press on the left / right / bottom edge starts the OS edge-resize: it must reach AppKit, not be swallowed here
                // (swallowing it made only the top edge resizable).
                let p: NSPoint = send(ev, sel("locationInWindow"));
                let w_points = send_rect(self.view, sel("frame")).size.width;
                let on_border = if self.frameless {
                    // no operating-system title bar: all four edges resize, except where the application keeps its presses
                    sizing::in_frame_border(
                        x,
                        y,
                        (w_points * scale) as f32,
                        (h_points * scale) as f32,
                        (RESIZE_BORDER_PT * scale) as f32,
                        &self.exclusions,
                    )
                } else {
                    sizing::in_resize_border(p.x, p.y, w_points, h_points, RESIZE_BORDER_PT)
                };
                if y >= 0.0 && !on_border {
                    if ty == 1 && self.frameless {
                        self.remember_press(ev);
                    }
                    out.push(WindowEvent::MouseDown { x, y, button, mods });
                    forward = false;
                }
            }
            2 | 4 | 26 if mine => {
                let (x, y) = pos(ev);
                let button = match ty {
                    2 => MouseButton::Left,
                    4 => MouseButton::Right,
                    _ => MouseButton::Middle,
                };
                out.push(WindowEvent::MouseUp { x, y, button });
            }
            5 | 6 | 7 | 27 if mine => {
                let (x, y) = pos(ev);
                out.push(WindowEvent::MouseMove { x, y });
            }
            9 if mine => out.push(WindowEvent::MouseLeave),
            22 if mine => {
                let (x, y) = pos(ev);
                let dx: f64 = send(ev, sel("scrollingDeltaX"));
                let dy: f64 = send(ev, sel("scrollingDeltaY"));
                let precise: bool = send(ev, sel("hasPreciseScrollingDeltas"));
                let k = if precise { 1.0 / 40.0 } else { 1.0 };
                out.push(WindowEvent::Wheel {
                    x,
                    y,
                    dx: (-dx * k) as f32,
                    dy: (-dy * k) as f32,
                });
                forward = false;
            }
            10 | 11 => {
                let code: u16 = send(ev, sel("keyCode"));
                let base = to_string(send::<Id>(ev, sel("charactersIgnoringModifiers")));
                let key = keycode_to_key(code, &base);
                if ty == 10 {
                    out.push(WindowEvent::KeyDown { key, mods });
                    if !mods.ctrl && !mods.meta {
                        for c in to_string(send::<Id>(ev, sel("characters"))).chars() {
                            if !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) {
                                out.push(WindowEvent::Text(c));
                            }
                        }
                    }
                } else {
                    out.push(WindowEvent::KeyUp { key, mods });
                }
                forward = false; // forwarding unhandled key events would make AppKit beep
            }
            _ => {}
        }
        if forward {
            send1::<Id, ()>(self.app, sel("sendEvent:"), ev);
        }
    }
}

impl Backend for CocoaWindow {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn scale_factor(&self) -> f32 {
        self.scale
    }
    fn poll_events(&mut self, out: &mut Vec<WindowEvent>) {
        // SAFETY: main-thread AppKit calls on objects owned by `self`.
        unsafe { self.pump(out, None) }
    }
    fn wait_events(&mut self, out: &mut Vec<WindowEvent>, timeout: Option<Duration>) {
        // SAFETY: as above. `None` waits in long slices so the close/resize polling still runs.
        unsafe { self.pump(out, Some(timeout.unwrap_or(Duration::from_millis(250)))) }
    }
    fn present(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
        _dirty: Option<(i32, i32, i32, i32)>,
    ) {
        // SAFETY: main-thread AppKit/CoreGraphics calls on the view and window owned by `self`.
        unsafe { present_image(self.view, self.window, pixels, width, height) }
    }
    fn events_live(
        &mut self,
        out: &mut Vec<WindowEvent>,
        wait: Option<Duration>,
        redraw: &mut LiveRedraw<'_>,
    ) {
        // SAFETY: the hook pointer is only dereferenced from the delegate callback, which AppKit invokes synchronously on this
        // thread while `pump` below is running; `LiveGuard` clears it before this function returns (also on unwind), so the
        // erased lifetime never outlives `redraw`.
        let erased: *mut LiveRedraw<'static> =
            unsafe { std::mem::transmute(redraw as *mut LiveRedraw<'_>) };
        let mut ctx = LiveCtx {
            hook: erased,
            view: self.view,
            window: self.window,
            scale_override: self.scale_fixed.then_some(self.scale),
            busy: false,
        };
        let _guard = LiveGuard::install(&mut ctx);
        match wait {
            Some(d) => self.wait_events(out, Some(d)),
            None => self.poll_events(out),
        }
    }
    fn set_fullscreen(&mut self, on: bool) -> Result<(), WindowError> {
        // SAFETY: main-thread AppKit call. `toggleFullScreen:` flips the state, so only call it when it differs; the
        // transition is animated and its end is noticed by the size / style polling in `pump`.
        unsafe {
            let style: u64 = send(self.window, sel("styleMask"));
            if (style & STYLE_FULLSCREEN != 0) != on {
                send1::<Id, ()>(self.window, sel("toggleFullScreen:"), std::ptr::null_mut());
            }
        }
        Ok(())
    }
    fn can_minimize_maximize(&self) -> bool {
        true
    }
    fn minimize(&mut self) -> Result<(), WindowError> {
        // SAFETY: main-thread AppKit call on the window owned by `self`.
        unsafe {
            send1::<Id, ()>(self.window, sel("miniaturize:"), std::ptr::null_mut());
        }
        Ok(())
    }
    fn toggle_maximize(&mut self) -> Result<(), WindowError> {
        // SAFETY: main-thread AppKit call; `zoom:` toggles between the standard and the user size, as the green button.
        unsafe {
            send1::<Id, ()>(self.window, sel("zoom:"), std::ptr::null_mut());
        }
        Ok(())
    }
    fn is_maximized(&self) -> bool {
        // SAFETY: main-thread AppKit call on the window owned by `self`.
        unsafe { send::<i8>(self.window, sel("isZoomed")) != 0 }
    }
    fn custom_titlebar_active(&self) -> bool {
        self.frameless
    }
    fn begin_move(&mut self) -> Result<(), WindowError> {
        if self.press_event.is_null() {
            return Err(WindowError::Failed(
                "there is no mouse press to start a window move from".into(),
            ));
        }
        // SAFETY: main-thread AppKit calls; `press_event` is a retained NSEvent owned by `self`, and the window is only sent
        // the message when it answers it (macOS 10.11+).
        unsafe {
            let known: bool = send1::<Sel, bool>(
                self.window,
                sel("respondsToSelector:"),
                sel("performWindowDragWithEvent:"),
            );
            if !known {
                return Err(WindowError::Unsupported(
                    "this macOS version cannot start a window move from code",
                ));
            }
            send1::<Id, ()>(
                self.window,
                sel("performWindowDragWithEvent:"),
                self.press_event,
            );
        }
        Ok(())
    }
    fn native_edge_resize(&self) -> bool {
        // AppKit resizes a resizable window from its edges and has no call to start a resize from code.
        self.frameless
    }
    fn set_resize_exclusions(&mut self, rects: &[sizing::PixelRect]) {
        self.exclusions = rects.to_vec();
    }
    fn is_fullscreen(&self) -> bool {
        // SAFETY: main-thread AppKit call on the window owned by `self`.
        unsafe {
            let style: u64 = send(self.window, sel("styleMask"));
            style & STYLE_FULLSCREEN != 0
        }
    }
    fn set_cursor(&mut self, c: CursorIcon) {
        if c == self.cursor {
            return;
        }
        self.cursor = c;
        let name = match c {
            CursorIcon::Arrow => "arrowCursor",
            CursorIcon::Hand => "pointingHandCursor",
            CursorIcon::IBeam => "IBeamCursor",
            CursorIcon::ResizeH => "resizeLeftRightCursor",
            CursorIcon::ResizeV => "resizeUpDownCursor",
            CursorIcon::Move => "openHandCursor",
            CursorIcon::NotAllowed => "operationNotAllowedCursor",
            // AppKit shows its own diagonal resize cursors on the native window corners, so these are not requested here.
            CursorIcon::ResizeNwSe | CursorIcon::ResizeNeSw => "arrowCursor",
            CursorIcon::Crosshair => "crosshairCursor",
        };
        // SAFETY: NSCursor class methods; `set` applies the cursor immediately.
        unsafe {
            let cur = send::<Id>(class("NSCursor"), sel(name));
            send::<()>(cur, sel("set"));
        }
    }
    fn set_title(&mut self, title: &str) {
        // SAFETY: valid window; autoreleased NSString.
        unsafe {
            send1::<Id, ()>(self.window, sel("setTitle:"), nsstring(title));
        }
    }
}

impl Drop for CocoaWindow {
    fn drop(&mut self) {
        if !self.press_event.is_null() {
            // SAFETY: `press_event` was retained by `remember_press` and is released exactly once.
            unsafe { send::<()>(self.press_event, sel("release")) };
            self.press_event = std::ptr::null_mut();
        }
    }
}
