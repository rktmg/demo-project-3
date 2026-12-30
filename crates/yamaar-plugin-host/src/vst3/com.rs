//! An owning interface pointer (one COM reference): released when dropped, cloned with `addRef`.
//! Unsafe: calls through the plug-in's tables; every pointer comes from a plug-in that promised a valid object.
#![allow(unsafe_code)]

use super::abi::{Com, FUnknownVtbl, Tuid, RESULT_OK};
use std::ffi::c_void;
use std::ptr::NonNull;

/// One counted reference to an object whose table type is `V` (the table starts with the `FUnknown` members).
pub struct ComPtr<V> {
    ptr: NonNull<Com<V>>,
}

// SAFETY: a plug-in object is used by one thread at a time (the owner moves the pointer whole); calls that the interface
// allows from several threads are the owner's business and documented where they are made.
unsafe impl<V> Send for ComPtr<V> {}

impl<V> ComPtr<V> {
    /// Takes over one reference. `None` for a null pointer.
    ///
    /// # Safety
    /// `p` must be null or point to a live COM object whose table is a `V` and that the caller owns one reference to.
    pub unsafe fn from_raw(p: *mut c_void) -> Option<ComPtr<V>> {
        NonNull::new(p.cast::<Com<V>>()).map(|ptr| ComPtr { ptr })
    }

    /// The interface pointer to hand to calls (still owned by `self`).
    pub fn as_ptr(&self) -> *mut c_void {
        self.ptr.as_ptr().cast()
    }

    /// The table. Valid while `self` lives (the `from_raw` contract).
    pub fn vtbl(&self) -> &V {
        // SAFETY: from_raw guarantees a live object with a table of type V.
        unsafe { &*(*self.ptr.as_ptr()).vtbl }
    }

    fn unknown(&self) -> &FUnknownVtbl {
        // SAFETY: every interface table begins with the FUnknown members.
        unsafe { &*(*self.ptr.as_ptr()).vtbl.cast::<FUnknownVtbl>() }
    }

    /// `queryInterface`: another interface of the same object (an owned reference), or `None`.
    pub fn query<W>(&self, iid: &Tuid) -> Option<ComPtr<W>> {
        let mut out: *mut c_void = std::ptr::null_mut();
        // SAFETY: live object; `iid` is 16 bytes; `out` is a valid out pointer.
        let r = unsafe { (self.unknown().query_interface)(self.as_ptr(), iid.as_ptr(), &mut out) };
        if r != RESULT_OK {
            return None;
        }
        // SAFETY: on kResultOk the plug-in returned an owned reference to an interface with the requested id, whose table is
        // a `W` by the caller's choice of `iid`.
        unsafe { ComPtr::from_raw(out) }
    }
}

impl<V> Clone for ComPtr<V> {
    fn clone(&self) -> Self {
        // SAFETY: live object.
        unsafe { (self.unknown().add_ref)(self.as_ptr()) };
        ComPtr { ptr: self.ptr }
    }
}

impl<V> Drop for ComPtr<V> {
    fn drop(&mut self) {
        // SAFETY: we own one reference, given back exactly once here.
        unsafe { (self.unknown().release)(self.as_ptr()) };
    }
}
