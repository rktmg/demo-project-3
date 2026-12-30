//! Test plug-in module for the hosting tests (the original's `Tests/TestPlugins`): a VST3 module written with no SDK and no
//! crate, exporting `ModuleEntry`, `ModuleExit` and `GetPluginFactory` and three classes - a gain effect, a latency effect
//! and a synth. It declares the C ABI on its own (it is the "plug-in side", so it must not share code with the host).
//! CP09b: the factory and the class records (CP09a) and, step by step, the instance (`plugin.rs`).
//! NOT a real third-party plug-in: a host that passes against it has been checked against our reading of the interface only.

use std::ffi::{c_char, c_void};

#[cfg_attr(windows, allow(dead_code))] // the run loop of Linux hosts
mod abi;
mod crashmode;
#[cfg_attr(windows, path = "editor_win.rs")]
mod editor;
#[cfg_attr(windows, allow(dead_code))] // what only the X11 editor uses
mod plugin;
use abi::*;
use plugin::{Fault, Kind, Role};

#[repr(C)]
struct FactoryTable {
    unknown: Unknown,
    get_factory_info: unsafe extern "C" fn(*mut c_void, *mut FactoryInfo) -> i32,
    count_classes: unsafe extern "C" fn(*mut c_void) -> i32,
    get_class_info: unsafe extern "C" fn(*mut c_void, i32, *mut ClassInfo) -> i32,
    create_instance:
        unsafe extern "C" fn(*mut c_void, *const u8, *const u8, *mut *mut c_void) -> i32,
    get_class_info2: unsafe extern "C" fn(*mut c_void, i32, *mut ClassInfo2) -> i32,
    get_class_info_unicode: unsafe extern "C" fn(*mut c_void, i32, *mut ClassInfoW) -> i32,
    set_host_context: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32,
}
#[repr(C)]
struct FactoryObject {
    table: &'static FactoryTable,
}
// SAFETY: the object is immutable.
unsafe impl Sync for FactoryObject {}
#[repr(C)]
struct FactoryInfo {
    vendor: [c_char; 64],
    url: [c_char; 256],
    email: [c_char; 128],
    flags: i32,
}
#[repr(C)]
struct ClassInfo {
    cid: [u8; 16],
    cardinality: i32,
    category: [c_char; 32],
    name: [c_char; 64],
}
#[repr(C)]
struct ClassInfo2 {
    cid: [u8; 16],
    cardinality: i32,
    category: [c_char; 32],
    name: [c_char; 64],
    class_flags: u32,
    sub_categories: [c_char; 128],
    vendor: [c_char; 64],
    version: [c_char; 64],
    sdk_version: [c_char; 64],
}
#[repr(C)]
struct ClassInfoW {
    cid: [u8; 16],
    cardinality: i32,
    category: [c_char; 32],
    name: [u16; 64],
    class_flags: u32,
    sub_categories: [c_char; 128],
    vendor: [u16; 64],
    version: [u16; 64],
    sdk_version: [u16; 64],
}

struct Class {
    cid: [u8; 16],
    name: &'static str,
    sub_categories: &'static str,
    category: &'static str,
    kind: Kind,
    role: Role,
    fault: Fault,
}

const AUDIO: &str = "Audio Module Class";
const fn audio(id: &[u8; 16], name: &'static str, subs: &'static str, kind: Kind) -> Class {
    Class {
        cid: cid(id),
        name,
        sub_categories: subs,
        category: AUDIO,
        kind,
        role: Role::Combined,
        fault: Fault::None,
    }
}
/// Class ids are spelled out as bytes here, not computed by the host's helper.
const CLASSES: &[Class] = &[
    audio(b"YamAarTestGain01", "YamAar Test Gain", "Fx", Kind::Gain),
    audio(
        b"YamAarTestLatenc",
        "YamAar Test Latency",
        "Fx|Delay",
        Kind::Latency,
    ),
    audio(
        b"YamAarTestSynth1",
        "YamAar Test Synth",
        "Instrument|Synth",
        Kind::Synth,
    ),
    audio(
        b"YamAarTestDuck01",
        "YamAar Test Ducker",
        "Fx|Dynamics",
        Kind::Ducker,
    ),
    // Only in a build with `--cfg yamaar_variants`: a plug-in with a separate controller, and broken plug-ins.
    #[cfg(yamaar_variants)]
    Class {
        role: Role::ComponentOnly,
        ..audio(b"YamAarTestSplCmp", "Split Component", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        category: "Component Controller Class",
        role: Role::ControllerOnly,
        ..audio(b"YamAarTestSplCtl", "Split Controller", "", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::InitFails,
        ..audio(b"YamAarTestBadIni", "Bad Init Fails", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::NoProcessor,
        ..audio(b"YamAarTestNoProc", "Bad No Processor", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::CreateFails,
        ..audio(b"YamAarTestCreate", "Bad Create Fails", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::MonoOnly,
        ..audio(b"YamAarTestMonoFx", "Mono Only Effect", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::SetupFails,
        ..audio(b"YamAarTestSetupF", "Bad Setup Fails", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::NoFloat,
        ..audio(b"YamAarTestNoFlt1", "Bad No Float", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::ProcessFails,
        ..audio(b"YamAarTestProcFl", "Bad Process Fails", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::GarbageSilent,
        ..audio(b"YamAarTestGarbSl", "Bad Silent Garbage", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::NanOutput,
        ..audio(b"YamAarTestNanOut", "Bad NaN Output", "Fx", Kind::Gain)
    },
    #[cfg(yamaar_variants)]
    Class {
        fault: Fault::NullObject,
        ..audio(b"YamAarTestNullOb", "Bad Null Object", "Fx", Kind::Gain)
    },
];

/// `BadMetadata` crash fixture: class records a host must not trust (empty name, control characters, bytes that are not valid
/// text, a class id used twice). Used only when the module file is called `BadMetadata` (see `crashmode`).
struct BadClass {
    cid: [u8; 16],
    name: &'static [u8],
    vendor: &'static [u8],
}
const BAD_CLASSES: &[BadClass] = &[
    BadClass {
        cid: cid(b"BadMetaGoodOne01"),
        name: b"Good One",
        vendor: b"V",
    },
    BadClass {
        cid: cid(b"BadMetaEmptyNam1"),
        name: b"",
        vendor: b"V",
    },
    BadClass {
        cid: cid(b"BadMetaControl01"),
        name: b"bell\x07name",
        vendor: b"V",
    },
    BadClass {
        cid: cid(b"BadMetaGoodOne01"),
        name: b"Duplicate Id",
        vendor: b"V",
    },
    BadClass {
        cid: cid(b"BadMetaBadBytes1"),
        name: b"bad\xff\xfebytes",
        vendor: b"\xff",
    },
];
fn put_raw8(field: &mut [c_char], bytes: &[u8]) {
    field.fill(0);
    let room = field.len() - 1;
    for (d, s) in field.iter_mut().zip(bytes.iter().take(room)) {
        *d = *s as c_char;
    }
}
fn put_raw16(field: &mut [u16], bytes: &[u8]) {
    field.fill(0);
    let room = field.len() - 1;
    for (d, s) in field.iter_mut().zip(bytes.iter().take(room)) {
        *d = if *s >= 0x80 { 0xD800 } else { *s as u16 };
    }
}

/// Read by the hosting tests: the plug-in's editor moves a parameter (begin / perform / end on the host's handler).
/// Returns the result of `performEdit`, or -100 when the host gave no handler.
#[no_mangle]
pub extern "C" fn yamaar_test_edit(id: u32, value: f64) -> i32 {
    plugin::editor_edit(id, value)
}

/// Read by the hosting tests: the plug-in raises `restartComponent(flags)` on the host's handler.
#[no_mangle]
pub extern "C" fn yamaar_test_restart(flags: i32) -> i32 {
    plugin::editor_restart(flags)
}

/// Read by the hosting tests: what the Synth received (see `plugin::event_value`); -1 for an unknown index.
#[no_mangle]
pub extern "C" fn yamaar_test_event(index: i32) -> i64 {
    plugin::event_value(index as usize)
}

/// Read by the hosting tests: while on, the Synth adds every note it receives to its output list one octave up.
#[no_mangle]
pub extern "C" fn yamaar_test_echo(on: i32) {
    plugin::set_echo(on != 0);
}

/// Read by the hosting tests: the value the Gain controller keeps in its own saved state (`set` != 0 stores `value` first).
#[no_mangle]
pub extern "C" fn yamaar_test_slot(set: i32, value: u32) -> u32 {
    plugin::slot((set != 0).then_some(value))
}

/// Read by the hosting tests: what the last `setupProcessing` said (0 sample rate, 1 block size, 2 process mode).
#[no_mangle]
pub extern "C" fn yamaar_test_setup(index: i32) -> f64 {
    plugin::setup_value(index as usize)
}

/// Read by the hosting tests: the Gain editor's counters (0 attached, 1 removed, 2 timer ticks, 3 clicks, 4 run-loop
/// registrations alive, 5 last background colour, 6 child window id).
#[no_mangle]
pub extern "C" fn yamaar_test_editor(index: i32) -> i64 {
    editor::stat(index as usize)
}

/// Read by the hosting tests: how many objects are alive, how often each lifecycle call came, how many protocol mistakes
/// the host made (see `plugin.rs`).
#[no_mangle]
pub extern "C" fn yamaar_test_counter(index: i32) -> i64 {
    plugin::counter(index as usize)
}

fn put8(field: &mut [c_char], text: &str) {
    field.fill(0);
    let room = field.len() - 1;
    for (slot, b) in field.iter_mut().zip(text.bytes().take(room)) {
        *slot = b as c_char;
    }
}
pub(crate) fn put16(field: &mut [u16], text: &str) {
    field.fill(0);
    let room = field.len() - 1;
    for (slot, u) in field.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = u;
    }
}

/// The factory answers for `FUnknown` and the three factory interfaces.
fn answers_to(iid: &[u8]) -> bool {
    [FUNKNOWN, FACTORY, FACTORY2, FACTORY3]
        .iter()
        .any(|i| i[..] == *iid)
}

unsafe extern "C" fn query_interface(
    this: *mut c_void,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> i32 {
    if answers_to(std::slice::from_raw_parts(iid, 16)) {
        *obj = this;
        OK
    } else {
        *obj = std::ptr::null_mut();
        NO_INTERFACE
    }
}
unsafe extern "C" fn add_ref(_: *mut c_void) -> u32 {
    1
}
unsafe extern "C" fn release(_: *mut c_void) -> u32 {
    1
}
unsafe extern "C" fn get_factory_info(_: *mut c_void, info: *mut FactoryInfo) -> i32 {
    let i = &mut *info;
    put8(&mut i.vendor, "YamAar");
    put8(&mut i.url, "https://example.invalid/yamaar");
    put8(&mut i.email, "tests@example.invalid");
    i.flags = 16; // unicode
    OK
}
unsafe extern "C" fn count_classes(_: *mut c_void) -> i32 {
    if crashmode::bad_metadata() {
        return BAD_CLASSES.len() as i32;
    }
    CLASSES.len() as i32
}
unsafe extern "C" fn get_class_info(_: *mut c_void, index: i32, info: *mut ClassInfo) -> i32 {
    if crashmode::bad_metadata() {
        let Some(c) = BAD_CLASSES.get(index as usize) else {
            return INVALID_ARGUMENT;
        };
        let i = &mut *info;
        i.cid = c.cid;
        i.cardinality = 0x7FFF_FFFF;
        put8(&mut i.category, AUDIO);
        put_raw8(&mut i.name, c.name);
        return OK;
    }
    let Some(c) = CLASSES.get(index as usize) else {
        return INVALID_ARGUMENT;
    };
    let i = &mut *info;
    i.cid = c.cid;
    i.cardinality = 0x7FFF_FFFF;
    put8(&mut i.category, c.category);
    put8(&mut i.name, c.name);
    OK
}
unsafe extern "C" fn get_class_info2(_: *mut c_void, index: i32, info: *mut ClassInfo2) -> i32 {
    if crashmode::bad_metadata() {
        let Some(c) = BAD_CLASSES.get(index as usize) else {
            return INVALID_ARGUMENT;
        };
        let i = &mut *info;
        i.cid = c.cid;
        i.cardinality = 0x7FFF_FFFF;
        put8(&mut i.category, AUDIO);
        put_raw8(&mut i.name, c.name);
        i.class_flags = 0;
        put8(&mut i.sub_categories, "Fx");
        put_raw8(&mut i.vendor, c.vendor);
        put8(&mut i.version, "1.0.0");
        put8(&mut i.sdk_version, "VST 3.7");
        return OK;
    }
    let Some(c) = CLASSES.get(index as usize) else {
        return INVALID_ARGUMENT;
    };
    let i = &mut *info;
    i.cid = c.cid;
    i.cardinality = 0x7FFF_FFFF;
    put8(&mut i.category, c.category);
    put8(&mut i.name, c.name);
    i.class_flags = 0;
    put8(&mut i.sub_categories, c.sub_categories);
    put8(&mut i.vendor, "YamAar");
    put8(&mut i.version, "1.0.0");
    put8(&mut i.sdk_version, "VST 3.7");
    OK
}
unsafe extern "C" fn get_class_info_unicode(
    _: *mut c_void,
    index: i32,
    info: *mut ClassInfoW,
) -> i32 {
    if crashmode::bad_metadata() {
        let Some(c) = BAD_CLASSES.get(index as usize) else {
            return INVALID_ARGUMENT;
        };
        let i = &mut *info;
        i.cid = c.cid;
        i.cardinality = 0x7FFF_FFFF;
        put8(&mut i.category, AUDIO);
        put_raw16(&mut i.name, c.name);
        i.class_flags = 0;
        put8(&mut i.sub_categories, "Fx");
        put_raw16(&mut i.vendor, c.vendor);
        put16(&mut i.version, "1.0.0");
        put16(&mut i.sdk_version, "VST 3.7");
        return OK;
    }
    let Some(c) = CLASSES.get(index as usize) else {
        return INVALID_ARGUMENT;
    };
    let i = &mut *info;
    i.cid = c.cid;
    i.cardinality = 0x7FFF_FFFF;
    put8(&mut i.category, c.category);
    put16(&mut i.name, c.name);
    i.class_flags = 0;
    put8(&mut i.sub_categories, c.sub_categories);
    put16(&mut i.vendor, "YamAar");
    put16(&mut i.version, "1.0.0");
    put16(&mut i.sdk_version, "VST 3.7");
    OK
}
unsafe extern "C" fn create_instance(
    _: *mut c_void,
    cid: *const u8,
    iid: *const u8,
    obj: *mut *mut c_void,
) -> i32 {
    *obj = std::ptr::null_mut();
    let want = std::slice::from_raw_parts(cid, 16);
    crashmode::on_create(*want == CLASSES[0].cid[..]);
    match CLASSES.iter().find(|c| c.cid[..] == *want) {
        Some(c) => plugin::create_for_host(c.kind, c.role, c.fault, iid, obj),
        None => INVALID_ARGUMENT,
    }
}
unsafe extern "C" fn set_host_context(_: *mut c_void, _: *mut c_void) -> i32 {
    NOT_IMPLEMENTED
}

static TABLE: FactoryTable = FactoryTable {
    unknown: Unknown {
        query_interface,
        add_ref,
        release,
    },
    get_factory_info,
    count_classes,
    get_class_info,
    create_instance,
    get_class_info2,
    get_class_info_unicode,
    set_host_context,
};
static FACTORY_OBJECT: FactoryObject = FactoryObject { table: &TABLE };

// Linux names the entry points `ModuleEntry` / `ModuleExit`, macOS `bundleEntry` / `bundleExit`, Windows `InitDll` /
// `ExitDll`
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", export_name = "bundleEntry")]
#[cfg_attr(not(target_os = "macos"), export_name = "ModuleEntry")]
pub extern "C" fn module_entry(_library: *mut c_void) -> bool {
    crashmode::on_entry();
    true
}
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", export_name = "bundleExit")]
#[cfg_attr(not(target_os = "macos"), export_name = "ModuleExit")]
pub extern "C" fn module_exit() -> bool {
    true
}
#[cfg(windows)]
#[no_mangle]
pub extern "C" fn InitDll() -> bool {
    crashmode::on_entry();
    true
}
#[cfg(windows)]
#[no_mangle]
pub extern "C" fn ExitDll() -> bool {
    true
}
#[no_mangle]
pub extern "C" fn GetPluginFactory() -> *mut c_void {
    crashmode::on_factory();
    &FACTORY_OBJECT as *const FactoryObject as *mut c_void
}
