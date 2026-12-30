//! Opening a shared library and finding a function in it, on every system. A plug-in binary is only ever opened by the
//! worker process (or in this one when the user asked for in-process hosting).
//! Unsafe: the loader calls of the system. A library stays loaded while its [`Library`] lives.
#![allow(unsafe_code)]
use std::ffi::{c_void, CString};
use std::io::Read;
use std::path::Path;

/// Refuses a file built for another processor in words; the system's own message is often misleading ("not found", "%1 is
/// not a valid Win32 application"). A file that is not recognised is left to the system.
pub fn check_arch(file: &Path) -> Result<(), String> {
    let mut head = Vec::new();
    let read = std::fs::File::open(file).and_then(|f| f.take(4096).read_to_end(&mut head));
    if let Err(e) = read {
        return Err(format!("{}: {e}", file.display()));
    }
    match yamaar_core::plugin_formats::wrong_arch(&head, std::env::consts::ARCH) {
        Some(why) => Err(format!("{}: {why}", file.display())),
        None => Ok(()),
    }
}

pub struct Library {
    handle: *mut c_void,
}

// SAFETY: a library handle may be used from any thread.
unsafe impl Send for Library {}
// SAFETY: looking up a symbol is thread safe on every system.
unsafe impl Sync for Library {}

#[cfg(unix)]
mod sys {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    #[link(name = "dl")]
    extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }
    const RTLD_NOW: c_int = 2;

    pub fn open(file: &std::path::Path) -> Result<*mut c_void, String> {
        let c = CString::new(file.as_os_str().as_bytes())
            .map_err(|_| "the path contains a NUL".to_string())?;
        // SAFETY: a NUL-terminated path; dlerror returns null or a string of the C library that lives until the next call.
        unsafe {
            let h = dlopen(c.as_ptr(), RTLD_NOW);
            if !h.is_null() {
                return Ok(h);
            }
            let e = dlerror();
            Err(if e.is_null() {
                "unknown error".into()
            } else {
                CStr::from_ptr(e).to_string_lossy().into_owned()
            })
        }
    }
    #[cfg(not(target_os = "macos"))]
    pub fn keep(file: &std::path::Path) {
        const RTLD_NODELETE: c_int = 0x1000;
        if let Ok(c) = CString::new(file.as_os_str().as_bytes()) {
            // SAFETY: a NUL-terminated path of a library that was just opened.
            unsafe {
                let h = dlopen(c.as_ptr(), RTLD_NOW | RTLD_NODELETE);
                if !h.is_null() {
                    dlclose(h);
                }
            }
        }
    }
    pub unsafe fn symbol(h: *mut c_void, name: *const c_char) -> *mut c_void {
        dlsym(h, name)
    }
    pub unsafe fn close(h: *mut c_void) {
        dlclose(h);
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::{c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }
    /// Libraries the plug-in brings along are searched in ITS folder, not in ours.
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;

    pub fn open(file: &std::path::Path) -> Result<*mut c_void, String> {
        // the flag above needs an absolute path
        let full = std::path::absolute(file).map_err(|e| e.to_string())?;
        let mut w: Vec<u16> = full.as_os_str().encode_wide().collect();
        if w.contains(&0) {
            return Err("the path contains a NUL".into());
        }
        w.push(0);
        // SAFETY: a NUL-terminated absolute path; the reserved argument is null.
        let h = unsafe {
            LoadLibraryExW(
                w.as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
        };
        if h.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(h)
    }
    pub unsafe fn symbol(h: *mut c_void, name: *const c_char) -> *mut c_void {
        GetProcAddress(h, name)
    }
    pub unsafe fn close(h: *mut c_void) {
        FreeLibrary(h);
    }
}

impl Library {
    pub fn open(file: &Path) -> Result<Library, String> {
        check_arch(file)?;
        sys::open(file)
            .map(|handle| Library { handle })
            .map_err(|e| format!("{}: {e}", file.display()))
    }
    /// As `open`, and the code stays in memory when the last handle goes. For libraries that bring a user interface along:
    /// what those (cairo, GLib, OpenGL) leave behind for the end of a thread is code of theirs, and calling it after the
    /// library was unloaded crashed with a third of the real LV2 windows tried.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn open_for_good(file: &Path) -> Result<Library, String> {
        let l = Library::open(file)?;
        // the same library once more, with the flag that keeps it; its own handle is not needed
        sys::keep(file);
        Ok(l)
    }
    /// The address of an exported function, or null.
    pub fn symbol(&self, name: &str) -> *mut c_void {
        match CString::new(name) {
            // SAFETY: our handle is open; the name is NUL-terminated.
            Ok(n) => unsafe { sys::symbol(self.handle, n.as_ptr()) },
            Err(_) => std::ptr::null_mut(),
        }
    }
    /// The system's handle (`ModuleEntry` of a VST3 module on Linux is given it).
    pub fn handle(&self) -> *mut c_void {
        self.handle
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        unsafe { sys::close(self.handle) }
    }
}
