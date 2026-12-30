//! GUI foundation demo: a DAW-style window built only from `yamaar-ui` widgets, driven by a small shell.
//! It is independent of the audio engine (no `yamaar-engine` / `yamaar-audio-io` use): every number on screen is demo data.

pub mod demo;
pub mod selftest;
pub mod shell;
pub mod studio_shell;

/// Smallest window the demo layout supports (logical px): below this the transport bar would overflow.
pub const MIN_WINDOW: (u32, u32) = (1200, 640);

pub use demo::{Demo, DemoIds};
pub use shell::{map_event, Shell};
