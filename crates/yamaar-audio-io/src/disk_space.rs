//! Free space on the volume of a folder (checkpoint 08bi): the recorder refuses to start on a nearly full disk.
//! System calls without crates: `statvfs` (Linux, macOS) and `GetDiskFreeSpaceExW` (Windows).
//!
//! STATUS: the Linux path is UNIT TESTED and RUNTIME VERIFIED on Linux x86-64 only; the Windows path ran UNDER WINE ONLY. The macOS
//! path is WRITTEN, type-checked on Linux (`check-foreign-backends`), NOT LINKED OR RUN there: its
//! `statvfs` field offsets are unverified until then. On any failure or on another
//! system the answer is `None` ("cannot tell"), and the recorder then does not refuse (as the original: `! ec`).
#![allow(unsafe_code)]

use std::path::Path;

/// Bytes a normal user can still write on the volume that holds `folder`; `None` when the system cannot tell.
pub fn available_bytes(folder: &Path) -> Option<u64> {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    return linux::available_bytes(folder);
    #[cfg(target_os = "macos")]
    return macos::available_bytes(folder);
    #[cfg(target_os = "windows")]
    return windows::free_and_total(folder).map(|(free, _)| free);
    // Reached only on a platform with no back-end above; elsewhere the `return` before it makes it unreachable.
    #[allow(unreachable_code)]
    {
        let _ = folder;
        None
    }
}

/// Bytes a normal user can still write on the volume that holds `folder`, and its size. Windows only so far; `None` elsewhere.
pub fn free_and_total(folder: &Path) -> Option<(u64, u64)> {
    #[cfg(target_os = "windows")]
    return windows::free_and_total(folder);
    #[allow(unreachable_code)]
    {
        let _ = folder;
        None
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use std::ffi::{c_char, c_int, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    extern "C" {
        fn statvfs(path: *const c_char, buf: *mut u64) -> c_int;
    }

    /// glibc / musl 64-bit `struct statvfs`: `f_bsize`, `f_frsize`, `f_blocks`, `f_bfree`, `f_bavail`, ... all 64-bit.
    pub fn available_bytes(folder: &Path) -> Option<u64> {
        let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
        let mut buf = [0u64; 32]; // the real struct is 112 bytes
                                  // SAFETY: `path` is a NUL-terminated string and `buf` is larger than the structure the call fills.
        if unsafe { statvfs(path.as_ptr(), buf.as_mut_ptr()) } != 0 {
            return None;
        }
        buf[4].checked_mul(buf[1])
    }
}

#[cfg(any(target_os = "macos", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos {
    use std::ffi::{c_char, c_int, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    extern "C" {
        fn statvfs(path: *const c_char, buf: *mut u64) -> c_int;
    }

    /// macOS `struct statvfs`: `f_bsize` and `f_frsize` are 64-bit, then `f_blocks`, `f_bfree`, `f_bavail` are 32-bit
    /// (bytes 16..28), little endian on every Mac.
    pub fn available_bytes(folder: &Path) -> Option<u64> {
        let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
        let mut buf = [0u64; 32];
        // SAFETY: as on Linux.
        if unsafe { statvfs(path.as_ptr(), buf.as_mut_ptr()) } != 0 {
            return None;
        }
        let bavail = buf[3] & 0xffff_ffff;
        bavail.checked_mul(buf[1])
    }
}

#[cfg(any(target_os = "windows", feature = "check-foreign-backends"))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod windows {
    use std::path::Path;

    #[cfg_attr(target_os = "windows", link(name = "kernel32"))]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            avail: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }

    /// What the user can still write, and the size of the volume.
    pub fn free_and_total(folder: &Path) -> Option<(u64, u64)> {
        let wide: Vec<u16> = folder
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        // SAFETY: `wide` is NUL-terminated and the three outputs are valid for writes.
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
        (ok != 0).then_some((avail, total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    #[test]
    fn the_temp_folder_reports_some_free_space() {
        let n = available_bytes(&std::env::temp_dir()).expect("statvfs works on Linux");
        assert!(n > 0, "this test machine has some free disk");
    }

    #[test]
    fn a_missing_folder_gives_none() {
        assert_eq!(
            available_bytes(Path::new("/definitely/not/here/yamaar")),
            None
        );
    }
}
