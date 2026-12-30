//! A bundle whose code is loaded through CoreFoundation, which is how plug-in bundles are meant to be opened on macOS: it
//! picks the right half of a universal binary, and the plug-in can find its resources by the reference it is given.
//! Unsafe: CoreFoundation calls on references owned here.
#![allow(unsafe_code)]
use crate::cf::{self, CfRef, Owned};
use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub struct Bundle(Owned);

// SAFETY: a CFBundle may be used from any thread; looking up a function does not change it.
unsafe impl Send for Bundle {}
// SAFETY: as above.
unsafe impl Sync for Bundle {}

impl Bundle {
    /// The bundle without loading its code (for reading its `Info.plist`).
    pub fn open(path: &Path) -> Result<Bundle, String> {
        let b = path.as_os_str().as_bytes();
        // SAFETY: a valid buffer of the stated length; the results are owned (Create rule).
        unsafe {
            let url = Owned::new(cf::CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                b.as_ptr(),
                b.len() as isize,
                1,
            ))
            .ok_or("the path cannot be used")?;
            Owned::new(cf::CFBundleCreate(std::ptr::null(), url.get()))
                .map(Bundle)
                .ok_or_else(|| "it is not a bundle".to_string())
        }
    }
    /// Opens the bundle and loads its code. The code is never unloaded: Objective-C classes a plug-in registered stay known
    /// to the runtime.
    pub fn load(path: &Path) -> Result<Bundle, String> {
        let b = Bundle::open(path)?;
        let mut err: CfRef = std::ptr::null();
        // SAFETY: a live bundle; `err` is a valid out pointer and owned when set.
        unsafe {
            if cf::CFBundleLoadExecutableAndReturnError(b.0.get(), &mut err) != 0 {
                return Ok(b);
            }
            let text = Owned::new(err)
                .and_then(|e| Owned::new(cf::CFErrorCopyDescription(e.get())))
                .and_then(|d| cf::string(d.get()));
            Err(text.unwrap_or_else(|| "macOS could not load its code".into()))
        }
    }
    pub fn as_ptr(&self) -> CfRef {
        self.0.get()
    }
    /// The address of an exported function, or null.
    pub fn symbol(&self, name: &str) -> *mut c_void {
        let Some(n) = cf::new_string(name) else {
            return std::ptr::null_mut();
        };
        // SAFETY: live bundle and string.
        unsafe { cf::CFBundleGetFunctionPointerForName(self.0.get(), n.get()) }
    }
    /// The bundle's `Info.plist` as a dictionary; it belongs to the bundle.
    pub fn info(&self) -> CfRef {
        // SAFETY: live bundle.
        unsafe { cf::CFBundleGetInfoDictionary(self.0.get()) }
    }
}
