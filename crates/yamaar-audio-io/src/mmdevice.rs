//! Windows: the active audio endpoints and their properties, through the MMDevice API (Vista and later), called through its COM
//! tables: to discover and identify devices, and to get the one a stream is opened on (`wasapi.rs`).
//! Unsafe is confined to those calls. Every interface pointer is held by [`Com`], which releases it.
#![allow(unsafe_code)]

use crate::device::Direction;
use crate::win_devices::Endpoint;
use std::ffi::c_void;

pub(crate) type Hresult = i32;
pub(crate) type Ptr = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

#[repr(C)]
struct PropertyKey {
    fmt: Guid,
    pid: u32,
}

/// `PROPVARIANT`: a type, padding, and a union of two pointers' size.
#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    value: [usize; 2],
}
const VT_UI4: u16 = 19;
const VT_LPWSTR: u16 = 31;

const CLSID_ENUMERATOR: Guid = Guid(
    0xBCDE_0395,
    0xE52F,
    0x467C,
    [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
);
const IID_ENUMERATOR: Guid = Guid(
    0xA956_64D2,
    0x9614,
    0x4F35,
    [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
);
const DEVICE: Guid = Guid(
    0xA45C_254E,
    0xDF1C,
    0x4EFD,
    [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
);
const FRIENDLY_NAME: PropertyKey = PropertyKey {
    fmt: DEVICE,
    pid: 14,
};
const ENUMERATOR_NAME: PropertyKey = PropertyKey {
    fmt: DEVICE,
    pid: 24,
};
const ADAPTER_NAME: PropertyKey = PropertyKey {
    fmt: Guid(
        0x026E_516E,
        0xB814,
        0x414B,
        [0x83, 0xCD, 0x85, 0x6D, 0x6F, 0xEF, 0x48, 0x22],
    ),
    pid: 2,
};
const FORM_FACTOR: PropertyKey = PropertyKey {
    fmt: Guid(
        0x1DA5_D803,
        0xD492,
        0x4EDD,
        [0x8C, 0x23, 0xE0, 0xC0, 0xFF, 0xEE, 0x7F, 0x0E],
    ),
    pid: 0,
};
/// The hardware id of the adapter. Windows writes it for every endpoint but does not document the key, so it is only an extra
/// hint: without it the adapter's name decides.
const HARDWARE_ID: PropertyKey = PropertyKey {
    fmt: Guid(
        0xB3F8_FA53,
        0x0004,
        0x438E,
        [0x90, 0x03, 0x51, 0xA4, 0x6E, 0x13, 0x9B, 0xFC],
    ),
    pid: 2,
};

const COINIT_APARTMENTTHREADED: u32 = 2;
const CLSCTX_ALL: u32 = 23;
const DEVICE_STATE_ACTIVE: u32 = 1;

#[cfg_attr(target_os = "windows", link(name = "ole32"))]
extern "system" {
    fn CoInitializeEx(reserved: Ptr, flags: u32) -> Hresult;
    fn CoCreateInstance(
        class: *const Guid,
        outer: Ptr,
        context: u32,
        iid: *const Guid,
        out: *mut Ptr,
    ) -> Hresult;
    pub(crate) fn CoTaskMemFree(p: Ptr);
    fn CoUninitialize();
    fn PropVariantClear(v: *mut PropVariant) -> Hresult;
}

/// An owned interface pointer.
pub(crate) struct Com(pub Ptr);

impl Com {
    /// Function `slot` of the interface's table.
    ///
    /// # Safety
    /// `F` must be the type of that function.
    pub(crate) unsafe fn method<F: Copy>(&self, slot: usize) -> F {
        let table = *(self.0 as *const *const usize);
        std::mem::transmute_copy::<usize, F>(&*table.add(slot))
    }

    /// Calls something that gives an interface pointer.
    pub(crate) fn made(f: impl FnOnce(*mut Ptr) -> Hresult) -> Option<Com> {
        let mut p: Ptr = std::ptr::null_mut();
        let r = f(&mut p);
        // not `then_some`: it would make (and release) a pointer that was never given
        (r >= 0 && !p.is_null()).then(|| Com(p))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release of a pointer we own, once.
        unsafe { self.method::<unsafe extern "system" fn(Ptr) -> u32>(2)(self.0) };
    }
}

/// Copies a NUL-terminated UTF-16 string.
///
/// # Safety
/// `p` is NULL or points to such a string.
unsafe fn wide(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
}

fn device_id(d: &Com) -> Option<String> {
    let mut p: *mut u16 = std::ptr::null_mut();
    // SAFETY: IMMDevice::GetId; the string is ours to free.
    unsafe {
        let r =
            d.method::<unsafe extern "system" fn(Ptr, *mut *mut u16) -> Hresult>(5)(d.0, &mut p);
        let s = if r >= 0 { wide(p) } else { None };
        CoTaskMemFree(p as Ptr);
        s
    }
}

enum Value {
    Text(String),
    Number(u32),
}

fn property(store: &Com, key: &PropertyKey) -> Option<Value> {
    let mut v = PropVariant {
        vt: 0,
        reserved: [0; 3],
        value: [0; 2],
    };
    // SAFETY: IPropertyStore::GetValue fills `v`, which is read according to its type and then cleared.
    unsafe {
        let r = store.method::<unsafe extern "system" fn(
            Ptr,
            *const PropertyKey,
            *mut PropVariant,
        ) -> Hresult>(5)(store.0, key, &mut v);
        let out = match v.vt {
            _ if r < 0 => None,
            VT_LPWSTR => wide(v.value[0] as *const u16).map(Value::Text),
            VT_UI4 => Some(Value::Number(v.value[0] as u32)),
            _ => None,
        };
        PropVariantClear(&mut v);
        out
    }
}

fn text(store: &Com, key: &PropertyKey) -> Option<String> {
    match property(store, key) {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

/// COM for a thread that only uses finished interface pointers (a stream's thread); undone when dropped.
pub(crate) struct ComThread(bool);

impl ComThread {
    pub(crate) fn enter() -> ComThread {
        // SAFETY: COINIT_MULTITHREADED for the calling thread, balanced in Drop when it succeeded.
        ComThread(unsafe { CoInitializeEx(std::ptr::null_mut(), 0) } >= 0)
    }
}

impl Drop for ComThread {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn enumerator() -> Option<Com> {
    // SAFETY: COM is set up for this (control) thread and stays so; "already set up" and "set up differently" are both fine
    // for this API. The call has the documented signature.
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        Com::made(|p| {
            CoCreateInstance(
                &CLSID_ENUMERATOR,
                std::ptr::null_mut(),
                CLSCTX_ALL,
                &IID_ENUMERATOR,
                p,
            )
        })
    }
}

type Pick = unsafe extern "system" fn(Ptr, u32, u32, *mut Ptr) -> Hresult;

fn flow(d: Direction) -> u32 {
    match d {
        Direction::Output => 0,
        Direction::Input => 1,
    }
}

/// The endpoint with this id, or the default one (role eConsole), with its id.
pub(crate) fn endpoint(d: Direction, id: Option<&str>) -> Option<(Com, String)> {
    let en = enumerator()?;
    let dev = match id {
        // SAFETY: IMMDeviceEnumerator::GetDefaultAudioEndpoint.
        None => Com::made(|p| unsafe { en.method::<Pick>(4)(en.0, flow(d), 0, p) }),
        Some(id) => {
            let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
            type Get = unsafe extern "system" fn(Ptr, *const u16, *mut Ptr) -> Hresult;
            // SAFETY: IMMDeviceEnumerator::GetDevice with a NUL-terminated string.
            Com::made(|p| unsafe { en.method::<Get>(5)(en.0, w.as_ptr(), p) })
        }
    }?;
    let id = device_id(&dev)?;
    Some((dev, id))
}

/// The active endpoints in Windows' order; `None` when the service cannot be asked.
pub fn endpoints(d: Direction) -> Option<Vec<Endpoint>> {
    let flow = flow(d);
    let en = enumerator()?;
    // SAFETY: the calls below have the documented signatures and slots.
    unsafe {
        // the default for ordinary programs (role eConsole)
        let default = Com::made(|p| en.method::<Pick>(4)(en.0, flow, 0, p))
            .as_ref()
            .and_then(device_id);
        let all = Com::made(|p| en.method::<Pick>(3)(en.0, flow, DEVICE_STATE_ACTIVE, p))?;
        let mut n = 0u32;
        let r = all.method::<unsafe extern "system" fn(Ptr, *mut u32) -> Hresult>(3)(all.0, &mut n);
        if r < 0 {
            return None;
        }
        type Item = unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hresult;
        let mut v = Vec::new();
        for i in 0..n {
            let Some(dev) = Com::made(|p| all.method::<Item>(4)(all.0, i, p)) else {
                continue;
            };
            let Some(id) = device_id(&dev) else {
                continue;
            };
            let mut e = Endpoint {
                is_default: Some(&id) == default.as_ref(),
                id,
                ..Default::default()
            };
            // STGM_READ
            if let Some(s) = Com::made(|p| dev.method::<Item>(4)(dev.0, 0, p)) {
                e.friendly = text(&s, &FRIENDLY_NAME);
                e.adapter = text(&s, &ADAPTER_NAME);
                e.enumerator = text(&s, &ENUMERATOR_NAME);
                e.hardware = text(&s, &HARDWARE_ID);
                e.form = match property(&s, &FORM_FACTOR) {
                    Some(Value::Number(f)) => Some(f),
                    _ => None,
                };
            }
            v.push(e);
        }
        Some(v)
    }
}
