//! macOS MIDI input: CoreMIDI (C API, system framework, no crates). Every source endpoint is a port; its CoreMIDI unique ID
//! (a stable 32-bit number) is the port id. The read proc runs on a CoreMIDI thread and passes each packet's bytes on unchanged.
//! MIDI output (CP08bv): every destination endpoint is an output port (unique ID as the port id), one packet per message via
//! `MIDISend`; short messages only, no sysex. Limits: a removed device is NOT reported as `lost` (no notification proc is installed) — the device model
//! notices it when it re-lists the ports; sysex is passed on and dropped by the parser.
//!
//! STATUS: WRITTEN, NOT COMPILED OR RUN BY THE AUTHOR (no macOS toolchain). Type-checked on Linux only via the
//! `check-foreign-backends` feature. Treat every line as unverified until it has run on a Mac with a real device.
#![allow(unsafe_code)]

use crate::backend::*;
use crate::packed::{next_packet_offset, packet_list};
use std::ffi::{c_char, c_void, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

type CfString = *const c_void;
type MidiRef = u32;
type OsStatus = i32;

type ReadProc = extern "C" fn(*const u8, *mut c_void, *mut c_void);

#[cfg_attr(target_os = "macos", link(name = "CoreMIDI", kind = "framework"))]
extern "C" {
    static kMIDIPropertyName: CfString;
    static kMIDIPropertyUniqueID: CfString;
    fn MIDIClientCreate(
        name: CfString,
        notify: *const c_void,
        refcon: *mut c_void,
        out: *mut MidiRef,
    ) -> OsStatus;
    fn MIDIClientDispose(client: MidiRef) -> OsStatus;
    fn MIDIInputPortCreate(
        client: MidiRef,
        name: CfString,
        read: ReadProc,
        refcon: *mut c_void,
        out: *mut MidiRef,
    ) -> OsStatus;
    fn MIDIPortConnectSource(port: MidiRef, source: MidiRef, conn_refcon: *mut c_void) -> OsStatus;
    fn MIDIPortDispose(port: MidiRef) -> OsStatus;
    fn MIDIOutputPortCreate(client: MidiRef, name: CfString, out: *mut MidiRef) -> OsStatus;
    fn MIDISend(port: MidiRef, dest: MidiRef, list: *const u8) -> OsStatus;
    fn MIDIGetNumberOfDestinations() -> usize;
    fn MIDIGetDestination(index: usize) -> MidiRef;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(index: usize) -> MidiRef;
    fn MIDIObjectGetIntegerProperty(obj: MidiRef, prop: CfString, out: *mut i32) -> OsStatus;
    fn MIDIObjectGetStringProperty(obj: MidiRef, prop: CfString, out: *mut CfString) -> OsStatus;
}

#[cfg_attr(target_os = "macos", link(name = "CoreFoundation", kind = "framework"))]
extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32)
        -> CfString;
    fn CFStringGetCString(s: CfString, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFRelease(o: *const c_void);
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `MIDIPacketNext` rounds up to 4 bytes on ARM only.
const ALIGN4: bool = cfg!(target_arch = "aarch64");

pub struct CoreMidi;

fn cf_string(s: &str) -> Option<CfString> {
    let c = CString::new(s).ok()?;
    // SAFETY: valid NUL-terminated string; the caller releases the result with CFRelease.
    let r = unsafe {
        CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8)
    };
    (!r.is_null()).then_some(r)
}

fn source_name(obj: MidiRef) -> String {
    let mut s: CfString = std::ptr::null();
    // SAFETY: valid object and out-pointer; a returned string is ours to release.
    let r = unsafe { MIDIObjectGetStringProperty(obj, kMIDIPropertyName, &mut s) };
    if r != 0 || s.is_null() {
        return "MIDI input".into();
    }
    let mut buf = [0 as c_char; 256];
    // SAFETY: `buf` is valid for 256 bytes; `s` is a live CFString released right after.
    let ok = unsafe {
        let ok = CFStringGetCString(
            s,
            buf.as_mut_ptr(),
            buf.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
        );
        CFRelease(s);
        ok
    };
    if ok == 0 {
        return "MIDI input".into();
    }
    // SAFETY: CFStringGetCString wrote a NUL-terminated string into `buf`.
    unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn unique_id(obj: MidiRef) -> i32 {
    let mut v = 0i32;
    // SAFETY: valid object and out-pointer.
    unsafe { MIDIObjectGetIntegerProperty(obj, kMIDIPropertyUniqueID, &mut v) };
    v
}

/// State handed to the read proc. Lives in a Box that outlives the port.
struct Ctx {
    sink: Mutex<ByteSink>,
}

extern "C" fn on_packets(list: *const u8, refcon: *mut c_void, _conn: *mut c_void) {
    // SAFETY: `refcon` is the Ctx pointer given to MIDIInputPortCreate; valid until `Port::drop` has disposed the port.
    let ctx = unsafe { &*(refcon as *const Ctx) };
    // SAFETY: `list` is a MIDIPacketList: u32 count, then packed packets (u64 time stamp, u16 length, data).
    unsafe {
        let count = std::ptr::read_unaligned(list as *const u32);
        let mut offset = 4usize;
        for _ in 0..count {
            let length = std::ptr::read_unaligned(list.add(offset + 8) as *const u16) as usize;
            let data = std::slice::from_raw_parts(list.add(offset + 10), length);
            let mut sink = ctx.sink.lock().unwrap_or_else(|e| e.into_inner());
            // a panic in the sink must not unwind into CoreMIDI
            let _ = catch_unwind(AssertUnwindSafe(|| (*sink)(data)));
            offset = next_packet_offset(offset, length, ALIGN4);
        }
    }
}

struct Port {
    client: MidiRef,
    port: MidiRef,
    _ctx: Box<Ctx>,
}

// SAFETY: the CoreMIDI refs are plain integers; the port is only disposed in `drop`.
unsafe impl Send for Port {}

impl InputHandle for Port {
    fn lost(&self) -> bool {
        false
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: disposing the port stops the read proc before `_ctx` is freed (Drop::drop runs before the fields drop).
        unsafe {
            MIDIPortDispose(self.port);
            MIDIClientDispose(self.client);
        }
    }
}

/// An open output: a client, an output port and the destination it sends to.
struct OutPort {
    client: MidiRef,
    port: MidiRef,
    dest: MidiRef,
    lost: bool,
}

// SAFETY: the CoreMIDI refs are plain integers; only the application's MIDI output thread sends, `drop` disposes.
unsafe impl Send for OutPort {}

impl OutputHandle for OutPort {
    fn send(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() > 3 {
            return false; // short messages only
        }
        let list = packet_list(bytes);
        // SAFETY: valid port and destination; `list` is a well-formed one-packet MIDIPacketList that lives through the call.
        let r = unsafe { MIDISend(self.port, self.dest, list.as_ptr()) };
        if r != 0 {
            self.lost = true;
        }
        r == 0
    }
    fn lost(&self) -> bool {
        self.lost
    }
}

impl Drop for OutPort {
    fn drop(&mut self) {
        // SAFETY: disposing what `open_output` created, exactly once.
        unsafe {
            MIDIPortDispose(self.port);
            MIDIClientDispose(self.client);
        }
    }
}

impl MidiBackend for CoreMidi {
    fn name(&self) -> &'static str {
        "coremidi"
    }
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String> {
        // SAFETY: simple queries.
        let n = unsafe { MIDIGetNumberOfSources() };
        Ok((0..n)
            .map(|i| {
                // SAFETY: index below the count just read.
                let src = unsafe { MIDIGetSource(i) };
                PortInfo {
                    id: unique_id(src).to_string(),
                    name: source_name(src),
                }
            })
            .collect())
    }
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String> {
        // SAFETY: simple queries.
        let n = unsafe { MIDIGetNumberOfDestinations() };
        Ok((0..n)
            .map(|i| {
                // SAFETY: index below the count just read.
                let d = unsafe { MIDIGetDestination(i) };
                PortInfo {
                    id: unique_id(d).to_string(),
                    name: source_name(d),
                }
            })
            .collect())
    }
    fn open_output(&self, id: &str) -> Result<Box<dyn OutputHandle>, String> {
        let wanted: i32 = id.parse().map_err(|_| format!("{id}: not a CoreMIDI id"))?;
        // SAFETY: simple queries.
        let n = unsafe { MIDIGetNumberOfDestinations() };
        let dest = (0..n)
            // SAFETY: index below the count just read.
            .map(|i| unsafe { MIDIGetDestination(i) })
            .find(|d| unique_id(*d) == wanted)
            .ok_or_else(|| format!("{id}: no such MIDI output"))?;
        let name = cf_string("YamAar Studio").ok_or("could not create a CFString")?;
        let (mut client, mut port) = (0u32, 0u32);
        // SAFETY: valid name and out-pointer; no notify proc.
        let r =
            unsafe { MIDIClientCreate(name, std::ptr::null(), std::ptr::null_mut(), &mut client) };
        if r != 0 {
            // SAFETY: created above.
            unsafe { CFRelease(name) };
            return Err(format!("MIDIClientCreate status {r}"));
        }
        // SAFETY: valid client, name and out-pointer.
        let r = unsafe { MIDIOutputPortCreate(client, name, &mut port) };
        // SAFETY: created above; CoreMIDI keeps its own copy.
        unsafe { CFRelease(name) };
        if r != 0 {
            // SAFETY: created above.
            unsafe { MIDIClientDispose(client) };
            return Err(format!("MIDIOutputPortCreate status {r}"));
        }
        Ok(Box::new(OutPort {
            client,
            port,
            dest,
            lost: false,
        }))
    }
    fn open_input(&self, id: &str, sink: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        self.open_input_impl(id, sink)
    }
}

impl CoreMidi {
    fn open_input_impl(&self, id: &str, sink: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        let wanted: i32 = id.parse().map_err(|_| format!("{id}: not a CoreMIDI id"))?;
        // SAFETY: simple queries.
        let n = unsafe { MIDIGetNumberOfSources() };
        let source = (0..n)
            // SAFETY: index below the count just read.
            .map(|i| unsafe { MIDIGetSource(i) })
            .find(|s| unique_id(*s) == wanted)
            .ok_or_else(|| format!("{id}: no such MIDI input"))?;
        let name = cf_string("YamAar Studio").ok_or("could not create a CFString")?;
        let mut ctx = Box::new(Ctx {
            sink: Mutex::new(sink),
        });
        let (mut client, mut port) = (0u32, 0u32);
        // SAFETY: valid name and out-pointer; no notify proc.
        let r =
            unsafe { MIDIClientCreate(name, std::ptr::null(), std::ptr::null_mut(), &mut client) };
        if r != 0 {
            // SAFETY: created above.
            unsafe { CFRelease(name) };
            return Err(format!("MIDIClientCreate status {r}"));
        }
        // SAFETY: valid client; `ctx` is heap-allocated and outlives the port (disposed in Port::drop before the box is freed).
        let r = unsafe {
            MIDIInputPortCreate(
                client,
                name,
                on_packets,
                &mut *ctx as *mut Ctx as *mut c_void,
                &mut port,
            )
        };
        // SAFETY: created above; CoreMIDI keeps its own copy.
        unsafe { CFRelease(name) };
        if r != 0 {
            // SAFETY: created above.
            unsafe { MIDIClientDispose(client) };
            return Err(format!("MIDIInputPortCreate status {r}"));
        }
        let handle = Port {
            client,
            port,
            _ctx: ctx,
        };
        // SAFETY: valid port and source.
        let r = unsafe { MIDIPortConnectSource(handle.port, source, std::ptr::null_mut()) };
        if r != 0 {
            return Err(format!("{id}: MIDIPortConnectSource status {r}"));
        }
        Ok(Box::new(handle))
    }
}
