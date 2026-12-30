//! yamaar-plugin-host: hosting third-party plug-ins, written from scratch with no third-party crate and no C or C++ source.
//! [`hosted::HostedInstance`] is one plug-in of any format; behind it are `vst3` (Linux, Windows, macOS), `lv2` (Linux) and
//! `au` (macOS). What runs where, and what was checked how, is said by `yamaar_core::plugin_formats`, not here.
//! Loading a plug-in runs its code: that belongs in the worker process (`yamaar-plugin-worker`).
pub mod au;
pub mod base64;
#[cfg(any(target_os = "macos", test))]
mod cf;
pub mod dl;
pub mod editor;
pub mod hosted;
pub mod io;
pub mod lv2;
#[cfg(target_os = "macos")]
mod mac;
pub mod midi;
pub mod project_ref;
pub mod scan;
pub mod state;
pub mod vst3;
pub mod window;
