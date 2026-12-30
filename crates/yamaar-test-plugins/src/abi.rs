//! The plug-in side's own declaration of the interface tables it implements (it does not share code with the host's
//! `abi.rs`: two readings of the interface that agree are worth more than one reading used twice).
use std::ffi::{c_char, c_void};

pub const OK: i32 = 0;
pub const FALSE: i32 = 1;
/// On Windows VST3 uses the result codes of COM.
const fn code(elsewhere: i32, windows: u32) -> i32 {
    if cfg!(windows) {
        windows as i32
    } else {
        elsewhere
    }
}
pub const INVALID_ARGUMENT: i32 = code(2, 0x8007_0057);
pub const NOT_IMPLEMENTED: i32 = code(3, 0x8000_4001);
pub const INTERNAL_ERROR: i32 = code(4, 0x8000_4005);
pub const NOT_INITIALIZED: i32 = code(5, 0x8000_FFFF);
pub const NO_INTERFACE: i32 = code(-1, 0x8000_4002);

pub type Iid = [u8; 16];

/// Words big-endian; on Windows (a COM compatible platform) in the order of a GUID in memory.
pub const fn id(a: u32, b: u32, c: u32, d: u32) -> Iid {
    let (a, b, c, d) = (
        a.to_be_bytes(),
        b.to_be_bytes(),
        c.to_be_bytes(),
        d.to_be_bytes(),
    );
    cid(&[
        a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3], d[0], d[1], d[2],
        d[3],
    ])
}

/// The sixteen bytes of an id as a module of this system stores them.
pub const fn cid(b: &[u8; 16]) -> Iid {
    if cfg!(windows) {
        [
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15],
        ]
    } else {
        *b
    }
}

pub const FUNKNOWN: Iid = id(0, 0, 0xC000_0000, 0x46);
pub const PLUGIN_BASE: Iid = id(0x22888DDB, 0x156E45AE, 0x8358B348, 0x08190625);
pub const COMPONENT: Iid = id(0xE831FF31, 0xF2D54301, 0x928EBBEE, 0x25697802);
pub const AUDIO_PROCESSOR: Iid = id(0x42043F99, 0xB7DA453C, 0xA569E79D, 0x9AAEC33D);
pub const EDIT_CONTROLLER: Iid = id(0xDCD7BBE3, 0x7742448D, 0xA874AACC, 0x979C759E);
pub const CONNECTION_POINT: Iid = id(0x70A4156F, 0x6E6E4026, 0x989148BF, 0xAA60D8D1);
pub const MIDI_MAPPING: Iid = id(0xDF0FF9F7, 0x49B74669, 0xB63AB732, 0x7ADBF5E5);
pub const HOST_APPLICATION: Iid = id(0x58E595CC, 0xDB2D4969, 0x8B6AAF8C, 0x36A664E5);
pub const FACTORY: Iid = id(0x7A4D811C, 0x52114A1F, 0xAED9D2EE, 0x0B43BF9F);
pub const FACTORY2: Iid = id(0x0007B650, 0xF24B4C0B, 0xA464EDB9, 0xF00B2ABB);
pub const FACTORY3: Iid = id(0x4555A2AB, 0xC1234E57, 0x9B122910, 0x36878931);

type This = *mut c_void;

#[repr(C)]
pub struct Unknown {
    pub query_interface: unsafe extern "C" fn(This, *const u8, *mut *mut c_void) -> i32,
    pub add_ref: unsafe extern "C" fn(This) -> u32,
    pub release: unsafe extern "C" fn(This) -> u32,
}

#[repr(C)]
pub struct ComponentTable {
    pub unknown: Unknown,
    pub initialize: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub terminate: unsafe extern "C" fn(This) -> i32,
    pub get_controller_class_id: unsafe extern "C" fn(This, *mut u8) -> i32,
    pub set_io_mode: unsafe extern "C" fn(This, i32) -> i32,
    pub get_bus_count: unsafe extern "C" fn(This, i32, i32) -> i32,
    pub get_bus_info: unsafe extern "C" fn(This, i32, i32, i32, *mut c_void) -> i32,
    pub get_routing_info: unsafe extern "C" fn(This, *mut c_void, *mut c_void) -> i32,
    pub activate_bus: unsafe extern "C" fn(This, i32, i32, i32, u8) -> i32,
    pub set_active: unsafe extern "C" fn(This, u8) -> i32,
    pub set_state: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub get_state: unsafe extern "C" fn(This, *mut c_void) -> i32,
}

#[repr(C)]
pub struct ProcessorTable {
    pub unknown: Unknown,
    pub set_bus_arrangements: unsafe extern "C" fn(This, *mut u64, i32, *mut u64, i32) -> i32,
    pub get_bus_arrangement: unsafe extern "C" fn(This, i32, i32, *mut u64) -> i32,
    pub can_process_sample_size: unsafe extern "C" fn(This, i32) -> i32,
    pub get_latency_samples: unsafe extern "C" fn(This) -> u32,
    pub setup_processing: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub set_processing: unsafe extern "C" fn(This, u8) -> i32,
    pub process: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub get_tail_samples: unsafe extern "C" fn(This) -> u32,
}

#[repr(C)]
pub struct ControllerTable {
    pub unknown: Unknown,
    pub initialize: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub terminate: unsafe extern "C" fn(This) -> i32,
    pub set_component_state: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub set_state: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub get_state: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub get_parameter_count: unsafe extern "C" fn(This) -> i32,
    pub get_parameter_info: unsafe extern "C" fn(This, i32, *mut c_void) -> i32,
    pub get_param_string_by_value: unsafe extern "C" fn(This, u32, f64, *mut u16) -> i32,
    pub get_param_value_by_string: unsafe extern "C" fn(This, u32, *const u16, *mut f64) -> i32,
    pub normalized_to_plain: unsafe extern "C" fn(This, u32, f64) -> f64,
    pub plain_to_normalized: unsafe extern "C" fn(This, u32, f64) -> f64,
    pub get_normalized: unsafe extern "C" fn(This, u32) -> f64,
    pub set_normalized: unsafe extern "C" fn(This, u32, f64) -> i32,
    pub set_component_handler: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub create_view: unsafe extern "C" fn(This, *const c_char) -> *mut c_void,
}

#[repr(C)]
pub struct ConnectionTable {
    pub unknown: Unknown,
    pub connect: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub disconnect: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub notify: unsafe extern "C" fn(This, *mut c_void) -> i32,
}

/// `IMidiMapping`.
#[repr(C)]
pub struct MidiMapTable {
    pub unknown: Unknown,
    pub get_assignment: unsafe extern "C" fn(This, i32, i16, i16, *mut u32) -> i32,
}

/// What the plug-in calls on the host's `IHostApplication`.
#[repr(C)]
pub struct HostTable {
    pub unknown: Unknown,
    pub get_name: unsafe extern "C" fn(This, *mut u16) -> i32,
    pub create_instance: unsafe extern "C" fn(This, *const u8, *const u8, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct BusInfo {
    pub media_type: i32,
    pub direction: i32,
    pub channel_count: i32,
    pub name: [u16; 128],
    pub bus_type: i32,
    pub flags: u32,
}

#[repr(C)]
pub struct ProcessSetup {
    pub process_mode: i32,
    pub symbolic_sample_size: i32,
    pub max_samples_per_block: i32,
    pub sample_rate: f64,
}

#[repr(C)]
pub struct AudioBusBuffers {
    pub num_channels: i32,
    pub silence_flags: u64,
    pub channel_buffers32: *mut *mut f32,
}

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
    pub process_context: *mut c_void,
}

#[repr(C)]
pub struct ParameterInfo {
    pub id: u32,
    pub title: [u16; 128],
    pub short_title: [u16; 128],
    pub units: [u16; 128],
    pub step_count: i32,
    pub default_normalized: f64,
    pub unit_id: i32,
    pub flags: i32,
}

/// `Event` as this plug-in reads it: 20 bytes of header, then a union that holds doubles and pointers and so starts at the
/// next 8-byte boundary (24). `body` is that union, 24 bytes, read by member offsets.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Event {
    pub bus_index: i32,
    pub sample_offset: i32,
    pub ppq_position: f64,
    pub flags: u16,
    pub kind: u16,
    pub body: [u64; 3],
}

impl Event {
    fn bytes(&self) -> &[u8; 24] {
        // SAFETY: `body` is 24 initialised bytes.
        unsafe { &*(self.body.as_ptr() as *const [u8; 24]) }
    }
    pub fn channel(&self) -> i16 {
        i16::from_le_bytes([self.bytes()[0], self.bytes()[1]])
    }
    pub fn pitch(&self) -> i16 {
        i16::from_le_bytes([self.bytes()[2], self.bytes()[3]])
    }
    pub fn velocity(&self) -> f32 {
        let at = if self.kind == 0 { 8 } else { 4 };
        let b = self.bytes();
        f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }
    pub fn note_id(&self) -> i32 {
        let at = if self.kind == 0 { 16 } else { 8 };
        let b = self.bytes();
        i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }
    /// A `kLegacyMIDICCOutEvent` (65535): control number @0, channel @1, value @2, value2 @3.
    pub fn legacy_cc_out(offset: i32, channel: i8, control: u8, v1: i8, v2: i8) -> Event {
        let mut e = Event {
            bus_index: 0,
            sample_offset: offset,
            ppq_position: 0.0,
            flags: 1,
            kind: 65535,
            body: [0; 3],
        };
        // SAFETY: as in `bytes`.
        let b = unsafe { &mut *(e.body.as_mut_ptr() as *mut [u8; 24]) };
        b[0] = control;
        b[1] = channel as u8;
        b[2] = v1 as u8;
        b[3] = v2 as u8;
        e
    }
    pub fn set_pitch(&mut self, pitch: i16) {
        // SAFETY: as in `bytes`.
        let b = unsafe { &mut *(self.body.as_mut_ptr() as *mut [u8; 24]) };
        b[2..4].copy_from_slice(&pitch.to_le_bytes());
    }
}

/// What the plug-in calls on the host's `IEventList`.
#[repr(C)]
pub struct EventListTable {
    pub unknown: Unknown,
    pub get_event_count: unsafe extern "C" fn(This) -> i32,
    pub get_event: unsafe extern "C" fn(This, i32, *mut Event) -> i32,
    pub add_event: unsafe extern "C" fn(This, *mut Event) -> i32,
}

/// What the plug-in calls on the host's `IBStream` (the stream it saves its state to and loads it from).
#[repr(C)]
pub struct StreamTable {
    pub unknown: Unknown,
    pub read: unsafe extern "C" fn(This, *mut c_void, i32, *mut i32) -> i32,
    pub write: unsafe extern "C" fn(This, *mut c_void, i32, *mut i32) -> i32,
    pub seek: unsafe extern "C" fn(This, i64, i32, *mut i64) -> i32,
    pub tell: unsafe extern "C" fn(This, *mut i64) -> i32,
}

/// What the plug-in calls on the host's `IComponentHandler`.
#[repr(C)]
pub struct HandlerTable {
    pub unknown: Unknown,
    pub begin_edit: unsafe extern "C" fn(This, u32) -> i32,
    pub perform_edit: unsafe extern "C" fn(This, u32, f64) -> i32,
    pub end_edit: unsafe extern "C" fn(This, u32) -> i32,
    pub restart_component: unsafe extern "C" fn(This, i32) -> i32,
}

/// What the plug-in calls on the host's `IParameterChanges`.
#[repr(C)]
pub struct ChangesTable {
    pub unknown: Unknown,
    pub get_parameter_count: unsafe extern "C" fn(This) -> i32,
    pub get_parameter_data: unsafe extern "C" fn(This, i32) -> *mut c_void,
    pub add_parameter_data: unsafe extern "C" fn(This, *const u32, *mut i32) -> *mut c_void,
}

/// What the plug-in calls on a host `IParamValueQueue`.
#[repr(C)]
pub struct QueueTable {
    pub unknown: Unknown,
    pub get_parameter_id: unsafe extern "C" fn(This) -> u32,
    pub get_point_count: unsafe extern "C" fn(This) -> i32,
    pub get_point: unsafe extern "C" fn(This, i32, *mut i32, *mut f64) -> i32,
    pub add_point: unsafe extern "C" fn(This, i32, f64, *mut i32) -> i32,
}

pub const PLUG_VIEW: Iid = id(0x5BC32507, 0xD06049EA, 0xA6151B52, 0x2B755B29);
pub const RUN_LOOP: Iid = id(0x18C35366, 0x97764F1A, 0x9C5B8385, 0x7A871389);
pub const EVENT_HANDLER: Iid = id(0x561E65C9, 0x13A0496F, 0x813A2C35, 0x654D7983);
pub const TIMER_HANDLER: Iid = id(0x10BDD94F, 0x41424774, 0x821FAD8F, 0xECA72CA9);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ViewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `IPlugView`.
#[repr(C)]
pub struct ViewTable {
    pub unknown: Unknown,
    pub is_platform_type_supported: unsafe extern "C" fn(This, *const c_char) -> i32,
    pub attached: unsafe extern "C" fn(This, *mut c_void, *const c_char) -> i32,
    pub removed: unsafe extern "C" fn(This) -> i32,
    pub on_wheel: unsafe extern "C" fn(This, f32) -> i32,
    pub on_key_down: unsafe extern "C" fn(This, u16, i16, i16) -> i32,
    pub on_key_up: unsafe extern "C" fn(This, u16, i16, i16) -> i32,
    pub get_size: unsafe extern "C" fn(This, *mut ViewRect) -> i32,
    pub on_size: unsafe extern "C" fn(This, *mut ViewRect) -> i32,
    pub on_focus: unsafe extern "C" fn(This, u8) -> i32,
    pub set_frame: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub can_resize: unsafe extern "C" fn(This) -> i32,
    pub check_size_constraint: unsafe extern "C" fn(This, *mut ViewRect) -> i32,
}

/// `IRunLoop` (the host's).
#[repr(C)]
pub struct RunLoopTable {
    pub unknown: Unknown,
    pub register_event_handler: unsafe extern "C" fn(This, *mut c_void, i32) -> i32,
    pub unregister_event_handler: unsafe extern "C" fn(This, *mut c_void) -> i32,
    pub register_timer: unsafe extern "C" fn(This, *mut c_void, u64) -> i32,
    pub unregister_timer: unsafe extern "C" fn(This, *mut c_void) -> i32,
}

#[repr(C)]
pub struct EventHandlerTable {
    pub unknown: Unknown,
    pub on_fd_is_set: unsafe extern "C" fn(This, i32),
}

#[repr(C)]
pub struct TimerHandlerTable {
    pub unknown: Unknown,
    pub on_timer: unsafe extern "C" fn(This),
}
