//! yamaar-core — shared primitives: ordered JSON-like value tree, ids, time/beat types, units, errors, limits.
//! No operating-system or GUI dependency. Standard library only.

pub mod capacity;
mod capacity_sys;
pub mod diag;
pub mod error;
pub mod limits;
pub mod plugin_formats;
pub mod process;
pub mod shared;
pub mod time;
pub mod units;
pub mod value;

pub use error::{YamAarError, YamAarResult};
pub use shared::{List, Shared};
pub use value::{Obj, Value};
