//! The memory both processes see (see `map_unix.rs`, `map_windows.rs`): a sealed memfd on Linux, a POSIX shared-memory object
//! on macOS, a page-file section on Windows. On any other platform `create` and `open` fail with `Unsupported`, so the crates
//! that depend on it still build and the hosted plug-in path reports "unavailable".
#[cfg(unix)]
#[path = "map_unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "map_windows.rs"]
mod imp;
#[cfg(not(any(unix, windows)))]
#[path = "map_other.rs"]
mod imp;
pub use imp::Mapping;
#[cfg(any(unix, windows))]
pub use imp::Protection;
#[cfg(unix)]
pub use imp::{shm_name, SHM_PREFIX};
