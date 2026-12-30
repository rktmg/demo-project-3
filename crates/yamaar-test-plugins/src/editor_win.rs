//! The Gain fixture's editor on Windows: a child window of the host's window, a timer that lives on the host's message loop,
//! and a click that turns the gain (x position = new value). Counters as in `editor.rs`: 0 attached, 1 removed, 2 timer
//! ticks, 3 clicks, 6 the child window.
use crate::abi::*;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering::SeqCst};

static STATS: [AtomicI64; 8] = [const { AtomicI64::new(0) }; 8];
pub fn stat(i: usize) -> i64 {
    STATS.get(i).map_or(-1, |c| c.load(SeqCst))
}
pub const WIDTH: i32 = 320;
pub const HEIGHT: i32 = 200;

type Hwnd = *mut c_void;
#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(w: Hwnd) -> i32;
    fn SetTimer(
        w: Hwnd,
        id: usize,
        ms: u32,
        f: unsafe extern "system" fn(Hwnd, u32, usize, u32),
    ) -> usize;
    fn KillTimer(w: Hwnd, id: usize) -> i32;
    fn SetWindowPos(w: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    #[link_name = "SetWindowLongPtrW"]
    fn set_long(w: Hwnd, i: i32, v: isize) -> isize;
    fn CallWindowProcW(f: isize, w: Hwnd, m: u32, wp: usize, lp: isize) -> isize;
}

#[repr(C)]
struct View {
    table: *const ViewTable,
    refs: AtomicU32,
    controller: usize,
    window: AtomicUsize,
    frame: AtomicUsize,
}
static VIEW: ViewTable = ViewTable {
    unknown: Unknown {
        query_interface: v_query,
        add_ref: v_add_ref,
        release: v_release,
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

unsafe fn view<'a>(this: *mut c_void) -> &'a View {
    &*this.cast::<View>()
}
unsafe extern "C" fn v_query(this: *mut c_void, iid: *const u8, obj: *mut *mut c_void) -> i32 {
    let id = std::slice::from_raw_parts(iid, 16);
    if id == FUNKNOWN || id == PLUG_VIEW {
        v_add_ref(this);
        *obj = this;
        return OK;
    }
    *obj = std::ptr::null_mut();
    NO_INTERFACE
}
unsafe extern "C" fn v_add_ref(this: *mut c_void) -> u32 {
    view(this).refs.fetch_add(1, SeqCst) + 1
}
unsafe extern "C" fn v_release(this: *mut c_void) -> u32 {
    let n = view(this).refs.fetch_sub(1, SeqCst) - 1;
    if n == 0 {
        let v = Box::from_raw(this.cast::<View>());
        let c = v.controller as *mut c_void;
        ((*(*c.cast::<*const Unknown>())).release)(c);
    }
    n
}
unsafe extern "C" fn v_supported(_: *mut c_void, kind: *const c_char) -> i32 {
    if !kind.is_null() && CStr::from_ptr(kind).to_bytes() == b"HWND" {
        OK
    } else {
        FALSE
    }
}

static OLD_PROC: AtomicI64 = AtomicI64::new(0);
static CONTROLLER: AtomicUsize = AtomicUsize::new(0);
static WINDOW_WIDTH: AtomicI64 = AtomicI64::new(WIDTH as i64);

unsafe extern "system" fn on_timer(_: Hwnd, _: u32, _: usize, _: u32) {
    STATS[2].fetch_add(1, SeqCst);
    crate::crashmode::on_editor_timer();
}
unsafe extern "system" fn on_message(w: Hwnd, m: u32, wp: usize, lp: isize) -> isize {
    if m == 0x0201 {
        // WM_LBUTTONDOWN
        STATS[3].fetch_add(1, SeqCst);
        let v = ((lp & 0xFFFF) as f64 / WINDOW_WIDTH.load(SeqCst) as f64).clamp(0.0, 1.0);
        crate::plugin::editor_edit(crate::plugin::P_GAIN, v);
        crate::plugin::set_controller_gain(CONTROLLER.load(SeqCst) as *mut c_void, v);
        return 0;
    }
    CallWindowProcW(OLD_PROC.load(SeqCst) as isize, w, m, wp, lp)
}

unsafe extern "C" fn v_attached(
    this: *mut c_void,
    parent: *mut c_void,
    kind: *const c_char,
) -> i32 {
    if v_supported(this, kind) != OK || parent.is_null() {
        return INVALID_ARGUMENT;
    }
    let v = view(this);
    if v.window.load(SeqCst) != 0 {
        return INTERNAL_ERROR; // attached twice
    }
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let null = std::ptr::null_mut();
    // WS_CHILD | WS_VISIBLE | SS_NOTIFY (so that it is told of clicks)
    let w = CreateWindowExW(
        0,
        class.as_ptr(),
        std::ptr::null(),
        0x5000_0100,
        0,
        0,
        WIDTH,
        HEIGHT,
        parent,
        null,
        null,
        null,
    );
    if w.is_null() {
        return INTERNAL_ERROR;
    }
    CONTROLLER.store(v.controller, SeqCst);
    OLD_PROC.store(
        set_long(w, -4, on_message as *const () as isize) as i64,
        SeqCst,
    );
    SetTimer(w, 1, 30, on_timer);
    v.window.store(w as usize, SeqCst);
    STATS[6].store(w as i64, SeqCst);
    STATS[0].fetch_add(1, SeqCst);
    OK
}
unsafe extern "C" fn v_removed(this: *mut c_void) -> i32 {
    let w = view(this).window.swap(0, SeqCst) as Hwnd;
    if !w.is_null() {
        KillTimer(w, 1);
        DestroyWindow(w);
    }
    STATS[1].fetch_add(1, SeqCst);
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
    let w = view(this).window.load(SeqCst) as Hwnd;
    if !w.is_null() {
        let (x, y) = ((*r).right - (*r).left, (*r).bottom - (*r).top);
        WINDOW_WIDTH.store(x.max(1) as i64, SeqCst);
        SetWindowPos(w, std::ptr::null_mut(), 0, 0, x, y, 2 | 4 | 16);
    }
    OK
}
unsafe extern "C" fn v_focus(_: *mut c_void, _: u8) -> i32 {
    OK
}
unsafe extern "C" fn v_set_frame(this: *mut c_void, frame: *mut c_void) -> i32 {
    if !frame.is_null() {
        ((*(*frame.cast::<*const Unknown>())).add_ref)(frame);
    }
    let old = view(this).frame.swap(frame as usize, SeqCst) as *mut c_void;
    if !old.is_null() {
        ((*(*old.cast::<*const Unknown>())).release)(old);
    }
    OK
}
unsafe extern "C" fn v_can_resize(_: *mut c_void) -> i32 {
    OK
}
unsafe extern "C" fn v_check(_: *mut c_void, _: *mut ViewRect) -> i32 {
    OK
}

/// A new view for the controller `controller` (a reference to it is kept while the view lives).
pub unsafe fn new_view(controller: *mut c_void) -> *mut c_void {
    ((*(*controller.cast::<*const Unknown>())).add_ref)(controller);
    Box::into_raw(Box::new(View {
        table: &VIEW,
        refs: AtomicU32::new(1),
        controller: controller as usize,
        window: AtomicUsize::new(0),
        frame: AtomicUsize::new(0),
    }))
    .cast()
}
