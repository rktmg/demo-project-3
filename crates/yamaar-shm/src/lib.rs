//! Shared memory for CP09f (out-of-process plug-in audio). See `docs/CP09F_DESIGN.md`.
pub mod link;
pub mod map;
pub use map::Mapping;
#[cfg(any(unix, windows))]
pub use map::Protection;
#[cfg(unix)]
pub use map::{shm_name, SHM_PREFIX};
