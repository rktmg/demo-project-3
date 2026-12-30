//! A VST3 plug-in's own view (CP09i): `IEditController::createView("editor")` -> `IPlugView`, embedded in the host's window as
//! `X11EmbedWindowID`, `HWND` or `NSView`. The host gives the view an `IPlugFrame` that on Linux also answers `IRunLoop`:
//! plug-ins there register file descriptors and timers, and the editor's thread runs them (`Editor::pump`). Elsewhere the
//! system's own event loop does that.
//! Threads: see `crate::editor`. The view must be gone before the instance is dropped (the controller is terminated then).
//! Unsafe: C-ABI calls into the plug-in's view, and the host objects the plug-in calls back.
#![allow(unsafe_code)]

use super::abi::*;
use super::com::ComPtr;
use super::instance::Instance;
pub use crate::editor::EditorHandle;
use crate::editor::{EditorSource, EditorView};
use std::ffi::{c_char, c_void};
use std::mem::offset_of;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Linux: which of the descriptors can be read, waiting up to `wait` for the first.
#[cfg(all(unix, not(target_os = "macos")))]
fn readable(fds: &[i32], wait: Duration) -> Vec<bool> {
    use std::ffi::{c_int, c_ulong};
    extern "C" {
        fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
    }
    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }
    const POLLIN: i16 = 1;
    let mut p: Vec<PollFd> = fds
        .iter()
        .map(|fd| PollFd {
            fd: *fd,
            events: POLLIN,
            revents: 0,
        })
        .collect();
    // SAFETY: `p` is a valid array of `len` poll records; a negative result (EINTR) is treated as nothing ready.
    let n = unsafe {
        poll(
            p.as_mut_ptr(),
            p.len() as c_ulong,
            wait.as_millis() as c_int,
        )
    };
    p.iter().map(|p| n > 0 && p.revents & POLLIN != 0).collect()
}
/// Elsewhere there is no `IRunLoop`, so there are no descriptors: only the wait is left.
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn readable(fds: &[i32], wait: Duration) -> Vec<bool> {
    std::thread::sleep(wait);
    vec![false; fds.len()]
}

struct FdHandler {
    handler: usize,
    fd: i32,
}
struct TimerEntry {
    handler: usize,
    every: Duration,
    next: Instant,
}
#[derive(Default)]
struct FrameState {
    fds: Vec<FdHandler>,
    timers: Vec<TimerEntry>,
    resize: Option<(i32, i32)>,
}

/// The object given to the view: `IPlugFrame` and, through `queryInterface`, `IRunLoop` (two tables, one reference count).
#[repr(C)]
struct Frame {
    frame_vtbl: *const PlugFrameVtbl,
    loop_vtbl: *const RunLoopVtbl,
    refs: AtomicU32,
    state: Mutex<FrameState>,
}

static FRAME_VTBL: PlugFrameVtbl = PlugFrameVtbl {
    base: FUnknownVtbl {
        query_interface: frame_query,
        add_ref: frame_add_ref,
        release: frame_release,
    },
    resize_view: frame_resize,
};
static LOOP_VTBL: RunLoopVtbl = RunLoopVtbl {
    base: FUnknownVtbl {
        query_interface: loop_query,
        add_ref: loop_add_ref,
        release: loop_release,
    },
    register_event_handler: loop_reg_fd,
    unregister_event_handler: loop_unreg_fd,
    register_timer: loop_reg_timer,
    unregister_timer: loop_unreg_timer,
};

/// The `Frame` of an interface pointer: `this` of `IPlugFrame` is the object itself, `this` of `IRunLoop` is its second field.
unsafe fn frame_of_loop<'a>(this: *mut c_void) -> &'a Frame {
    // SAFETY: the plug-in calls `IRunLoop` with the pointer `frame_query` handed out: the address of `loop_vtbl`.
    unsafe {
        &*this
            .cast::<u8>()
            .sub(offset_of!(Frame, loop_vtbl))
            .cast::<Frame>()
    }
}

unsafe extern "C" fn frame_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a 16-byte id; `this` is a Frame.
    unsafe {
        let id = std::slice::from_raw_parts(iid, 16);
        let f = this.cast::<Frame>();
        if id == FUNKNOWN_IID || id == PLUG_FRAME_IID {
            frame_add_ref(this);
            *obj = this;
            RESULT_OK
        } else if id == RUN_LOOP_IID && cfg!(all(unix, not(target_os = "macos"))) {
            frame_add_ref(this);
            *obj = std::ptr::addr_of_mut!((*f).loop_vtbl).cast();
            RESULT_OK
        } else {
            *obj = std::ptr::null_mut();
            NO_INTERFACE
        }
    }
}
unsafe extern "C" fn frame_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a Frame made by `new_frame`.
    unsafe { (*this.cast::<Frame>()).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "C" fn frame_release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box it was made from.
    unsafe {
        let n = (*this.cast::<Frame>()).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<Frame>()));
        }
        n
    }
}
unsafe extern "C" fn frame_resize(
    this: *mut c_void,
    _view: *mut c_void,
    size: *mut ViewRect,
) -> TResult {
    if size.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: `this` is a Frame; `size` is the plug-in's rectangle.
    unsafe {
        let r = *size;
        let f = &*this.cast::<Frame>();
        f.state.lock().unwrap_or_else(|e| e.into_inner()).resize =
            Some((r.right - r.left, r.bottom - r.top));
    }
    RESULT_OK
}
unsafe extern "C" fn loop_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    // SAFETY: `this` is the second field of a Frame.
    unsafe {
        let f = (this.cast::<u8>().sub(offset_of!(Frame, loop_vtbl))).cast::<c_void>();
        frame_query(f, iid, obj)
    }
}
unsafe extern "C" fn loop_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: see `frame_of_loop`.
    unsafe { frame_of_loop(this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "C" fn loop_release(this: *mut c_void) -> u32 {
    // SAFETY: see `frame_of_loop`; the object is freed when the count reaches zero.
    unsafe {
        let base = this
            .cast::<u8>()
            .sub(offset_of!(Frame, loop_vtbl))
            .cast::<c_void>();
        frame_release(base)
    }
}
unsafe extern "C" fn loop_reg_fd(this: *mut c_void, handler: *mut c_void, fd: i32) -> TResult {
    if handler.is_null() || fd < 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: see `frame_of_loop`.
    let f = unsafe { frame_of_loop(this) };
    f.state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fds
        .push(FdHandler {
            handler: handler as usize,
            fd,
        });
    RESULT_OK
}
unsafe extern "C" fn loop_unreg_fd(this: *mut c_void, handler: *mut c_void) -> TResult {
    // SAFETY: see `frame_of_loop`.
    let f = unsafe { frame_of_loop(this) };
    f.state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fds
        .retain(|h| h.handler != handler as usize);
    RESULT_OK
}
unsafe extern "C" fn loop_reg_timer(this: *mut c_void, handler: *mut c_void, ms: u64) -> TResult {
    if handler.is_null() || ms == 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: see `frame_of_loop`.
    let f = unsafe { frame_of_loop(this) };
    let every = Duration::from_millis(ms);
    f.state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .timers
        .push(TimerEntry {
            handler: handler as usize,
            every,
            next: Instant::now() + every,
        });
    RESULT_OK
}
unsafe extern "C" fn loop_unreg_timer(this: *mut c_void, handler: *mut c_void) -> TResult {
    // SAFETY: see `frame_of_loop`.
    let f = unsafe { frame_of_loop(this) };
    f.state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .timers
        .retain(|t| t.handler != handler as usize);
    RESULT_OK
}

fn new_frame() -> ComPtr<PlugFrameVtbl> {
    let b = Box::new(Frame {
        frame_vtbl: &FRAME_VTBL,
        loop_vtbl: &LOOP_VTBL,
        refs: AtomicU32::new(1),
        state: Mutex::new(FrameState::default()),
    });
    // SAFETY: a live object with a table of the right type and one reference, handed over.
    unsafe { ComPtr::from_raw(Box::into_raw(b).cast()) }.expect("Box pointer is never null")
}

/// The kind of window this system embeds views in, by VST3's name.
const PLATFORM: &std::ffi::CStr = if cfg!(windows) {
    c"HWND"
} else if cfg!(target_os = "macos") {
    c"NSView"
} else {
    c"X11EmbedWindowID"
};

/// What it takes to make an editor later, on another thread (a reference to the controller).
pub struct EditorFactory {
    controller: ComPtr<EditControllerVtbl>,
}

impl Instance {
    /// A way to create the plug-in's editor, or `None` for a plug-in without an edit controller.
    pub fn editor_factory(&self) -> Option<EditorFactory> {
        self.controller_ptr()
            .cloned()
            .map(|controller| EditorFactory { controller })
    }
}

impl EditorFactory {
    /// `createView("editor")`. Errors say why there is no editor (none offered, no embedding of this system's kind).
    pub fn create(&self) -> Result<Editor, String> {
        // SAFETY: live controller (we hold a reference); the name is NUL-terminated.
        let p = unsafe {
            (self.controller.vtbl().create_view)(self.controller.as_ptr(), c"editor".as_ptr())
        };
        // SAFETY: the plug-in returns an owned reference to an IPlugView, or null.
        let view: ComPtr<PlugViewVtbl> = unsafe { ComPtr::from_raw(p) }
            .ok_or_else(|| "this plug-in has no editor".to_string())?;
        // SAFETY: live view; NUL-terminated type name.
        let ok =
            unsafe { (view.vtbl().is_platform_type_supported)(view.as_ptr(), PLATFORM.as_ptr()) };
        if ok != RESULT_OK {
            return Err(format!(
                "the plug-in's editor does not support {} embedding",
                PLATFORM.to_string_lossy()
            ));
        }
        let mut r = ViewRect::default();
        // SAFETY: live view; valid out pointer.
        let g = unsafe { (view.vtbl().get_size)(view.as_ptr(), &mut r) };
        if g != RESULT_OK || r.right <= r.left || r.bottom <= r.top {
            return Err("the plug-in's editor reports no usable size".into());
        }
        Ok(Editor {
            view,
            frame: new_frame(),
            size: (r.right - r.left, r.bottom - r.top),
            attached: false,
        })
    }
}

pub struct Editor {
    view: ComPtr<PlugViewVtbl>,
    frame: ComPtr<PlugFrameVtbl>,
    size: (i32, i32),
    attached: bool,
}

impl Editor {
    /// The size the plug-in asked for (width, height).
    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// `setFrame`, then `attached` inside the host window `parent`.
    pub fn attach(&mut self, parent: u64) -> Result<(), String> {
        // SAFETY: live view and frame; `parent` is a window of this system's kind; NUL-terminated type name.
        unsafe {
            (self.view.vtbl().set_frame)(self.view.as_ptr(), self.frame.as_ptr());
            let r = (self.view.vtbl().attached)(
                self.view.as_ptr(),
                parent as usize as *mut c_void,
                PLATFORM.as_ptr() as *const c_char,
            );
            if r != RESULT_OK {
                (self.view.vtbl().set_frame)(self.view.as_ptr(), std::ptr::null_mut());
                return Err(format!("the editor refused to attach (result {r})"));
            }
        }
        self.attached = true;
        Ok(())
    }

    /// Runs the run loop for up to `max_wait`: ready file descriptors and due timers call the plug-in's handlers.
    pub fn pump(&mut self, max_wait: Duration) {
        // SAFETY: the frame was made by `new_frame`.
        let f = unsafe { &*self.frame.as_ptr().cast::<Frame>() };
        let (fds, wait) = {
            let s = f.state.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let mut wait = max_wait;
            for t in &s.timers {
                wait = wait.min(t.next.saturating_duration_since(now));
            }
            (
                s.fds.iter().map(|h| (h.handler, h.fd)).collect::<Vec<_>>(),
                wait,
            )
        };
        let numbers: Vec<i32> = fds.iter().map(|f| f.1).collect();
        for (i, ready) in readable(&numbers, wait).into_iter().enumerate() {
            if ready && self.fd_registered(fds[i].0) {
                // SAFETY: the plug-in registered this handler and has not unregistered it; its table is IEventHandler.
                unsafe {
                    let h = fds[i].0 as *mut c_void;
                    let t = *(h as *mut *const EventHandlerVtbl);
                    ((*t).on_fd_is_set)(h, fds[i].1);
                }
            }
        }
        let now = Instant::now();
        let due: Vec<usize> = {
            let mut s = f.state.lock().unwrap_or_else(|e| e.into_inner());
            s.timers
                .iter_mut()
                .filter(|t| t.next <= now)
                .map(|t| {
                    t.next = now + t.every;
                    t.handler
                })
                .collect()
        };
        for h in due {
            if self.timer_registered(h) {
                // SAFETY: registered and not unregistered; its table is ITimerHandler.
                unsafe {
                    let p = h as *mut c_void;
                    let t = *(p as *mut *const TimerHandlerVtbl);
                    ((*t).on_timer)(p);
                }
            }
        }
    }

    fn fd_registered(&self, handler: usize) -> bool {
        // SAFETY: made by `new_frame`.
        let f = unsafe { &*self.frame.as_ptr().cast::<Frame>() };
        let s = f.state.lock().unwrap_or_else(|e| e.into_inner());
        s.fds.iter().any(|h| h.handler == handler)
    }
    fn timer_registered(&self, handler: usize) -> bool {
        // SAFETY: made by `new_frame`.
        let f = unsafe { &*self.frame.as_ptr().cast::<Frame>() };
        let s = f.state.lock().unwrap_or_else(|e| e.into_inner());
        s.timers.iter().any(|t| t.handler == handler)
    }

    /// A size the plug-in asked for through `IPlugFrame::resizeView` since the last call.
    pub fn take_resize(&mut self) -> Option<(i32, i32)> {
        // SAFETY: made by `new_frame`.
        let f = unsafe { &*self.frame.as_ptr().cast::<Frame>() };
        let r = f
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .resize
            .take();
        if let Some(s) = r {
            self.size = s;
        }
        r
    }

    /// `onSize`: the window was resized by the user.
    pub fn on_size(&mut self, w: i32, h: i32) {
        let mut r = ViewRect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        // SAFETY: live view; valid rectangle.
        unsafe { (self.view.vtbl().on_size)(self.view.as_ptr(), &mut r) };
        self.size = (w, h);
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.attached {
            // SAFETY: live view; `removed` before `setFrame(null)` before the last release, as the interface asks.
            unsafe {
                (self.view.vtbl().removed)(self.view.as_ptr());
                (self.view.vtbl().set_frame)(self.view.as_ptr(), std::ptr::null_mut());
            }
        }
    }
}

impl EditorSource for EditorFactory {
    fn create(&self) -> Result<Box<dyn EditorView>, String> {
        EditorFactory::create(self).map(|e| Box::new(e) as _)
    }
}

impl EditorView for Editor {
    fn size(&self) -> (i32, i32) {
        Editor::size(self)
    }
    fn attach(&mut self, parent: u64) -> Result<(), String> {
        Editor::attach(self, parent)
    }
    fn pump(&mut self, max_wait: Duration) {
        Editor::pump(self, max_wait)
    }
    fn take_resize(&mut self) -> Option<(i32, i32)> {
        let r = Editor::take_resize(self);
        // Linux keeps what was run with real plug-ins: the X window's own resize event is what they follow there
        if let (Some((w, h)), false) = (r, cfg!(all(unix, not(target_os = "macos")))) {
            self.on_size(w, h); // the interface's answer to `resizeView`: the window has that size now
        }
        r
    }
}
