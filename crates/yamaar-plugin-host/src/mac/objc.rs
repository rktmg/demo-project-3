//! Sending messages to Objective-C objects through the runtime's C interface.
//! Unsafe: `objc_msgSend` is called through a function pointer of the exact type of each method, as the runtime requires on
//! Apple Silicon.
#![allow(unsafe_code)]
use std::ffi::{c_char, c_void, CString};

pub type Id = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

#[link(name = "objc", kind = "dylib")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    pub fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    pub fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(p: *mut c_void);
}
#[link(name = "AppKit", kind = "framework")]
extern "C" {}

/// Null when the class does not exist.
pub fn class(name: &str) -> Id {
    let n = CString::new(name).unwrap_or_default();
    // SAFETY: a NUL-terminated name.
    unsafe { objc_getClass(n.as_ptr()) }
}
pub fn sel(name: &str) -> *const c_void {
    let n = CString::new(name).unwrap_or_default();
    // SAFETY: a NUL-terminated name.
    unsafe { sel_registerName(n.as_ptr()) }
}

/// `msg!(object, "selector:", Ret; Type value, ...)`: one message with the method's exact types.
macro_rules! msg {
    ($o:expr, $s:literal, $r:ty $(; $($t:ty: $v:expr),+)?) => {{
        let f: unsafe extern "C" fn($crate::mac::objc::Id, *const std::ffi::c_void $($(, $t)+)?) -> $r =
            std::mem::transmute($crate::mac::objc::objc_msgSend as unsafe extern "C" fn());
        f($o, $crate::mac::objc::sel($s) $($(, $v)+)?)
    }};
}
pub(crate) use msg;

/// A message that returns a rectangle: on Intel it comes back through a hidden pointer, by another entry point.
///
/// # Safety
/// `o` is a live object whose method `s` takes nothing and returns an `NSRect`.
pub unsafe fn rect(o: Id, s: &str) -> Rect {
    #[cfg(target_arch = "x86_64")]
    {
        let f: unsafe extern "C" fn(*mut Rect, Id, *const c_void) =
            std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
        let mut r = Rect::default();
        f(&mut r, o, sel(s));
        r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let f: unsafe extern "C" fn(Id, *const c_void) -> Rect =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f(o, sel(s))
    }
}

/// Runs `f` with an autorelease pool, which AppKit calls need outside its own event loop.
pub fn pooled<R>(f: impl FnOnce() -> R) -> R {
    struct Pool(*mut c_void);
    impl Drop for Pool {
        fn drop(&mut self) {
            // SAFETY: the matching push.
            unsafe { objc_autoreleasePoolPop(self.0) }
        }
    }
    // SAFETY: popped by the guard, in order, on this thread.
    let _p = Pool(unsafe { objc_autoreleasePoolPush() });
    f()
}
