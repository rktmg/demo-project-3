//! The Gain fixture's editor: an `IPlugView` that opens a real X11 child window in the host's parent window, paints it with a
//! colour that follows the gain, and takes mouse clicks (x position = new gain, sent to the host as begin / perform / end
//! edit). It asks the host's `IRunLoop` for a file descriptor handler (the X connection) and a 30 ms timer, as plug-ins do
//! on Linux. Counters are read by the hosting tests (`yamaar_test_editor`).
use crate::abi::*;
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr};
use std::mem::offset_of;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::Mutex;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// 0 attached, 1 removed, 2 timer ticks, 3 clicks, 4 handler registrations alive, 5 last background colour, 6 window id
/// (the child), 7 frame resize requests answered.
static STATS: [AtomicI64; 8] = [const { AtomicI64::new(0) }; 8];
pub fn stat(i: usize) -> i64 {
    STATS.get(i).map_or(-1, |c| c.load(Ordering::SeqCst))
}

const BUTTON_PRESS: c_int = 4;
const BUTTON_PRESS_MASK: c_long = 1 << 2;
const EXPOSURE_MASK: c_long = 1 << 15;
pub const WIDTH: i32 = 320;
pub const HEIGHT: i32 = 200;

struct X {
    open: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    close: unsafe extern "C" fn(*mut c_void) -> c_int,
    create: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> c_ulong,
    destroy: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    map: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    select: unsafe extern "C" fn(*mut c_void, c_ulong, c_long) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    pending: unsafe extern "C" fn(*mut c_void) -> c_int,
    next: unsafe extern "C" fn(*mut c_void, *mut [c_long; 24]) -> c_int,
    conn: unsafe extern "C" fn(*mut c_void) -> c_int,
    set_bg: unsafe extern "C" fn(*mut c_void, c_ulong, c_ulong) -> c_int,
    clear: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    resize: unsafe extern "C" fn(*mut c_void, c_ulong, c_uint, c_uint) -> c_int,
}

fn x() -> Option<&'static X> {
    static CELL: std::sync::OnceLock<Option<X>> = std::sync::OnceLock::new();
    CELL.get_or_init(|| unsafe {
        let h = dlopen(c"libX11.so.6".as_ptr(), 2);
        if h.is_null() {
            return None;
        }
        macro_rules! s {
            ($n:literal) => {{
                let p = dlsym(h, concat!($n, "\0").as_ptr().cast());
                if p.is_null() {
                    return None;
                }
                std::mem::transmute(p)
            }};
        }
        Some(X {
            open: s!("XOpenDisplay"),
            close: s!("XCloseDisplay"),
            create: s!("XCreateSimpleWindow"),
            destroy: s!("XDestroyWindow"),
            map: s!("XMapWindow"),
            select: s!("XSelectInput"),
            flush: s!("XFlush"),
            pending: s!("XPending"),
            next: s!("XNextEvent"),
            conn: s!("XConnectionNumber"),
            set_bg: s!("XSetWindowBackground"),
            clear: s!("XClearWindow"),
            resize: s!("XResizeWindow"),
        })
    })
    .as_ref()
}

#[derive(Default)]
struct Inner {
    dpy: usize,
    win: c_ulong,
    frame: usize,
    run_loop: usize,
    width: i32,
}

/// One allocation, three interfaces: `IPlugView`, `IEventHandler`, `ITimerHandler` (one reference count).
#[repr(C)]
struct View {
    view: *const ViewTable,
    fd: *const EventHandlerTable,
    timer: *const TimerHandlerTable,
    refs: AtomicU32,
    controller: usize,
    inner: Mutex<Inner>,
}

const OFF_FD: usize = offset_of!(View, fd);
const OFF_TIMER: usize = offset_of!(View, timer);

static VIEW: ViewTable = ViewTable {
    unknown: Unknown {
        query_interface: v_query::<0>,
        add_ref: v_add_ref::<0>,
        release: v_release::<0>,
    },
    is_platform_type_supported: v_supported,
    attached: v_attached,
    removed: v_removed,
    on_wheel: v_wheel,
    on_key_down: v_key,
    on_key_up: v_key,
    get_size: v_get_size,
    on_size: v_on_size,
    on_focus: v_focus,
    set_frame: v_set_frame,
    can_resize: v_can_resize,
    check_size_constraint: v_check,
};
static FD: EventHandlerTable = EventHandlerTable {
    unknown: Unknown {
        query_interface: v_query::<OFF_FD>,
        add_ref: v_add_ref::<OFF_FD>,
        release: v_release::<OFF_FD>,
    },
    on_fd_is_set: h_fd,
};
static TIMER: TimerHandlerTable = TimerHandlerTable {
    unknown: Unknown {
        query_interface: v_query::<OFF_TIMER>,
        add_ref: v_add_ref::<OFF_TIMER>,
        release: v_release::<OFF_TIMER>,
    },
    on_timer: h_timer,
};

unsafe fn base<const OFF: usize>(this: *mut c_void) -> *mut View {
    this.cast::<u8>().sub(OFF).cast()
}
unsafe extern "C" fn v_query<const OFF: usize>(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> i32 {
    let v = base::<OFF>(this);
    let id = std::slice::from_raw_parts(iid, 16);
    let found: Option<*mut c_void> = if id == FUNKNOWN || id == PLUG_VIEW {
        Some(v.cast())
    } else if id == EVENT_HANDLER {
        Some(std::ptr::addr_of_mut!((*v).fd).cast())
    } else if id == TIMER_HANDLER {
        Some(std::ptr::addr_of_mut!((*v).timer).cast())
    } else {
        None
    };
    match found {
        Some(p) => {
            (*v).refs.fetch_add(1, Ordering::SeqCst);
            *obj = p;
            OK
        }
        None => {
            *obj = std::ptr::null_mut();
            NO_INTERFACE
        }
    }
}
unsafe extern "C" fn v_add_ref<const OFF: usize>(this: *mut c_void) -> u32 {
    (*base::<OFF>(this)).refs.fetch_add(1, Ordering::SeqCst) + 1
}
unsafe extern "C" fn v_release<const OFF: usize>(this: *mut c_void) -> u32 {
    let v = base::<OFF>(this);
    let n = (*v).refs.fetch_sub(1, Ordering::SeqCst) - 1;
    if n == 0 {
        let c = (*v).controller as *mut c_void;
        if !c.is_null() {
            let u = *(c as *mut *const Unknown);
            ((*u).release)(c);
        }
        drop(Box::from_raw(v));
    }
    n
}

unsafe extern "C" fn v_supported(_: *mut c_void, kind: *const c_char) -> i32 {
    if !kind.is_null() && CStr::from_ptr(kind).to_bytes() == b"X11EmbedWindowID" {
        OK
    } else {
        FALSE
    }
}

fn colour(gain: f64) -> c_ulong {
    let r = (gain.clamp(0.0, 1.0) * 255.0) as c_ulong;
    (r << 16) | (0x60 << 8) | 0x20
}

unsafe fn paint(v: &View, inner: &Inner) {
    let Some(x) = x() else { return };
    if inner.dpy == 0 {
        return;
    }
    let gain = crate::plugin::controller_gain(v.controller as *mut c_void);
    let c = colour(gain);
    (x.set_bg)(inner.dpy as *mut c_void, inner.win, c);
    (x.clear)(inner.dpy as *mut c_void, inner.win);
    (x.flush)(inner.dpy as *mut c_void);
    STATS[5].store(c as i64, Ordering::SeqCst);
}

unsafe extern "C" fn v_attached(
    this: *mut c_void,
    parent: *mut c_void,
    kind: *const c_char,
) -> i32 {
    if v_supported(this, kind) != OK || parent.is_null() {
        return INVALID_ARGUMENT;
    }
    let Some(x) = x() else { return INTERNAL_ERROR };
    let v = &*this.cast::<View>();
    let mut inner = v.inner.lock().unwrap();
    if inner.dpy != 0 {
        return INTERNAL_ERROR; // attached twice
    }
    let dpy = (x.open)(std::ptr::null());
    if dpy.is_null() {
        return INTERNAL_ERROR;
    }
    let gain = crate::plugin::controller_gain(v.controller as *mut c_void);
    let win = (x.create)(
        dpy,
        parent as usize as c_ulong,
        0,
        0,
        WIDTH as c_uint,
        HEIGHT as c_uint,
        0,
        0,
        colour(gain),
    );
    (x.select)(dpy, win, BUTTON_PRESS_MASK | EXPOSURE_MASK);
    (x.map)(dpy, win);
    (x.flush)(dpy);
    inner.dpy = dpy as usize;
    inner.win = win;
    inner.width = WIDTH;
    STATS[6].store(win as i64, Ordering::SeqCst);
    STATS[5].store(colour(gain) as i64, Ordering::SeqCst);
    // the host's run loop, from the frame given to `setFrame`
    if inner.frame != 0 {
        let frame = inner.frame as *mut c_void;
        let fu = *(frame as *mut *const Unknown);
        let mut rl: *mut c_void = std::ptr::null_mut();
        if ((*fu).query_interface)(frame, RUN_LOOP.as_ptr(), &mut rl) == OK && !rl.is_null() {
            let t = *(rl as *mut *const RunLoopTable);
            let fd_handler = std::ptr::addr_of!(v.fd) as *mut c_void;
            let timer_handler = std::ptr::addr_of!(v.timer) as *mut c_void;
            ((*t).register_event_handler)(rl, fd_handler, (x.conn)(dpy));
            ((*t).register_timer)(rl, timer_handler, 30);
            STATS[4].fetch_add(2, Ordering::SeqCst);
            inner.run_loop = rl as usize; // keeps the reference from queryInterface until `removed`
        }
    }
    STATS[0].fetch_add(1, Ordering::SeqCst);
    OK
}

unsafe extern "C" fn v_removed(this: *mut c_void) -> i32 {
    let v = &*this.cast::<View>();
    let mut inner = v.inner.lock().unwrap();
    if inner.run_loop != 0 {
        let rl = inner.run_loop as *mut c_void;
        let t = *(rl as *mut *const RunLoopTable);
        ((*t).unregister_event_handler)(rl, std::ptr::addr_of!(v.fd) as *mut c_void);
        ((*t).unregister_timer)(rl, std::ptr::addr_of!(v.timer) as *mut c_void);
        STATS[4].fetch_sub(2, Ordering::SeqCst);
        let u = *(rl as *mut *const Unknown);
        ((*u).release)(rl);
        inner.run_loop = 0;
    }
    if inner.dpy != 0 {
        if let Some(x) = x() {
            (x.destroy)(inner.dpy as *mut c_void, inner.win);
            (x.flush)(inner.dpy as *mut c_void);
            (x.close)(inner.dpy as *mut c_void);
        }
        inner.dpy = 0;
        inner.win = 0;
    }
    STATS[1].fetch_add(1, Ordering::SeqCst);
    OK
}
unsafe extern "C" fn v_wheel(_: *mut c_void, _: f32) -> i32 {
    NOT_IMPLEMENTED
}
unsafe extern "C" fn v_key(_: *mut c_void, _: u16, _: i16, _: i16) -> i32 {
    NOT_IMPLEMENTED
}
unsafe extern "C" fn v_get_size(_: *mut c_void, r: *mut ViewRect) -> i32 {
    *r = ViewRect {
        left: 0,
        top: 0,
        right: WIDTH,
        bottom: HEIGHT,
    };
    OK
}
unsafe extern "C" fn v_on_size(this: *mut c_void, r: *mut ViewRect) -> i32 {
    let v = &*this.cast::<View>();
    let mut inner = v.inner.lock().unwrap();
    if let (Some(x), true) = (x(), inner.dpy != 0) {
        let (w, h) = ((*r).right - (*r).left, (*r).bottom - (*r).top);
        (x.resize)(
            inner.dpy as *mut c_void,
            inner.win,
            w.max(1) as c_uint,
            h.max(1) as c_uint,
        );
        (x.flush)(inner.dpy as *mut c_void);
        inner.width = w.max(1);
    }
    OK
}
unsafe extern "C" fn v_focus(_: *mut c_void, _: u8) -> i32 {
    OK
}
unsafe extern "C" fn v_set_frame(this: *mut c_void, frame: *mut c_void) -> i32 {
    let v = &*this.cast::<View>();
    let mut inner = v.inner.lock().unwrap();
    if !frame.is_null() {
        let u = *(frame as *mut *const Unknown);
        ((*u).add_ref)(frame);
    }
    let old = std::mem::replace(&mut inner.frame, frame as usize) as *mut c_void;
    if !old.is_null() {
        let u = *(old as *mut *const Unknown);
        ((*u).release)(old);
    }
    OK
}
unsafe extern "C" fn v_can_resize(_: *mut c_void) -> i32 {
    OK
}
unsafe extern "C" fn v_check(_: *mut c_void, _: *mut ViewRect) -> i32 {
    OK
}

unsafe extern "C" fn h_fd(this: *mut c_void, _fd: i32) {
    let v = &*base::<OFF_FD>(this);
    let inner = v.inner.lock().unwrap();
    let Some(x) = x() else { return };
    if inner.dpy == 0 {
        return;
    }
    let dpy = inner.dpy as *mut c_void;
    while (x.pending)(dpy) > 0 {
        let mut ev = [0 as c_long; 24];
        (x.next)(dpy, &mut ev);
        if *(ev.as_ptr().cast::<c_int>()) == BUTTON_PRESS {
            // XButtonEvent: type, serial, send_event, display, window, root, subwindow, time, x, y ...
            let px = *(ev.as_ptr().cast::<u8>().add(64).cast::<c_int>());
            let value = (px as f64 / inner.width.max(1) as f64).clamp(0.0, 1.0);
            STATS[3].fetch_add(1, Ordering::SeqCst);
            crate::plugin::editor_edit(crate::plugin::P_GAIN, value);
            crate::plugin::set_controller_gain(v.controller as *mut c_void, value);
            paint(v, &inner);
        }
    }
}
unsafe extern "C" fn h_timer(this: *mut c_void) {
    let v = &*base::<OFF_TIMER>(this);
    let inner = v.inner.lock().unwrap();
    STATS[2].fetch_add(1, Ordering::SeqCst);
    paint(v, &inner);
    drop(inner);
    crate::crashmode::on_editor_timer();
}

/// A new view for the controller `controller` (a reference to it is kept while the view lives).
pub unsafe fn new_view(controller: *mut c_void) -> *mut c_void {
    let u = *(controller as *mut *const Unknown);
    ((*u).add_ref)(controller);
    Box::into_raw(Box::new(View {
        view: &VIEW,
        fd: &FD,
        timer: &TIMER,
        refs: AtomicU32::new(1),
        controller: controller as usize,
        inner: Mutex::new(Inner::default()),
    }))
    .cast()
}
