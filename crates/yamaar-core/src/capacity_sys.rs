//! The only unsafe code of yamaar-core: the two operating-system memory queries (Windows `GlobalMemoryStatusEx`, macOS
//! `sysctlbyname("hw.memsize")`). They are written to the documented signatures. There is no Windows or macOS machine here: the
//! Windows query is cross-compiled and run under Wine, the macOS one is only type-checked. On Linux only the structure below
//! is compiled, and a test checks its size.
#![allow(unsafe_code)]
#![allow(dead_code)]

/// `MEMORYSTATUSEX` of the Windows API (64 bytes). Declared on every platform so its size can be checked by a test here.
#[repr(C)]
#[allow(dead_code)]
pub(crate) struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[cfg(windows)]
pub(crate) fn windows_available() -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut m = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // One call at a time. Wine keeps the answer for a second, and a second thread that asks while the first answer is
    // still being filled in is handed all zeros.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: `m` is a correctly sized, writable MEMORYSTATUSEX with `length` set, as the API requires.
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) };
    // (no memory at all available cannot be: an empty answer is no answer)
    (ok != 0 && m.total_phys != 0 && m.avail_phys != 0).then_some(m.avail_phys)
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_estimate() -> Option<u64> {
    extern "C" {
        fn sysctlbyname(
            name: *const std::os::raw::c_char,
            oldp: *mut std::os::raw::c_void,
            oldlenp: *mut usize,
            newp: *mut std::os::raw::c_void,
            newlen: usize,
        ) -> std::os::raw::c_int;
    }
    let mut mem: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: the name is NUL terminated; `mem` and `len` describe a writable u64 as sysctlbyname requires.
    let r = unsafe {
        sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut mem as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0 && len == 8).then_some(mem / 2)
}
