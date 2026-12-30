//! The objects the host gives to plug-ins. CP09b step 1: `IHostApplication` (name; `createInstance` makes `IMessage` objects,
//! see `host_messages.rs`).
//! Unsafe: C-ABI callbacks called by the plug-in.
#![allow(unsafe_code)]

use super::abi::*;
use super::com::ComPtr;
use super::params::ParamShared;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub const HOST_NAME: &str = "YamAar Studio";

#[repr(C)]
struct HostApp {
    /// Read by the plug-in through the C ABI, never by Rust.
    vtbl: *const HostApplicationVtbl,
    refs: AtomicU32,
}

static HOST_VTBL: HostApplicationVtbl = HostApplicationVtbl {
    base: FUnknownVtbl {
        query_interface: host_query,
        add_ref: host_add_ref,
        release: host_release,
    },
    get_name: host_get_name,
    create_instance: host_create_instance,
};

unsafe extern "C" fn host_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a 16-byte id.
    let id = unsafe { std::slice::from_raw_parts(iid, 16) };
    if id == FUNKNOWN_IID || id == HOST_APPLICATION_IID {
        unsafe {
            host_add_ref(this);
            *obj = this;
        }
        RESULT_OK
    } else {
        unsafe { *obj = std::ptr::null_mut() };
        NO_INTERFACE
    }
}

unsafe extern "C" fn host_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a HostApp made by `new_host_application`.
    unsafe {
        (*this.cast::<HostApp>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}

unsafe extern "C" fn host_release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box it was made from.
    unsafe {
        let n = (*this.cast::<HostApp>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<HostApp>()));
        }
        n
    }
}

unsafe extern "C" fn host_get_name(_this: *mut c_void, name: *mut u16) -> TResult {
    if name.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a String128.
    put16(unsafe { &mut *name.cast::<String128>() }, HOST_NAME);
    RESULT_OK
}

unsafe extern "C" fn host_create_instance(
    _this: *mut c_void,
    cid: *const u8,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // HI-7: a plug-in creates its `IMessage`s here (see `host_messages`); nothing else is offered
    let made = super::host_messages::create(cid, iid);
    // SAFETY: a valid out pointer.
    unsafe { *obj = made.unwrap_or(std::ptr::null_mut()) };
    if made.is_some() {
        RESULT_OK
    } else {
        NOT_IMPLEMENTED
    }
}

/// A new host object with one reference, owned by the returned pointer.
pub fn new_host_application() -> ComPtr<HostApplicationVtbl> {
    let b = Box::new(HostApp {
        vtbl: &HOST_VTBL,
        refs: AtomicU32::new(1),
    });
    // SAFETY: a live object with a table of the right type and one reference, handed over.
    unsafe { ComPtr::from_raw(Box::into_raw(b).cast()) }.expect("Box pointer is never null")
}

/// `IComponentHandler`: what the edit controller tells the host. `performEdit` feeds the processor (the plug-in's editor
/// moved a parameter) and the host's own notification lane; `restartComponent` flags are kept for the control side.
#[repr(C)]
struct Handler {
    /// Read by the plug-in through the C ABI, never by Rust.
    vtbl: *const ComponentHandlerVtbl,
    refs: AtomicU32,
    shared: Arc<ParamShared>,
}

static HANDLER_VTBL: ComponentHandlerVtbl = ComponentHandlerVtbl {
    base: FUnknownVtbl {
        query_interface: handler_query,
        add_ref: handler_add_ref,
        release: handler_release,
    },
    begin_edit: handler_begin_end,
    perform_edit: handler_perform_edit,
    end_edit: handler_begin_end,
    restart_component: handler_restart,
};

unsafe extern "C" fn handler_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a 16-byte id.
    let id = unsafe { std::slice::from_raw_parts(iid, 16) };
    if id == FUNKNOWN_IID || id == COMPONENT_HANDLER_IID {
        unsafe {
            handler_add_ref(this);
            *obj = this;
        }
        RESULT_OK
    } else {
        unsafe { *obj = std::ptr::null_mut() };
        NO_INTERFACE
    }
}
unsafe extern "C" fn handler_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a Handler made by `new_component_handler`.
    unsafe {
        (*this.cast::<Handler>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}
unsafe extern "C" fn handler_release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box.
    unsafe {
        let n = (*this.cast::<Handler>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<Handler>()));
        }
        n
    }
}
unsafe extern "C" fn handler_begin_end(_this: *mut c_void, _id: u32) -> TResult {
    RESULT_OK
}
unsafe extern "C" fn handler_perform_edit(this: *mut c_void, id: u32, value: f64) -> TResult {
    if value.is_nan() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: `this` is a Handler.
    let shared = unsafe { &(*this.cast::<Handler>()).shared };
    match shared.position_of(id) {
        Some(p) => {
            let v = value.clamp(0.0, 1.0);
            shared.post_to_plugin(p, v);
            shared.post_from_plugin(p, v);
            RESULT_OK
        }
        None => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn handler_restart(this: *mut c_void, flags: i32) -> TResult {
    // SAFETY: `this` is a Handler.
    unsafe { (*this.cast::<Handler>()).shared.add_restart(flags) };
    RESULT_OK
}

/// A new handler with one reference, owned by the returned pointer.
pub fn new_component_handler(shared: Arc<ParamShared>) -> ComPtr<ComponentHandlerVtbl> {
    let b = Box::new(Handler {
        vtbl: &HANDLER_VTBL,
        refs: AtomicU32::new(1),
        shared,
    });
    // SAFETY: a live object with a table of the right type and one reference, handed over.
    unsafe { ComPtr::from_raw(Box::into_raw(b).cast()) }.expect("Box pointer is never null")
}
