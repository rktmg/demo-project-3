//! The shared-memory mapping on a platform without `mmap` support in this port: it cannot be created, so no value of
//! [`Mapping`] ever exists and the accessors can never run. NOT compiled or run on Linux (see `map.rs`); written from the
//! Unix version's public API only.
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64};

/// Never constructed on this platform.
pub struct Mapping {
    never: std::convert::Infallible,
}

fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "shared memory for out-of-process plug-ins is not implemented on this platform",
    )
}

impl Mapping {
    pub fn create(_path: &Path, _len: usize) -> io::Result<Mapping> {
        Err(unsupported())
    }
    pub fn create_named(_path: &Path, _len: usize) -> io::Result<Mapping> {
        Err(unsupported())
    }
    pub fn open(_path: &Path) -> io::Result<Mapping> {
        Err(unsupported())
    }
    pub fn len(&self) -> usize {
        match self.never {}
    }
    pub fn is_empty(&self) -> bool {
        match self.never {}
    }
    pub fn path(&self) -> &Path {
        match self.never {}
    }
    pub fn unlink(&self) {
        match self.never {}
    }
    pub fn u32_at(&self, _off: usize) -> &AtomicU32 {
        match self.never {}
    }
    pub fn prepare_wait(&self, _off: usize) {
        match self.never {}
    }
    pub fn futex_wait(&self, _off: usize, _expected: u32, _timeout: std::time::Duration) {
        match self.never {}
    }
    pub fn futex_wake(&self, _off: usize) {
        match self.never {}
    }
    pub fn u64_at(&self, _off: usize) -> &AtomicU64 {
        match self.never {}
    }
    pub fn read_bytes(&self, _off: usize, _out: &mut [u8]) {
        match self.never {}
    }
    pub fn write_bytes(&self, _off: usize, _data: &[u8]) {
        match self.never {}
    }
    pub fn read_f32s(&self, _off: usize, _out: &mut [f32]) {
        match self.never {}
    }
    pub fn write_f32s(&self, _off: usize, _data: &[f32]) {
        match self.never {}
    }
}
