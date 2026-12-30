//! Live MIDI devices: discovery, opening, hot-plug handling and note bookkeeping.
//!
//! * `msg`      – raw byte stream -> channel messages (running status, system messages skipped).
//! * `backend`  – the operating-system boundary (`MidiBackend`), nothing else knows about the OS.
//! * `devices`  – the device model (stable indices, enabled/present, held notes released when a device goes away).
//! * `scripted` – a TEST DOUBLE back-end; it never appears in the application.
//! * `alsa_rawmidi` – Linux back-end (dlopen of libasound, no crate).
//! * `winmm_midi` (Windows, midiIn) – WRITTEN in CP08bn; linked and loaded under Wine, never with a MIDI device or on Windows.
//! * `coremidi` (macOS) – WRITTEN in CP08bn, type-checked on Linux only, never linked or run.
//! * `packed`   – portable helpers of those two (unit tested).
pub mod backend;
pub mod devices;
pub mod msg;
mod packed;
pub mod scripted;

#[cfg(target_os = "linux")]
mod alsa_rawmidi;

#[cfg(any(target_os = "macos", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod coremidi;
#[cfg(any(target_os = "windows", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod winmm_midi;

pub use backend::{ByteSink, InputHandle, MidiBackend, OutputHandle, PortInfo};
pub use devices::{InputEntry, MidiDevices, OutputEntry};
pub use msg::{Message, Parser};

/// The back-end of this platform. Where none exists the returned back-end says so instead of listing anything.
pub fn default_backend() -> Box<dyn MidiBackend> {
    #[cfg(target_os = "linux")]
    {
        Box::new(alsa_rawmidi::AlsaMidi)
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(winmm_midi::WinmmMidi)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(coremidi::CoreMidi)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Box::new(backend::Unavailable(
            "MIDI device access is not implemented on this platform yet",
        ))
    }
}
