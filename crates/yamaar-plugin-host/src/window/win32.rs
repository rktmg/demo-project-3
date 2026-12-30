//! A top-level Win32 window for a plug-in's view (`HWND`). Created, pumped and destroyed on one thread.
//! Unsafe: user32 calls with the signatures of the Windows headers; the window procedure only touches a flag that lives as
//! long as the window.
#![allow(unsafe_code)]
use std::cell::Cell;
use std::ffi::c_void;

type Hwnd = *mut c_void;

#[repr(C)]
struct WndClassExW {
    size: u32,
    style: u32,
    wnd_proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
    icon_sm: *mut c_void,
}
#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    private: u32,
}
#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const WndClassExW) -> u16;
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
    fn DefWindowProcW(w: Hwnd, m: u32, wp: usize, lp: isize) -> isize;
    fn PeekMessageW(m: *mut Msg, w: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn AdjustWindowRectEx(r: *mut Rect, style: u32, menu: i32, ex: u32) -> i32;
    fn SetWindowPos(w: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn ShowWindow(w: Hwnd, cmd: i32) -> i32;
    fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(w: Hwnd, index: i32, v: isize) -> isize;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(w: Hwnd, index: i32) -> isize;
    #[cfg(target_pointer_width = "32")]
    #[link_name = "SetWindowLongW"]
    fn SetWindowLongPtrW(w: Hwnd, index: i32, v: isize) -> isize;
    #[cfg(target_pointer_width = "32")]
    #[link_name = "GetWindowLongW"]
    fn GetWindowLongPtrW(w: Hwnd, index: i32) -> isize;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

const GWLP_USERDATA: i32 = -21;
const WM_CLOSE: u32 = 0x0010;
/// Caption, system menu and minimise box; no sizing border: the plug-in decides its size.
const STYLE: u32 = 0x00C0_0000 | 0x0008_0000 | 0x0002_0000 | 0x0200_0000; // + WS_CLIPCHILDREN
const CW_USEDEFAULT: i32 = i32::MIN;
const SW_SHOW: i32 = 5;
const SWP_NOMOVE_NOZORDER_NOACTIVATE: u32 = 2 | 4 | 16;

unsafe extern "system" fn wnd_proc(w: Hwnd, m: u32, wp: usize, lp: isize) -> isize {
    if m == WM_CLOSE {
        // SAFETY: the user data is null or the `Cell` in the `HostWindow` that owns `w`, cleared before that goes.
        unsafe {
            let flag = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Cell<bool>;
            if let Some(f) = flag.as_ref() {
                f.set(true);
            }
        }
        return 0; // the owner destroys the window after the view has left it
    }
    // SAFETY: the arguments the system passed.
    unsafe { DefWindowProcW(w, m, wp, lp) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16()
        .filter(|c| *c != 0)
        .chain(std::iter::once(0))
        .collect()
}

pub struct HostWindow {
    hwnd: Hwnd,
    closed: Box<Cell<bool>>,
}

fn outer(w: u32, h: u32) -> (i32, i32) {
    let mut r = Rect {
        right: w.max(1) as i32,
        bottom: h.max(1) as i32,
        ..Rect::default()
    };
    // SAFETY: a valid rectangle.
    unsafe { AdjustWindowRectEx(&mut r, STYLE, 0, 0) };
    (r.right - r.left, r.bottom - r.top)
}

impl HostWindow {
    pub fn open(title: &str, w: u32, h: u32) -> Result<HostWindow, String> {
        let class = wide("YamAarPluginEditor");
        let (cw, ch) = outer(w, h);
        // SAFETY: the structures and strings live through the calls; the class procedure is a function of this program.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let c = WndClassExW {
                size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                wnd_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: std::ptr::null_mut(),
                cursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16), // IDC_ARROW
                background: std::ptr::without_provenance_mut(1),
                menu_name: std::ptr::null(),
                class_name: class.as_ptr(),
                icon_sm: std::ptr::null_mut(),
            };
            RegisterClassExW(&c); // fails when it is registered already, which is what is wanted
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                wide(title).as_ptr(),
                STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                cw,
                ch,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return Err(format!(
                    "cannot create a window: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let closed = Box::new(Cell::new(false));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*closed as *const Cell<bool> as isize);
            ShowWindow(hwnd, SW_SHOW);
            Ok(HostWindow { hwnd, closed })
        }
    }
    pub fn id(&self) -> u64 {
        self.hwnd as usize as u64
    }
    pub fn resize(&self, w: u32, h: u32) {
        let (cw, ch) = outer(w, h);
        // SAFETY: our window.
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                0,
                0,
                cw,
                ch,
                SWP_NOMOVE_NOZORDER_NOACTIVATE,
            )
        };
    }
    /// The user closed the window (its messages are read by [`pump_events`]).
    pub fn closed(&mut self) -> bool {
        self.closed.get()
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: our window, on its thread, once; the flag is taken away before it is freed.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}

/// Dispatches the messages waiting for this thread; a flood is cut off so that the caller's other work gets its turn.
pub fn pump_events() {
    // SAFETY: a message structure of the documented layout; a null window means every window of this thread.
    unsafe {
        let mut m: Msg = std::mem::zeroed();
        for _ in 0..200 {
            if PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, 1) == 0 {
                break;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
