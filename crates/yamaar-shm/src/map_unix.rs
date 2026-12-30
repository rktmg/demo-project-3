//! A file mapped `MAP_SHARED` into this process. Every access is bounds- and alignment-checked, so callers need no unsafe.
//! Cross-process synchronisation is the caller's job (atomics with Release / Acquire; see `link.rs`).
#![allow(unsafe_code)]
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))] // memfd sealing and `futex(2)` are Linux-only
use std::fs::OpenOptions;
use std::io;
use std::os::raw::{c_int, c_long, c_void};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64};

extern "C" {
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        off: c_long,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}
// macOS: POSIX shared memory. A `shm_open` object can be sized exactly once (a second `ftruncate` fails with EINVAL), which is the
// platform-native equivalent of Linux's SEAL_SHRINK | SEAL_GROW (Campaign 11, S-5). Compile-checked only; the runtime self-test in
// `create_posix_shm` proves the property on the machine it runs on before the block is used.
#[cfg(target_os = "macos")]
extern "C" {
    fn shm_open(name: *const std::os::raw::c_char, oflag: c_int, ...) -> c_int;
    fn shm_unlink(name: *const std::os::raw::c_char) -> c_int;
    fn ftruncate(fd: c_int, len: i64) -> c_int;
}
#[cfg(target_os = "macos")]
const O_RDWR: c_int = 2;
#[cfg(target_os = "macos")]
const O_CREAT: c_int = 0x200;
#[cfg(target_os = "macos")]
const O_EXCL: c_int = 0x800;
/// The public futex of macOS 14.4 and later (`<os/os_sync_wait_on_address.h>`), looked up at run time because older systems do
/// not have it; there the waiter polls. NOT RUN on a Mac.
#[cfg(target_os = "macos")]
mod futex {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;
    use std::time::Duration;

    type Wait = unsafe extern "C" fn(*mut c_void, u64, usize, u32, u32, u64) -> c_int;
    type Wake = unsafe extern "C" fn(*mut c_void, usize, u32) -> c_int;
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    /// `OS_SYNC_WAIT_ON_ADDRESS_SHARED` and `OS_SYNC_WAKE_BY_ADDRESS_SHARED`: the word is in memory shared by processes.
    const SHARED: u32 = 1;
    const OS_CLOCK_MACH_ABSOLUTE_TIME: u32 = 32;
    const EINTR: i32 = 4;
    const EFAULT: i32 = 14;
    const ETIMEDOUT: i32 = 60;

    /// Both functions, or none. The look-up may allocate, so `prepare_wait` does it first.
    pub fn functions() -> Option<(Wait, Wake)> {
        static F: OnceLock<Option<(Wait, Wake)>> = OnceLock::new();
        *F.get_or_init(|| {
            const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
            // SAFETY: NUL-terminated names; the types are those of the system's header.
            unsafe {
                let wait = dlsym(
                    RTLD_DEFAULT,
                    c"os_sync_wait_on_address_with_timeout".as_ptr(),
                );
                let wake = dlsym(RTLD_DEFAULT, c"os_sync_wake_by_address_all".as_ptr());
                (!wait.is_null() && !wake.is_null()).then(|| {
                    (
                        std::mem::transmute::<*mut c_void, Wait>(wait),
                        std::mem::transmute::<*mut c_void, Wake>(wake),
                    )
                })
            }
        })
    }
    /// False when nothing was waited for, so the caller has to sleep in another way (or it would spin).
    pub fn wait(word: *const u32, expected: u32, timeout: Duration) -> bool {
        let Some((f, _)) = functions() else {
            return false;
        };
        let ns = u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX).max(1); // 0 is an error
                                                                               // SAFETY: a live, aligned u32 that the kernel only reads.
        let r = unsafe {
            f(
                word as *mut c_void,
                u64::from(expected),
                4,
                SHARED,
                OS_CLOCK_MACH_ABSOLUTE_TIME,
                ns,
            )
        };
        r >= 0
            || matches!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(EINTR | EFAULT | ETIMEDOUT)
            )
    }
    pub fn wake(word: *const u32) {
        if let Some((_, f)) = functions() {
            // SAFETY: as above. An error only says that nobody waits.
            unsafe { f(word as *mut c_void, 4, SHARED) };
        }
    }
}
/// Prefix of a path that names a POSIX shared-memory object instead of a file (macOS only; `/` + this + pid + counter).
pub const SHM_PREFIX: &str = "/yamaar.";

/// How the block's size is protected against a peer that shrinks it (which would raise SIGBUS in the host).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// Linux: a memfd sealed against shrink, grow and further sealing.
    SealedMemfd,
    /// macOS: a POSIX shm object whose size is fixed after its one `ftruncate`; the refusal was observed at creation.
    FixedSizeShm,
    /// A plain 0600 file: a peer that has it open can shrink it. Only when nothing better exists.
    Unprotected,
}

/// The shm object name for `pid` and `n`. At most 31 bytes (macOS `PSHMNAMLEN`), always starts with `SHM_PREFIX`.
pub fn shm_name(pid: u32, n: u32) -> String {
    format!("{SHM_PREFIX}{pid}.{n}")
}
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
extern "C" {
    fn syscall(num: c_long, ...) -> c_long;
}
/// `futex(2)`: 202 on x86-64, 98 on aarch64.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const SYS_FUTEX: c_long = 202;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const SYS_FUTEX: c_long = 98;
/// `memfd_create(2)`: 319 on x86-64, 279 on aarch64.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const SYS_MEMFD_CREATE: c_long = 319;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const SYS_MEMFD_CREATE: c_long = 279;
const MFD_CLOEXEC: u32 = 1;
const MFD_ALLOW_SEALING: u32 = 2;
const F_ADD_SEALS: c_int = 1033;
const F_SEAL_SEAL: c_int = 1;
const F_SEAL_SHRINK: c_int = 2;
const F_SEAL_GROW: c_int = 4;
const FUTEX_WAIT: c_int = 0;
const FUTEX_WAKE: c_int = 1;
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const MAP_SHARED: c_int = 1;

pub struct Mapping {
    ptr: *mut u8,
    len: usize,
    path: PathBuf,
    owner: bool,
    /// Linux: the sealed in-memory file behind the mapping; it must stay open while a worker may still open `path`.
    _memfd: Option<std::fs::File>,
    protection: Protection,
}

// SAFETY: the mapping is plain memory; all access goes through atomics or explicit copies.
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    fn map(file: &std::fs::File, len: usize) -> io::Result<*mut u8> {
        // SAFETY: a fresh shared mapping of an open file of at least `len` bytes; the result is checked.
        let p = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if p as isize == -1 || p.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(p as *mut u8)
        }
    }
    /// A sealed anonymous file (Linux): its size can neither shrink nor grow for anyone, so a peer that shares it cannot make the
    /// host's next access raise SIGBUS (Campaign 10, S-1). Its name is `/proc/<pid>/fd/<n>`, which only a process of the same user
    /// can open.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn sealed(len: usize) -> Option<(std::fs::File, PathBuf)> {
        let name = b"yamaar-link\0";
        // SAFETY: `name` is NUL terminated and outlives the call; the kernel only reads it.
        let fd = unsafe {
            syscall(
                SYS_MEMFD_CREATE,
                name.as_ptr(),
                MFD_CLOEXEC | MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return None;
        }
        // SAFETY: `fd` is a fresh descriptor that nothing else owns.
        let f = unsafe { std::fs::File::from_raw_fd(fd as c_int) };
        f.set_len(len as u64).ok()?;
        // SAFETY: plain fcntl on a descriptor we own.
        let r = unsafe {
            fcntl(
                f.as_raw_fd(),
                F_ADD_SEALS,
                F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_SEAL,
            )
        };
        if r != 0 {
            return None;
        }
        let path = PathBuf::from(format!("/proc/{}/fd/{}", std::process::id(), f.as_raw_fd()));
        Some((f, path))
    }
    /// Creates and maps a zero-filled block of `len` bytes. Linux: a sealed memfd whose `path()` is `/proc/<pid>/fd/<n>`. Elsewhere,
    /// or when memfd is refused: a new file at `path` (created exclusively, mode 0600, so an old file is never reused and other
    /// users cannot open it).
    pub fn create(path: &Path, len: usize) -> io::Result<Mapping> {
        if len == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty mapping"));
        }
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        if let Some((f, p)) = Mapping::sealed(len) {
            let ptr = Mapping::map(&f, len)?;
            return Ok(Mapping {
                ptr,
                len,
                path: p,
                owner: false,
                _memfd: Some(f),
                protection: Protection::SealedMemfd,
            });
        }
        #[cfg(target_os = "macos")]
        if let Some(m) = Mapping::create_posix_shm(len) {
            return Ok(m);
        }
        Mapping::create_named(path, len)
    }
    /// macOS (S-5): a POSIX shm object, sized once. Before the block is trusted the size refusal is observed: a second `ftruncate`
    /// (smaller and larger) must fail and `fstat` must still say `len`; if the platform does not behave so, the object is removed
    /// and `None` is returned (the caller falls back to the plain file, reported as `Protection::Unprotected`).
    #[cfg(target_os = "macos")]
    fn create_posix_shm(len: usize) -> Option<Mapping> {
        use std::ffi::CString;
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let (half, double) = (
            i64::try_from(len / 2).ok()?,
            i64::try_from(len.checked_mul(2)?).ok()?,
        );
        let want = i64::try_from(len).ok()?;
        // A name left behind by a crashed earlier run (same pid reused) is EEXIST: take the next counter instead of giving up.
        let (name, c, fd) = (0..16).find_map(|_| {
            let name = shm_name(std::process::id(), N.fetch_add(1, Ordering::Relaxed));
            let c = CString::new(name.clone()).ok()?;
            // SAFETY: `c` is NUL terminated; the mode argument is the variadic `mode_t` (promoted to int).
            let fd = unsafe { shm_open(c.as_ptr(), O_RDWR | O_CREAT | O_EXCL, 0o600 as c_int) };
            (fd >= 0).then_some((name, c, fd))
        })?;
        // SAFETY: `fd` is a fresh descriptor that nothing else owns.
        let f = unsafe { std::fs::File::from_raw_fd(fd) };
        let undo = || {
            // SAFETY: `c` is a valid NUL-terminated name.
            unsafe { shm_unlink(c.as_ptr()) };
        };
        // SAFETY: plain ftruncate on a descriptor we own.
        let sized = unsafe { ftruncate(fd, want) } == 0;
        let shrink_refused = unsafe { ftruncate(fd, half) } != 0;
        let grow_refused = unsafe { ftruncate(fd, double) } != 0;
        let still = f
            .metadata()
            .map(|m| m.len() as usize == len)
            .unwrap_or(false);
        if !(sized && shrink_refused && grow_refused && still) {
            // not the behaviour the design relies on (or fstat reports a rounded size, which the worker's exact-size header check
            // would reject): remove the object and let the caller fall back to the plain file, reported as `Unprotected`
            undo();
            return None;
        }
        let Ok(ptr) = Mapping::map(&f, len) else {
            undo();
            return None;
        };
        Some(Mapping {
            ptr,
            len,
            path: PathBuf::from(name),
            owner: true,
            _memfd: Some(f),
            protection: Protection::FixedSizeShm,
        })
    }
    /// The worker side of `create_posix_shm`: opens the named object and maps it at its (fixed) size.
    #[cfg(target_os = "macos")]
    fn open_posix_shm(path: &Path) -> io::Result<Mapping> {
        use std::ffi::CString;
        let c = CString::new(path.to_str().unwrap_or_default())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad shm name"))?;
        // SAFETY: `c` is NUL terminated.
        let fd = unsafe { shm_open(c.as_ptr(), O_RDWR, 0 as c_int) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a fresh descriptor that nothing else owns.
        let f = unsafe { std::fs::File::from_raw_fd(fd) };
        let len = f.metadata()?.len() as usize;
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "empty shm object",
            ));
        }
        let ptr = Mapping::map(&f, len)?;
        Ok(Mapping {
            ptr,
            len,
            path: path.to_path_buf(),
            owner: false,
            _memfd: Some(f),
            protection: Protection::FixedSizeShm,
        })
    }
    /// A new file-backed block at `path` (exclusive, mode 0600, removed when the owner drops). It cannot be sealed: a peer that has
    /// the file open can still shrink it (see `create`). Used where memfd does not exist.
    pub fn create_named(path: &Path, len: usize) -> io::Result<Mapping> {
        if len == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty mapping"));
        }
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        f.set_len(len as u64)?;
        let ptr = Mapping::map(&f, len)?;
        Ok(Mapping {
            ptr,
            len,
            path: path.to_path_buf(),
            owner: true,
            _memfd: None,
            protection: Protection::Unprotected,
        })
    }
    /// Maps an existing file; its size decides the length.
    pub fn open(path: &Path) -> io::Result<Mapping> {
        #[cfg(target_os = "macos")]
        if path.to_str().is_some_and(|s| s.starts_with(SHM_PREFIX)) {
            return Mapping::open_posix_shm(path);
        }
        let f = OpenOptions::new().read(true).write(true).open(path)?;
        let len = f.metadata()?.len() as usize;
        if len == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "empty file"));
        }
        let ptr = Mapping::map(&f, len)?;
        Ok(Mapping {
            ptr,
            len,
            path: path.to_path_buf(),
            owner: false,
            _memfd: None,
            protection: Protection::Unprotected,
        })
    }
    /// How this block resists a peer that tries to shrink it. A worker-side `open` of a path reports what that path offers.
    pub fn protection(&self) -> Protection {
        self.protection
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
    /// Removes the file name (the mapping stays valid in every process that has it open). Idempotent.
    pub fn unlink(&self) {
        #[cfg(target_os = "macos")]
        if self.protection == Protection::FixedSizeShm {
            if let Ok(c) = std::ffi::CString::new(self.path.to_str().unwrap_or_default()) {
                // SAFETY: a valid NUL-terminated name; the mapping stays valid in every process that has it open.
                unsafe { shm_unlink(c.as_ptr()) };
            }
            return;
        }
        if self._memfd.is_some() {
            return; // anonymous: there is no name to remove
        }
        let _ = std::fs::remove_file(&self.path);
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
        // SAFETY: in range, 4-aligned (the mapping is page aligned), and lives as long as `self`.
        unsafe { &*(self.ptr.add(off) as *const AtomicU32) }
    }
    /// Gets ready what waiting for a word needs, so that waiting and waking do not allocate: on macOS its functions are looked
    /// up, on Linux there is nothing to do (Windows makes its events).
    pub fn prepare_wait(&self, _off: usize) {
        #[cfg(target_os = "macos")]
        futex::functions();
    }
    /// Sleeps until the word at `off` is woken by [`futex_wake`](Self::futex_wake) or `timeout` passes, but only while it still
    /// holds `expected` (the kernel checks that atomically, so a change between the caller's check and the sleep is never missed).
    /// Returns at once if the word differs. Spurious returns happen (signals, timeout): the caller re-checks its condition and
    /// always bounds the wait. Linux x86-64 / aarch64: the shared (cross-process) futex. macOS 14.4 and later:
    /// `os_sync_wait_on_address`, the same thing there. Elsewhere this sleeps at most 200 us (polling). Windows:
    /// `map_windows.rs`.
    pub fn futex_wait(&self, off: usize, expected: u32, timeout: std::time::Duration) {
        let word = self.u32_at(off);
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            let ts = Timespec {
                sec: timeout.as_secs().min(i64::MAX as u64) as i64,
                nsec: i64::from(timeout.subsec_nanos()),
            };
            // SAFETY: `word` is a live, aligned u32 in this mapping; `ts` outlives the call; the kernel only reads both.
            unsafe {
                syscall(
                    SYS_FUTEX,
                    word as *const AtomicU32,
                    FUTEX_WAIT,
                    expected,
                    &ts as *const Timespec,
                    std::ptr::null::<u32>(),
                    0u32,
                );
            }
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )))]
        {
            #[cfg(target_os = "macos")]
            if futex::wait(word.as_ptr(), expected, timeout) {
                return;
            }
            if word.load(std::sync::atomic::Ordering::Acquire) == expected {
                std::thread::sleep(timeout.min(std::time::Duration::from_micros(200)));
            }
        }
    }
    /// Wakes every waiter on the word at `off` (another process included). Does not block. A no-op without futex support
    /// (the waiter then polls).
    pub fn futex_wake(&self, off: usize) {
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            let word = self.u32_at(off);
            // SAFETY: as in `futex_wait`.
            unsafe {
                syscall(
                    SYS_FUTEX,
                    word as *const AtomicU32,
                    FUTEX_WAKE,
                    i32::MAX,
                    std::ptr::null::<Timespec>(),
                    std::ptr::null::<u32>(),
                    0u32,
                );
            }
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )))]
        {
            let _word = self.u32_at(off);
            #[cfg(target_os = "macos")]
            futex::wake(_word.as_ptr());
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
        // SAFETY: unmaps exactly what `map` returned; no reference outlives `self`.
        unsafe {
            munmap(self.ptr as *mut c_void, self.len);
        }
        if self.owner {
            #[cfg(target_os = "macos")]
            if self.protection == Protection::FixedSizeShm {
                self.unlink();
                return;
            }
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
