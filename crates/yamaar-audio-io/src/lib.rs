//! yamaar-audio-io — audio device enumeration, output streams, the live engine (audio callback) and transport.
//!
//! STATUS (Checkpoint 05):
//! * Portable core — IMPLEMENTED + tested on Linux: device/stream traits, lock-free transport, live engine, live MIDI notes,
//!   pump-thread stream, software test back-end.
//! * Linux (`linux.rs`): PulseAudio / PipeWire, JACK and ALSA. Tested against real servers with virtual devices and ALSA's `null`
//!   device; NOT tested with real sound hardware.
//! * Windows (WASAPI shared mode, winmm as fallback, devices through the MMDevice API): run under Wine only, never on Windows.
//! * macOS (AudioQueue, devices through CoreAudio): type-checked only, never linked or run.
//!
//! Device names, identity and choice: `labels.rs`, `devices.rs` and `docs/architecture/AUDIO-DEVICES.md`. No ASIO.
#![deny(unsafe_code)]

pub mod capture;
pub mod device;
pub mod devices;
pub mod disk_space;
pub mod error;
pub mod handoff;
pub mod labels;
pub mod live;
pub mod live_notes;
pub mod manual;
pub mod midi_out_ring;
pub mod monitor_ring;
pub mod pump;
pub mod rt_priority;
pub mod session;
pub mod splice;
pub mod transport;

#[cfg(all(feature = "native", target_os = "linux"))]
pub mod alsa;
#[cfg(any(
    all(feature = "native", target_os = "macos"),
    feature = "check-foreign-backends"
))]
pub mod coreaudio;
#[cfg(all(feature = "native", target_os = "linux"))]
mod dl;
#[cfg(all(feature = "native", target_os = "linux"))]
pub mod jack;
#[cfg(all(feature = "native", target_os = "linux"))]
pub mod linux;
#[cfg(any(
    test,
    all(feature = "native", target_os = "macos"),
    feature = "check-foreign-backends"
))]
mod mac_devices;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
mod mmdevice;
#[cfg(all(feature = "native", target_os = "linux"))]
pub mod pulse;
#[cfg(any(
    test,
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
mod relay;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
mod wasapi;
#[cfg(any(
    test,
    all(feature = "native", target_os = "macos"),
    feature = "check-foreign-backends"
))]
mod watchdog;
#[cfg(any(
    test,
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
mod win_devices;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
pub mod windows;
#[cfg(any(
    all(feature = "native", target_os = "windows"),
    feature = "check-foreign-backends"
))]
pub mod winmm;

pub use device::{
    AudioBackend, AudioCallback, Canonical, Capabilities, DeviceInfo, DeviceKind, DeviceRole,
    Direction, InputCallback, InputStream, LatencySource, OutputStream, StreamConfig, StreamInfo,
};
pub use error::{AudioError, AudioResult};
pub use live::{LiveControl, LiveEngine, RendererSwap};
pub use live_notes::{NoteEvent, NoteSender};
pub use midi_out_ring::MidiOutRing;
pub use monitor_ring::{MonitorRing, MonitorStats};
pub use session::LiveSession;
pub use transport::{Command, TransportHandle, TransportState};

/// The back-end for this operating system, if this build has one.
pub fn default_backend() -> AudioResult<Box<dyn AudioBackend>> {
    #[cfg(all(feature = "native", target_os = "linux"))]
    {
        return Ok(Box::new(linux::LinuxBackend::new()));
    }
    #[cfg(all(feature = "native", target_os = "windows"))]
    {
        return Ok(Box::new(windows::WindowsBackend::new()));
    }
    #[cfg(all(feature = "native", target_os = "macos"))]
    {
        return Ok(Box::new(coreaudio::CoreAudioBackend::new()));
    }
    // Reached only when no native back-end is compiled in; otherwise one of the `return`s above always runs first.
    #[allow(unreachable_code)]
    Err(AudioError::NoBackend)
}
