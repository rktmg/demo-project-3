//! A plain top-level window for a plug-in's view, on each system: X11 (`vst3/x11_host.rs`), Win32, Cocoa. The same few calls
//! everywhere: `open`, `id` (what the plug-in is given as the parent), `resize`, `closed`.
#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(target_os = "macos")]
pub use cocoa::{pump_events, HostWindow};
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub use win32::{pump_events, HostWindow};

#[cfg(all(unix, not(target_os = "macos")))]
pub use crate::vst3::x11_host::HostWindow;
/// Hands this thread's window messages to their windows. Plug-ins on Windows and macOS rely on it even when they have no
/// window open (timers and calls between threads arrive as messages). X11 editors read their own connections.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn pump_events() {}
