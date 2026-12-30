//! Windows MIDI input: winmm `midiIn` (plain C API, no COM, no extra libraries). The driver calls `on_midi` on its own thread
//! for every short message (`MIM_DATA`); system-exclusive messages are not requested. Ports are named by device name
//! (winmm indices change when a device is plugged in); repeated names get "#2", "#3".
//! MIDI output (CP08bv): `midiOut`, short messages only (`midiOutShortMsg`); no sysex (the original does not send any either).
//! Limits: device names are cut at 31 characters; no sysex; the original also offers WinRT MIDI, not ported (DEFERRED: it needs
//! WinRT / COM, which cannot be written and checked without a Windows toolchain).
//!
//! STATUS: built with MinGW and loaded UNDER WINE ONLY, never with a MIDI device; also type-checked on Linux via the
//! `check-foreign-backends` feature. Treat every line as unverified until it has run on Windows with a real device.
#![allow(unsafe_code)]

use crate::backend::*;
use crate::packed::{pack_short_message, short_message_bytes, unique_ids};
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Mutex;

type Hmi = *mut c_void;

#[repr(C)]
struct MidiInCapsW {
    mid: u16,
    pid: u16,
    driver_version: u32,
    name: [u16; 32],
    support: u32,
}

type MidiProc = extern "system" fn(Hmi, u32, usize, usize, usize);

#[cfg_attr(target_os = "windows", link(name = "winmm"))]
extern "system" {
    fn midiInGetNumDevs() -> u32;
    fn midiInGetDevCapsW(id: usize, caps: *mut MidiInCapsW, size: u32) -> u32;
    fn midiInOpen(h: *mut Hmi, id: u32, callback: MidiProc, instance: usize, flags: u32) -> u32;
    fn midiInStart(h: Hmi) -> u32;
    fn midiInReset(h: Hmi) -> u32;
    fn midiInClose(h: Hmi) -> u32;
    fn midiOutGetNumDevs() -> u32;
    fn midiOutGetDevCapsW(id: usize, caps: *mut MidiOutCapsW, size: u32) -> u32;
    fn midiOutOpen(h: *mut Hmi, id: u32, callback: usize, instance: usize, flags: u32) -> u32;
    fn midiOutShortMsg(h: Hmi, msg: u32) -> u32;
    fn midiOutReset(h: Hmi) -> u32;
    fn midiOutClose(h: Hmi) -> u32;
}

#[repr(C)]
struct MidiOutCapsW {
    mid: u16,
    pid: u16,
    driver_version: u32,
    name: [u16; 32],
    technology: u16,
    voices: u16,
    notes: u16,
    channel_mask: u16,
    support: u32,
}

fn out_device_names() -> Vec<String> {
    // SAFETY: simple query.
    let n = unsafe { midiOutGetNumDevs() };
    (0..n)
        .map(|i| {
            let mut caps = MidiOutCapsW {
                mid: 0,
                pid: 0,
                driver_version: 0,
                name: [0; 32],
                technology: 0,
                voices: 0,
                notes: 0,
                channel_mask: 0,
                support: 0,
            };
            // SAFETY: valid out-struct of the declared size.
            let r = unsafe {
                midiOutGetDevCapsW(
                    i as usize,
                    &mut caps,
                    std::mem::size_of::<MidiOutCapsW>() as u32,
                )
            };
            if r == 0 {
                let len = caps.name.iter().position(|c| *c == 0).unwrap_or(32);
                String::from_utf16_lossy(&caps.name[..len])
            } else {
                format!("MIDI output {i}")
            }
        })
        .collect()
}

/// An open `midiOut` device.
struct OutPort {
    h: Hmi,
    lost: bool,
}

// SAFETY: the handle is used by one thread at a time (the application's MIDI output thread) and closed in `drop`.
unsafe impl Send for OutPort {}

impl OutputHandle for OutPort {
    fn send(&mut self, bytes: &[u8]) -> bool {
        let Some(msg) = pack_short_message(bytes) else {
            return false;
        };
        // SAFETY: valid open output handle.
        let r = unsafe { midiOutShortMsg(self.h, msg) };
        if r != 0 {
            self.lost = true; // MIDIERR_NODEVICE and friends: report it so the caller closes the port
        }
        r == 0
    }
    fn lost(&self) -> bool {
        self.lost
    }
}

impl Drop for OutPort {
    fn drop(&mut self) {
        // SAFETY: reset silences hanging notes and close releases the device, exactly once.
        unsafe {
            midiOutReset(self.h);
            midiOutClose(self.h);
        }
    }
}

const CALLBACK_FUNCTION: u32 = 0x0003_0000;
const MIM_CLOSE: u32 = 0x3C2;
const MIM_DATA: u32 = 0x3C3;
const MMSYSERR_ALLOCATED: u32 = 4;

pub struct WinmmMidi;

fn device_names() -> Vec<String> {
    // SAFETY: simple query.
    let n = unsafe { midiInGetNumDevs() };
    (0..n)
        .map(|i| {
            let mut caps = MidiInCapsW {
                mid: 0,
                pid: 0,
                driver_version: 0,
                name: [0; 32],
                support: 0,
            };
            // SAFETY: valid out-struct of the declared size.
            let r = unsafe {
                midiInGetDevCapsW(
                    i as usize,
                    &mut caps,
                    std::mem::size_of::<MidiInCapsW>() as u32,
                )
            };
            if r == 0 {
                let len = caps.name.iter().position(|c| *c == 0).unwrap_or(32);
                String::from_utf16_lossy(&caps.name[..len])
            } else {
                format!("MIDI input {i}")
            }
        })
        .collect()
}

/// State handed to the driver callback. Lives in a Box that outlives the open port.
struct Ctx {
    sink: Mutex<ByteSink>,
    lost: AtomicBool,
}

extern "system" fn on_midi(_h: Hmi, msg: u32, instance: usize, p1: usize, _p2: usize) {
    // SAFETY: `instance` is the Ctx pointer given to midiInOpen; it is valid until `Port::drop` has closed the device.
    let ctx = unsafe { &*(instance as *const Ctx) };
    match msg {
        MIM_DATA => {
            let (bytes, len) = short_message_bytes(p1 as u32);
            if len == 0 {
                return;
            }
            let mut sink = ctx.sink.lock().unwrap_or_else(|e| e.into_inner());
            // a panic in the sink must not unwind into the driver
            if catch_unwind(AssertUnwindSafe(|| (*sink)(&bytes[..len]))).is_err() {
                ctx.lost.store(true, Release);
            }
        }
        MIM_CLOSE => ctx.lost.store(true, Release),
        _ => {}
    }
}

struct Port {
    h: Hmi,
    ctx: Box<Ctx>,
}

// SAFETY: the handle is used only from control calls (drop) and the driver's own thread via the callback.
unsafe impl Send for Port {}

impl InputHandle for Port {
    fn lost(&self) -> bool {
        self.ctx.lost.load(Acquire)
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: reset returns pending buffers and close ends the callbacks before `ctx` is freed (Drop::drop runs before the fields drop).
        unsafe {
            midiInReset(self.h);
            midiInClose(self.h);
        }
    }
}

impl MidiBackend for WinmmMidi {
    fn name(&self) -> &'static str {
        "winmm-midi"
    }
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String> {
        let names = device_names();
        Ok(unique_ids(&names)
            .into_iter()
            .zip(names)
            .map(|(id, name)| PortInfo { id, name })
            .collect())
    }
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String> {
        let names = out_device_names();
        Ok(unique_ids(&names)
            .into_iter()
            .zip(names)
            .map(|(id, name)| PortInfo { id, name })
            .collect())
    }
    fn open_output(&self, id: &str) -> Result<Box<dyn OutputHandle>, String> {
        let names = out_device_names();
        let index = unique_ids(&names)
            .iter()
            .position(|p| p == id)
            .ok_or_else(|| format!("{id}: no such MIDI output"))?;
        let mut h: Hmi = std::ptr::null_mut();
        // SAFETY: valid out-pointer; no callback (CALLBACK_NULL = 0).
        let r = unsafe { midiOutOpen(&mut h, index as u32, 0, 0, 0) };
        if r != 0 {
            return Err(if r == MMSYSERR_ALLOCATED {
                format!("{id}: the device is in use by another program")
            } else {
                format!("{id}: midiOutOpen failed (MMRESULT {r})")
            });
        }
        Ok(Box::new(OutPort { h, lost: false }))
    }
    fn open_input(&self, id: &str, sink: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        let names = device_names();
        let index = unique_ids(&names)
            .iter()
            .position(|p| p == id)
            .ok_or_else(|| format!("{id}: no such MIDI input"))?;
        let mut ctx = Box::new(Ctx {
            sink: Mutex::new(sink),
            lost: AtomicBool::new(false),
        });
        let mut h: Hmi = std::ptr::null_mut();
        // SAFETY: valid out-pointer; `ctx` is heap-allocated and outlives the port (closed in Port::drop before the box is freed).
        let r = unsafe {
            midiInOpen(
                &mut h,
                index as u32,
                on_midi,
                &mut *ctx as *mut Ctx as usize,
                CALLBACK_FUNCTION,
            )
        };
        if r != 0 {
            return Err(if r == MMSYSERR_ALLOCATED {
                format!("{id}: the device is in use by another program")
            } else {
                format!("{id}: midiInOpen failed (MMRESULT {r})")
            });
        }
        let port = Port { h, ctx };
        // SAFETY: valid open handle.
        let r = unsafe { midiInStart(port.h) };
        if r != 0 {
            return Err(format!("{id}: midiInStart failed (MMRESULT {r})"));
        }
        Ok(Box::new(port))
    }
}
