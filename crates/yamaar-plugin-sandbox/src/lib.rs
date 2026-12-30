//! yamaar-plugin-sandbox - the application's side of plug-in isolation (CP09c).
//!
//! Plug-in modules are loaded only in a separate worker process (`yamaar-plugin-worker`); this crate speaks to it
//! (`protocol`, `client`), runs scan sessions (`scan`), keeps the saved list (`store`) and provides the `yamaar-plugin-scan`
//! command (`cli`). It is safe code and does not depend on `yamaar-plugin-host`.
//!
//! WHAT THIS IS: crash isolation for scanning and one-time validation - a plug-in that crashes, hangs or prints garbage while it
//! is scanned or validated does not take the application down. WHAT IT IS NOT: a security sandbox (same user, same files), and
//! live audio processing is NOT isolated (CP09d). Verified on Linux only; Windows and macOS are NOT PORTED.
pub mod build_id;
pub mod cli;
pub mod client;
pub mod crc;
pub mod protocol;
pub mod scan;
pub mod store;
