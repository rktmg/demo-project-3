//! HI-7: `IMessage` and `IAttributeList` for plug-ins. A plug-in whose edit controller and component talk to each other
//! (`IConnectionPoint::notify`) creates its messages through `IHostApplication::createInstance(IMessage::iid, IMessage::iid)`;
//! the host connected the two objects directly already (`instance.rs`), so the host only has to supply these objects.
//!
//! Not offered: `createInstance` of a stand-alone `IAttributeList` (its interface id is not confirmed here), and
//! `queryInterface` for `IAttributeList` on the list (a plug-in gets the list from `IMessage::getAttributes`).
//! Third-party plug-ins have never been loaded on this machine; tests call these objects through the C tables.
//! Unsafe: C-ABI callbacks called by the plug-in.
#![allow(unsafe_code)]

use super::abi::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

enum Attr {
    Int(i64),
    Float(f64),
    /// UTF-16 units, terminator included.
    Str(Vec<u16>),
    Bin(Vec<u8>),
}

#[repr(C)]
struct HostAttrs {
    /// Read by the plug-in through the C ABI, never by Rust.
    vtbl: *const AttributeListVtbl,
    refs: AtomicU32,
    map: Mutex<HashMap<String, Attr>>,
}

#[repr(C)]
struct HostMessage {
    /// Read by the plug-in through the C ABI, never by Rust.
    vtbl: *const MessageVtbl,
    refs: AtomicU32,
    id: Mutex<CString>,
    attrs: *mut HostAttrs,
}

static ATTRS_VTBL: AttributeListVtbl = AttributeListVtbl {
    base: FUnknownVtbl {
        query_interface: attrs_query,
        add_ref: attrs_add_ref,
        release: attrs_release,
    },
    set_int: attrs_set_int,
    get_int: attrs_get_int,
    set_float: attrs_set_float,
    get_float: attrs_get_float,
    set_string: attrs_set_string,
    get_string: attrs_get_string,
    set_binary: attrs_set_binary,
    get_binary: attrs_get_binary,
};

static MESSAGE_VTBL: MessageVtbl = MessageVtbl {
    base: FUnknownVtbl {
        query_interface: msg_query,
        add_ref: msg_add_ref,
        release: msg_release,
    },
    get_message_id: msg_get_id,
    set_message_id: msg_set_id,
    get_attributes: msg_get_attributes,
};

fn key(id: *const c_char) -> Option<String> {
    if id.is_null() {
        return None;
    }
    // SAFETY: attribute ids are NUL-terminated C strings.
    Some(unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned())
}

fn same(iid: *const u8, want: &Tuid) -> bool {
    // SAFETY: the caller passes a 16-byte id.
    let id = unsafe { std::slice::from_raw_parts(iid, 16) };
    id == FUNKNOWN_IID || id == *want
}

// ---- IAttributeList ----

unsafe extern "C" fn attrs_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    // SAFETY: the caller passes a 16-byte id.
    let id = unsafe { std::slice::from_raw_parts(iid, 16) };
    if id == FUNKNOWN_IID {
        unsafe {
            attrs_add_ref(this);
            *obj = this;
        }
        RESULT_OK
    } else {
        unsafe { *obj = std::ptr::null_mut() };
        NO_INTERFACE
    }
}
unsafe extern "C" fn attrs_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a HostAttrs made by `new_message`.
    unsafe {
        (*this.cast::<HostAttrs>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}
unsafe extern "C" fn attrs_release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box.
    unsafe {
        let n = (*this.cast::<HostAttrs>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<HostAttrs>()));
        }
        n
    }
}

fn put(this: *mut c_void, id: *const c_char, v: Attr) -> TResult {
    let Some(k) = key(id) else {
        return INVALID_ARGUMENT;
    };
    // SAFETY: `this` is a HostAttrs.
    let a = unsafe { &*this.cast::<HostAttrs>() };
    a.map.lock().unwrap_or_else(|e| e.into_inner()).insert(k, v);
    RESULT_OK
}

unsafe extern "C" fn attrs_set_int(this: *mut c_void, id: *const c_char, v: i64) -> TResult {
    put(this, id, Attr::Int(v))
}
unsafe extern "C" fn attrs_set_float(this: *mut c_void, id: *const c_char, v: f64) -> TResult {
    put(this, id, Attr::Float(v))
}
unsafe extern "C" fn attrs_set_string(
    this: *mut c_void,
    id: *const c_char,
    s: *const u16,
) -> TResult {
    if s.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut v = Vec::new();
    // SAFETY: the plug-in passes a NUL-terminated UTF-16 string; reading is capped.
    unsafe {
        let mut i = 0;
        while i < (1 << 20) {
            let c = *s.add(i);
            v.push(c);
            if c == 0 {
                break;
            }
            i += 1;
        }
        if v.last() != Some(&0) {
            v.push(0);
        }
    }
    put(this, id, Attr::Str(v))
}
unsafe extern "C" fn attrs_set_binary(
    this: *mut c_void,
    id: *const c_char,
    data: *const c_void,
    size: u32,
) -> TResult {
    if data.is_null() && size > 0 {
        return INVALID_ARGUMENT;
    }
    let bytes = if size == 0 {
        Vec::new()
    } else {
        // SAFETY: `data` points to `size` readable bytes.
        unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) }.to_vec()
    };
    put(this, id, Attr::Bin(bytes))
}

fn with<T>(this: *mut c_void, id: *const c_char, f: impl FnOnce(&Attr) -> Option<T>) -> Option<T> {
    let k = key(id)?;
    // SAFETY: `this` is a HostAttrs.
    let a = unsafe { &*this.cast::<HostAttrs>() };
    let m = a.map.lock().unwrap_or_else(|e| e.into_inner());
    m.get(&k).and_then(f)
}

unsafe extern "C" fn attrs_get_int(this: *mut c_void, id: *const c_char, out: *mut i64) -> TResult {
    if out.is_null() {
        return INVALID_ARGUMENT;
    }
    match with(this, id, |a| match a {
        Attr::Int(v) => Some(*v),
        _ => None,
    }) {
        Some(v) => {
            // SAFETY: a valid out pointer.
            unsafe { *out = v };
            RESULT_OK
        }
        None => RESULT_FALSE,
    }
}
unsafe extern "C" fn attrs_get_float(
    this: *mut c_void,
    id: *const c_char,
    out: *mut f64,
) -> TResult {
    if out.is_null() {
        return INVALID_ARGUMENT;
    }
    match with(this, id, |a| match a {
        Attr::Float(v) => Some(*v),
        _ => None,
    }) {
        Some(v) => {
            // SAFETY: a valid out pointer.
            unsafe { *out = v };
            RESULT_OK
        }
        None => RESULT_FALSE,
    }
}
unsafe extern "C" fn attrs_get_string(
    this: *mut c_void,
    id: *const c_char,
    out: *mut u16,
    size_in_bytes: u32,
) -> TResult {
    if out.is_null() {
        return INVALID_ARGUMENT;
    }
    let cap = (size_in_bytes as usize) / 2;
    match with(this, id, |a| match a {
        Attr::Str(v) => Some(v.clone()),
        _ => None,
    }) {
        Some(v) => {
            let n = v.len().min(cap);
            // SAFETY: `out` has room for `size_in_bytes` bytes, and `n` units fit in them.
            unsafe {
                std::ptr::copy_nonoverlapping(v.as_ptr(), out, n);
                if n > 0 && n == cap && v.len() > cap {
                    *out.add(n - 1) = 0; // truncated: keep it terminated
                }
            }
            RESULT_OK
        }
        None => RESULT_FALSE,
    }
}
unsafe extern "C" fn attrs_get_binary(
    this: *mut c_void,
    id: *const c_char,
    data: *mut *const c_void,
    size: *mut u32,
) -> TResult {
    if data.is_null() || size.is_null() {
        return INVALID_ARGUMENT;
    }
    let Some(k) = key(id) else {
        return INVALID_ARGUMENT;
    };
    // SAFETY: `this` is a HostAttrs; the returned pointer stays valid until the attribute is replaced or the list freed,
    // which is what the interface promises ("valid as long as the list exists and the attribute is not changed").
    let a = unsafe { &*this.cast::<HostAttrs>() };
    let m = a.map.lock().unwrap_or_else(|e| e.into_inner());
    match m.get(&k) {
        Some(Attr::Bin(b)) => {
            unsafe {
                *data = b.as_ptr().cast();
                *size = b.len() as u32;
            }
            RESULT_OK
        }
        _ => RESULT_FALSE,
    }
}

// ---- IMessage ----

unsafe extern "C" fn msg_query(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> TResult {
    if iid.is_null() || obj.is_null() {
        return INVALID_ARGUMENT;
    }
    if same(iid, &MESSAGE_IID) {
        unsafe {
            msg_add_ref(this);
            *obj = this;
        }
        RESULT_OK
    } else {
        unsafe { *obj = std::ptr::null_mut() };
        NO_INTERFACE
    }
}
unsafe extern "C" fn msg_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a HostMessage made by `new_message`.
    unsafe {
        (*this.cast::<HostMessage>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}
unsafe extern "C" fn msg_release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last release frees the Box and drops the message's own reference to its attribute list.
    unsafe {
        let n = (*this.cast::<HostMessage>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if n == 0 {
            let m = Box::from_raw(this.cast::<HostMessage>());
            attrs_release(m.attrs.cast());
            drop(m);
        }
        n
    }
}
unsafe extern "C" fn msg_get_id(this: *mut c_void) -> *const c_char {
    // SAFETY: `this` is a HostMessage; the string's buffer stays put until the id is set again.
    let m = unsafe { &*this.cast::<HostMessage>() };
    m.id.lock().unwrap_or_else(|e| e.into_inner()).as_ptr()
}
unsafe extern "C" fn msg_set_id(this: *mut c_void, id: *const c_char) {
    // SAFETY: `this` is a HostMessage.
    let m = unsafe { &*this.cast::<HostMessage>() };
    let s = if id.is_null() {
        CString::default()
    } else {
        // SAFETY: a NUL-terminated string.
        unsafe { CStr::from_ptr(id) }.to_owned()
    };
    *m.id.lock().unwrap_or_else(|e| e.into_inner()) = s;
}
unsafe extern "C" fn msg_get_attributes(this: *mut c_void) -> *mut c_void {
    // SAFETY: `this` is a HostMessage; no reference is added (the interface says the message owns the list).
    unsafe { (*this.cast::<HostMessage>()).attrs.cast() }
}

/// A new message with one reference (owned by the caller) and its own empty attribute list.
pub(super) fn new_message() -> *mut c_void {
    let attrs = Box::into_raw(Box::new(HostAttrs {
        vtbl: &ATTRS_VTBL,
        refs: AtomicU32::new(1), // the message's reference
        map: Mutex::new(HashMap::new()),
    }));
    Box::into_raw(Box::new(HostMessage {
        vtbl: &MESSAGE_VTBL,
        refs: AtomicU32::new(1),
        id: Mutex::new(CString::default()),
        attrs,
    }))
    .cast()
}

/// What `IHostApplication::createInstance` makes: a message for `(IMessage::iid, IMessage::iid)`, nothing else.
pub(super) fn create(cid: *const u8, iid: *const u8) -> Option<*mut c_void> {
    if cid.is_null() || iid.is_null() {
        return None;
    }
    // SAFETY: both are 16-byte ids.
    let (c, i) = unsafe {
        (
            std::slice::from_raw_parts(cid, 16),
            std::slice::from_raw_parts(iid, 16),
        )
    };
    (c == MESSAGE_IID && i == MESSAGE_IID).then(new_message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg_vtbl(m: *mut c_void) -> &'static MessageVtbl {
        // SAFETY: `m` is a HostMessage whose first field is its table.
        unsafe { &**(m.cast::<*const MessageVtbl>()) }
    }
    fn attr_vtbl(a: *mut c_void) -> &'static AttributeListVtbl {
        // SAFETY: `a` is a HostAttrs whose first field is its table.
        unsafe { &**(a.cast::<*const AttributeListVtbl>()) }
    }

    #[test]
    fn create_only_for_imessage() {
        let other = tuid(1, 2, 3, 4);
        assert!(create(MESSAGE_IID.as_ptr(), other.as_ptr()).is_none());
        assert!(create(other.as_ptr(), MESSAGE_IID.as_ptr()).is_none());
        assert!(create(std::ptr::null(), MESSAGE_IID.as_ptr()).is_none());
        let m = create(MESSAGE_IID.as_ptr(), MESSAGE_IID.as_ptr()).expect("message");
        unsafe { (msg_vtbl(m).base.release)(m) };
    }

    #[test]
    fn id_and_attributes_round_trip() {
        let m = new_message();
        let v = msg_vtbl(m);
        unsafe {
            let empty = CStr::from_ptr((v.get_message_id)(m));
            assert_eq!(empty.to_bytes(), b"");
            (v.set_message_id)(m, c"state".as_ptr());
            assert_eq!(CStr::from_ptr((v.get_message_id)(m)).to_bytes(), b"state");
            let a = (v.get_attributes)(m);
            let t = attr_vtbl(a);
            assert_eq!((t.set_int)(a, c"n".as_ptr(), -7), RESULT_OK);
            assert_eq!((t.set_float)(a, c"f".as_ptr(), 2.5), RESULT_OK);
            let s: Vec<u16> = "नमस्ते".encode_utf16().chain([0]).collect();
            assert_eq!((t.set_string)(a, c"s".as_ptr(), s.as_ptr()), RESULT_OK);
            let blob = [1u8, 2, 3, 4, 5];
            assert_eq!(
                (t.set_binary)(a, c"b".as_ptr(), blob.as_ptr().cast(), 5),
                RESULT_OK
            );

            let mut i = 0i64;
            assert_eq!((t.get_int)(a, c"n".as_ptr(), &mut i), RESULT_OK);
            assert_eq!(i, -7);
            let mut f = 0f64;
            assert_eq!((t.get_float)(a, c"f".as_ptr(), &mut f), RESULT_OK);
            assert_eq!(f, 2.5);
            let mut buf = [0u16; 16];
            assert_eq!(
                (t.get_string)(a, c"s".as_ptr(), buf.as_mut_ptr(), 32),
                RESULT_OK
            );
            let n = buf.iter().position(|&c| c == 0).unwrap();
            assert_eq!(String::from_utf16(&buf[..n]).unwrap(), "नमस्ते");
            let (mut p, mut len) = (std::ptr::null(), 0u32);
            assert_eq!(
                (t.get_binary)(a, c"b".as_ptr(), &mut p, &mut len),
                RESULT_OK
            );
            assert_eq!(
                std::slice::from_raw_parts(p.cast::<u8>(), len as usize),
                &blob
            );

            // wrong kind and missing id are not found
            assert_eq!((t.get_float)(a, c"n".as_ptr(), &mut f), RESULT_FALSE);
            assert_eq!((t.get_int)(a, c"nope".as_ptr(), &mut i), RESULT_FALSE);
            // a short buffer truncates but stays terminated
            let mut small = [9u16; 3];
            assert_eq!(
                (t.get_string)(a, c"s".as_ptr(), small.as_mut_ptr(), 6),
                RESULT_OK
            );
            assert_eq!(small[2], 0);
            // replacing an attribute replaces the value
            (t.set_int)(a, c"n".as_ptr(), 3);
            (t.get_int)(a, c"n".as_ptr(), &mut i);
            assert_eq!(i, 3);
            assert_eq!((t.set_int)(a, std::ptr::null(), 1), INVALID_ARGUMENT);
            (v.base.release)(m);
        }
    }

    #[test]
    fn query_interface_and_refcount() {
        let m = new_message();
        let v = msg_vtbl(m);
        unsafe {
            let mut out = std::ptr::null_mut();
            assert_eq!(
                (v.base.query_interface)(m, MESSAGE_IID.as_ptr(), &mut out),
                RESULT_OK
            );
            assert_eq!(out, m);
            assert_eq!((v.base.release)(m), 1);
            let other = tuid(9, 9, 9, 9);
            assert_eq!(
                (v.base.query_interface)(m, other.as_ptr(), &mut out),
                NO_INTERFACE
            );
            assert!(out.is_null());
            assert_eq!((v.base.release)(m), 0);
        }
    }
}
