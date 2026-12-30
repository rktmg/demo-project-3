//! The shared block on Windows: a named section backed by the page file. Its size is fixed when it is made, so a peer cannot
//! shrink it. The name lives in the session's own namespace (`Local\`) and, by the default security of kernel objects, opens
//! only for the same user; it carries the exact length, because Windows rounds a view up to whole pages.
//!
//! Sleeping: `WaitOnAddress` works inside one process only, so each word that is waited for has a named auto-reset event. A
//! wake with nobody asleep is remembered by the event and makes the next wait return at once, which callers expect anyway.
//! One process waits for a word at a time, as in `link.rs`.
//! Every access is bounds- and alignment-checked, so callers need no unsafe. Unsafe: the system calls and the mapping.
#![allow(unsafe_code)]
use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

type Handle = *mut c_void;
const INVALID: Handle = -1isize as Handle;
const PAGE_READWRITE: u32 = 4;
const FILE_MAP_READ_WRITE: u32 = 2 | 4;
const ERROR_ALREADY_EXISTS: i32 = 183;

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileMappingW(
        file: Handle,
        security: *const c_void,
        protect: u32,
        size_high: u32,
        size_low: u32,
        name: *const u16,
    ) -> Handle;
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn MapViewOfFile(section: Handle, access: u32, high: u32, low: u32, len: usize) -> *mut c_void;
    fn UnmapViewOfFile(p: *const c_void) -> i32;
    fn CreateEventW(security: *const c_void, manual: i32, set: i32, name: *const u16) -> Handle;
    fn SetEvent(h: Handle) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn CloseHandle(h: Handle) -> i32;
}

/// How the block's size is protected against a peer that shrinks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// Windows: a page-file section, whose size cannot change.
    FixedSizeSection,
}

/// Words that may be waited for: the first 64 of the block.
const EVENTS: usize = 64;

struct Event(Handle);
// SAFETY: a kernel handle may be used from any thread.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: our handle, closed once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub struct Mapping {
    ptr: *mut u8,
    len: usize,
    path: PathBuf,
    section: Event,
    /// `create_named`: holds the name whatever the size.
    _name: Option<Event>,
    events: Box<[OnceLock<Option<Event>>]>,
}

// SAFETY: the mapping is plain memory; all access goes through atomics or explicit copies.
unsafe impl Send for Mapping {}
// SAFETY: as above.
unsafe impl Sync for Mapping {}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Mapping {
    fn view(section: Event, name: PathBuf, len: usize) -> io::Result<Mapping> {
        // SAFETY: a section we opened. Asking for `len` bytes fails when the section is smaller.
        let p = unsafe { MapViewOfFile(section.0, FILE_MAP_READ_WRITE, 0, 0, len) };
        if p.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapping {
            ptr: p.cast(),
            len,
            path: name,
            section,
            _name: None,
            events: (0..EVENTS).map(|_| OnceLock::new()).collect(),
        })
    }
    /// A new section; an existing one of that name is an error, never reused.
    fn make(name: &str, len: usize) -> io::Result<Mapping> {
        if len == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty mapping"));
        }
        let name = PathBuf::from(format!("{name}-{len}"));
        // SAFETY: a NUL-terminated name; no file and default security; the results are checked.
        let h = unsafe {
            CreateFileMappingW(
                INVALID,
                std::ptr::null(),
                PAGE_READWRITE,
                (len as u64 >> 32) as u32,
                len as u32,
                wide(name.as_os_str()).as_ptr(),
            )
        };
        let e = io::Error::last_os_error();
        if h.is_null() {
            return Err(e);
        }
        let h = Event(h);
        if e.raw_os_error() == Some(ERROR_ALREADY_EXISTS) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, e));
        }
        Mapping::view(h, name, len)
    }
    /// Creates and maps a zero-filled block of `len` bytes; `path()` is its name for the other process. The path given is not
    /// used: nothing is written to a disk.
    pub fn create(_path: &Path, len: usize) -> io::Result<Mapping> {
        static N: AtomicU32 = AtomicU32::new(0);
        let mut last = invalid("no free name");
        for _ in 0..16 {
            let n = N.fetch_add(1, Ordering::Relaxed);
            match Mapping::make(
                &format!("Local\\yamaar-shm-{}-{n}", std::process::id()),
                len,
            ) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
                r => return r,
            }
        }
        Err(last)
    }
    /// As `create`, named after `path`; an error while another block of that name and size exists.
    pub fn create_named(path: &Path, len: usize) -> io::Result<Mapping> {
        let name = path.to_string_lossy().replace('\\', "/");
        let name = format!("Local\\yamaar-named-{name}");
        // SAFETY: a NUL-terminated name.
        let h = unsafe {
            CreateEventW(
                std::ptr::null(),
                0,
                0,
                wide(format!("{name}-held").as_ref()).as_ptr(),
            )
        };
        let e = io::Error::last_os_error();
        if h.is_null() {
            return Err(e);
        }
        let held = Event(h);
        if e.raw_os_error() == Some(ERROR_ALREADY_EXISTS) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, e));
        }
        let mut m = Mapping::make(&name, len)?;
        m._name = Some(held);
        Ok(m)
    }
    /// Maps the block another process made; `path` is what its `path()` says.
    pub fn open(path: &Path) -> io::Result<Mapping> {
        let len = path
            .to_str()
            .and_then(|s| s.rsplit_once('-'))
            .and_then(|(_, n)| n.parse().ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| invalid("not the name of a shared block"))?;
        // SAFETY: a NUL-terminated name.
        let h =
            unsafe { OpenFileMappingW(FILE_MAP_READ_WRITE, 0, wide(path.as_os_str()).as_ptr()) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Mapping::view(Event(h), path.to_path_buf(), len)
    }
    pub fn protection(&self) -> Protection {
        Protection::FixedSizeSection
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Nothing to remove: the name goes with the last handle.
    pub fn unlink(&self) {
        let _ = &self.section;
    }
    fn check(&self, off: usize, size: usize, align: usize) {
        assert!(
            off.is_multiple_of(align),
            "unaligned shared-memory access at {off}"
        );
        assert!(
            off.checked_add(size).is_some_and(|e| e <= self.len),
            "shared-memory access out of range: {off}+{size} > {}",
            self.len
        );
    }
    pub fn u32_at(&self, off: usize) -> &AtomicU32 {
        self.check(off, 4, 4);
        // SAFETY: in range, 4-aligned (a view starts on a page), and lives as long as `self`.
        unsafe { &*(self.ptr.add(off) as *const AtomicU32) }
    }
    fn event(&self, off: usize) -> Option<&Event> {
        self.events
            .get(off / 4)?
            .get_or_init(|| {
                let mut name = self.path.as_os_str().to_os_string();
                name.push(format!("-e{off}"));
                // SAFETY: a NUL-terminated name; opens the event if the other process made it first.
                let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(&name).as_ptr()) };
                (!h.is_null()).then_some(h).map(Event)
            })
            .as_ref()
    }
    /// Gets everything ready that waiting for the word at `off` or waking it needs, so that neither allocates later.
    pub fn prepare_wait(&self, off: usize) {
        let _ = self.event(off);
    }
    /// Sleeps until the word at `off` is woken by [`futex_wake`](Self::futex_wake) or `timeout` passes, but only while it still
    /// holds `expected`. Spurious returns happen: the caller re-checks its condition and always bounds the wait.
    pub fn futex_wait(&self, off: usize, expected: u32, timeout: Duration) {
        if self.u32_at(off).load(Ordering::Acquire) != expected {
            return;
        }
        // a change after this check has set the event, so the wait below returns
        match self.event(off) {
            Some(e) => {
                let ms = timeout.as_micros().div_ceil(1000).min(1 << 30) as u32;
                // SAFETY: a live event.
                unsafe {
                    WaitForSingleObject(e.0, ms);
                }
            }
            None => std::thread::sleep(timeout.min(Duration::from_millis(1))),
        }
    }
    /// Wakes the waiter on the word at `off` (in another process too). Does not block.
    pub fn futex_wake(&self, off: usize) {
        if let Some(e) = self.event(off) {
            // SAFETY: a live event.
            unsafe {
                SetEvent(e.0);
            }
        }
    }
    pub fn u64_at(&self, off: usize) -> &AtomicU64 {
        self.check(off, 8, 8);
        // SAFETY: as above, 8-aligned.
        unsafe { &*(self.ptr.add(off) as *const AtomicU64) }
    }
    /// Copies bytes out. The caller has synchronised through an atomic first.
    pub fn read_bytes(&self, off: usize, out: &mut [u8]) {
        self.check(off, out.len(), 1);
        // SAFETY: in range; `out` is a distinct local buffer.
        unsafe { std::ptr::copy_nonoverlapping(self.ptr.add(off), out.as_mut_ptr(), out.len()) }
    }
    pub fn write_bytes(&self, off: usize, data: &[u8]) {
        self.check(off, data.len(), 1);
        // SAFETY: in range; `data` is a distinct local buffer. The other process reads only after an atomic hand-over.
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.ptr.add(off), data.len()) }
    }
    pub fn read_f32s(&self, off: usize, out: &mut [f32]) {
        self.check(off, out.len() * 4, 4);
        // SAFETY: in range, aligned; any bit pattern is a valid f32.
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.ptr.add(off) as *const f32,
                out.as_mut_ptr(),
                out.len(),
            )
        }
    }
    pub fn write_f32s(&self, off: usize, data: &[f32]) {
        self.check(off, data.len() * 4, 4);
        // SAFETY: in range, aligned.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.ptr.add(off) as *mut f32, data.len())
        }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: unmaps exactly what `view` mapped; no reference outlives `self`.
        unsafe {
            UnmapViewOfFile(self.ptr as *const c_void);
        }
    }
}
