//! The Audio Unit (version 2) interface of the AudioToolbox framework, declared from Apple's published C headers. The names
//! and values are the interface's own. Compiled for macOS; elsewhere only for the unit tests, which link `fake.rs` instead.
//! Unsafe: declarations of foreign functions.
#![allow(unsafe_code)]
use crate::cf::CfRef;
use std::ffi::c_void;

pub type Unit = *mut c_void;
pub type Status = i32;

pub const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
pub const EFFECT: u32 = code(b"aufx");
pub const MUSIC_EFFECT: u32 = code(b"aumf");
pub const INSTRUMENT: u32 = code(b"aumu");

pub const GLOBAL: u32 = 0;
pub const INPUT: u32 = 1;
pub const OUTPUT: u32 = 2;

pub const P_CLASS_INFO: u32 = 0;
pub const P_PARAMETER_LIST: u32 = 3;
pub const P_PARAMETER_INFO: u32 = 4;
pub const P_STREAM_FORMAT: u32 = 8;
pub const P_ELEMENT_COUNT: u32 = 11;
pub const P_LATENCY: u32 = 12;
pub const P_CHANNELS: u32 = 13;
pub const P_MAX_FRAMES: u32 = 14;
pub const P_TAIL: u32 = 20;
pub const P_RENDER_CALLBACK: u32 = 23;
pub const P_HOST_CALLBACKS: u32 = 27;
#[cfg(target_os = "macos")]
pub const P_COCOA_UI: u32 = 31;
pub const P_VALUE_TEXT: u32 = 33;
pub const P_OFFLINE: u32 = 37;
pub const P_MIDI_OUT: u32 = 48;

pub const F_LOGARITHMIC: u32 = 1 << 22;
pub const F_NOT_REAL_TIME: u32 = 1 << 24;
pub const F_HAS_CF_NAME: u32 = 1 << 27;
pub const F_NAME_IS_OURS: u32 = 1 << 4;
pub const F_READABLE: u32 = 1 << 30;
pub const F_WRITABLE: u32 = 1 << 31;

pub const U_INDEXED: u32 = 1;
pub const U_BOOLEAN: u32 = 2;
pub const U_CUSTOM: u32 = 26;

/// Render flag: the buffers hold silence whatever is in them.
pub const SILENCE: u32 = 1 << 4;
pub const NO_CONNECTION: Status = -10876;
/// `kAUParameterListener_AnyParameter`.
pub const ANY_PARAMETER: u32 = u32::MAX;

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComponentDescription {
    pub ty: u32,
    pub subtype: u32,
    pub manufacturer: u32,
    pub flags: u32,
    pub mask: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StreamFormat {
    pub rate: f64,
    pub id: u32,
    pub flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels: u32,
    pub bits: u32,
    pub reserved: u32,
}
impl StreamFormat {
    /// 32-bit float, one buffer per channel.
    pub fn float(rate: f64, channels: u32) -> StreamFormat {
        StreamFormat {
            rate,
            id: code(b"lpcm"),
            flags: 1 | 8 | 32, // float, packed, not interleaved
            bytes_per_packet: 4,
            frames_per_packet: 1,
            bytes_per_frame: 4,
            channels,
            bits: 32,
            reserved: 0,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelInfo {
    pub input: i16,
    pub output: i16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParameterInfo {
    pub name: [u8; 52],
    pub unit_name: CfRef,
    pub clump: u32,
    pub cf_name: CfRef,
    pub unit: u32,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub flags: u32,
}
#[repr(C)]
pub struct ValueText {
    pub id: u32,
    pub value: *const f32,
    pub text: CfRef,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioBuffer {
    pub channels: u32,
    pub bytes: u32,
    pub data: *mut c_void,
}
/// An `AudioBufferList` with room for the two channels this host uses.
#[repr(C)]
pub struct BufferList {
    pub count: u32,
    pub buffers: [AudioBuffer; 2],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TimeStamp {
    pub sample: f64,
    pub host: u64,
    pub scalar: f64,
    pub word: u64,
    pub smpte: [u32; 6],
    pub flags: u32,
    pub reserved: u32,
}
pub type RenderProc = unsafe extern "C" fn(
    me: *mut c_void,
    flags: *mut u32,
    time: *const TimeStamp,
    bus: u32,
    frames: u32,
    data: *mut BufferList,
) -> Status;
#[repr(C)]
pub struct RenderCallback {
    pub proc_: Option<RenderProc>,
    pub me: *mut c_void,
}
#[repr(C)]
pub struct HostCallbacks {
    pub me: *mut c_void,
    pub beat: Option<unsafe extern "C" fn(*mut c_void, *mut f64, *mut f64) -> Status>,
    pub time:
        Option<unsafe extern "C" fn(*mut c_void, *mut u32, *mut f32, *mut u32, *mut f64) -> Status>,
    pub transport: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *mut u8,
            *mut u8,
            *mut f64,
            *mut u8,
            *mut f64,
            *mut f64,
        ) -> Status,
    >,
    pub transport2: *const c_void,
}
/// `AUMIDIOutputCallbackStruct`.
#[repr(C)]
pub struct MidiCallback {
    pub proc_: Option<
        unsafe extern "C" fn(
            me: *mut c_void,
            time: *const TimeStamp,
            output: u32,
            packets: *const c_void,
        ) -> Status,
    >,
    pub me: *mut c_void,
}
pub type PropertyProc =
    unsafe extern "C" fn(me: *mut c_void, unit: Unit, property: u32, scope: u32, element: u32);
/// `AudioUnitParameter`, for telling a plug-in's window that values changed.
#[repr(C)]
pub struct ParameterAddress {
    pub unit: Unit,
    pub id: u32,
    pub scope: u32,
    pub element: u32,
}

#[cfg_attr(target_os = "macos", link(name = "AudioToolbox", kind = "framework"))]
extern "C" {
    pub fn AudioComponentInstanceDispose(u: Unit) -> Status;
    pub fn AudioUnitInitialize(u: Unit) -> Status;
    pub fn AudioUnitUninitialize(u: Unit) -> Status;
    pub fn AudioUnitReset(u: Unit, scope: u32, element: u32) -> Status;
    pub fn AudioUnitGetPropertyInfo(
        u: Unit,
        id: u32,
        scope: u32,
        element: u32,
        size: *mut u32,
        writable: *mut u8,
    ) -> Status;
    pub fn AudioUnitGetProperty(
        u: Unit,
        id: u32,
        scope: u32,
        element: u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> Status;
    pub fn AudioUnitSetProperty(
        u: Unit,
        id: u32,
        scope: u32,
        element: u32,
        data: *const c_void,
        size: u32,
    ) -> Status;
    pub fn AudioUnitAddPropertyListener(
        u: Unit,
        id: u32,
        f: PropertyProc,
        me: *mut c_void,
    ) -> Status;
    pub fn AudioUnitRemovePropertyListenerWithUserData(
        u: Unit,
        id: u32,
        f: PropertyProc,
        me: *mut c_void,
    ) -> Status;
    pub fn AudioUnitGetParameter(u: Unit, id: u32, scope: u32, element: u32, v: *mut f32)
        -> Status;
    pub fn AudioUnitSetParameter(
        u: Unit,
        id: u32,
        scope: u32,
        element: u32,
        v: f32,
        offset: u32,
    ) -> Status;
    pub fn AudioUnitRender(
        u: Unit,
        flags: *mut u32,
        time: *const TimeStamp,
        bus: u32,
        frames: u32,
        data: *mut BufferList,
    ) -> Status;
    pub fn MusicDeviceMIDIEvent(u: Unit, status: u32, d1: u32, d2: u32, offset: u32) -> Status;
    pub fn AUParameterListenerNotify(
        listener: *mut c_void,
        object: *mut c_void,
        p: *const ParameterAddress,
    ) -> Status;
}
#[cfg(target_os = "macos")]
#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    pub fn AudioComponentRegister(
        d: *const ComponentDescription,
        name: CfRef,
        version: u32,
        factory: *mut c_void,
    ) -> *mut c_void;
    pub fn AudioComponentInstanceNew(c: *mut c_void, out: *mut Unit) -> Status;
}

const _: () = {
    // the sizes the headers give on 64-bit systems
    assert!(size_of::<StreamFormat>() == 40);
    assert!(size_of::<ParameterInfo>() == 104);
    assert!(size_of::<TimeStamp>() == 64);
    assert!(size_of::<BufferList>() == 40);
};
