//! Windows back-end: Win32 (user32/gdi32/kernel32), declared by hand — no crates.
//!
//! STATUS: built with MinGW and run UNDER WINE ONLY (`yamaar-gui --selftest`: window, resize, drawing, mouse, keyboard). A window on
//! Windows itself has not been observed by the author. An earlier note here cited runs of GitHub's Windows machines (44076212057,
//! 44076216970); their logs are not in this repository.
#![allow(unsafe_code)]
#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::time::Duration;

use crate::sizing::{pack_point_lparam, win32_hit_code};
use crate::{
    Backend, CursorIcon, Key, Modifiers, MouseButton, ResizeEdge, Synthetic, WindowConfig,
    WindowError, WindowEvent,
};

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HDC = *mut c_void;
type HCURSOR = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type BOOL = i32;

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    time: u32,
    pt: POINT,
}
type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: WNDPROC,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: *mut c_void,
    hCursor: HCURSOR,
    hbrBackground: *mut c_void,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: *mut c_void,
}
#[repr(C)]
struct CREATESTRUCTW {
    lpCreateParams: *mut c_void,
    hInstance: HINSTANCE,
    hMenu: *mut c_void,
    hwndParent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: i32,
    lpszName: *const u16,
    lpszClass: *const u16,
    dwExStyle: u32,
}
#[repr(C)]
struct MONITORINFO {
    cbSize: u32,
    rcMonitor: RECT,
    rcWork: RECT,
    dwFlags: u32,
}
#[repr(C)]
struct MINMAXINFO {
    ptReserved: POINT,
    ptMaxSize: POINT,
    ptMaxPosition: POINT,
    ptMinTrackSize: POINT,
    ptMaxTrackSize: POINT,
}
/// `NCCALCSIZE_PARAMS`: with `wParam` TRUE, `rgrc[0]` is the proposed window rectangle and the new client rectangle.
#[repr(C)]
struct NCCALCSIZE_PARAMS {
    rgrc: [RECT; 3],
    lppos: *mut c_void,
}
#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}
#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}
#[repr(C)]
struct TRACKMOUSEEVENT {
    cbSize: u32,
    dwFlags: u32,
    hwndTrack: HWND,
    dwHoverTime: u32,
}

#[cfg_attr(target_os = "windows", link(name = "user32"))]
extern "system" {
    fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: *mut c_void,
        inst: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(h: HWND) -> BOOL;
    fn ShowWindow(h: HWND, cmd: i32) -> BOOL;
    fn IsZoomed(h: HWND) -> BOOL;
    fn DefWindowProcW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn PeekMessageW(msg: *mut MSG, h: HWND, min: u32, max: u32, remove: u32) -> BOOL;
    fn TranslateMessage(msg: *const MSG) -> BOOL;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn MsgWaitForMultipleObjects(
        n: u32,
        handles: *const *mut c_void,
        all: BOOL,
        ms: u32,
        mask: u32,
    ) -> u32;
    fn GetClientRect(h: HWND, r: *mut RECT) -> BOOL;
    fn AdjustWindowRectEx(r: *mut RECT, style: u32, menu: BOOL, ex: u32) -> BOOL;
    fn SetWindowPos(h: HWND, after: HWND, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> BOOL;
    fn SetWindowTextW(h: HWND, t: *const u16) -> BOOL;
    fn GetDC(h: HWND) -> HDC;
    fn ReleaseDC(h: HWND, dc: HDC) -> i32;
    fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    fn LoadCursorW(inst: HINSTANCE, name: usize) -> HCURSOR;
    fn SetCursor(c: HCURSOR) -> HCURSOR;
    fn SetCapture(h: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn TrackMouseEvent(t: *mut TRACKMOUSEEVENT) -> BOOL;
    fn GetKeyState(vk: i32) -> i16;
    fn MapVirtualKeyW(code: u32, map: u32) -> u32;
    fn ScreenToClient(h: HWND, p: *mut POINT) -> BOOL;
    fn SetWindowLongPtrW(h: HWND, idx: i32, v: isize) -> isize;
    fn GetWindowLongPtrW(h: HWND, idx: i32) -> isize;
    fn SetProcessDPIAware() -> BOOL;
    fn GetWindowRect(h: HWND, r: *mut RECT) -> BOOL;
    fn MonitorFromWindow(h: HWND, flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(m: *mut c_void, mi: *mut MONITORINFO) -> BOOL;
    fn GetProcAddress(m: *mut c_void, name: *const u8) -> *mut c_void;
    fn SendMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn PostMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> BOOL;
    fn GetCursorPos(p: *mut POINT) -> BOOL;
    fn SetCursorPos(x: i32, y: i32) -> BOOL;
    fn ClientToScreen(h: HWND, p: *mut POINT) -> BOOL;
    fn SetForegroundWindow(h: HWND) -> BOOL;
    fn GetKeyboardState(state: *mut u8) -> BOOL;
    fn SetKeyboardState(state: *const u8) -> BOOL;
    fn VkKeyScanW(c: u16) -> i16;
    fn GetSystemMetrics(index: i32) -> i32;
}
#[cfg_attr(target_os = "windows", link(name = "gdi32"))]
extern "system" {
    fn StretchDIBits(
        dc: HDC,
        xd: i32,
        yd: i32,
        wd: i32,
        hd: i32,
        xs: i32,
        ys: i32,
        ws: i32,
        hs: i32,
        bits: *const c_void,
        bmi: *const BITMAPINFOHEADER,
        usage: u32,
        rop: u32,
    ) -> i32;
    fn GetDeviceCaps(dc: HDC, index: i32) -> i32;
}
#[cfg_attr(target_os = "windows", link(name = "kernel32"))]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn AttachConsole(process: u32) -> BOOL;
}

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_SETFOCUS: u32 = 0x0007;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_PAINT: u32 = 0x000F;
const WM_CLOSE: u32 = 0x0010;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_SETCURSOR: u32 = 0x0020;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_NCCREATE: u32 = 0x0081;
const WM_NCCALCSIZE: u32 = 0x0083;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MBUTTONDOWN: u32 = 0x0207;
const WM_MBUTTONUP: u32 = 0x0208;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_DPICHANGED: u32 = 0x02E0;
const GWLP_USERDATA: i32 = -21;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
const SW_SHOW: i32 = 5;
const PM_REMOVE: u32 = 1;
const QS_ALLINPUT: u32 = 0x04FF;
const SRCCOPY: u32 = 0x00CC_0020;
const TME_LEAVE: u32 = 2;
const LOGPIXELSX: i32 = 88;
const SWP_NOZORDER: u32 = 4;
const SWP_FRAMECHANGED: u32 = 0x20;
const WS_POPUP: u32 = 0x8000_0000;
const GWL_STYLE: i32 = -16;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_NOSIZE: u32 = 1;
const SWP_NOMOVE: u32 = 2;
const HTCLIENT: isize = 1;
/// `HTCAPTION`: sent with `WM_NCLBUTTONDOWN`, it starts the system's move loop (with Aero Snap, as a real title bar does).
const HTCAPTION: isize = 2;
const SM_CXFRAME: i32 = 32;
const SM_CYFRAME: i32 = 33;
const SM_CXPADDEDBORDER: i32 = 92;

/// Prints to the console this program was started from, if there is one: a program built for windows has no console of its own (and
/// opens none). Call it before the first output.
pub fn attach_parent_console() {
    // SAFETY: no preconditions; it fails without effect when there is no such console. ATTACH_PARENT_PROCESS = -1.
    unsafe { AttachConsole(u32::MAX) };
}

/// State shared with the window procedure (boxed: its address is stored in the window's user data).
struct Shared {
    events: Vec<WindowEvent>,
    width: u32,
    height: u32,
    dpi: u32,
    min_w: u32,
    min_h: u32,
    style: u32,
    /// No operating-system title bar or border (`WindowConfig::custom_titlebar`): the client area is the whole window.
    frameless: bool,
    tracking: bool,
    high_surrogate: u16,
    cursor: HCURSOR,
    last: Vec<u32>,
    last_w: u32,
    last_h: u32,
}

pub struct Win32Window {
    /// Window rectangle and style before full-screen (`None` when not full-screen).
    windowed: Option<(RECT, isize)>,
    hwnd: HWND,
    /// Owned (freed in `Drop`) raw pointer, never a `Box` / reference: the window procedure reaches the same allocation through the
    /// pointer stored in the window's user data, also while a call below is running, so no unique reference may exist (S-6).
    shared: *mut Shared,
    cursors: [HCURSOR; 10],
}

/// `AdjustWindowRectExForDpi` (Windows 10 1607+) when available, otherwise the DPI-unaware `AdjustWindowRectEx`.
/// SAFETY: `r` must be a valid RECT.
unsafe fn adjust_rect_for_dpi(r: &mut RECT, style: u32, dpi: u32) {
    let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
    let p = GetProcAddress(user32, c"AdjustWindowRectExForDpi".as_ptr().cast());
    if p.is_null() {
        AdjustWindowRectEx(r, style, 0, 0);
    } else {
        let f: unsafe extern "system" fn(*mut RECT, u32, BOOL, u32, u32) -> BOOL =
            std::mem::transmute(p);
        f(r, style, 0, 0, dpi);
    }
}

/// Thickness (x, y) of the sizing border of a window at `dpi`, padded border included: `GetSystemMetricsForDpi`
/// (Windows 10 1607+) when available, otherwise the system-wide `GetSystemMetrics`.
/// SAFETY: plain Win32 calls with no preconditions.
unsafe fn frame_metrics(dpi: u32) -> (i32, i32) {
    let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
    let p = GetProcAddress(user32, c"GetSystemMetricsForDpi".as_ptr().cast());
    let metric = |index: i32| -> i32 {
        if p.is_null() {
            GetSystemMetrics(index)
        } else {
            let f: unsafe extern "system" fn(i32, u32) -> i32 = std::mem::transmute(p);
            f(index, dpi)
        }
    };
    let padded = metric(SM_CXPADDEDBORDER);
    (metric(SM_CXFRAME) + padded, metric(SM_CYFRAME) + padded)
}

/// `GetDpiForWindow` (Windows 10 1607+): the DPI of the monitor the window is actually on.
/// SAFETY: `hwnd` must be a valid window.
unsafe fn window_dpi(hwnd: HWND) -> Option<u32> {
    let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
    let p = GetProcAddress(user32, c"GetDpiForWindow".as_ptr().cast());
    if p.is_null() {
        return None;
    }
    let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(p);
    match f(hwnd) {
        0 => None,
        d => Some(d),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn loword(v: isize) -> i32 {
    (v & 0xFFFF) as u16 as i16 as i32
}
fn hiword(v: isize) -> i32 {
    ((v >> 16) & 0xFFFF) as u16 as i16 as i32
}

fn mods_now() -> Modifiers {
    // SAFETY: GetKeyState has no preconditions.
    unsafe {
        Modifiers {
            shift: GetKeyState(0x10) < 0,
            ctrl: GetKeyState(0x11) < 0,
            alt: GetKeyState(0x12) < 0,
            meta: GetKeyState(0x5B) < 0 || GetKeyState(0x5C) < 0,
        }
    }
}

fn vk_to_key(vk: u32) -> Key {
    match vk {
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        0x0D => Key::Enter,
        0x1B => Key::Escape,
        0x20 => Key::Space,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x2E => Key::Delete,
        0x30..=0x39 => Key::Char((b'0' + (vk - 0x30) as u8) as char),
        0x41..=0x5A => Key::Char((b'a' + (vk - 0x41) as u8) as char),
        0x70..=0x7B => Key::F((vk - 0x70 + 1) as u8),
        _ => {
            // SAFETY: MapVirtualKeyW(MAPVK_VK_TO_CHAR) has no preconditions.
            let c = unsafe { MapVirtualKeyW(vk, 2) } & 0x7FFF_FFFF;
            char::from_u32(c)
                .filter(|c| !c.is_control() && *c != '\0')
                .map_or(Key::Unknown, |c| Key::Char(c.to_ascii_lowercase()))
        }
    }
}

/// The virtual key that [`vk_to_key`] turns into `key` (input synthesis).
fn key_to_vk(key: Key) -> Option<u32> {
    Some(match key {
        Key::Backspace => 0x08,
        Key::Tab => 0x09,
        Key::Enter => 0x0D,
        Key::Escape => 0x1B,
        Key::Space => 0x20,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::Left => 0x25,
        Key::Up => 0x26,
        Key::Right => 0x27,
        Key::Down => 0x28,
        Key::Delete => 0x2E,
        Key::F(n @ 1..=12) => 0x70 + u32::from(n) - 1,
        Key::Char(c @ ('0'..='9' | 'a'..='z' | 'A'..='Z')) => c.to_ascii_uppercase() as u32,
        Key::Char(c) => {
            let unit = u16::try_from(c as u32).ok()?;
            // SAFETY: VkKeyScanW has no preconditions; -1 = no key of the layout gives this character.
            let vk = unsafe { VkKeyScanW(unit) };
            if vk == -1 {
                return None;
            }
            (vk & 0xFF) as u32
        }
        _ => return None,
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lp as *const CREATESTRUCTW;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let sh = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Shared;
    if sh.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    // S-6: `sh` stays a raw pointer. Several calls below (SetWindowPos, SetCapture, ReleaseCapture, BeginPaint, DefWindowProcW)
    // synchronously re-enter this procedure with WM_SIZE / WM_CAPTURECHANGED / WM_ERASEBKGND; a `&mut Shared` live across them
    // would alias the nested call's. Every access is a short-lived `(*sh).field` place, never a held reference.
    match msg {
        WM_CLOSE => {
            (*sh).events.push(WindowEvent::CloseRequested);
            0
        }
        WM_DESTROY => 0,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            if !(*sh).last.is_empty() {
                blit(dc, &(*sh).last, (*sh).last_w, (*sh).last_h);
            }
            EndPaint(hwnd, &ps);
            (*sh).events.push(WindowEvent::Expose);
            0
        }
        WM_SIZE => {
            let w = (lp & 0xFFFF) as u32;
            let h = ((lp >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 && (w, h) != ((*sh).width, (*sh).height) {
                (*sh).width = w;
                (*sh).height = h;
                (*sh).events.push(WindowEvent::Resized {
                    width: w,
                    height: h,
                });
            }
            0
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lp as *mut MINMAXINFO);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: ((*sh).min_w as f32 * (*sh).dpi as f32 / 96.0) as i32,
                bottom: ((*sh).min_h as f32 * (*sh).dpi as f32 / 96.0) as i32,
            };
            if !(*sh).frameless {
                adjust_rect_for_dpi(&mut r, (*sh).style, (*sh).dpi);
            }
            mmi.ptMinTrackSize = POINT {
                x: r.right - r.left,
                y: r.bottom - r.top,
            };
            0
        }
        WM_DPICHANGED => {
            (*sh).dpi = (wp & 0xFFFF) as u32;
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            yamaar_core::diag!(
                yamaar_core::diag::Level::Info,
                "window.win32",
                "WM_DPICHANGED"
            );
            (*sh).events.push(WindowEvent::ScaleChanged {
                scale: (*sh).dpi as f32 / 96.0,
            });
            0
        }
        WM_NCCALCSIZE if (*sh).frameless => {
            // The client area is the whole window: no operating-system title bar and no border. A maximised window is
            // placed so that its sizing border (invisible now) lies beyond the monitor, so inset by that border to keep the
            // content on the work area. Full screen (a popup without a sizing border) needs no inset.
            if wp != 0
                && IsZoomed(hwnd) != 0
                && (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME) != 0
            {
                let params = &mut *(lp as *mut NCCALCSIZE_PARAMS);
                let (fx, fy) = frame_metrics((*sh).dpi);
                params.rgrc[0].left += fx;
                params.rgrc[0].right -= fx;
                params.rgrc[0].top += fy;
                params.rgrc[0].bottom -= fy;
            }
            0
        }
        WM_SETFOCUS => {
            (*sh).events.push(WindowEvent::Focus(true));
            0
        }
        WM_KILLFOCUS => {
            (*sh).events.push(WindowEvent::Focus(false));
            0
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) == HTCLIENT {
                SetCursor((*sh).cursor);
                1
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_MOUSEMOVE => {
            if !(*sh).tracking {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
                (*sh).tracking = true;
            }
            (*sh).events.push(WindowEvent::MouseMove {
                x: loword(lp) as f32,
                y: hiword(lp) as f32,
            });
            0
        }
        WM_MOUSELEAVE => {
            (*sh).tracking = false;
            (*sh).events.push(WindowEvent::MouseLeave);
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            SetCapture(hwnd);
            let button = if msg == WM_LBUTTONDOWN {
                MouseButton::Left
            } else if msg == WM_RBUTTONDOWN {
                MouseButton::Right
            } else {
                MouseButton::Middle
            };
            (*sh).events.push(WindowEvent::MouseDown {
                x: loword(lp) as f32,
                y: hiword(lp) as f32,
                button,
                mods: mods_now(),
            });
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            ReleaseCapture();
            let button = if msg == WM_LBUTTONUP {
                MouseButton::Left
            } else if msg == WM_RBUTTONUP {
                MouseButton::Right
            } else {
                MouseButton::Middle
            };
            (*sh).events.push(WindowEvent::MouseUp {
                x: loword(lp) as f32,
                y: hiword(lp) as f32,
                button,
            });
            0
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = hiword(wp as isize) as f32 / 120.0;
            let mut p = POINT {
                x: loword(lp),
                y: hiword(lp),
            };
            ScreenToClient(hwnd, &mut p);
            let (dx, dy) = if msg == WM_MOUSEWHEEL {
                (0.0, -delta)
            } else {
                (delta, 0.0)
            };
            (*sh).events.push(WindowEvent::Wheel {
                x: p.x as f32,
                y: p.y as f32,
                dx,
                dy,
            });
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            (*sh).events.push(WindowEvent::KeyDown {
                key: vk_to_key(wp as u32),
                mods: mods_now(),
            });
            if msg == WM_SYSKEYDOWN {
                DefWindowProcW(hwnd, msg, wp, lp)
            } else {
                0
            }
        }
        WM_KEYUP | WM_SYSKEYUP => {
            (*sh).events.push(WindowEvent::KeyUp {
                key: vk_to_key(wp as u32),
                mods: mods_now(),
            });
            if msg == WM_SYSKEYUP {
                DefWindowProcW(hwnd, msg, wp, lp)
            } else {
                0
            }
        }
        WM_CHAR => {
            let u = wp as u16;
            if (0xD800..0xDC00).contains(&u) {
                (*sh).high_surrogate = u;
            } else {
                let c = if (0xDC00..0xE000).contains(&u) && (*sh).high_surrogate != 0 {
                    char::decode_utf16([(*sh).high_surrogate, u])
                        .next()
                        .and_then(|r| r.ok())
                } else {
                    char::from_u32(u as u32)
                };
                (*sh).high_surrogate = 0;
                let m = mods_now();
                if let Some(c) = c {
                    if !c.is_control() && !m.ctrl {
                        (*sh).events.push(WindowEvent::Text(c));
                    }
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn blit(dc: HDC, pixels: &[u32], w: u32, h: u32) {
    let bmi = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    StretchDIBits(
        dc,
        0,
        0,
        w as i32,
        h as i32,
        0,
        0,
        w as i32,
        h as i32,
        pixels.as_ptr() as *const c_void,
        &bmi,
        0,
        SRCCOPY,
    );
}

impl Win32Window {
    pub fn open(cfg: &WindowConfig) -> Result<Win32Window, WindowError> {
        // SAFETY: plain Win32 calls with handles created here; strings are NUL-terminated UTF-16 that outlive the calls.
        unsafe {
            // Best effort per-monitor DPI awareness (Windows 10+), falling back to system DPI awareness.
            let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
            let set_ctx = GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr().cast());
            if !set_ctx.is_null() {
                let f: unsafe extern "system" fn(isize) -> BOOL = std::mem::transmute(set_ctx);
                f(-4);
            } else {
                SetProcessDPIAware();
            }
            let dc = GetDC(std::ptr::null_mut());
            let sys_dpi = if dc.is_null() {
                96
            } else {
                GetDeviceCaps(dc, LOGPIXELSX).max(48)
            };
            if !dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), dc);
            }
            let scale = cfg.scale_override.unwrap_or(sys_dpi as f32 / 96.0);
            let dpi = (scale * 96.0).round() as u32;
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide("YamAarStudioWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: wndproc,
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), 32512),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let mut style = WS_OVERLAPPEDWINDOW;
            if !cfg.resizable {
                style &= !(WS_THICKFRAME | WS_MAXIMIZEBOX);
            }
            let (cw, ch) = (
                (cfg.width as f32 * scale).round() as i32,
                (cfg.height as f32 * scale).round() as i32,
            );
            let mut r = RECT {
                left: 0,
                top: 0,
                right: cw,
                bottom: ch,
            };
            if !cfg.custom_titlebar {
                AdjustWindowRectEx(&mut r, style, 0, 0);
            }
            let shared: *mut Shared = Box::into_raw(Box::new(Shared {
                events: Vec::new(),
                width: cw as u32,
                height: ch as u32,
                dpi,
                min_w: cfg.min_width,
                min_h: cfg.min_height,
                style,
                frameless: cfg.custom_titlebar,
                tracking: false,
                high_surrogate: 0,
                cursor: LoadCursorW(std::ptr::null_mut(), 32512),
                last: Vec::new(),
                last_w: 0,
                last_h: 0,
            }));
            let title = wide(&cfg.title);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                r.right - r.left,
                r.bottom - r.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                shared.cast::<c_void>(),
            );
            if hwnd.is_null() {
                drop(Box::from_raw(shared));
                return Err(WindowError::Failed("CreateWindowExW failed".into()));
            }
            ShowWindow(hwnd, SW_SHOW);
            // arrow, hand, I-beam, size W-E, size N-S, size all, no, the diagonal sizes NW-SE and NE-SW, and cross
            let ids: [usize; 10] = [
                32512, 32649, 32513, 32644, 32645, 32646, 32648, 32642, 32643, 32515,
            ];
            let mut cursors = [std::ptr::null_mut(); 10];
            for (i, id) in ids.iter().enumerate() {
                cursors[i] = LoadCursorW(std::ptr::null_mut(), *id);
            }
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut cr);
            (*shared).width = (cr.right - cr.left).max(1) as u32;
            (*shared).height = (cr.bottom - cr.top).max(1) as u32;
            // The monitor the window really opened on can have another DPI than the primary monitor's (per-monitor
            // awareness sends WM_DPICHANGED only on later moves): adopt it and resize the client to the same logical size.
            if cfg.scale_override.is_none() {
                if let Some(d) = window_dpi(hwnd) {
                    if d != (*shared).dpi {
                        (*shared).dpi = d;
                        let s = d as f32 / 96.0;
                        let mut rr = RECT {
                            left: 0,
                            top: 0,
                            right: (cfg.width as f32 * s).round() as i32,
                            bottom: (cfg.height as f32 * s).round() as i32,
                        };
                        if !cfg.custom_titlebar {
                            adjust_rect_for_dpi(&mut rr, style, d);
                        }
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            0,
                            0,
                            rr.right - rr.left,
                            rr.bottom - rr.top,
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
                        );
                    }
                }
            }
            GetClientRect(hwnd, &mut cr);
            (*shared).width = (cr.right - cr.left).max(1) as u32;
            (*shared).height = (cr.bottom - cr.top).max(1) as u32;
            Ok(Win32Window {
                windowed: None,
                hwnd,
                shared,
                cursors,
            })
        }
    }
}

impl Backend for Win32Window {
    fn size(&self) -> (u32, u32) {
        // SAFETY: `shared` is valid until `Drop`; read on the window's thread, no reference is kept.
        unsafe { ((*self.shared).width, (*self.shared).height) }
    }
    fn scale_factor(&self) -> f32 {
        // SAFETY: as in `size`.
        unsafe { (*self.shared).dpi as f32 / 96.0 }
    }
    fn poll_events(&mut self, out: &mut Vec<WindowEvent>) {
        // SAFETY: standard message pump on the thread that created the window.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // SAFETY: the pump above has returned; `append` is a short-lived access.
        unsafe { out.append(&mut (*self.shared).events) };
    }
    fn wait_events(&mut self, out: &mut Vec<WindowEvent>, timeout: Option<Duration>) {
        // SAFETY: waits for any queued input message or the timeout.
        unsafe {
            let ms = timeout.map_or(0xFFFF_FFFF, |t| t.as_millis().min(0xFFFF_FFFE) as u32);
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, ms, QS_ALLINPUT);
        }
        self.poll_events(out);
    }
    fn present(
        &mut self,
        pixels: &[u32],
        width: u32,
        height: u32,
        _dirty: Option<(i32, i32, i32, i32)>,
    ) {
        if pixels.len() < (width as usize) * (height as usize) || width == 0 || height == 0 {
            return;
        }
        // Whole-frame blit (partial top-down DIB blits have quirky source origins); also keep a copy for WM_PAINT.
        // SAFETY: valid window and `shared`; every access is a short-lived place, and the DC is released after use.
        unsafe {
            (*self.shared).last.clear();
            (*self.shared)
                .last
                .extend_from_slice(&pixels[..(width as usize) * (height as usize)]);
            (*self.shared).last_w = width;
            (*self.shared).last_h = height;
            let dc = GetDC(self.hwnd);
            if !dc.is_null() {
                blit(dc, &(*self.shared).last, width, height);
                ReleaseDC(self.hwnd, dc);
            }
        }
    }
    fn position(&self) -> Result<(i32, i32), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open`; the rectangle is a local.
        unsafe {
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowRect(self.hwnd, &mut rect) == 0 {
                return Err(WindowError::Failed("GetWindowRect failed".into()));
            }
            Ok((rect.left, rect.top))
        }
    }
    fn set_position(&mut self, x: i32, y: i32) -> Result<(), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open`; the window keeps its size and z-order.
        unsafe {
            if SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
            ) == 0
            {
                return Err(WindowError::Failed("SetWindowPos failed".into()));
            }
        }
        Ok(())
    }
    fn raise(&mut self) -> Result<(), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open` (a null `after` = HWND_TOP).
        let done = unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if done == 0 {
            return Err(WindowError::Failed("SetWindowPos failed".into()));
        }
        Ok(())
    }
    fn focus(&mut self) -> Result<(), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open`. The system may refuse while another program is in front (it
        // then flashes the button in the task bar): that is its decision and no error.
        unsafe { SetForegroundWindow(self.hwnd) };
        Ok(())
    }
    fn request_close(&mut self) -> Result<(), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open`; the window procedure turns it into `CloseRequested`.
        if unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) } == 0 {
            return Err(WindowError::Failed("PostMessageW failed".into()));
        }
        Ok(())
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), WindowError> {
        // SAFETY: plain Win32 calls on the window created in `open`; `shared` as in `size`. SetWindowPos re-enters the window
        // procedure with WM_SIZE, no reference is held meanwhile. SW_RESTORE = 9: a maximised window has no size of its own.
        unsafe {
            if IsZoomed(self.hwnd) != 0 {
                ShowWindow(self.hwnd, 9);
            }
            let mut r = RECT {
                left: 0,
                top: 0,
                right: width.max(1) as i32,
                bottom: height.max(1) as i32,
            };
            if !(*self.shared).frameless {
                adjust_rect_for_dpi(&mut r, (*self.shared).style, (*self.shared).dpi);
            }
            if SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
            ) == 0
            {
                return Err(WindowError::Failed("SetWindowPos failed".into()));
            }
        }
        Ok(())
    }
    fn synthesize(&mut self, s: Synthetic) -> Result<(), WindowError> {
        // SAFETY: plain Win32 calls on the window created in `open`, on its thread; the key table is a local of the size the calls
        // need. The messages go through `TranslateMessage` and the window procedure, as those of the system do.
        unsafe {
            match s {
                Synthetic::MouseMove { x, y } => {
                    // the pointer itself moves too, or the system would report at once that it has left the window
                    let mut p = POINT { x, y };
                    ClientToScreen(self.hwnd, &mut p);
                    SetCursorPos(p.x, p.y);
                    SendMessageW(self.hwnd, WM_MOUSEMOVE, 0, pack_point_lparam(x, y));
                }
                Synthetic::MouseDown { x, y, button } | Synthetic::MouseUp { x, y, button } => {
                    let down = matches!(s, Synthetic::MouseDown { .. });
                    let message = match (button, down) {
                        (MouseButton::Left, true) => WM_LBUTTONDOWN,
                        (MouseButton::Left, false) => WM_LBUTTONUP,
                        (MouseButton::Right, true) => WM_RBUTTONDOWN,
                        (MouseButton::Right, false) => WM_RBUTTONUP,
                        (MouseButton::Middle, true) => WM_MBUTTONDOWN,
                        (MouseButton::Middle, false) => WM_MBUTTONUP,
                    };
                    SendMessageW(self.hwnd, message, 0, pack_point_lparam(x, y));
                }
                Synthetic::KeyDown { key, mods } | Synthetic::KeyUp { key, mods } => {
                    let down = matches!(s, Synthetic::KeyDown { .. });
                    let Some(vk) = key_to_vk(key) else {
                        return Err(WindowError::Failed("no virtual key for key".into()));
                    };
                    let mut before = [0u8; 256];
                    GetKeyboardState(before.as_mut_ptr());
                    let mut held = before;
                    let modifiers = [
                        (0x10, mods.shift),
                        (0x11, mods.ctrl),
                        (0x12, mods.alt),
                        (0x5B, mods.meta),
                    ];
                    for (code, on) in modifiers {
                        held[code] = if on { 0x80 } else { 0 };
                    }
                    SetKeyboardState(held.as_ptr());
                    let scan = (MapVirtualKeyW(vk, 0) & 0xFF) as isize;
                    let msg = MSG {
                        hwnd: self.hwnd,
                        message: if down { WM_KEYDOWN } else { WM_KEYUP },
                        wparam: vk as usize,
                        // repeat count 1, scan code, and for a release "was down" and "goes up"
                        lparam: 1 | scan << 16 | if down { 0 } else { 0xC000_0000 },
                        time: 0,
                        pt: POINT { x: 0, y: 0 },
                    };
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    SetKeyboardState(before.as_ptr());
                }
            }
        }
        Ok(())
    }
    fn set_fullscreen(&mut self, on: bool) -> Result<(), WindowError> {
        // SAFETY: plain Win32 calls on the window created in `open`.
        unsafe {
            if on && self.windowed.is_none() {
                let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let mut rect: RECT = std::mem::zeroed();
                GetWindowRect(self.hwnd, &mut rect);
                let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    rcMonitor: std::mem::zeroed(),
                    rcWork: std::mem::zeroed(),
                    dwFlags: 0,
                };
                if GetMonitorInfoW(mon, &mut mi) == 0 {
                    return Err(WindowError::Failed("GetMonitorInfoW failed".into()));
                }
                self.windowed = Some((rect, style));
                SetWindowLongPtrW(
                    self.hwnd,
                    GWL_STYLE,
                    ((style as u32 & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as isize,
                );
                let m = mi.rcMonitor;
                SetWindowPos(
                    self.hwnd,
                    std::ptr::null_mut(),
                    m.left,
                    m.top,
                    m.right - m.left,
                    m.bottom - m.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            } else if !on {
                if let Some((rect, style)) = self.windowed.take() {
                    SetWindowLongPtrW(self.hwnd, GWL_STYLE, style);
                    SetWindowPos(
                        self.hwnd,
                        std::ptr::null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                }
            }
        }
        Ok(())
    }
    fn is_fullscreen(&self) -> bool {
        self.windowed.is_some()
    }
    fn can_minimize_maximize(&self) -> bool {
        true
    }
    fn minimize(&mut self) -> Result<(), WindowError> {
        // SAFETY: plain Win32 call on the window created in `open`. SW_MINIMIZE = 6.
        unsafe {
            ShowWindow(self.hwnd, 6);
        }
        Ok(())
    }
    fn toggle_maximize(&mut self) -> Result<(), WindowError> {
        // SAFETY: plain Win32 calls on the window created in `open`. SW_MAXIMIZE = 3, SW_RESTORE = 9.
        unsafe {
            let zoomed = IsZoomed(self.hwnd) != 0;
            ShowWindow(self.hwnd, if zoomed { 9 } else { 3 });
        }
        Ok(())
    }
    fn is_maximized(&self) -> bool {
        // SAFETY: plain Win32 call on the window created in `open`.
        unsafe { IsZoomed(self.hwnd) != 0 }
    }
    fn custom_titlebar_active(&self) -> bool {
        // SAFETY: as in `size`.
        unsafe { (*self.shared).frameless }
    }
    fn begin_move(&mut self) -> Result<(), WindowError> {
        self.start_system_drag(HTCAPTION)
    }
    fn begin_resize(&mut self, edge: ResizeEdge) -> Result<(), WindowError> {
        self.start_system_drag(win32_hit_code(edge))
    }
    fn set_cursor(&mut self, c: CursorIcon) {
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
        // SAFETY: as in `size`.
        unsafe { (*self.shared).cursor = self.cursors[i] };
        // SAFETY: valid cursor handle.
        unsafe {
            SetCursor(self.cursors[i]);
        }
    }
    fn set_title(&mut self, title: &str) {
        let t = wide(title);
        // SAFETY: valid window; NUL-terminated UTF-16.
        unsafe {
            SetWindowTextW(self.hwnd, t.as_ptr());
        }
    }
}

impl Win32Window {
    /// Starts the system's move loop (`hit` = `HTCAPTION`) or sizing loop (`HTLEFT` .. `HTBOTTOMRIGHT`) by sending the
    /// non-client press the window system would send for a real title bar or border. The call returns when the user
    /// releases the button; the application never sees that release.
    fn start_system_drag(&mut self, hit: isize) -> Result<(), WindowError> {
        // SAFETY: plain Win32 calls on the window created in `open`. The capture taken on the client press is released
        // first: the system loop needs the pointer for itself.
        unsafe {
            ReleaseCapture();
            let mut p = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut p) == 0 {
                return Err(WindowError::Failed("GetCursorPos failed".into()));
            }
            SendMessageW(
                self.hwnd,
                WM_NCLBUTTONDOWN,
                hit as usize,
                pack_point_lparam(p.x, p.y),
            );
        }
        Ok(())
    }
}

impl Drop for Win32Window {
    fn drop(&mut self) {
        // SAFETY: the window was created by `open` and is destroyed exactly once; clear user data first so the window procedure stops touching `shared`.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            // the procedure can no longer reach it (user data cleared before the destroy): free what `open` leaked with `into_raw`
            drop(Box::from_raw(self.shared));
        }
    }
}
