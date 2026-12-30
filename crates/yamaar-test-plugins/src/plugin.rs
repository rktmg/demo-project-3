//! The plug-in object: one allocation that answers for `IComponent`, `IAudioProcessor`, `IEditController` and
//! `IConnectionPoint` the way a real plug-in does (one pointer per interface, all counting the same references).
//! It also checks the host: every protocol mistake (terminate while active, activate before initialise, ...) is counted and
//! the tests expect zero. CP09b step 1: lifecycle only; processing, parameters and state come with later steps.
use crate::abi::*;
use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Gain,
    Latency,
    Synth,
    /// A ducking effect with a side-chain input: the main input is turned down while the key (auxiliary input bus) is loud.
    Ducker,
}
/// Which interfaces the object offers: one object for everything (most plug-ins), or the component and the controller apart.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(yamaar_variants), allow(dead_code))]
pub enum Role {
    Combined,
    ComponentOnly,
    ControllerOnly,
}
/// Deliberate faults of the broken variants (built only with `--cfg yamaar_variants`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(yamaar_variants), allow(dead_code))]
pub enum Fault {
    None,
    InitFails,
    NoProcessor,
    CreateFails,
    NullObject,
    /// Accepts only a mono bus layout.
    MonoOnly,
    SetupFails,
    NoFloat,
    ProcessFails,
    /// Writes garbage but flags every output channel silent.
    GarbageSilent,
    NanOutput,
}

pub const C_LIVE: usize = 0;
pub const C_INITIALIZE: usize = 1;
pub const C_TERMINATE: usize = 2;
pub const C_ACTIVATE: usize = 3;
pub const C_DEACTIVATE: usize = 4;
pub const C_CONNECT: usize = 5;
pub const C_DISCONNECT: usize = 6;
pub const C_VIOLATIONS: usize = 7;
pub const C_SETUP: usize = 8;
pub const C_ACTIVATE_BUS: usize = 9;
pub const C_PROCESS: usize = 10;
pub const C_PROCESSING_ON: usize = 11;
pub const C_PROCESSING_OFF: usize = 12;
pub const C_KEY_BLOCKS: usize = 13;
pub const C_NO_KEY_BLOCKS: usize = 14;
static COUNTERS: [AtomicI64; 15] = [const { AtomicI64::new(0) }; 15];
/// The Ducker's side-chain bus was activated by the host (last `activateBus` for it) / its depth parameter (f64 bits).
static AUX_ACTIVE: AtomicBool = AtomicBool::new(false);
static DEPTH: AtomicU64 = AtomicU64::new(0x3FF0000000000000); // 1.0

/// What the last `setupProcessing` said (read by the tests): sample rate, block size, process mode.
static SETUP_RATE: AtomicU64 = AtomicU64::new(0);
static SETUP_BLOCK: AtomicI64 = AtomicI64::new(0);
static SETUP_MODE: AtomicI64 = AtomicI64::new(-1);
pub fn setup_value(i: usize) -> f64 {
    match i {
        0 => f64::from_bits(SETUP_RATE.load(Ordering::SeqCst)),
        1 => SETUP_BLOCK.load(Ordering::SeqCst) as f64,
        2 => SETUP_MODE.load(Ordering::SeqCst) as f64,
        _ => -1.0,
    }
}

const STEREO: u64 = 0x03;
/// The mono speaker bit as this fixture remembers it (`kSpeakerM`, bit 19). Not checked against the header: the host does
/// not use this value, it counts the bits of whatever the plug-in reports.
const MONO: u64 = 1 << 19;
/// Latency the Latency plug-in reports, in frames.
/// The Latency plug-in's default delay and its longest one; the delay is a parameter (normalised = frames / MAX_DELAY).
pub const LATENCY_FRAMES: u32 = 64;
pub const MAX_DELAY: u32 = 128;
pub const P_DELAY: u32 = 200;
const RESTART_LATENCY_CHANGED: i32 = 1 << 3;

pub fn count(i: usize, by: i64) {
    COUNTERS[i].fetch_add(by, Ordering::SeqCst);
}
pub fn counter(i: usize) -> i64 {
    COUNTERS.get(i).map_or(-1, |c| c.load(Ordering::SeqCst))
}

#[repr(C)]
pub struct Obj {
    component: *const ComponentTable,
    processor: *const ProcessorTable,
    controller: *const ControllerTable,
    connection: *const ConnectionTable,
    midi_map: *const MidiMapTable,
    refs: AtomicU32,
    pub kind: Kind,
    role: Role,
    fault: Fault,
    initialized: AtomicBool,
    active: AtomicBool,
    set_up: AtomicBool,
    processing: AtomicBool,
    max_block: AtomicI64,
    /// The Gain plug-in's gain (f64 bits).
    gain: AtomicU64,
    bypass: AtomicBool,
    /// The controller's own copies of the parameters (normalised f64 bits).
    ctrl_gain: AtomicU64,
    ctrl_bypass: AtomicU64,
    /// The Latency plug-in: its delay in frames (the processor's and the controller's view agree, as in a one-object plug-in).
    delay_frames: AtomicU32,
    ctrl_delay: AtomicU64,
    /// The Latency plug-in's delay line (2 channels x LATENCY_FRAMES), made in `setupProcessing`.
    delay: std::cell::UnsafeCell<Vec<f32>>,
    delay_pos: std::sync::atomic::AtomicUsize,
    arr_in: AtomicU64,
    arr_out: AtomicU64,
    /// The Synth's controller-driven values (normalised f64 bits): pitch bend (0.5 = centre), mod wheel, channel pressure.
    bend: AtomicU64,
    modw: AtomicU64,
    press: AtomicU64,
    /// The program-change parameter of the Synth (normalised f64 bits); the Synth plays a fifth higher per program step.
    program: AtomicU64,
    ctrl_depth: AtomicU64,
    /// The Synth's voices (touched only by `process`).
    voices: std::cell::UnsafeCell<[Voice; VOICES]>,
}

const OFF_COMP: usize = 0;
const OFF_PROC: usize = offset_of!(Obj, processor);
const OFF_CTRL: usize = offset_of!(Obj, controller);
const OFF_CONN: usize = offset_of!(Obj, connection);
const OFF_MAP: usize = offset_of!(Obj, midi_map);

/// The controller class id the split component names.
pub const SPLIT_CONTROLLER: [u8; 16] = cid(b"YamAarTestSplCtl");

pub fn create(kind: Kind, role: Role, fault: Fault) -> *mut Obj {
    count(C_LIVE, 1);
    Box::into_raw(Box::new(Obj {
        component: &COMPONENT_TABLE,
        processor: &PROCESSOR_TABLE,
        controller: &CONTROLLER_TABLE,
        connection: &CONNECTION_TABLE,
        midi_map: &MIDI_MAP_TABLE,
        refs: AtomicU32::new(1),
        kind,
        role,
        fault,
        initialized: AtomicBool::new(false),
        active: AtomicBool::new(false),
        set_up: AtomicBool::new(false),
        processing: AtomicBool::new(false),
        max_block: AtomicI64::new(0),
        gain: AtomicU64::new(0.5f64.to_bits()),
        bypass: AtomicBool::new(false),
        ctrl_gain: AtomicU64::new(0.25f64.to_bits()),
        ctrl_bypass: AtomicU64::new(0f64.to_bits()),
        delay_frames: AtomicU32::new(LATENCY_FRAMES),
        ctrl_delay: AtomicU64::new((LATENCY_FRAMES as f64 / MAX_DELAY as f64).to_bits()),
        delay: std::cell::UnsafeCell::new(Vec::new()),
        delay_pos: std::sync::atomic::AtomicUsize::new(0),
        bend: AtomicU64::new(0.5f64.to_bits()),
        modw: AtomicU64::new(0f64.to_bits()),
        press: AtomicU64::new(0f64.to_bits()),
        program: AtomicU64::new(0f64.to_bits()),
        ctrl_depth: AtomicU64::new(1f64.to_bits()),
        voices: std::cell::UnsafeCell::new([Voice::OFF; VOICES]),
        arr_in: AtomicU64::new(if fault == Fault::MonoOnly {
            MONO
        } else {
            STEREO
        }),
        arr_out: AtomicU64::new(if fault == Fault::MonoOnly {
            MONO
        } else {
            STEREO
        }),
    }))
}

unsafe fn obj<const OFF: usize>(this: *mut c_void) -> *mut Obj {
    this.cast::<u8>().sub(OFF).cast()
}

fn violation() {
    count(C_VIOLATIONS, 1);
}

/// `queryInterface` for every interface pointer of the object (`OFF` = that interface's field offset).
pub unsafe extern "C" fn query<const OFF: usize>(
    this: *mut c_void,
    iid: *const u8,
    out: *mut *mut c_void,
) -> i32 {
    let o = obj::<OFF>(this);
    let want = std::slice::from_raw_parts(iid, 16);
    let has_component = (*o).role != Role::ControllerOnly;
    let has_controller = (*o).role != Role::ComponentOnly;
    let field = |off: usize| o.cast::<u8>().add(off).cast::<c_void>();
    let found = if want == FUNKNOWN || want == PLUGIN_BASE {
        Some(if has_component {
            field(0)
        } else {
            field(OFF_CTRL)
        })
    } else if want == COMPONENT && has_component {
        Some(field(0))
    } else if want == AUDIO_PROCESSOR && has_component && (*o).fault != Fault::NoProcessor {
        Some(field(OFF_PROC))
    } else if want == EDIT_CONTROLLER && has_controller {
        Some(field(OFF_CTRL))
    } else if want == MIDI_MAPPING && has_controller && (*o).kind == Kind::Synth {
        Some(field(OFF_MAP))
    } else if want == CONNECTION_POINT && (*o).role != Role::Combined {
        Some(field(OFF_CONN))
    } else {
        None
    };
    match found {
        Some(p) => {
            (*o).refs.fetch_add(1, Ordering::Relaxed);
            *out = p;
            OK
        }
        None => {
            *out = std::ptr::null_mut();
            NO_INTERFACE
        }
    }
}
unsafe extern "C" fn add_ref<const OFF: usize>(this: *mut c_void) -> u32 {
    (*obj::<OFF>(this)).refs.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn release<const OFF: usize>(this: *mut c_void) -> u32 {
    let o = obj::<OFF>(this);
    let n = (*o).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        if (*o).initialized.load(Ordering::SeqCst) {
            violation(); // destroyed without terminate
        }
        count(C_LIVE, -1);
        drop(Box::from_raw(o));
    }
    n
}

/// The host must answer `IHostApplication.getName` with its name, or this plug-in refuses to initialise.
unsafe fn host_is_valid(context: *mut c_void) -> bool {
    if context.is_null() {
        return false;
    }
    let unknown = *(context as *mut *const Unknown);
    let mut host: *mut c_void = std::ptr::null_mut();
    if ((*unknown).query_interface)(context, HOST_APPLICATION.as_ptr(), &mut host) != OK
        || host.is_null()
    {
        return false;
    }
    let table = *(host as *mut *const HostTable);
    let mut name = [0u16; 128];
    let r = ((*table).get_name)(host, name.as_mut_ptr());
    ((*table).unknown.release)(host);
    let text: String = char::decode_utf16(name.iter().take_while(|c| **c != 0).copied())
        .map(|c| c.unwrap_or('?'))
        .collect();
    r == OK && text == "YamAar Studio"
}

unsafe extern "C" fn initialize<const OFF: usize>(this: *mut c_void, context: *mut c_void) -> i32 {
    let o = obj::<OFF>(this);
    if (*o).fault == Fault::InitFails {
        return INTERNAL_ERROR;
    }
    if (*o).initialized.load(Ordering::SeqCst) {
        violation();
        return INTERNAL_ERROR;
    }
    if !host_is_valid(context) {
        return INVALID_ARGUMENT;
    }
    (*o).initialized.store(true, Ordering::SeqCst);
    count(C_INITIALIZE, 1);
    OK
}
unsafe extern "C" fn terminate<const OFF: usize>(this: *mut c_void) -> i32 {
    let o = obj::<OFF>(this);
    if (*o).processing.load(Ordering::SeqCst) {
        violation();
    }
    if !(*o).initialized.swap(false, Ordering::SeqCst) || (*o).active.load(Ordering::SeqCst) {
        violation();
    }
    count(C_TERMINATE, 1);
    OK
}

unsafe extern "C" fn get_controller_class_id(this: *mut c_void, cid: *mut u8) -> i32 {
    if (*obj::<0>(this)).role == Role::ComponentOnly {
        std::ptr::copy_nonoverlapping(SPLIT_CONTROLLER.as_ptr(), cid, 16);
        OK
    } else {
        NOT_IMPLEMENTED
    }
}
unsafe extern "C" fn set_io_mode(_: *mut c_void, _: i32) -> i32 {
    OK
}
/// One main audio output; one main audio input unless it is a synth; a synth has one event input.
unsafe extern "C" fn get_bus_count(this: *mut c_void, media: i32, dir: i32) -> i32 {
    bus_count_of((*obj::<0>(this)).kind, media, dir)
}
fn bus_count_of(kind: Kind, media: i32, dir: i32) -> i32 {
    let synth = kind == Kind::Synth;
    match (media, dir) {
        (0, 0) => {
            if kind == Kind::Ducker {
                2 // main input and one auxiliary (side-chain) input
            } else {
                (!synth) as i32
            }
        }
        (0, 1) => 1,
        (1, 0) => synth as i32,
        _ => 0,
    }
}
unsafe extern "C" fn get_bus_info(
    this: *mut c_void,
    media: i32,
    dir: i32,
    index: i32,
    info: *mut c_void,
) -> i32 {
    if index < 0 || index >= get_bus_count(this, media, dir) {
        return INVALID_ARGUMENT;
    }
    let o = obj::<0>(this);
    let i = &mut *(info as *mut BusInfo);
    i.media_type = media;
    i.direction = dir;
    i.channel_count = if media == 0 {
        let a = if dir == 0 {
            &(*o).arr_in
        } else {
            &(*o).arr_out
        };
        a.load(Ordering::SeqCst).count_ones() as i32
    } else {
        1
    };
    i.name = [0; 128];
    let aux = media == 0 && dir == 0 && index == 1;
    let name = match (media, dir) {
        (0, 0) if aux => "Sidechain",
        (0, 0) => "Main In",
        (0, _) => "Main Out",
        _ => "Events In",
    };
    for (slot, u) in i.name.iter_mut().zip(name.encode_utf16()) {
        *slot = u;
    }
    i.bus_type = aux as i32; // kAux = 1
    i.flags = if aux { 0 } else { 1 }; // an auxiliary bus is not active by default
    OK
}
unsafe extern "C" fn get_routing_info(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    NOT_IMPLEMENTED
}
unsafe extern "C" fn activate_bus(
    this: *mut c_void,
    media: i32,
    dir: i32,
    index: i32,
    state: u8,
) -> i32 {
    if index < 0 || index >= get_bus_count(this, media, dir) {
        return INVALID_ARGUMENT;
    }
    if (*obj::<0>(this)).active.load(Ordering::SeqCst) {
        violation(); // buses are switched while the component is inactive
    }
    if media == 0 && dir == 0 && index == 1 {
        AUX_ACTIVE.store(state != 0, Ordering::SeqCst);
    }
    count(C_ACTIVATE_BUS, 1);
    OK
}
unsafe extern "C" fn set_active(this: *mut c_void, state: u8) -> i32 {
    let o = obj::<0>(this);
    if !(*o).initialized.load(Ordering::SeqCst) {
        violation();
        return NOT_INITIALIZED;
    }
    let on = state != 0;
    if on && !(*o).set_up.load(Ordering::SeqCst) {
        violation(); // setupProcessing comes first
    }
    if !on && (*o).processing.load(Ordering::SeqCst) {
        violation(); // processing is stopped before deactivating
    }
    if (*o).active.swap(on, Ordering::SeqCst) == on {
        violation(); // the host must not repeat a state
    }
    count(if on { C_ACTIVATE } else { C_DEACTIVATE }, 1);
    OK
}

// ---- state (Gain only): component = [1][gain normalised f64 LE][bypass u8]; controller = [1][slot u32 LE] ----
const STATE_VERSION: u8 = 1;
/// The controller's own saved value (what an editor would keep: a selected preset slot), one per module copy.
static SLOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn slot(set: Option<u32>) -> u32 {
    if let Some(v) = set {
        SLOT.store(v, Ordering::SeqCst);
    }
    SLOT.load(Ordering::SeqCst)
}

unsafe fn put(stream: *mut c_void, bytes: &[u8]) -> bool {
    if stream.is_null() {
        return false;
    }
    let t = &**(stream as *mut *const StreamTable);
    let mut written = 0i32;
    (t.write)(
        stream,
        bytes.as_ptr() as *mut c_void,
        bytes.len() as i32,
        &mut written,
    ) == OK
        && written as usize == bytes.len()
}
/// Reads exactly `N` bytes and then insists that nothing follows (a longer state is not ours).
unsafe fn take<const N: usize>(stream: *mut c_void) -> Option<[u8; N]> {
    if stream.is_null() {
        return None;
    }
    let t = &**(stream as *mut *const StreamTable);
    let mut buf = [0u8; N];
    let mut got = 0i32;
    if (t.read)(stream, buf.as_mut_ptr() as *mut c_void, N as i32, &mut got) != OK
        || got as usize != N
    {
        return None;
    }
    let mut extra = [0u8; 1];
    let mut more = 0i32;
    if (t.read)(stream, extra.as_mut_ptr() as *mut c_void, 1, &mut more) != OK || more != 0 {
        return None;
    }
    Some(buf)
}
fn parse_component(b: [u8; 10]) -> Option<(f64, bool)> {
    let g = f64::from_le_bytes(b[1..9].try_into().ok()?);
    (b[0] == STATE_VERSION && (0.0..=1.0).contains(&g) && b[9] <= 1).then_some((g, b[9] == 1))
}
/// The Synth keeps a large state (2.5 MiB of a known pattern) only while `YAMAAR_TEST_BIG_STATE` is set in the process that
/// loads it, so the transfer of states larger than the shared-memory blob can be tested; otherwise it has no state.
const BIG_STATE_BYTES: usize = 2_621_440;
fn big_state_wanted() -> bool {
    std::env::var_os("YAMAAR_TEST_BIG_STATE").is_some()
}
/// With `YAMAAR_TEST_PROGRAM_STATE` set, the Synth saves and restores its selected program (the way a plug-in keeps a preset
/// choice in its state); otherwise it keeps no state, as before.
fn program_state_wanted() -> bool {
    std::env::var_os("YAMAAR_TEST_PROGRAM_STATE").is_some()
}
/// The names the Synth gives its five programs (value 0..=4 of the program parameter).
pub const PROGRAM_NAMES: [&str; 5] = ["Init", "Warm", "Bright", "Bass", "Pad"];
fn big_byte(i: usize) -> u8 {
    (i.wrapping_mul(31).wrapping_add(7) % 251) as u8
}
unsafe fn take_all(stream: *mut c_void) -> Option<Vec<u8>> {
    if stream.is_null() {
        return None;
    }
    let t = &**(stream as *mut *const StreamTable);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let mut got = 0i32;
        if (t.read)(
            stream,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as i32,
            &mut got,
        ) != OK
        {
            return None;
        }
        if got <= 0 {
            return Some(out);
        }
        out.extend_from_slice(&buf[..got as usize]);
    }
}
unsafe extern "C" fn component_get_state(this: *mut c_void, stream: *mut c_void) -> i32 {
    let o = obj::<OFF_COMP>(this);
    if (*o).kind == Kind::Synth && big_state_wanted() {
        let all: Vec<u8> = (0..BIG_STATE_BYTES).map(big_byte).collect();
        return if put(stream, &all) {
            OK
        } else {
            INTERNAL_ERROR
        };
    }
    if (*o).kind == Kind::Synth && program_state_wanted() {
        let mut b = vec![STATE_VERSION];
        b.extend_from_slice(&f64::from_bits((*o).program.load(Ordering::SeqCst)).to_le_bytes());
        return if put(stream, &b) { OK } else { INTERNAL_ERROR };
    }
    if (*o).kind != Kind::Gain {
        return NOT_IMPLEMENTED;
    }
    if crate::crashmode::blank_state() {
        return if put(stream, &[0]) {
            OK
        } else {
            INTERNAL_ERROR
        };
    }
    let g = f64::from_bits((*o).gain.load(Ordering::SeqCst)) / GAIN_RANGE;
    let mut b = vec![STATE_VERSION];
    b.extend_from_slice(&g.to_le_bytes());
    b.push((*o).bypass.load(Ordering::SeqCst) as u8);
    if put(stream, &b) {
        OK
    } else {
        INTERNAL_ERROR
    }
}
unsafe extern "C" fn component_set_state(this: *mut c_void, stream: *mut c_void) -> i32 {
    let o = obj::<OFF_COMP>(this);
    if (*o).kind == Kind::Synth && big_state_wanted() {
        return match take_all(stream) {
            Some(b)
                if b.len() == BIG_STATE_BYTES
                    && b.iter().enumerate().all(|(i, x)| *x == big_byte(i)) =>
            {
                OK
            }
            _ => INVALID_ARGUMENT,
        };
    }
    if (*o).kind == Kind::Synth && program_state_wanted() {
        return match take::<9>(stream) {
            Some(b) if b[0] == STATE_VERSION => {
                let v = f64::from_le_bytes(b[1..9].try_into().unwrap());
                if (0.0..=1.0).contains(&v) {
                    (*o).program.store(v.to_bits(), Ordering::SeqCst);
                    OK
                } else {
                    INVALID_ARGUMENT
                }
            }
            _ => INVALID_ARGUMENT,
        };
    }
    if (*o).kind != Kind::Gain {
        return NOT_IMPLEMENTED;
    }
    if crate::crashmode::blank_state() || crate::crashmode::refuses_state() {
        return INTERNAL_ERROR;
    }
    match take::<10>(stream).and_then(parse_component) {
        Some((g, byp)) => {
            (*o).gain
                .store((g * GAIN_RANGE).to_bits(), Ordering::SeqCst);
            (*o).bypass.store(byp, Ordering::SeqCst);
            OK
        }
        None => INVALID_ARGUMENT,
    }
}

static COMPONENT_TABLE: ComponentTable = ComponentTable {
    unknown: Unknown {
        query_interface: query::<0>,
        add_ref: add_ref::<0>,
        release: release::<0>,
    },
    initialize: initialize::<0>,
    terminate: terminate::<0>,
    get_controller_class_id,
    set_io_mode,
    get_bus_count,
    get_bus_info,
    get_routing_info,
    activate_bus,
    set_active,
    set_state: component_set_state,
    get_state: component_get_state,
};

unsafe extern "C" fn set_bus_arrangements(
    this: *mut c_void,
    ins: *mut u64,
    n_in: i32,
    outs: *mut u64,
    n_out: i32,
) -> i32 {
    let o = obj::<OFF_PROC>(this);
    if (*o).active.load(Ordering::SeqCst) {
        violation();
    }
    let kind = (*o).kind;
    if bus_count_of(kind, 0, 0) != n_in || bus_count_of(kind, 0, 1) != n_out {
        return INVALID_ARGUMENT;
    }
    let accepted = if (*o).fault == Fault::MonoOnly {
        MONO
    } else {
        STEREO
    };
    let all = |p: *mut u64, n: i32| (0..n as usize).all(|i| *p.add(i) == accepted);
    if all(ins, n_in) && all(outs, n_out) {
        (*o).arr_in.store(accepted, Ordering::SeqCst);
        (*o).arr_out.store(accepted, Ordering::SeqCst);
        OK
    } else {
        FALSE
    }
}
unsafe extern "C" fn get_bus_arrangement(
    this: *mut c_void,
    dir: i32,
    index: i32,
    arr: *mut u64,
) -> i32 {
    let o = obj::<OFF_PROC>(this);
    if index < 0 || index >= bus_count_of((*o).kind, 0, dir) {
        return INVALID_ARGUMENT;
    }
    *arr = if dir == 0 {
        &(*o).arr_in
    } else {
        &(*o).arr_out
    }
    .load(Ordering::SeqCst);
    OK
}
unsafe extern "C" fn can_process_sample_size(this: *mut c_void, size: i32) -> i32 {
    if size == 0 && (*obj::<OFF_PROC>(this)).fault != Fault::NoFloat {
        OK
    } else {
        FALSE
    }
}
unsafe extern "C" fn latency(this: *mut c_void) -> u32 {
    if (*obj::<OFF_PROC>(this)).kind == Kind::Latency {
        (*obj::<OFF_PROC>(this)).delay_frames.load(Ordering::SeqCst)
    } else {
        0
    }
}
/// The Latency plug-in reports a tail of 4800 frames (0.1 s at 48 kHz); every other plug-in reports none.
unsafe extern "C" fn tail(this: *mut c_void) -> u32 {
    if (*obj::<OFF_PROC>(this)).kind == Kind::Latency {
        4800
    } else {
        0
    }
}

unsafe extern "C" fn setup_processing(this: *mut c_void, setup: *mut c_void) -> i32 {
    let o = obj::<OFF_PROC>(this);
    if !(*o).initialized.load(Ordering::SeqCst) || (*o).active.load(Ordering::SeqCst) {
        violation();
        return NOT_INITIALIZED;
    }
    if (*o).fault == Fault::SetupFails {
        return INTERNAL_ERROR;
    }
    let s = &*(setup as *const ProcessSetup);
    if s.symbolic_sample_size != 0
        || s.max_samples_per_block <= 0
        || s.sample_rate.is_nan()
        || s.sample_rate <= 0.0
    {
        return INVALID_ARGUMENT;
    }
    if std::env::var_os("YAMAAR_TEST_ECHO").is_some() {
        ECHO.store(true, Ordering::SeqCst); // set for a worker process, which cannot be reached through `yamaar_test_echo`
    }
    SETUP_RATE.store(s.sample_rate.to_bits(), Ordering::SeqCst);
    SETUP_BLOCK.store(s.max_samples_per_block as i64, Ordering::SeqCst);
    SETUP_MODE.store(s.process_mode as i64, Ordering::SeqCst);
    (*o).set_up.store(true, Ordering::SeqCst);
    (*o).max_block
        .store(s.max_samples_per_block as i64, Ordering::SeqCst);
    *(*o).delay.get() = vec![0.0; 2 * (MAX_DELAY as usize + 1)];
    (*o).delay_pos.store(0, Ordering::SeqCst);
    count(C_SETUP, 1);
    OK
}
unsafe extern "C" fn set_processing(this: *mut c_void, state: u8) -> i32 {
    let o = obj::<OFF_PROC>(this);
    let on = state != 0;
    if !(*o).active.load(Ordering::SeqCst) {
        violation();
        return NOT_INITIALIZED;
    }
    if (*o).processing.swap(on, Ordering::SeqCst) == on {
        violation();
    }
    count(
        if on {
            C_PROCESSING_ON
        } else {
            C_PROCESSING_OFF
        },
        1,
    );
    OK
}

unsafe extern "C" fn process(this: *mut c_void, data: *mut c_void) -> i32 {
    let o = obj::<OFF_PROC>(this);
    let d = &*(data as *const ProcessData);
    crate::crashmode::on_process();
    count(C_PROCESS, 1);
    if !(*o).processing.load(Ordering::SeqCst) || !(*o).active.load(Ordering::SeqCst) {
        violation();
        return NOT_INITIALIZED;
    }
    let n = d.num_samples as usize;
    if d.num_samples < 0
        || d.num_samples as i64 > (*o).max_block.load(Ordering::SeqCst)
        || d.symbolic_sample_size != 0
        || d.num_outputs < 1
        || d.outputs.is_null()
    {
        violation();
        return INVALID_ARGUMENT;
    }
    if (*o).fault == Fault::ProcessFails {
        return INTERNAL_ERROR;
    }
    let out = &mut *d.outputs;
    let outs = std::slice::from_raw_parts(out.channel_buffers32, out.num_channels as usize);
    let input = if d.num_inputs > 0 && !d.inputs.is_null() && (*d.inputs).num_channels > 0 {
        Some(&*d.inputs)
    } else {
        None
    };
    let ins: &[*mut f32] = match input {
        Some(i) => std::slice::from_raw_parts(i.channel_buffers32, i.num_channels as usize),
        None => &[],
    };
    let all = (1u64 << outs.len()) - 1;
    match (*o).fault {
        Fault::GarbageSilent => {
            for c in outs {
                std::slice::from_raw_parts_mut(*c, n).fill(0.5);
            }
            out.silence_flags = all;
            return OK;
        }
        Fault::NanOutput => {
            for c in outs {
                std::slice::from_raw_parts_mut(*c, n).fill(f32::NAN);
            }
            return OK;
        }
        _ => {}
    }
    match (*o).kind {
        Kind::Gain => {
            // parameter changes of this block: (frame, parameter id, normalised value), applied in frame order
            let mut ev = [(0i32, 0u32, 0f64); 256];
            let mut ne = 0;
            let changes = d.input_parameter_changes;
            if !changes.is_null() {
                let t = *(changes as *mut *const ChangesTable);
                for qi in 0..((*t).get_parameter_count)(changes) {
                    let q = ((*t).get_parameter_data)(changes, qi);
                    if q.is_null() {
                        continue;
                    }
                    let qt = *(q as *mut *const QueueTable);
                    let id = ((*qt).get_parameter_id)(q);
                    for pi in 0..((*qt).get_point_count)(q) {
                        let (mut off, mut val) = (0i32, 0f64);
                        if ((*qt).get_point)(q, pi, &mut off, &mut val) == OK && ne < ev.len() {
                            ev[ne] = (off, id, val);
                            ne += 1;
                        }
                    }
                }
            }
            ev[..ne].sort_unstable_by_key(|e| e.0);
            let (gain0, byp0) = (
                f64::from_bits((*o).gain.load(Ordering::Relaxed)),
                (*o).bypass.load(Ordering::Relaxed),
            );
            let mut peak = 0.0f32;
            let (mut gain_end, mut byp_end) = (gain0, byp0);
            for (c, dst) in outs.iter().enumerate() {
                let dst = std::slice::from_raw_parts_mut(*dst, n);
                let src = ins.get(c).map(|s| std::slice::from_raw_parts(*s, n));
                let (mut gain, mut byp, mut next) = (gain0, byp0, 0usize);
                for (i, d) in dst.iter_mut().enumerate() {
                    while next < ne && ev[next].0 <= i as i32 {
                        match ev[next].1 {
                            P_GAIN => gain = ev[next].2 * GAIN_RANGE,
                            P_BYPASS => byp = ev[next].2 >= 0.5,
                            _ => {}
                        }
                        next += 1;
                    }
                    let x = src.map_or(0.0, |s| s[i]);
                    *d = if byp { x } else { x * gain as f32 };
                    peak = peak.max(d.abs());
                }
                gain_end = gain;
                byp_end = byp;
            }
            if n == 0 {
                // A parameter flush: VST3 reserves a `process` call with no frames for handing over parameter changes alone.
                // There is no frame to apply them at, so each queue's points are taken as they stand. Without this the host
                // could not give the plug-in a value while nothing plays.
                for (_, id, v) in &ev[..ne] {
                    match *id {
                        P_GAIN => gain_end = *v * GAIN_RANGE,
                        P_BYPASS => byp_end = *v >= 0.5,
                        _ => {}
                    }
                }
            }
            (*o).gain.store(gain_end.to_bits(), Ordering::Relaxed);
            (*o).bypass.store(byp_end, Ordering::Relaxed);
            if let Some(i) = input {
                if i.silence_flags & ((1u64 << ins.len()) - 1) == (1u64 << ins.len()) - 1 {
                    out.silence_flags = all; // silent in, silent out
                }
            }
            // the output level goes back to the host as an output parameter
            let outc = d.output_parameter_changes;
            if !outc.is_null() {
                let t = *(outc as *mut *const ChangesTable);
                let id = P_LEVEL;
                let mut idx = 0i32;
                let q = ((*t).add_parameter_data)(outc, &id, &mut idx);
                if !q.is_null() {
                    let qt = *(q as *mut *const QueueTable);
                    ((*qt).add_point)(q, 0, peak.min(1.0) as f64, &mut idx);
                }
            }
        }
        Kind::Latency => {
            if let Some(v) = last_param(d, P_DELAY) {
                (*o).delay_frames.store(delay_of(v), Ordering::SeqCst);
            }
            let delay = ((*o).delay_frames.load(Ordering::SeqCst) as usize).min(MAX_DELAY as usize);
            let line = &mut *(*o).delay.get();
            // one longer than the longest delay, so that a delay of MAX_DELAY reads an older sample than the one just written
            let len = MAX_DELAY as usize + 1;
            let start = (*o).delay_pos.load(Ordering::Relaxed);
            for (c, dst) in outs.iter().enumerate() {
                let dst = std::slice::from_raw_parts_mut(*dst, n);
                let src = ins.get(c).map(|s| std::slice::from_raw_parts(*s, n));
                let ring = &mut line[c * len..(c + 1) * len];
                let mut pos = start;
                for (i, d) in dst.iter_mut().enumerate() {
                    ring[pos] = src.map_or(0.0, |s| s[i]);
                    *d = ring[(pos + len - delay) % len];
                    pos = (pos + 1) % len;
                }
            }
            (*o).delay_pos.store((start + n) % len, Ordering::Relaxed);
        }
        Kind::Ducker => {
            // the key is the second input bus; absent or inactive means no ducking (and is counted)
            let key = if d.num_inputs > 1 && !d.inputs.is_null() {
                let k = &*d.inputs.add(1);
                (k.num_channels > 0 && !k.channel_buffers32.is_null()).then_some(k)
            } else {
                None
            };
            let mut keys: [&[f32]; 2] = [&[], &[]];
            if let Some(k) = key {
                count(C_KEY_BLOCKS, 1);
                let chans =
                    std::slice::from_raw_parts(k.channel_buffers32, k.num_channels as usize);
                for (slot, c) in keys.iter_mut().zip(chans) {
                    *slot = std::slice::from_raw_parts(*c, n);
                }
            } else {
                count(C_NO_KEY_BLOCKS, 1);
            }
            if let Some(v) = last_param(d, P_DEPTH) {
                DEPTH.store(v.to_bits(), Ordering::Relaxed);
            }
            let depth = f64::from_bits(DEPTH.load(Ordering::Relaxed)) as f32;
            // sample-accurate: a frame is ducked when the key is loud on that very frame (so the tests can measure alignment)
            for (c, dst) in outs.iter().enumerate() {
                let dst = std::slice::from_raw_parts_mut(*dst, n);
                let src = ins.get(c).map(|s| std::slice::from_raw_parts(*s, n));
                for (i, d) in dst.iter_mut().enumerate() {
                    let loud = keys
                        .iter()
                        .any(|k| k.get(i).is_some_and(|v| v.abs() > 0.05));
                    let gain = if loud { 1.0 - 0.9 * depth } else { 1.0 };
                    *d = src.map_or(0.0, |s| s[i]) * gain;
                }
            }
        }
        Kind::Synth => {
            let silent = render_synth(o, d, outs, n);
            if silent {
                out.silence_flags = all;
            }
        }
    }
    OK
}

/// The last value the host sent for a parameter in this block (any frame), if any.
unsafe fn last_param(d: &ProcessData, id: u32) -> Option<f64> {
    let changes = d.input_parameter_changes;
    if changes.is_null() {
        return None;
    }
    let t = *(changes as *mut *const ChangesTable);
    let mut found = None;
    for qi in 0..((*t).get_parameter_count)(changes) {
        let q = ((*t).get_parameter_data)(changes, qi);
        if q.is_null() {
            continue;
        }
        let qt = *(q as *mut *const QueueTable);
        if ((*qt).get_parameter_id)(q) != id {
            continue;
        }
        for pi in 0..((*qt).get_point_count)(q) {
            let (mut off, mut val) = (0i32, 0f64);
            if ((*qt).get_point)(q, pi, &mut off, &mut val) == OK {
                found = Some(val);
            }
        }
    }
    found
}
fn delay_of(normalised: f64) -> u32 {
    (normalised.clamp(0.0, 1.0) * MAX_DELAY as f64).round() as u32
}

// ---- the Synth: sound only from notes ----
const VOICES: usize = 16;
const RELEASE_FRAMES: f32 = 64.0;
#[derive(Clone, Copy)]
struct Voice {
    on: bool,
    releasing: bool,
    id: i32,
    channel: i16,
    pitch: i16,
    gain: f32,
    phase: f64,
    env: f32,
    /// Polyphonic key pressure (0..1).
    press: f32,
}
impl Voice {
    const OFF: Voice = Voice {
        on: false,
        releasing: false,
        id: -1,
        channel: 0,
        pitch: 0,
        gain: 0.0,
        phase: 0.0,
        env: 0.0,
        press: 0.0,
    };
}

/// What the Synth received (read by the tests): 0 note-on count, 1 note-off count, then the last note-on (2 channel,
/// 3 pitch, 4 velocity x 127 rounded, 5 sample offset, 6 note id) and the last note-off (7 channel, 8 pitch, 9 note id,
/// 10 offset), 11 most events in one block, 12 note-ons that found their note already sounding.
/// 13 pitch-bend parameter points received, 14 offset of the last one, 15 poly-pressure events, 16 their pitch, 17 pressure x 127,
/// 18 offset, 19 mod-wheel points, 20 channel-pressure points, 21 program points, 22 offset of the last one.
static EV: [AtomicI64; 23] = [const { AtomicI64::new(0) }; 23];
static ECHO: AtomicBool = AtomicBool::new(false);
pub fn event_value(i: usize) -> i64 {
    EV.get(i).map_or(-1, |v| v.load(Ordering::SeqCst))
}
/// While on, every note the Synth receives is also added to its output list, one octave up.
pub fn set_echo(on: bool) {
    ECHO.store(on, Ordering::SeqCst);
}

unsafe fn render_synth(o: *mut Obj, d: &ProcessData, outs: &[*mut f32], n: usize) -> bool {
    let rate = f64::from_bits(SETUP_RATE.load(Ordering::SeqCst));
    let voices = &mut *(*o).voices.get();
    let list = d.input_events;
    let count = if list.is_null() {
        0
    } else {
        ((**(list as *mut *const EventListTable)).get_event_count)(list) as usize
    };
    EV[11].fetch_max(count as i64, Ordering::SeqCst);
    let fetch = |i: usize| -> Option<Event> {
        let t = &**(list as *mut *const EventListTable);
        let mut e = std::mem::MaybeUninit::<Event>::zeroed();
        ((t.get_event)(list, i as i32, e.as_mut_ptr()) == OK).then(|| e.assume_init())
    };
    // parameter points of the block (frame, id, value), in frame order
    let mut pts = [(0i32, 0u32, 0f64); 32];
    let mut np = 0;
    let changes = d.input_parameter_changes;
    if !changes.is_null() {
        let t = *(changes as *mut *const ChangesTable);
        for qi in 0..((*t).get_parameter_count)(changes) {
            let q = ((*t).get_parameter_data)(changes, qi);
            if q.is_null() {
                continue;
            }
            let qt = *(q as *mut *const QueueTable);
            let id = ((*qt).get_parameter_id)(q);
            for pi in 0..((*qt).get_point_count)(q) {
                let (mut off, mut val) = (0i32, 0f64);
                if ((*qt).get_point)(q, pi, &mut off, &mut val) == OK && np < pts.len() {
                    pts[np] = (off, id, val);
                    np += 1;
                }
            }
        }
    }
    pts[..np].sort_by_key(|e| e.0);
    let mut pnext = 0usize;
    let mut next = 0usize;
    let mut last_offset = 0i32;
    let mut any = false;
    for frame in 0..n {
        while next < count {
            let Some(e) = fetch(next) else {
                violation();
                next = count;
                break;
            };
            if e.sample_offset > frame as i32 {
                break;
            }
            next += 1;
            // protocol checks: ascending, inside the block, bus 0, sane note numbers
            if e.sample_offset < last_offset
                || e.sample_offset < 0
                || e.sample_offset as usize >= n
                || e.bus_index != 0
                || !(0..16).contains(&e.channel())
                || !(0..128).contains(&e.pitch())
                || !(0.0..=1.0).contains(&e.velocity())
                || !(e.kind <= 1 || e.kind == 3)
            {
                violation();
                continue;
            }
            last_offset = e.sample_offset;
            let echo = ECHO.load(Ordering::SeqCst) && !d.output_events.is_null();
            if e.kind == 3 {
                // polyphonic key pressure: pressure f32 @4 (read as `velocity`), note id @8
                EV[15].fetch_add(1, Ordering::SeqCst);
                for (k, v) in [
                    (16, e.pitch() as i64),
                    (17, (e.velocity() * 127.0).round() as i64),
                    (18, e.sample_offset as i64),
                ] {
                    EV[k].store(v, Ordering::SeqCst);
                }
                for v in voices.iter_mut().filter(|v| v.on && !v.releasing) {
                    if v.id == e.note_id() {
                        v.press = e.velocity();
                    }
                }
                continue;
            }
            if e.kind == 0 {
                EV[0].fetch_add(1, Ordering::SeqCst);
                for (k, v) in [
                    (2, e.channel() as i64),
                    (3, e.pitch() as i64),
                    (4, (e.velocity() * 127.0).round() as i64),
                    (5, e.sample_offset as i64),
                    (6, e.note_id() as i64),
                ] {
                    EV[k].store(v, Ordering::SeqCst);
                }
                if voices.iter().any(|v| {
                    v.on && !v.releasing && v.channel == e.channel() && v.pitch == e.pitch()
                }) {
                    EV[12].fetch_add(1, Ordering::SeqCst);
                    violation(); // the host must end the old note first
                }
                let slot = voices.iter().position(|v| !v.on).unwrap_or(0);
                voices[slot] = Voice {
                    on: true,
                    releasing: false,
                    id: e.note_id(),
                    channel: e.channel(),
                    pitch: e.pitch(),
                    gain: e.velocity() * 0.25,
                    phase: 0.0,
                    env: 1.0,
                    press: 0.0,
                };
            } else {
                EV[1].fetch_add(1, Ordering::SeqCst);
                for (k, v) in [
                    (7, e.channel() as i64),
                    (8, e.pitch() as i64),
                    (9, e.note_id() as i64),
                    (10, e.sample_offset as i64),
                ] {
                    EV[k].store(v, Ordering::SeqCst);
                }
                for v in voices.iter_mut().filter(|v| v.on && !v.releasing) {
                    let hit = if e.note_id() >= 0 {
                        v.id == e.note_id()
                    } else {
                        v.channel == e.channel() && v.pitch == e.pitch()
                    };
                    if hit {
                        v.releasing = true;
                    }
                }
            }
            if echo {
                let mut copy = e;
                copy.set_pitch((e.pitch() + 12).min(127));
                let t = &**(d.output_events as *mut *const EventListTable);
                (t.add_event)(d.output_events, &mut copy);
            }
        }
        // controller-driven parameters take effect at their own frame
        while pnext < np && pts[pnext].0 <= frame as i32 {
            let (off, id, val) = pts[pnext];
            pnext += 1;
            // with the echo on, the plug-in writes what it was given back as MIDI on its event output (the way a real plug-in
            // reports a CC, bend, pressure or program change): `kLegacyMIDICCOutEvent`
            if ECHO.load(Ordering::SeqCst) && !d.output_events.is_null() {
                let ev = match id {
                    P_MOD => Some(Event::legacy_cc_out(
                        off,
                        0,
                        1,
                        (val * 127.0).round() as i8,
                        0,
                    )),
                    P_BEND => {
                        let v = (val * 16383.0).round() as i32;
                        Some(Event::legacy_cc_out(
                            off,
                            0,
                            129,
                            (v & 0x7f) as i8,
                            (v >> 7) as i8,
                        ))
                    }
                    P_PRESS => Some(Event::legacy_cc_out(
                        off,
                        0,
                        128,
                        (val * 127.0).round() as i8,
                        0,
                    )),
                    P_PROGRAM => Some(Event::legacy_cc_out(
                        off,
                        0,
                        130,
                        (val * 4.0).round() as i8,
                        0,
                    )),
                    _ => None,
                };
                if let Some(mut ev) = ev {
                    let t = &**(d.output_events as *mut *const EventListTable);
                    (t.add_event)(d.output_events, &mut ev);
                }
            }
            match id {
                P_BEND => {
                    (*o).bend.store(val.to_bits(), Ordering::Relaxed);
                    EV[13].fetch_add(1, Ordering::SeqCst);
                    EV[14].store(off as i64, Ordering::SeqCst);
                }
                P_MOD => {
                    (*o).modw.store(val.to_bits(), Ordering::Relaxed);
                    EV[19].fetch_add(1, Ordering::SeqCst);
                }
                P_PROGRAM => {
                    (*o).program.store(val.to_bits(), Ordering::Relaxed);
                    EV[21].fetch_add(1, Ordering::SeqCst);
                    EV[22].store(off as i64, Ordering::SeqCst);
                }
                P_PRESS => {
                    (*o).press.store(val.to_bits(), Ordering::Relaxed);
                    EV[20].fetch_add(1, Ordering::SeqCst);
                }
                _ => {}
            }
        }
        let bend = f64::from_bits((*o).bend.load(Ordering::Relaxed));
        let modw = f64::from_bits((*o).modw.load(Ordering::Relaxed));
        let press = f64::from_bits((*o).press.load(Ordering::Relaxed));
        // +-2 semitones for the bend; the mod wheel lowers the level, channel pressure raises it
        let bend_ratio = 2f64.powf((bend - 0.5) * 4.0 / 12.0);
        let level = ((1.0 - 0.5 * modw) * (1.0 + press)) as f32;
        let mut sum = 0.0f32;
        for v in voices.iter_mut().filter(|v| v.on) {
            let freq = 440.0 * 2f64.powf((v.pitch as f64 - 69.0) / 12.0) * bend_ratio;
            sum += (v.phase * std::f64::consts::TAU).sin() as f32
                * v.gain
                * v.env
                * level
                * (1.0 + v.press);
            v.phase = (v.phase + freq / rate).fract();
            if v.releasing {
                v.env -= 1.0 / RELEASE_FRAMES;
                if v.env <= 0.0 {
                    *v = Voice::OFF;
                }
            }
        }
        any |= sum != 0.0;
        for c in outs {
            *c.add(frame) = sum;
        }
    }
    !any
}

static PROCESSOR_TABLE: ProcessorTable = ProcessorTable {
    unknown: Unknown {
        query_interface: query::<OFF_PROC>,
        add_ref: add_ref::<OFF_PROC>,
        release: release::<OFF_PROC>,
    },
    set_bus_arrangements,
    get_bus_arrangement,
    can_process_sample_size,
    get_latency_samples: latency,
    setup_processing,
    set_processing,
    process,
    get_tail_samples: tail,
};

pub const P_GAIN: u32 = 100;
pub const P_BYPASS: u32 = 101;
pub const P_LEVEL: u32 = 102;
/// The Synth's controller-driven parameters (reached through `IMidiMapping`).
pub const P_BEND: u32 = 300;
pub const P_MOD: u32 = 301;
pub const P_PRESS: u32 = 302;
/// The Synth's program selector (`kIsProgramChange`, 4 steps = programs 0..=4 map to 0, 1/4 ... 1).
pub const P_PROGRAM: u32 = 303;
/// The Ducker's depth (how far the key turns the input down, 0..1, default 1).
pub const P_DEPTH: u32 = 400;
const GAIN_RANGE: f64 = 2.0;

/// Parameters of the Gain plug-in: gain (0..2, default 0.5), bypass switch, output level (read-only meter).
fn params_of(kind: Kind) -> &'static [u32] {
    match kind {
        Kind::Gain => &[P_GAIN, P_BYPASS, P_LEVEL],
        Kind::Latency => &[P_DELAY],
        Kind::Synth => &[P_BEND, P_MOD, P_PRESS, P_PROGRAM],
        Kind::Ducker => &[P_DEPTH],
    }
}
unsafe extern "C" fn ctrl_set_component_state(this: *mut c_void, stream: *mut c_void) -> i32 {
    let o = obj::<OFF_CTRL>(this);
    if (*o).kind != Kind::Gain {
        return NOT_IMPLEMENTED;
    }
    match take::<10>(stream).and_then(parse_component) {
        Some((g, byp)) => {
            (*o).ctrl_gain.store(g.to_bits(), Ordering::SeqCst);
            (*o).ctrl_bypass
                .store((byp as u8 as f64).to_bits(), Ordering::SeqCst);
            OK
        }
        None => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn ctrl_get_state(this: *mut c_void, stream: *mut c_void) -> i32 {
    if (*obj::<OFF_CTRL>(this)).kind != Kind::Gain {
        return NOT_IMPLEMENTED;
    }
    let mut b = vec![STATE_VERSION];
    b.extend_from_slice(&slot(None).to_le_bytes());
    if put(stream, &b) {
        OK
    } else {
        INTERNAL_ERROR
    }
}
unsafe extern "C" fn ctrl_set_state(this: *mut c_void, stream: *mut c_void) -> i32 {
    if (*obj::<OFF_CTRL>(this)).kind != Kind::Gain {
        return NOT_IMPLEMENTED;
    }
    match take::<5>(stream) {
        Some(b) if b[0] == STATE_VERSION => {
            slot(Some(u32::from_le_bytes([b[1], b[2], b[3], b[4]])));
            OK
        }
        _ => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn ctrl_count(this: *mut c_void) -> i32 {
    params_of((*obj::<OFF_CTRL>(this)).kind).len() as i32
}
unsafe extern "C" fn ctrl_info(this: *mut c_void, index: i32, info: *mut c_void) -> i32 {
    let Some(id) = params_of((*obj::<OFF_CTRL>(this)).kind)
        .get(index as usize)
        .copied()
    else {
        return INVALID_ARGUMENT;
    };
    let i = &mut *(info as *mut ParameterInfo);
    i.id = id;
    i.title = [0; 128];
    i.short_title = [0; 128];
    i.units = [0; 128];
    let (title, units, steps, default, flags) = match id {
        P_GAIN => ("Gain", "x", 0, 0.25, 1),
        P_BYPASS => ("Bypass", "", 1, 0.0, 1 | (1 << 16)),
        P_DELAY => ("Delay", "frames", MAX_DELAY as i32, 0.5, 1),
        P_BEND => ("Pitch Bend", "", 0, 0.5, 1),
        P_MOD => ("Mod Wheel", "", 0, 0.0, 1),
        P_PRESS => ("Pressure", "", 0, 0.0, 1),
        P_PROGRAM => ("Program", "", 4, 0.0, 1 | (1 << 15)),
        P_DEPTH => ("Depth", "", 0, 1.0, 1),
        _ => ("Output Level", "", 0, 0.0, 2),
    };
    crate::put16(&mut i.title, title);
    crate::put16(&mut i.short_title, &title[..title.len().min(4)]);
    crate::put16(&mut i.units, units);
    i.step_count = steps;
    i.default_normalized = default;
    i.unit_id = 0;
    i.flags = flags;
    OK
}
fn known(o: *mut Obj, id: u32) -> bool {
    params_of(unsafe { (*o).kind }).contains(&id)
}
unsafe extern "C" fn ctrl_to_plain(this: *mut c_void, id: u32, v: f64) -> f64 {
    if id == P_GAIN && known(obj::<OFF_CTRL>(this), id) {
        v * GAIN_RANGE
    } else if id == P_DELAY && known(obj::<OFF_CTRL>(this), id) {
        delay_of(v) as f64
    } else {
        v
    }
}
unsafe extern "C" fn ctrl_to_normalized(this: *mut c_void, id: u32, v: f64) -> f64 {
    if id == P_GAIN && known(obj::<OFF_CTRL>(this), id) {
        v / GAIN_RANGE
    } else if id == P_DELAY && known(obj::<OFF_CTRL>(this), id) {
        v / MAX_DELAY as f64
    } else {
        v
    }
}
unsafe extern "C" fn ctrl_to_string(this: *mut c_void, id: u32, v: f64, out: *mut u16) -> i32 {
    if !known(obj::<OFF_CTRL>(this), id) {
        return INVALID_ARGUMENT;
    }
    let text = match id {
        P_GAIN => format!("{:.2} x", v * GAIN_RANGE),
        P_BYPASS => (if v >= 0.5 { "On" } else { "Off" }).to_string(),
        P_DELAY => format!("{} frames", delay_of(v)),
        P_PROGRAM => PROGRAM_NAMES[((v * 4.0).round().clamp(0.0, 4.0)) as usize].to_string(),
        _ => format!("{:.3}", v),
    };
    crate::put16(&mut *(out as *mut [u16; 128]), &text);
    OK
}
unsafe extern "C" fn ctrl_from_string(_: *mut c_void, _: u32, _: *const u16, _: *mut f64) -> i32 {
    NOT_IMPLEMENTED
}
unsafe extern "C" fn ctrl_get(this: *mut c_void, id: u32) -> f64 {
    let o = obj::<OFF_CTRL>(this);
    match id {
        P_GAIN => f64::from_bits((*o).ctrl_gain.load(Ordering::SeqCst)),
        P_BYPASS => f64::from_bits((*o).ctrl_bypass.load(Ordering::SeqCst)),
        P_DELAY => f64::from_bits((*o).ctrl_delay.load(Ordering::SeqCst)),
        P_BEND => f64::from_bits((*o).bend.load(Ordering::SeqCst)),
        P_MOD => f64::from_bits((*o).modw.load(Ordering::SeqCst)),
        P_PRESS => f64::from_bits((*o).press.load(Ordering::SeqCst)),
        P_PROGRAM => f64::from_bits((*o).program.load(Ordering::SeqCst)),
        P_DEPTH => f64::from_bits((*o).ctrl_depth.load(Ordering::SeqCst)),
        _ => 0.0,
    }
}
unsafe extern "C" fn ctrl_set(this: *mut c_void, id: u32, v: f64) -> i32 {
    let o = obj::<OFF_CTRL>(this);
    if !known(o, id) || id == P_LEVEL {
        return INVALID_ARGUMENT;
    }
    let v = v.clamp(0.0, 1.0);
    if id == P_DELAY {
        // the controller changes the delay and tells the host, as an editor would (control thread)
        let frames = delay_of(v);
        (*o).ctrl_delay.store(v.to_bits(), Ordering::SeqCst);
        if (*o).delay_frames.swap(frames, Ordering::SeqCst) != frames {
            editor_restart(RESTART_LATENCY_CHANGED);
        }
        return OK;
    }
    let slot = match id {
        P_GAIN => &(*o).ctrl_gain,
        P_BEND => &(*o).bend,
        P_MOD => &(*o).modw,
        P_PRESS => &(*o).press,
        P_PROGRAM => &(*o).program,
        P_DEPTH => &(*o).ctrl_depth,
        _ => &(*o).ctrl_bypass,
    };
    slot.store(v.to_bits(), Ordering::SeqCst);
    OK
}

/// The host's handler as the plug-in's editor would use it (one per module copy; tests keep one instance per module).
static HANDLER: std::sync::atomic::AtomicPtr<c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
unsafe extern "C" fn ctrl_handler(_: *mut c_void, handler: *mut c_void) -> i32 {
    if !handler.is_null() {
        let u = *(handler as *mut *const Unknown);
        ((*u).add_ref)(handler);
    }
    let old = HANDLER.swap(handler, Ordering::SeqCst);
    if !old.is_null() {
        let u = *(old as *mut *const Unknown);
        ((*u).release)(old);
    }
    OK
}
/// The editor moves a parameter: begin, perform, end on the host's handler.
pub fn editor_edit(id: u32, value: f64) -> i32 {
    let h = HANDLER.load(Ordering::SeqCst);
    if h.is_null() {
        return -100;
    }
    unsafe {
        let t = *(h as *mut *const HandlerTable);
        ((*t).begin_edit)(h, id);
        let r = ((*t).perform_edit)(h, id, value);
        ((*t).end_edit)(h, id);
        r
    }
}
/// Tells the host the latency changed (`restartComponent`).
pub fn editor_restart(flags: i32) -> i32 {
    let h = HANDLER.load(Ordering::SeqCst);
    if h.is_null() {
        return -100;
    }
    unsafe {
        let t = *(h as *mut *const HandlerTable);
        ((*t).restart_component)(h, flags)
    }
}
/// The Gain plug-in offers an editor (`editor.rs`); the others have none.
unsafe extern "C" fn ctrl_view(this: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void {
    let o = obj::<OFF_CTRL>(this);
    let wants_editor = !name.is_null() && std::ffi::CStr::from_ptr(name).to_bytes() == b"editor";
    if (*o).kind != Kind::Gain || !wants_editor {
        return std::ptr::null_mut();
    }
    crate::editor::new_view(this)
}

/// The controller's own gain value (normalised), read by the editor.
pub unsafe fn controller_gain(controller: *mut c_void) -> f64 {
    ctrl_get(controller, P_GAIN)
}
/// The editor sets the controller's gain (as the plug-in's own GUI would).
pub unsafe fn set_controller_gain(controller: *mut c_void, v: f64) {
    ctrl_set(controller, P_GAIN, v);
}

static CONTROLLER_TABLE: ControllerTable = ControllerTable {
    unknown: Unknown {
        query_interface: query::<OFF_CTRL>,
        add_ref: add_ref::<OFF_CTRL>,
        release: release::<OFF_CTRL>,
    },
    initialize: initialize::<OFF_CTRL>,
    terminate: terminate::<OFF_CTRL>,
    set_component_state: ctrl_set_component_state,
    set_state: ctrl_set_state,
    get_state: ctrl_get_state,
    get_parameter_count: ctrl_count,
    get_parameter_info: ctrl_info,
    get_param_string_by_value: ctrl_to_string,
    get_param_value_by_string: ctrl_from_string,
    normalized_to_plain: ctrl_to_plain,
    plain_to_normalized: ctrl_to_normalized,
    get_normalized: ctrl_get,
    set_normalized: ctrl_set,
    set_component_handler: ctrl_handler,
    create_view: ctrl_view,
};

unsafe extern "C" fn connect(_: *mut c_void, other: *mut c_void) -> i32 {
    if other.is_null() {
        return INVALID_ARGUMENT;
    }
    count(C_CONNECT, 1);
    OK
}
unsafe extern "C" fn disconnect(_: *mut c_void, other: *mut c_void) -> i32 {
    if other.is_null() {
        return INVALID_ARGUMENT;
    }
    count(C_DISCONNECT, 1);
    OK
}
unsafe extern "C" fn notify(_: *mut c_void, _: *mut c_void) -> i32 {
    NOT_IMPLEMENTED
}

/// `IMidiMapping` of the Synth: mod wheel (CC 1) -> Mod Wheel, channel pressure -> Pressure, pitch bend -> Pitch Bend, on every
/// channel of bus 0. Everything else (the sustain pedal, other CCs) is deliberately not mapped.
unsafe extern "C" fn map_assignment(
    _: *mut c_void,
    bus: i32,
    ch: i16,
    ctrl: i16,
    id: *mut u32,
) -> i32 {
    if bus != 0 || !(0..16).contains(&ch) || id.is_null() {
        return INVALID_ARGUMENT;
    }
    *id = match ctrl {
        1 => P_MOD,
        128 => P_PRESS,
        129 => P_BEND,
        _ => return 1, // kResultFalse
    };
    OK
}
static MIDI_MAP_TABLE: MidiMapTable = MidiMapTable {
    unknown: Unknown {
        query_interface: query::<OFF_MAP>,
        add_ref: add_ref::<OFF_MAP>,
        release: release::<OFF_MAP>,
    },
    get_assignment: map_assignment,
};

static CONNECTION_TABLE: ConnectionTable = ConnectionTable {
    unknown: Unknown {
        query_interface: query::<OFF_CONN>,
        add_ref: add_ref::<OFF_CONN>,
        release: release::<OFF_CONN>,
    },
    connect,
    disconnect,
    notify,
};

/// The factory creates the object, asks it for the interface the host wanted and gives up its own reference.
pub unsafe fn create_for_host(
    kind: Kind,
    role: Role,
    fault: Fault,
    iid: *const u8,
    out: *mut *mut c_void,
) -> i32 {
    match fault {
        Fault::CreateFails => return INTERNAL_ERROR,
        Fault::NullObject => {
            *out = std::ptr::null_mut();
            return OK;
        }
        _ => {}
    }
    let o = create(kind, role, fault);
    let first = o.cast::<c_void>();
    let r = if role == Role::ControllerOnly {
        query::<OFF_CTRL>(o.cast::<u8>().add(OFF_CTRL).cast(), iid, out)
    } else {
        query::<0>(first, iid, out)
    };
    // drop the creation reference: the host owns what `query` handed out
    release::<0>(first);
    r
}
