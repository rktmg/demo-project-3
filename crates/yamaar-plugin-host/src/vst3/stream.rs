//! `IBStream` backed by memory: what the host hands a plug-in to save its state into or load it from. Unsafe: C-ABI callbacks.
#![allow(unsafe_code)]

use super::abi::*;
use super::com::ComPtr;
use crate::state::MAX_STATE_BYTES;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
struct MemoryStream {
    /// Read by the plug-in through the C ABI, never by Rust.
    vtbl: *const BStreamVtbl,
    refs: AtomicU32,
    data: Vec<u8>,
    pos: usize,
}

static VTBL: BStreamVtbl = BStreamVtbl {
    base: FUnknownVtbl {
        query_interface: query,
        add_ref,
        release,
    },
    read,
    write,
    seek,
    tell,
};

/// A stream holding `data`, positioned at its start, with one reference (owned by the returned pointer).
pub fn new_stream(data: Vec<u8>) -> ComPtr<BStreamVtbl> {
    let b = Box::new(MemoryStream {
        vtbl: &VTBL,
        refs: AtomicU32::new(1),
        data,
        pos: 0,
    });
    // SAFETY: a live object with a table of the right type and one reference, handed over.
    unsafe { ComPtr::from_raw(Box::into_raw(b).cast()) }.expect("Box pointer is never null")
}

/// What is in a stream made by `new_stream` (after a plug-in wrote to it).
pub fn stream_bytes(s: &ComPtr<BStreamVtbl>) -> Vec<u8> {
    // SAFETY: the only way to get a `ComPtr<BStreamVtbl>` is `new_stream`, so this is a `MemoryStream`; no other thread
    // uses it while the caller holds the pointer (the plug-in's call has returned).
    unsafe { (*s.as_ptr().cast::<MemoryStream>()).data.clone() }
}

unsafe extern "C" fn query(this: *mut c_void, iid: *const u8, obj: *mut *mut c_void) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a 16-byte id.
    let id = unsafe { std::slice::from_raw_parts(iid, 16) };
    if id == FUNKNOWN_IID || id == BSTREAM_IID {
        unsafe {
            add_ref(this);
            *obj = this;
        }
        RESULT_OK
    } else {
        unsafe { *obj = std::ptr::null_mut() };
        NO_INTERFACE
    }
}
unsafe extern "C" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a MemoryStream made by `new_stream`.
    unsafe {
        (*this.cast::<MemoryStream>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}
unsafe extern "C" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box.
    unsafe {
        let n = (*this.cast::<MemoryStream>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<MemoryStream>()));
        }
        n
    }
}
unsafe extern "C" fn read(
    this: *mut c_void,
    buffer: *mut c_void,
    bytes: i32,
    read: *mut i32,
) -> TResult {
    if buffer.is_null() || bytes < 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: `this` is a MemoryStream; the plug-in promises `bytes` writable bytes at `buffer`.
    unsafe {
        let s = &mut *this.cast::<MemoryStream>();
        let n = (bytes as usize).min(s.data.len().saturating_sub(s.pos));
        std::ptr::copy_nonoverlapping(
            s.data.as_ptr().add(s.pos.min(s.data.len())),
            buffer.cast::<u8>(),
            n,
        );
        s.pos += n;
        if !read.is_null() {
            *read = n as i32;
        }
    }
    RESULT_OK
}
unsafe extern "C" fn write(
    this: *mut c_void,
    buffer: *mut c_void,
    bytes: i32,
    written: *mut i32,
) -> TResult {
    if buffer.is_null() || bytes < 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: `this` is a MemoryStream; the plug-in promises `bytes` readable bytes at `buffer`.
    unsafe {
        let s = &mut *this.cast::<MemoryStream>();
        let end = match s.pos.checked_add(bytes as usize) {
            Some(e) if e <= MAX_STATE_BYTES => e,
            _ => return OUT_OF_MEMORY,
        };
        if s.data.len() < end {
            s.data.resize(end, 0);
        }
        std::ptr::copy_nonoverlapping(
            buffer.cast::<u8>(),
            s.data.as_mut_ptr().add(s.pos),
            bytes as usize,
        );
        s.pos = end;
        if !written.is_null() {
            *written = bytes;
        }
    }
    RESULT_OK
}
unsafe extern "C" fn seek(this: *mut c_void, pos: i64, mode: i32, result: *mut i64) -> TResult {
    // SAFETY: `this` is a MemoryStream.
    let s = unsafe { &mut *this.cast::<MemoryStream>() };
    let base = match mode {
        SEEK_SET => 0i64,
        SEEK_CUR => s.pos as i64,
        SEEK_END => s.data.len() as i64,
        _ => return INVALID_ARGUMENT,
    };
    match base.checked_add(pos) {
        Some(p) if p >= 0 && p as u64 <= MAX_STATE_BYTES as u64 => {
            s.pos = p as usize;
            if !result.is_null() {
                // SAFETY: the plug-in gave a writable i64.
                unsafe { *result = p };
            }
            RESULT_OK
        }
        _ => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn tell(this: *mut c_void, pos: *mut i64) -> TResult {
    if pos.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: `this` is a MemoryStream; `pos` is writable.
    unsafe { *pos = (*this.cast::<MemoryStream>()).pos as i64 };
    RESULT_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_seek_tell_through_the_table() {
        let s = new_stream(Vec::new());
        let t = s.vtbl();
        let (mut n, mut p) = (0i32, 0i64);
        let mut data = *b"hello world";
        unsafe {
            assert_eq!(
                (t.write)(s.as_ptr(), data.as_mut_ptr().cast(), 11, &mut n),
                RESULT_OK
            );
            assert_eq!(n, 11);
            assert_eq!((t.tell)(s.as_ptr(), &mut p), RESULT_OK);
            assert_eq!(p, 11);
            assert_eq!((t.seek)(s.as_ptr(), 6, SEEK_SET, &mut p), RESULT_OK);
            let mut buf = [0u8; 20];
            assert_eq!(
                (t.read)(s.as_ptr(), buf.as_mut_ptr().cast(), 20, &mut n),
                RESULT_OK
            );
            assert_eq!((n, &buf[..5]), (5, &b"world"[..]));
            assert_eq!(
                (t.read)(s.as_ptr(), buf.as_mut_ptr().cast(), 1, &mut n),
                RESULT_OK
            );
            assert_eq!(n, 0, "at the end");
            assert_eq!((t.seek)(s.as_ptr(), -5, SEEK_END, &mut p), RESULT_OK);
            assert_eq!(p, 6);
            assert_eq!(
                (t.seek)(s.as_ptr(), -100, SEEK_CUR, &mut p),
                INVALID_ARGUMENT
            );
            assert_eq!((t.seek)(s.as_ptr(), 0, 9, &mut p), INVALID_ARGUMENT);
            assert_eq!(
                (t.seek)(s.as_ptr(), i64::MAX, SEEK_SET, &mut p),
                INVALID_ARGUMENT
            );
        }
        assert_eq!(stream_bytes(&s), b"hello world");
    }

    #[test]
    fn writing_past_the_end_pads_with_zeros_and_the_size_cap_holds() {
        let s = new_stream(vec![1]);
        let t = s.vtbl();
        let (mut n, mut p) = (0i32, 0i64);
        let mut x = [7u8];
        unsafe {
            (t.seek)(s.as_ptr(), 3, SEEK_SET, &mut p);
            assert_eq!(
                (t.write)(s.as_ptr(), x.as_mut_ptr().cast(), 1, &mut n),
                RESULT_OK
            );
            assert_eq!(
                (t.seek)(s.as_ptr(), MAX_STATE_BYTES as i64, SEEK_SET, &mut p),
                RESULT_OK
            );
            assert_eq!(
                (t.write)(s.as_ptr(), x.as_mut_ptr().cast(), 1, &mut n),
                OUT_OF_MEMORY
            );
            assert_eq!(
                (t.write)(std::ptr::null_mut(), std::ptr::null_mut(), 1, &mut n),
                INVALID_ARGUMENT
            );
        }
        assert_eq!(stream_bytes(&s), [1, 0, 0, 7]);
    }

    #[test]
    fn unknown_interface_is_refused_and_references_count() {
        let s = new_stream(Vec::new());
        let mut out: *mut c_void = std::ptr::null_mut();
        unsafe {
            assert_eq!(
                (s.vtbl().base.query_interface)(s.as_ptr(), [9u8; 16].as_ptr(), &mut out),
                NO_INTERFACE
            );
            assert!(out.is_null());
            assert_eq!(
                (s.vtbl().base.query_interface)(s.as_ptr(), BSTREAM_IID.as_ptr(), &mut out),
                RESULT_OK
            );
            assert_eq!((s.vtbl().base.release)(out), 1);
        }
    }
}
