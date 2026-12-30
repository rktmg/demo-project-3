//! The VST3 interfaces as the C ABI sees them: ids, result codes, the structures of the plug-in factory and the table
//! layouts (vtables) of the interfaces the host calls. Written from the published interface layout; checked against it
//! (ids, member order, field sizes) but no code is taken from the SDK. Windows modules are "COM
//! compatible": the bytes of an id are in GUID order and failures have COM's numbers; everywhere else ids are big-endian
//! and the numbers are small.
//! Unsafe: only declarations and raw pointer types live here.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};

/// 16-byte interface / class id.
pub type Tuid = [u8; 16];
pub type TResult = i32;

pub const RESULT_OK: TResult = 0;
pub const RESULT_FALSE: TResult = 1;
#[cfg(not(windows))]
mod results {
    use super::TResult;
    pub const INVALID_ARGUMENT: TResult = 2;
    pub const NOT_IMPLEMENTED: TResult = 3;
    pub const INTERNAL_ERROR: TResult = 4;
    pub const NOT_INITIALIZED: TResult = 5;
    pub const OUT_OF_MEMORY: TResult = 6;
    pub const NO_INTERFACE: TResult = -1;
}
#[cfg(windows)]
mod results {
    use super::TResult;
    pub const INVALID_ARGUMENT: TResult = 0x8007_0057_u32 as i32;
    pub const NOT_IMPLEMENTED: TResult = 0x8000_4001_u32 as i32;
    pub const INTERNAL_ERROR: TResult = 0x8000_4005_u32 as i32;
    pub const NOT_INITIALIZED: TResult = 0x8000_FFFF_u32 as i32;
    pub const OUT_OF_MEMORY: TResult = 0x8007_000E_u32 as i32;
    pub const NO_INTERFACE: TResult = 0x8000_4002_u32 as i32;
}
pub use results::*;

/// The other byte order of an id: GUID order <-> big-endian. Its own inverse.
pub const fn guid_order(t: &Tuid) -> Tuid {
    [
        t[3], t[2], t[1], t[0], t[5], t[4], t[7], t[6], t[8], t[9], t[10], t[11], t[12], t[13],
        t[14], t[15],
    ]
}

/// The bytes of a class id as this program names it everywhere (projects, the scan list): big-endian, so that the same
/// plug-in has the same name on every system. Applied where ids enter and leave a module; its own inverse.
pub const fn canonical(raw: &Tuid) -> Tuid {
    if cfg!(windows) {
        guid_order(raw)
    } else {
        *raw
    }
}

/// `INLINE_UID (l1, l2, l3, l4)` as this system's modules store it: each word big-endian, in GUID order on Windows.
pub const fn tuid(l1: u32, l2: u32, l3: u32, l4: u32) -> Tuid {
    let (a, b, c, d) = (
        l1.to_be_bytes(),
        l2.to_be_bytes(),
        l3.to_be_bytes(),
        l4.to_be_bytes(),
    );
    canonical(&[
        a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3], d[0], d[1], d[2],
        d[3],
    ])
}

pub const FUNKNOWN_IID: Tuid = tuid(0x0000_0000, 0x0000_0000, 0xC000_0000, 0x0000_0046);
pub const PLUGIN_FACTORY_IID: Tuid = tuid(0x7A4D_811C, 0x5211_4A1F, 0xAED9_D2EE, 0x0B43_BF9F);
pub const PLUGIN_FACTORY2_IID: Tuid = tuid(0x0007_B650, 0xF24B_4C0B, 0xA464_EDB9, 0xF00B_2ABB);
pub const PLUGIN_FACTORY3_IID: Tuid = tuid(0x4555_A2AB, 0xC123_4E57, 0x9B12_2910, 0x3687_8931);

/// Class category of audio processing classes.
pub const AUDIO_MODULE_CLASS: &str = "Audio Module Class";

/// An interface pointer: a pointer to a table of functions.
#[repr(C)]
pub struct Com<V> {
    pub vtbl: *const V,
}

#[repr(C)]
pub struct FUnknownVtbl {
    pub query_interface:
        unsafe extern "C" fn(this: *mut c_void, iid: *const u8, obj: *mut *mut c_void) -> TResult,
    pub add_ref: unsafe extern "C" fn(this: *mut c_void) -> u32,
    pub release: unsafe extern "C" fn(this: *mut c_void) -> u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PFactoryInfo {
    pub vendor: [c_char; 64],
    pub url: [c_char; 256],
    pub email: [c_char; 128],
    pub flags: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PClassInfo {
    pub cid: Tuid,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [c_char; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PClassInfo2 {
    pub cid: Tuid,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [c_char; 64],
    pub class_flags: u32,
    pub sub_categories: [c_char; 128],
    pub vendor: [c_char; 64],
    pub version: [c_char; 64],
    pub sdk_version: [c_char; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PClassInfoW {
    pub cid: Tuid,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [u16; 64],
    pub class_flags: u32,
    pub sub_categories: [c_char; 128],
    pub vendor: [u16; 64],
    pub version: [u16; 64],
    pub sdk_version: [u16; 64],
}

/// `IPluginFactory`, then the members `IPluginFactory2` and `IPluginFactory3` add (a table of the newer one starts with
/// the older one's members).
#[repr(C)]
pub struct PluginFactoryVtbl {
    pub base: FUnknownVtbl,
    pub get_factory_info:
        unsafe extern "C" fn(this: *mut c_void, info: *mut PFactoryInfo) -> TResult,
    pub count_classes: unsafe extern "C" fn(this: *mut c_void) -> i32,
    pub get_class_info:
        unsafe extern "C" fn(this: *mut c_void, index: i32, info: *mut PClassInfo) -> TResult,
    pub create_instance: unsafe extern "C" fn(
        this: *mut c_void,
        cid: *const u8,
        iid: *const u8,
        obj: *mut *mut c_void,
    ) -> TResult,
}

#[repr(C)]
pub struct PluginFactory2Vtbl {
    pub base: PluginFactoryVtbl,
    pub get_class_info2:
        unsafe extern "C" fn(this: *mut c_void, index: i32, info: *mut PClassInfo2) -> TResult,
}

#[repr(C)]
pub struct PluginFactory3Vtbl {
    pub base: PluginFactory2Vtbl,
    pub get_class_info_unicode:
        unsafe extern "C" fn(this: *mut c_void, index: i32, info: *mut PClassInfoW) -> TResult,
    pub set_host_context: unsafe extern "C" fn(this: *mut c_void, context: *mut c_void) -> TResult,
}

pub type TBool = u8;
/// `String128`: 128 UTF-16 units.
pub type String128 = [u16; 128];

// Ids of the interfaces of a plug-in instance and of the host objects (word values from the published headers).
pub const PLUGIN_BASE_IID: Tuid = tuid(0x2288_8DDB, 0x156E_45AE, 0x8358_B348, 0x0819_0625);
pub const COMPONENT_IID: Tuid = tuid(0xE831_FF31, 0xF2D5_4301, 0x928E_BBEE, 0x2569_7802);
pub const AUDIO_PROCESSOR_IID: Tuid = tuid(0x4204_3F99, 0xB7DA_453C, 0xA569_E79D, 0x9AAE_C33D);
pub const EDIT_CONTROLLER_IID: Tuid = tuid(0xDCD7_BBE3, 0x7742_448D, 0xA874_AACC, 0x979C_759E);
pub const CONNECTION_POINT_IID: Tuid = tuid(0x70A4_156F, 0x6E6E_4026, 0x9891_48BF, 0xAA60_D8D1);
pub const HOST_APPLICATION_IID: Tuid = tuid(0x58E5_95CC, 0xDB2D_4969, 0x8B6A_AF8C, 0x36A6_64E5);

pub const MEDIA_AUDIO: i32 = 0;
pub const MEDIA_EVENT: i32 = 1;
pub const DIR_INPUT: i32 = 0;
pub const DIR_OUTPUT: i32 = 1;

/// `SpeakerArrangement` is a bit set of speakers; stereo is left | right (0x03, as the interface documents it). A mono
/// plug-in's value is never hard-coded here: the host takes the arrangement the plug-in reports and counts its bits.
pub const SPEAKERS_STEREO: u64 = 0x03;
pub const BUS_TYPE_MAIN: i32 = 0;
pub const BUS_DEFAULT_ACTIVE: u32 = 1;
pub const SAMPLE_32: i32 = 0;
pub const MODE_REALTIME: i32 = 0;
pub const MODE_OFFLINE: i32 = 2;

/// `BusInfo` (276 bytes on Linux).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BusInfo {
    pub media_type: i32,
    pub direction: i32,
    pub channel_count: i32,
    pub name: String128,
    pub bus_type: i32,
    pub flags: u32,
}

/// `ProcessSetup` (24 bytes).
#[repr(C)]
pub struct ProcessSetup {
    pub process_mode: i32,
    pub symbolic_sample_size: i32,
    pub max_samples_per_block: i32,
    pub sample_rate: f64,
}

/// `AudioBusBuffers` (24 bytes on 64-bit): channel count, one silence bit per channel, and the channel pointers (32-bit).
#[repr(C)]
pub struct AudioBusBuffers {
    pub num_channels: i32,
    pub silence_flags: u64,
    pub channel_buffers32: *mut *mut f32,
}

/// `ProcessData`. Parameter changes and event lists are interface pointers (null = none).
#[repr(C)]
pub struct ProcessData {
    pub process_mode: i32,
    pub symbolic_sample_size: i32,
    pub num_samples: i32,
    pub num_inputs: i32,
    pub num_outputs: i32,
    pub inputs: *mut AudioBusBuffers,
    pub outputs: *mut AudioBusBuffers,
    pub input_parameter_changes: *mut c_void,
    pub output_parameter_changes: *mut c_void,
    pub input_events: *mut c_void,
    pub output_events: *mut c_void,
    pub process_context: *mut ProcessContext,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Chord {
    pub key_note: u8,
    pub root_note: u8,
    pub chord_mask: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FrameRate {
    pub frames_per_second: u32,
    pub flags: u32,
}

/// `ProcessContext` (transport information handed to the plug-in with every block).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ProcessContext {
    pub state: u32,
    pub sample_rate: f64,
    pub project_time_samples: i64,
    pub system_time: i64,
    pub continuous_time_samples: i64,
    pub project_time_music: f64,
    pub bar_position_music: f64,
    pub cycle_start_music: f64,
    pub cycle_end_music: f64,
    pub tempo: f64,
    pub time_sig_numerator: i32,
    pub time_sig_denominator: i32,
    pub chord: Chord,
    pub smpte_offset_subframes: i32,
    pub frame_rate: FrameRate,
    pub samples_to_next_clock: i32,
}

pub const CTX_PLAYING: u32 = 1 << 1;
pub const CTX_PROJECT_TIME_MUSIC_VALID: u32 = 1 << 9;
pub const CTX_TEMPO_VALID: u32 = 1 << 10;
pub const CTX_TIME_SIG_VALID: u32 = 1 << 13;

pub const COMPONENT_HANDLER_IID: Tuid = tuid(0x93A0_BEA3, 0x0BD0_45DB, 0x8E89_0B0C, 0xC1E4_6AC6);
pub const PARAMETER_CHANGES_IID: Tuid = tuid(0xA477_9663, 0x0BB6_4A56, 0xB443_84A8, 0x466F_EB9D);
pub const PARAM_VALUE_QUEUE_IID: Tuid = tuid(0x0126_3A18, 0xED07_4F6F, 0x98C9_D356, 0x4686_F9BA);

pub const PARAM_CAN_AUTOMATE: i32 = 1;
pub const PARAM_IS_READ_ONLY: i32 = 1 << 1;
pub const PARAM_IS_LIST: i32 = 1 << 3;
pub const PARAM_IS_PROGRAM_CHANGE: i32 = 1 << 15;
pub const PARAM_IS_BYPASS: i32 = 1 << 16;

pub const RESTART_RELOAD_COMPONENT: i32 = 1;
pub const RESTART_IO_CHANGED: i32 = 1 << 1;
pub const RESTART_PARAM_VALUES_CHANGED: i32 = 1 << 2;
pub const RESTART_LATENCY_CHANGED: i32 = 1 << 3;

/// `ParameterInfo` (792 bytes on 64-bit).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParameterInfo {
    pub id: u32,
    pub title: String128,
    pub short_title: String128,
    pub units: String128,
    pub step_count: i32,
    pub default_normalized: f64,
    pub unit_id: i32,
    pub flags: i32,
}

/// `IComponentHandler`, the table the host gives the edit controller.
#[repr(C)]
pub struct ComponentHandlerVtbl {
    pub base: FUnknownVtbl,
    pub begin_edit: unsafe extern "C" fn(this: *mut c_void, id: u32) -> TResult,
    pub perform_edit: unsafe extern "C" fn(this: *mut c_void, id: u32, value: f64) -> TResult,
    pub end_edit: unsafe extern "C" fn(this: *mut c_void, id: u32) -> TResult,
    pub restart_component: unsafe extern "C" fn(this: *mut c_void, flags: i32) -> TResult,
}

/// `IParameterChanges`.
#[repr(C)]
pub struct ParameterChangesVtbl {
    pub base: FUnknownVtbl,
    pub get_parameter_count: unsafe extern "C" fn(this: *mut c_void) -> i32,
    pub get_parameter_data: unsafe extern "C" fn(this: *mut c_void, index: i32) -> *mut c_void,
    pub add_parameter_data:
        unsafe extern "C" fn(this: *mut c_void, id: *const u32, index: *mut i32) -> *mut c_void,
}

/// `IParamValueQueue`.
#[repr(C)]
pub struct ParamValueQueueVtbl {
    pub base: FUnknownVtbl,
    pub get_parameter_id: unsafe extern "C" fn(this: *mut c_void) -> u32,
    pub get_point_count: unsafe extern "C" fn(this: *mut c_void) -> i32,
    pub get_point: unsafe extern "C" fn(
        this: *mut c_void,
        index: i32,
        offset: *mut i32,
        value: *mut f64,
    ) -> TResult,
    pub add_point: unsafe extern "C" fn(
        this: *mut c_void,
        offset: i32,
        value: f64,
        index: *mut i32,
    ) -> TResult,
}

pub const BSTREAM_IID: Tuid = tuid(0xC3BF_6EA2, 0x3099_4752, 0x9B6B_F990, 0x1EE3_3E9B);
/// `IEventList` (checked against the SDK header `ivstevents.h`).
pub const EVENT_LIST_IID: Tuid = tuid(0x3A2C_4214, 0x3463_49FE, 0xB2C4_F397, 0xB969_5A44);
pub const EVENT_NOTE_ON: u16 = 0;
pub const EVENT_NOTE_OFF: u16 = 1;
pub const EVENT_IS_LIVE: u16 = 1;
/// `kLegacyMIDICCOutEvent` (ivstevents.h): how a plug-in writes MIDI CCs, pitch bend, pressure and program changes to
/// its event output. Body: controlNumber u8 @0, channel i8 @1, value i8 @2, value2 i8 @3. Control numbers: 0..=127 CC,
/// 128 channel pressure (`value`), 129 pitch bend (`value` = low 7 bits, `value2` = high 7 bits), 130 program change.
pub const EVENT_LEGACY_CC_OUT: u16 = 65535;
/// `kPolyPressureEvent` (ivstevents.h): channel i16 @0, pitch i16 @2, pressure f32 @4, noteId i32 @8.
pub const EVENT_POLY_PRESSURE: u16 = 3;
/// `IMidiMapping` (ivstmidicontrollers.h): which parameter a MIDI controller drives. Controller numbers 0..=127 are the
/// MIDI CCs, then `kAfterTouch` = 128 (channel pressure), `kPitchBend` = 129, `kCtrlProgramChange` = 130.
pub const MIDI_MAPPING_IID: Tuid = tuid(0xDF0F_F9F7, 0x49B7_4669, 0xB63A_B732, 0x7ADB_F5E5);
pub const CTRL_AFTER_TOUCH: usize = 128;
pub const CTRL_PITCH_BEND: usize = 129;
/// Controller numbers the host asks the plug-in about (0..=127 CC, aftertouch, pitch bend).
pub const MIDI_CONTROLLERS: usize = 130;

#[repr(C)]
pub struct MidiMappingVtbl {
    pub base: FUnknownVtbl,
    pub get_midi_controller_assignment: unsafe extern "C" fn(
        this: *mut c_void,
        bus_index: i32,
        channel: i16,
        controller: i16,
        id: *mut u32,
    ) -> TResult,
}

/// `Event`: 20 bytes of header, 4 of padding (the union holds doubles and pointers, so it starts at an 8-byte boundary),
/// then the 24-byte union. Union members used here (little endian, as on every platform this build targets):
/// NoteOn  = channel i16 @0, pitch i16 @2, tuning f32 @4, velocity f32 @8, length i32 @12, noteId i32 @16.
/// NoteOff = channel i16 @0, pitch i16 @2, velocity f32 @4, noteId i32 @8, tuning f32 @12.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub bus_index: i32,
    pub sample_offset: i32,
    pub ppq_position: f64,
    pub flags: u16,
    pub kind: u16,
    pub _pad: [u8; 4],
    pub body: [u8; 24],
}

impl Event {
    pub fn poly_pressure(
        offset: i32,
        channel: i16,
        pitch: i16,
        pressure: f32,
        note_id: i32,
    ) -> Event {
        let mut e = Event {
            sample_offset: offset,
            kind: EVENT_POLY_PRESSURE,
            flags: EVENT_IS_LIVE,
            ..Event::default()
        };
        e.body[0..2].copy_from_slice(&channel.to_le_bytes());
        e.body[2..4].copy_from_slice(&pitch.to_le_bytes());
        e.body[4..8].copy_from_slice(&pressure.to_le_bytes());
        e.body[8..12].copy_from_slice(&note_id.to_le_bytes());
        e
    }

    pub fn note_on(offset: i32, channel: i16, pitch: i16, velocity: f32, note_id: i32) -> Event {
        let mut e = Event {
            sample_offset: offset,
            kind: EVENT_NOTE_ON,
            flags: EVENT_IS_LIVE,
            ..Event::default()
        };
        e.body[0..2].copy_from_slice(&channel.to_le_bytes());
        e.body[2..4].copy_from_slice(&pitch.to_le_bytes());
        e.body[8..12].copy_from_slice(&velocity.to_le_bytes());
        e.body[12..16].copy_from_slice(&0i32.to_le_bytes()); // length unknown
        e.body[16..20].copy_from_slice(&note_id.to_le_bytes());
        e
    }
    pub fn note_off(offset: i32, channel: i16, pitch: i16, velocity: f32, note_id: i32) -> Event {
        let mut e = Event {
            sample_offset: offset,
            kind: EVENT_NOTE_OFF,
            flags: EVENT_IS_LIVE,
            ..Event::default()
        };
        e.body[0..2].copy_from_slice(&channel.to_le_bytes());
        e.body[2..4].copy_from_slice(&pitch.to_le_bytes());
        e.body[4..8].copy_from_slice(&velocity.to_le_bytes());
        e.body[8..12].copy_from_slice(&note_id.to_le_bytes());
        e
    }
    /// A `kLegacyMIDICCOutEvent` (used by tests that stand in for a plug-in's output).
    pub fn legacy_cc_out(offset: i32, channel: i8, control: u8, value: i8, value2: i8) -> Event {
        let mut e = Event {
            sample_offset: offset,
            kind: EVENT_LEGACY_CC_OUT,
            flags: EVENT_IS_LIVE,
            ..Event::default()
        };
        e.body[0] = control;
        e.body[1] = channel as u8;
        e.body[2] = value as u8;
        e.body[3] = value2 as u8;
        e
    }
    pub fn channel(&self) -> i16 {
        i16::from_le_bytes([self.body[0], self.body[1]])
    }
    pub fn pitch(&self) -> i16 {
        i16::from_le_bytes([self.body[2], self.body[3]])
    }
    /// Velocity of a note-on (@8) or note-off (@4).
    pub fn velocity(&self) -> f32 {
        let at = if self.kind == EVENT_NOTE_ON { 8 } else { 4 };
        f32::from_le_bytes([
            self.body[at],
            self.body[at + 1],
            self.body[at + 2],
            self.body[at + 3],
        ])
    }
    pub fn note_id(&self) -> i32 {
        let at = if self.kind == EVENT_NOTE_ON { 16 } else { 8 };
        i32::from_le_bytes([
            self.body[at],
            self.body[at + 1],
            self.body[at + 2],
            self.body[at + 3],
        ])
    }
}

/// `IEventList`.
#[repr(C)]
pub struct EventListVtbl {
    pub base: FUnknownVtbl,
    pub get_event_count: unsafe extern "C" fn(this: *mut c_void) -> i32,
    pub get_event: unsafe extern "C" fn(this: *mut c_void, index: i32, e: *mut Event) -> TResult,
    pub add_event: unsafe extern "C" fn(this: *mut c_void, e: *mut Event) -> TResult,
}
pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;

/// `IBStream`, the table of the memory streams the host gives for state.
#[repr(C)]
pub struct BStreamVtbl {
    pub base: FUnknownVtbl,
    pub read: unsafe extern "C" fn(
        this: *mut c_void,
        buffer: *mut c_void,
        bytes: i32,
        read: *mut i32,
    ) -> TResult,
    pub write: unsafe extern "C" fn(
        this: *mut c_void,
        buffer: *mut c_void,
        bytes: i32,
        written: *mut i32,
    ) -> TResult,
    pub seek:
        unsafe extern "C" fn(this: *mut c_void, pos: i64, mode: i32, result: *mut i64) -> TResult,
    pub tell: unsafe extern "C" fn(this: *mut c_void, pos: *mut i64) -> TResult,
}

/// `IPluginBase` members; every table of an interface that derives from it starts with `FUnknownVtbl` then these.
#[repr(C)]
pub struct PluginBaseVtbl {
    pub base: FUnknownVtbl,
    pub initialize: unsafe extern "C" fn(this: *mut c_void, context: *mut c_void) -> TResult,
    pub terminate: unsafe extern "C" fn(this: *mut c_void) -> TResult,
}

/// `IComponent`. Bus and routing members are declared with their final types in the processing step; the table is complete
/// here so that the order is fixed once.
#[repr(C)]
pub struct ComponentVtbl {
    pub base: PluginBaseVtbl,
    pub get_controller_class_id: unsafe extern "C" fn(this: *mut c_void, cid: *mut u8) -> TResult,
    pub set_io_mode: unsafe extern "C" fn(this: *mut c_void, mode: i32) -> TResult,
    pub get_bus_count: unsafe extern "C" fn(this: *mut c_void, media: i32, dir: i32) -> i32,
    pub get_bus_info: unsafe extern "C" fn(
        this: *mut c_void,
        media: i32,
        dir: i32,
        index: i32,
        info: *mut c_void,
    ) -> TResult,
    pub get_routing_info: unsafe extern "C" fn(
        this: *mut c_void,
        in_info: *mut c_void,
        out_info: *mut c_void,
    ) -> TResult,
    pub activate_bus: unsafe extern "C" fn(
        this: *mut c_void,
        media: i32,
        dir: i32,
        index: i32,
        state: TBool,
    ) -> TResult,
    pub set_active: unsafe extern "C" fn(this: *mut c_void, state: TBool) -> TResult,
    pub set_state: unsafe extern "C" fn(this: *mut c_void, stream: *mut c_void) -> TResult,
    pub get_state: unsafe extern "C" fn(this: *mut c_void, stream: *mut c_void) -> TResult,
}

/// `IAudioProcessor` (derives from FUnknown directly).
#[repr(C)]
pub struct AudioProcessorVtbl {
    pub base: FUnknownVtbl,
    pub set_bus_arrangements: unsafe extern "C" fn(
        this: *mut c_void,
        inputs: *mut u64,
        num_ins: i32,
        outputs: *mut u64,
        num_outs: i32,
    ) -> TResult,
    pub get_bus_arrangement:
        unsafe extern "C" fn(this: *mut c_void, dir: i32, index: i32, arr: *mut u64) -> TResult,
    pub can_process_sample_size: unsafe extern "C" fn(this: *mut c_void, size: i32) -> TResult,
    pub get_latency_samples: unsafe extern "C" fn(this: *mut c_void) -> u32,
    pub setup_processing: unsafe extern "C" fn(this: *mut c_void, setup: *mut c_void) -> TResult,
    pub set_processing: unsafe extern "C" fn(this: *mut c_void, state: TBool) -> TResult,
    pub process: unsafe extern "C" fn(this: *mut c_void, data: *mut c_void) -> TResult,
    pub get_tail_samples: unsafe extern "C" fn(this: *mut c_void) -> u32,
}

/// `IEditController`.
#[repr(C)]
pub struct EditControllerVtbl {
    pub base: PluginBaseVtbl,
    pub set_component_state:
        unsafe extern "C" fn(this: *mut c_void, stream: *mut c_void) -> TResult,
    pub set_state: unsafe extern "C" fn(this: *mut c_void, stream: *mut c_void) -> TResult,
    pub get_state: unsafe extern "C" fn(this: *mut c_void, stream: *mut c_void) -> TResult,
    pub get_parameter_count: unsafe extern "C" fn(this: *mut c_void) -> i32,
    pub get_parameter_info:
        unsafe extern "C" fn(this: *mut c_void, index: i32, info: *mut c_void) -> TResult,
    pub get_param_string_by_value:
        unsafe extern "C" fn(this: *mut c_void, id: u32, value: f64, string: *mut u16) -> TResult,
    pub get_param_value_by_string: unsafe extern "C" fn(
        this: *mut c_void,
        id: u32,
        string: *const u16,
        value: *mut f64,
    ) -> TResult,
    pub normalized_param_to_plain: unsafe extern "C" fn(this: *mut c_void, id: u32, v: f64) -> f64,
    pub plain_param_to_normalized: unsafe extern "C" fn(this: *mut c_void, id: u32, v: f64) -> f64,
    pub get_param_normalized: unsafe extern "C" fn(this: *mut c_void, id: u32) -> f64,
    pub set_param_normalized: unsafe extern "C" fn(this: *mut c_void, id: u32, v: f64) -> TResult,
    pub set_component_handler:
        unsafe extern "C" fn(this: *mut c_void, handler: *mut c_void) -> TResult,
    pub create_view: unsafe extern "C" fn(this: *mut c_void, name: *const c_char) -> *mut c_void,
}

/// `IConnectionPoint`.
#[repr(C)]
pub struct ConnectionPointVtbl {
    pub base: FUnknownVtbl,
    pub connect: unsafe extern "C" fn(this: *mut c_void, other: *mut c_void) -> TResult,
    pub disconnect: unsafe extern "C" fn(this: *mut c_void, other: *mut c_void) -> TResult,
    pub notify: unsafe extern "C" fn(this: *mut c_void, message: *mut c_void) -> TResult,
}

/// `Steinberg::Vst::IMessage` (HI-7). The id is the value the SDK declares for `IMessage`; a host creates one with
/// `IHostApplication::createInstance(IMessage::iid, IMessage::iid)`.
pub const MESSAGE_IID: Tuid = tuid(0x936F_033B, 0xC6C0_47DB, 0xBB08_82F8, 0x13C1_E613);

/// `IMessage`: an id and an attribute list. Declaration order of the SDK header.
#[repr(C)]
pub struct MessageVtbl {
    pub base: FUnknownVtbl,
    pub get_message_id: unsafe extern "C" fn(this: *mut c_void) -> *const std::ffi::c_char,
    pub set_message_id: unsafe extern "C" fn(this: *mut c_void, id: *const std::ffi::c_char),
    pub get_attributes: unsafe extern "C" fn(this: *mut c_void) -> *mut c_void,
}

/// `IAttributeList` (declaration order of the SDK header). Attribute ids are ASCII C strings, strings are UTF-16 and sizes
/// are in bytes.
#[repr(C)]
pub struct AttributeListVtbl {
    pub base: FUnknownVtbl,
    pub set_int:
        unsafe extern "C" fn(this: *mut c_void, id: *const std::ffi::c_char, v: i64) -> TResult,
    pub get_int: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        v: *mut i64,
    ) -> TResult,
    pub set_float:
        unsafe extern "C" fn(this: *mut c_void, id: *const std::ffi::c_char, v: f64) -> TResult,
    pub get_float: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        v: *mut f64,
    ) -> TResult,
    pub set_string: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        s: *const u16,
    ) -> TResult,
    pub get_string: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        s: *mut u16,
        size_in_bytes: u32,
    ) -> TResult,
    pub set_binary: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        data: *const c_void,
        size_in_bytes: u32,
    ) -> TResult,
    pub get_binary: unsafe extern "C" fn(
        this: *mut c_void,
        id: *const std::ffi::c_char,
        data: *mut *const c_void,
        size_in_bytes: *mut u32,
    ) -> TResult,
}

/// `IHostApplication`, the table the host hands to `initialize`.
#[repr(C)]
pub struct HostApplicationVtbl {
    pub base: FUnknownVtbl,
    pub get_name: unsafe extern "C" fn(this: *mut c_void, name: *mut u16) -> TResult,
    pub create_instance: unsafe extern "C" fn(
        this: *mut c_void,
        cid: *const u8,
        iid: *const u8,
        obj: *mut *mut c_void,
    ) -> TResult,
}

// ---- the editor (CP09i): IPlugView, IPlugFrame, IRunLoop, IEventHandler, ITimerHandler ----
pub const PLUG_VIEW_IID: Tuid = tuid(0x5BC3_2507, 0xD060_49EA, 0xA615_1B52, 0x2B75_5B29);
pub const PLUG_FRAME_IID: Tuid = tuid(0x367F_AF01, 0xAFA9_4693, 0x8D4D_A2A0, 0xED08_82A3);
pub const RUN_LOOP_IID: Tuid = tuid(0x18C3_5366, 0x9776_4F1A, 0x9C5B_8385, 0x7A87_1389);
pub const EVENT_HANDLER_IID: Tuid = tuid(0x561E_65C9, 0x13A0_496F, 0x813A_2C35, 0x654D_7983);
pub const TIMER_HANDLER_IID: Tuid = tuid(0x10BD_D94F, 0x4142_4774, 0x821F_AD8F, 0xECA7_2CA9);

/// `ViewRect`: left, top, right, bottom in pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `IPlugView`.
#[repr(C)]
pub struct PlugViewVtbl {
    pub base: FUnknownVtbl,
    pub is_platform_type_supported:
        unsafe extern "C" fn(this: *mut c_void, kind: *const c_char) -> TResult,
    pub attached: unsafe extern "C" fn(
        this: *mut c_void,
        parent: *mut c_void,
        kind: *const c_char,
    ) -> TResult,
    pub removed: unsafe extern "C" fn(this: *mut c_void) -> TResult,
    pub on_wheel: unsafe extern "C" fn(this: *mut c_void, distance: f32) -> TResult,
    pub on_key_down:
        unsafe extern "C" fn(this: *mut c_void, key: u16, code: i16, modifiers: i16) -> TResult,
    pub on_key_up:
        unsafe extern "C" fn(this: *mut c_void, key: u16, code: i16, modifiers: i16) -> TResult,
    pub get_size: unsafe extern "C" fn(this: *mut c_void, size: *mut ViewRect) -> TResult,
    pub on_size: unsafe extern "C" fn(this: *mut c_void, new_size: *mut ViewRect) -> TResult,
    pub on_focus: unsafe extern "C" fn(this: *mut c_void, state: u8) -> TResult,
    pub set_frame: unsafe extern "C" fn(this: *mut c_void, frame: *mut c_void) -> TResult,
    pub can_resize: unsafe extern "C" fn(this: *mut c_void) -> TResult,
    pub check_size_constraint:
        unsafe extern "C" fn(this: *mut c_void, rect: *mut ViewRect) -> TResult,
}

/// `IPlugFrame`, given to the view by the host.
#[repr(C)]
pub struct PlugFrameVtbl {
    pub base: FUnknownVtbl,
    pub resize_view: unsafe extern "C" fn(
        this: *mut c_void,
        view: *mut c_void,
        new_size: *mut ViewRect,
    ) -> TResult,
}

/// `Linux::IRunLoop`, offered by the host through the frame's `queryInterface`.
#[repr(C)]
pub struct RunLoopVtbl {
    pub base: FUnknownVtbl,
    pub register_event_handler:
        unsafe extern "C" fn(this: *mut c_void, handler: *mut c_void, fd: i32) -> TResult,
    pub unregister_event_handler:
        unsafe extern "C" fn(this: *mut c_void, handler: *mut c_void) -> TResult,
    pub register_timer:
        unsafe extern "C" fn(this: *mut c_void, handler: *mut c_void, ms: u64) -> TResult,
    pub unregister_timer: unsafe extern "C" fn(this: *mut c_void, handler: *mut c_void) -> TResult,
}

/// `Linux::IEventHandler`, implemented by the plug-in.
#[repr(C)]
pub struct EventHandlerVtbl {
    pub base: FUnknownVtbl,
    pub on_fd_is_set: unsafe extern "C" fn(this: *mut c_void, fd: i32),
}

/// `Linux::ITimerHandler`, implemented by the plug-in.
#[repr(C)]
pub struct TimerHandlerVtbl {
    pub base: FUnknownVtbl,
    pub on_timer: unsafe extern "C" fn(this: *mut c_void),
}

/// Text of a NUL-terminated `char8` field.
pub fn text8(field: &[c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Text of a NUL-terminated UTF-16 field.
pub fn text16(field: &[u16]) -> String {
    let units: Vec<u16> = field.iter().copied().take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&units)
}

/// Writes `text` into a `char8` field (cut at its size - 1, NUL-terminated).
pub fn put8(field: &mut [c_char], text: &str) {
    for c in field.iter_mut() {
        *c = 0;
    }
    let room = field.len() - 1;
    for (slot, b) in field.iter_mut().zip(text.bytes().take(room)) {
        *slot = b as c_char;
    }
}

/// Writes `text` into a UTF-16 field (cut at its size - 1, NUL-terminated).
pub fn put16(field: &mut [u16], text: &str) {
    for c in field.iter_mut() {
        *c = 0;
    }
    let room = field.len() - 1;
    for (slot, u) in field.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = u;
    }
}

/// `tuid` as lower-case hex (32 characters), the form saved in plug-in lists.
pub fn tuid_hex(id: &Tuid) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn ids_are_laid_out_big_endian_per_word() {
        // as this program names it; `tuid` itself is in the order of the system's modules
        let id = canonical(&tuid(0x7A4D_811C, 0x5211_4A1F, 0xAED9_D2EE, 0x0B43_BF9F));
        assert_eq!(id[0], 0x7A);
        assert_eq!(id[3], 0x1C);
        assert_eq!(id[15], 0x9F);
        let raw = tuid(0x7A4D_811C, 0x5211_4A1F, 0xAED9_D2EE, 0x0B43_BF9F);
        assert_eq!(raw[0], if cfg!(windows) { 0x1C } else { 0x7A });
        assert_eq!(guid_order(&guid_order(&id)), id);
        assert_eq!(tuid_hex(&FUNKNOWN_IID), "0000000000000000c000000000000046");
    }

    #[test]
    fn structures_have_the_sizes_of_the_interface() {
        assert_eq!(size_of::<PFactoryInfo>(), 64 + 256 + 128 + 4);
        assert_eq!(size_of::<PClassInfo>(), 16 + 4 + 32 + 64);
        assert_eq!(
            size_of::<PClassInfo2>(),
            16 + 4 + 32 + 64 + 4 + 128 + 64 * 3
        );
        assert_eq!(
            size_of::<PClassInfoW>(),
            16 + 4 + 32 + 128 + 4 + 128 + 128 * 3
        );
    }

    #[test]
    fn bus_and_setup_structures_have_the_sizes_of_the_interface() {
        // BusInfo: 3 x i32, String128 (256), i32, u32. ProcessSetup: 3 x i32, padding, f64.
        assert_eq!(size_of::<BusInfo>(), 12 + 256 + 4 + 4);
        assert_eq!(size_of::<ProcessSetup>(), 24);
        assert_eq!(SPEAKERS_STEREO, 0b11);
        // sizes derived from the C layout rules of a 64-bit platform (the header gives members, not sizes)
        assert_eq!(size_of::<AudioBusBuffers>(), 24);
        assert_eq!(size_of::<ProcessData>(), 80);
        assert_eq!(size_of::<ProcessContext>(), 112);
        assert_eq!(size_of::<ParameterInfo>(), 4 + 3 * 256 + 4 + 8 + 4 + 4);
        assert_eq!(size_of::<ParameterInfo>(), 792);
        // Event: header 20 + padding 4 + union 24 (largest member NoteExpressionText: 3 x 4 + pad 4 + pointer 8)
        assert_eq!(size_of::<Event>(), 48);
        assert_eq!(std::mem::offset_of!(Event, body), 24);
        assert_eq!(std::mem::align_of::<Event>(), 8);
    }

    #[test]
    fn text_fields_round_trip_and_are_cut() {
        let mut f = [0 as c_char; 8];
        put8(&mut f, "abcdefghij");
        assert_eq!(text8(&f), "abcdefg");
        let mut w = [0u16; 4];
        put16(&mut w, "aéxyz");
        assert_eq!(text16(&w), "aéx");
    }
}
