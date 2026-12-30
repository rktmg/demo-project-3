//! The few CoreFoundation calls the host uses, and an owner for their references. Compiled for macOS; the unit tests of the
//! Audio Unit host compile it on every system against a small stand-in (`au/fake.rs`).
//! Unsafe: foreign calls. Every reference in an [`Owned`] is released once.
#![allow(unsafe_code)]
use std::ffi::{c_char, c_void};

pub type CfRef = *const c_void;

#[cfg_attr(target_os = "macos", link(name = "CoreFoundation", kind = "framework"))]
extern "C" {
    pub fn CFRelease(r: CfRef);
    #[cfg(target_os = "macos")]
    pub fn CFStringCreateWithBytes(
        alloc: CfRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> CfRef;
    pub fn CFStringGetCString(s: CfRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    pub fn CFDataCreate(alloc: CfRef, bytes: *const u8, len: isize) -> CfRef;
    pub fn CFDataGetBytePtr(d: CfRef) -> *const u8;
    pub fn CFDataGetLength(d: CfRef) -> isize;
    pub fn CFPropertyListCreateData(
        alloc: CfRef,
        list: CfRef,
        format: isize,
        options: usize,
        error: *mut CfRef,
    ) -> CfRef;
    pub fn CFPropertyListCreateWithData(
        alloc: CfRef,
        data: CfRef,
        options: usize,
        format: *mut isize,
        error: *mut CfRef,
    ) -> CfRef;
}
#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub fn CFURLCreateFromFileSystemRepresentation(
        alloc: CfRef,
        path: *const u8,
        len: isize,
        directory: u8,
    ) -> CfRef;
    pub fn CFBundleCreate(alloc: CfRef, url: CfRef) -> CfRef;
    pub fn CFBundleLoadExecutableAndReturnError(b: CfRef, error: *mut CfRef) -> u8;
    pub fn CFBundleGetFunctionPointerForName(b: CfRef, name: CfRef) -> *mut c_void;
    pub fn CFBundleGetInfoDictionary(b: CfRef) -> CfRef;
    pub fn CFErrorCopyDescription(e: CfRef) -> CfRef;
    pub fn CFGetTypeID(r: CfRef) -> usize;
    pub fn CFStringGetTypeID() -> usize;
    pub fn CFArrayGetTypeID() -> usize;
    pub fn CFDictionaryGetTypeID() -> usize;
    pub fn CFNumberGetTypeID() -> usize;
    pub fn CFDictionaryGetValue(d: CfRef, key: CfRef) -> CfRef;
    pub fn CFArrayGetCount(a: CfRef) -> isize;
    pub fn CFArrayGetValueAtIndex(a: CfRef, i: isize) -> CfRef;
    pub fn CFNumberGetValue(n: CfRef, kind: isize, out: *mut c_void) -> u8;
    pub fn CFRunLoopRunInMode(mode: CfRef, seconds: f64, return_after_source: u8) -> i32;
    pub static kCFRunLoopDefaultMode: CfRef;
}
const UTF8: u32 = 0x0800_0100;
/// `kCFPropertyListBinaryFormat_v1_0`.
const BINARY: isize = 200;

/// A reference this program owns.
pub struct Owned(CfRef);
impl Owned {
    /// Takes over one reference; `None` for null.
    ///
    /// # Safety
    /// `r` is null or a live object the caller owns a reference to.
    pub unsafe fn new(r: CfRef) -> Option<Owned> {
        // not `then_some`: an `Owned` made of null would release it
        (!r.is_null()).then(|| Owned(r))
    }
    pub fn get(&self) -> CfRef {
        self.0
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: owned, released once.
        unsafe { CFRelease(self.0) }
    }
}

#[cfg(target_os = "macos")]
pub fn new_string(s: &str) -> Option<Owned> {
    // SAFETY: a valid buffer; the result is owned.
    unsafe {
        Owned::new(CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            UTF8,
            0,
        ))
    }
}

/// The text of a CFString (up to 4 KiB of UTF-8).
///
/// # Safety
/// `s` is null or a live CFString.
pub unsafe fn string(s: CfRef) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let mut buf = vec![0u8; 4096];
    if CFStringGetCString(s, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) == 0 {
        return None;
    }
    let n = buf.iter().position(|b| *b == 0)?;
    buf.truncate(n);
    String::from_utf8(buf).ok()
}

/// A property list as bytes (binary format).
///
/// # Safety
/// `list` is a live property list object.
pub unsafe fn plist_to_bytes(list: CfRef) -> Option<Vec<u8>> {
    let d = Owned::new(CFPropertyListCreateData(
        std::ptr::null(),
        list,
        BINARY,
        0,
        std::ptr::null_mut(),
    ))?;
    let (p, n) = (CFDataGetBytePtr(d.get()), CFDataGetLength(d.get()));
    if p.is_null() || n < 0 {
        return None;
    }
    Some(std::slice::from_raw_parts(p, n as usize).to_vec())
}

pub fn plist_from_bytes(b: &[u8]) -> Option<Owned> {
    // SAFETY: a valid buffer; both results are owned; damaged data gives null.
    unsafe {
        let d = Owned::new(CFDataCreate(std::ptr::null(), b.as_ptr(), b.len() as isize))?;
        Owned::new(CFPropertyListCreateWithData(
            std::ptr::null(),
            d.get(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ))
    }
}
