//! The LV2 C interface: only what this host uses, written from the published headers (lv2 1.18).
//! Unsafe: declarations and raw pointer types only.
use std::ffi::{c_char, c_int, c_void};

pub type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Feature {
    pub uri: *const c_char,
    pub data: *const c_void,
}
pub type Features = *const *const Feature;

#[repr(C)]
pub struct Descriptor {
    pub uri: *const c_char,
    pub instantiate: Option<
        unsafe extern "C" fn(
            d: *const Descriptor,
            rate: f64,
            bundle: *const c_char,
            features: Features,
        ) -> Handle,
    >,
    pub connect_port: Option<unsafe extern "C" fn(h: Handle, port: u32, data: *mut c_void)>,
    pub activate: Option<unsafe extern "C" fn(h: Handle)>,
    pub run: Option<unsafe extern "C" fn(h: Handle, frames: u32)>,
    pub deactivate: Option<unsafe extern "C" fn(h: Handle)>,
    pub cleanup: Option<unsafe extern "C" fn(h: Handle)>,
    pub extension_data: Option<unsafe extern "C" fn(uri: *const c_char) -> *const c_void>,
}
pub type DescriptorFn = unsafe extern "C" fn(index: u32) -> *const Descriptor;

#[repr(C)]
pub struct LibDescriptor {
    pub handle: *mut c_void,
    pub size: u32,
    pub cleanup: Option<unsafe extern "C" fn(h: *mut c_void)>,
    pub get_plugin: Option<unsafe extern "C" fn(h: *mut c_void, index: u32) -> *const Descriptor>,
}
pub type LibDescriptorFn =
    unsafe extern "C" fn(bundle: *const c_char, features: Features) -> *const LibDescriptor;

#[repr(C)]
pub struct UridMap {
    pub handle: *mut c_void,
    pub map: unsafe extern "C" fn(h: *mut c_void, uri: *const c_char) -> u32,
}
#[repr(C)]
pub struct UridUnmap {
    pub handle: *mut c_void,
    pub unmap: unsafe extern "C" fn(h: *mut c_void, urid: u32) -> *const c_char,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptionItem {
    /// 0 = the instance.
    pub context: u32,
    pub subject: u32,
    pub key: u32,
    pub size: u32,
    pub ty: u32,
    pub value: *const c_void,
}
#[repr(C)]
pub struct Schedule {
    pub handle: *mut c_void,
    pub schedule_work: unsafe extern "C" fn(h: *mut c_void, size: u32, data: *const c_void) -> u32,
}
pub type Respond = unsafe extern "C" fn(h: *mut c_void, size: u32, data: *const c_void) -> u32;
#[repr(C)]
pub struct WorkerInterface {
    pub work: Option<
        unsafe extern "C" fn(
            i: Handle,
            respond: Respond,
            h: *mut c_void,
            size: u32,
            data: *const c_void,
        ) -> u32,
    >,
    pub work_response:
        Option<unsafe extern "C" fn(i: Handle, size: u32, body: *const c_void) -> u32>,
    pub end_run: Option<unsafe extern "C" fn(i: Handle) -> u32>,
}
/// `printf` is declared by LV2 with "...": the arguments that follow are not looked at (see `host.rs`).
#[repr(C)]
pub struct Log {
    pub handle: *mut c_void,
    pub printf: unsafe extern "C" fn(h: *mut c_void, ty: u32, fmt: *const c_char) -> c_int,
    pub vprintf:
        unsafe extern "C" fn(h: *mut c_void, ty: u32, fmt: *const c_char, ap: *mut c_void) -> c_int,
}
pub type Store = unsafe extern "C" fn(
    h: *mut c_void,
    key: u32,
    value: *const c_void,
    size: usize,
    ty: u32,
    flags: u32,
) -> u32;
pub type Retrieve = unsafe extern "C" fn(
    h: *mut c_void,
    key: u32,
    size: *mut usize,
    ty: *mut u32,
    flags: *mut u32,
) -> *const c_void;
#[repr(C)]
pub struct StateInterface {
    pub save: Option<
        unsafe extern "C" fn(i: Handle, f: Store, h: *mut c_void, flags: u32, fe: Features) -> u32,
    >,
    pub restore: Option<
        unsafe extern "C" fn(
            i: Handle,
            f: Retrieve,
            h: *mut c_void,
            flags: u32,
            fe: Features,
        ) -> u32,
    >,
}
pub const STATE_POD: u32 = 1;
pub const STATE_PORTABLE: u32 = 2;
#[repr(C)]
pub struct MapPath {
    pub handle: *mut c_void,
    pub abstract_path: unsafe extern "C" fn(h: *mut c_void, p: *const c_char) -> *mut c_char,
    pub absolute_path: unsafe extern "C" fn(h: *mut c_void, p: *const c_char) -> *mut c_char,
}
#[repr(C)]
pub struct FreePath {
    pub handle: *mut c_void,
    pub free_path: unsafe extern "C" fn(h: *mut c_void, p: *mut c_char),
}

// ---- windows ----
pub type UiWrite =
    unsafe extern "C" fn(c: *mut c_void, port: u32, size: u32, protocol: u32, data: *const c_void);
#[repr(C)]
pub struct UiDescriptor {
    pub uri: *const c_char,
    pub instantiate: Option<
        unsafe extern "C" fn(
            d: *const UiDescriptor,
            plugin: *const c_char,
            bundle: *const c_char,
            write: UiWrite,
            controller: *mut c_void,
            widget: *mut *mut c_void,
            features: Features,
        ) -> *mut c_void,
    >,
    pub cleanup: Option<unsafe extern "C" fn(ui: *mut c_void)>,
    pub port_event: Option<
        unsafe extern "C" fn(
            ui: *mut c_void,
            port: u32,
            size: u32,
            format: u32,
            data: *const c_void,
        ),
    >,
    pub extension_data: Option<unsafe extern "C" fn(uri: *const c_char) -> *const c_void>,
}
pub type UiDescriptorFn = unsafe extern "C" fn(index: u32) -> *const UiDescriptor;
#[repr(C)]
pub struct UiResize {
    pub handle: *mut c_void,
    pub ui_resize: unsafe extern "C" fn(h: *mut c_void, w: c_int, hh: c_int) -> c_int,
}
#[repr(C)]
pub struct UiPortMap {
    pub handle: *mut c_void,
    pub port_index: unsafe extern "C" fn(h: *mut c_void, symbol: *const c_char) -> u32,
}
#[repr(C)]
pub struct UiIdle {
    pub idle: Option<unsafe extern "C" fn(ui: *mut c_void) -> c_int>,
}
#[repr(C)]
pub struct DataAccess {
    pub data_access: Option<unsafe extern "C" fn(uri: *const c_char) -> *const c_void>,
}
