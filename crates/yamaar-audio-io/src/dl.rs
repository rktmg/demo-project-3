//! Loading a system library at run time (Linux), so that a sound service that is not installed is simply not used.
//! Unsafe is confined to the `dlopen` / `dlsym` calls; the handles are never closed.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
}
const RTLD_NOW: c_int = 2;

#[repr(C)]
struct DlInfo {
    file: *const c_char,
    base: *mut c_void,
    name: *const c_char,
    addr: *mut c_void,
}

#[derive(Clone, Copy)]
pub(crate) struct Library(*mut c_void);

impl Library {
    pub fn open(name: &str) -> Result<Library, String> {
        let c = CString::new(name).map_err(|_| "bad library name".to_string())?;
        // SAFETY: plain dlopen of a system library by name; the handle is intentionally never closed.
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
        if h.is_null() {
            return Err(format!("{name} could not be loaded"));
        }
        Ok(Library(h))
    }

    /// The address of a function; never null.
    pub fn symbol(self, name: &str) -> Result<*mut c_void, String> {
        let c = CString::new(name).map_err(|_| "bad symbol name".to_string())?;
        // SAFETY: dlsym on a live handle.
        let p = unsafe { dlsym(self.0, c.as_ptr()) };
        if p.is_null() {
            return Err(format!("symbol {name} not found"));
        }
        Ok(p)
    }

    /// The real file a function of this library was loaded from.
    pub fn file_of(self, name: &str) -> Option<std::path::PathBuf> {
        let p = self.symbol(name).ok()?;
        let mut i = DlInfo {
            file: std::ptr::null(),
            base: std::ptr::null_mut(),
            name: std::ptr::null(),
            addr: std::ptr::null_mut(),
        };
        // SAFETY: `p` is a valid address and `i` a valid out-struct; `file` then points to the loader's own string.
        let file = unsafe {
            if dladdr(p, &mut i) == 0 || i.file.is_null() {
                return None;
            }
            CStr::from_ptr(i.file).to_string_lossy().into_owned()
        };
        std::fs::canonicalize(file).ok()
    }
}

/// `sym!(lib, "name")`: the function, with the type the place it is stored in declares.
macro_rules! sym {
    ($lib:expr, $n:literal) => {{
        let p = $lib.symbol($n)?;
        // SAFETY: the pointer came from dlsym for this exact C function; the declared type matches its C prototype.
        unsafe { std::mem::transmute(p) }
    }};
}
pub(crate) use sym;
