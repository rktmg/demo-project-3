//! CP09c crash fixtures. Only in a build with `--cfg yamaar_variants`; the ordinary fixture (CP09a/CP09b tests) has none of this.
//! The mode is chosen by the file stem of the module binary (found with `dladdr`), so one build serves every crash test: the
//! test copies the same `.so` to `<Mode>.vst3/Contents/<arch>-linux/<Mode>.so`. Our own code: a host that survives these has
//! been tested against our reading of how plug-ins fail, not against third-party plug-ins.
#![allow(dead_code)]

#[cfg(not(yamaar_variants))]
mod off {
    pub fn on_entry() {}
    pub fn on_factory() {}
    pub fn on_create(_gain: bool) {}
    pub fn on_process() {}
    pub fn on_editor_timer() {}
    pub fn bad_metadata() -> bool {
        false
    }
    pub fn blank_state() -> bool {
        false
    }
    pub fn refuses_state() -> bool {
        false
    }
}
#[cfg(not(yamaar_variants))]
pub use off::*;

#[cfg(yamaar_variants)]
mod on {
    #[cfg(windows)]
    use std::ffi::c_uint;
    #[cfg(unix)]
    use std::ffi::{c_char, CStr};
    use std::ffi::{c_int, c_void};
    use std::sync::OnceLock;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Mode {
        Normal,
        CrashOnEntry,
        AbortOnEntry,
        CrashInFactory,
        HangOnEntry,
        HangInFactory,
        ExitInEntry,
        StdoutNoise,
        BadMetadata,
        SlowButOk,
        CrashOnCreate,
        /// Only the class with the gain crashes when it is made.
        CrashOnGain,
        CrashOnProcess,
        StackOverflow,
        SpawnChildHang,
        /// Saves a one-byte zero state and refuses it (DPF with nothing to save).
        BlankState,
        /// Refuses its own, non-blank state.
        RefusesState,
        /// Works (and passes validation) until a file `<bundle>.trip` exists; then it does in `process` what the file says:
        /// `crash`, `abort` or `hang` (`load`: it crashes when an instance is made).
        Tripwire,
    }

    #[cfg(unix)]
    #[repr(C)]
    struct DlInfo {
        fname: *const c_char,
        fbase: *mut c_void,
        sname: *const c_char,
        saddr: *mut c_void,
    }
    extern "C" {
        #[cfg(unix)]
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
        fn _exit(code: c_int) -> !;
        fn abort() -> !;
        #[cfg(unix)]
        fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
        #[cfg(windows)]
        #[link_name = "_write"]
        fn write(fd: c_int, buf: *const c_void, n: c_uint) -> c_int;
    }
    #[cfg(windows)]
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleExW(flags: u32, address: *const c_void, out: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, n: u32) -> u32;
    }

    fn from_stem(stem: &str) -> Mode {
        match stem.to_ascii_lowercase().as_str() {
            "crashonentry" => Mode::CrashOnEntry,
            "abortonentry" => Mode::AbortOnEntry,
            "crashinfactory" => Mode::CrashInFactory,
            "hangonentry" => Mode::HangOnEntry,
            "hanginfactory" => Mode::HangInFactory,
            "exitinentry" => Mode::ExitInEntry,
            "stdoutnoise" => Mode::StdoutNoise,
            "badmetadata" => Mode::BadMetadata,
            "slowbutok" => Mode::SlowButOk,
            "crashoncreate" => Mode::CrashOnCreate,
            "crashongain" => Mode::CrashOnGain,
            "crashonprocess" => Mode::CrashOnProcess,
            "stackoverflow" => Mode::StackOverflow,
            "spawnchildhang" => Mode::SpawnChildHang,
            "blankstate" => Mode::BlankState,
            "refusesstate" => Mode::RefusesState,
            "tripwire" => Mode::Tripwire,
            _ => Mode::Normal,
        }
    }

    #[cfg(windows)]
    fn module_path() -> Option<String> {
        let mut m = std::ptr::null_mut();
        let mut b = [0u16; 1024];
        // SAFETY: the address of one of our own functions (flags: by address, no reference); a buffer of the stated size.
        let n = unsafe {
            if GetModuleHandleExW(4 | 2, module_path as *const () as *const c_void, &mut m) == 0 {
                return None;
            }
            GetModuleFileNameW(m, b.as_mut_ptr(), b.len() as u32)
        };
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }

    /// The path of this module's binary (as the loader knows it), if it can be found.
    #[cfg(unix)]
    fn module_path() -> Option<String> {
        let mut info = DlInfo {
            fname: std::ptr::null(),
            fbase: std::ptr::null_mut(),
            sname: std::ptr::null(),
            saddr: std::ptr::null_mut(),
        };
        // SAFETY: dladdr with the address of one of our own functions and a valid out structure.
        let ok = unsafe { dladdr(module_path as *const () as *const c_void, &mut info) };
        if ok == 0 || info.fname.is_null() {
            return None;
        }
        // SAFETY: dladdr gives a NUL-terminated path that stays valid while the library is loaded.
        Some(
            unsafe { CStr::from_ptr(info.fname) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    pub fn mode() -> Mode {
        static M: OnceLock<Mode> = OnceLock::new();
        *M.get_or_init(|| {
            let Some(path) = module_path() else {
                return Mode::Normal;
            };
            // `<binary>.fixed` next to the module = "the plug-in was repaired": behave like the ordinary fixture
            if std::path::Path::new(&format!("{path}.fixed")).exists() {
                return Mode::Normal;
            }
            let stem = std::path::Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            from_stem(&stem)
        })
    }

    fn segv() -> ! {
        // SAFETY: deliberate crash: a write to an unmapped page.
        unsafe { std::ptr::write_volatile(std::ptr::null_mut::<u8>().wrapping_add(8), 1) };
        loop {
            std::hint::spin_loop();
        }
    }
    fn hang() -> ! {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    // Deliberate (only with `--cfg yamaar_variants`): the stack-overflow fixture recurses until the stack runs out.
    #[allow(unconditional_recursion)]
    fn recurse(n: u64) -> u64 {
        let a = [n as u8; 2048];
        std::hint::black_box(&a);
        recurse(n + 1) + a[0] as u64
    }

    fn wire() -> String {
        static WIRE: OnceLock<Option<String>> = OnceLock::new();
        // <bundle>/Contents/<arch>/<binary>
        let wire = WIRE.get_or_init(|| {
            let m = module_path()?;
            let b = std::path::Path::new(&m).ancestors().nth(3)?;
            Some(format!("{}.trip", b.display()))
        });
        wire.as_ref()
            .and_then(|w| std::fs::read_to_string(w).ok())
            .map(|t| t.trim().to_string())
            .unwrap_or_default()
    }
    fn trip() {
        match wire().as_str() {
            "crash" => segv(),
            // SAFETY: deliberate abort.
            "abort" => unsafe { abort() },
            "hang" => hang(),
            _ => {}
        }
    }

    pub fn on_entry() {
        match mode() {
            Mode::CrashOnEntry => segv(),
            // SAFETY: deliberate abort.
            Mode::AbortOnEntry => unsafe { abort() },
            // SAFETY: deliberate exit without any cleanup.
            Mode::ExitInEntry => unsafe { _exit(7) },
            Mode::HangOnEntry => hang(),
            Mode::StackOverflow => {
                std::process::exit(recurse(0) as i32);
            }
            Mode::SlowButOk => std::thread::sleep(std::time::Duration::from_millis(1500)),
            Mode::StdoutNoise => {
                // what a careless plug-in does: text and bytes that look like a frame, straight to fd 1 and through stdio
                let junk = b"YPW1\x01\x00\x01\xff\xff\xff\xffhello from a noisy plug-in\n";
                // SAFETY: writing a valid buffer to fd 1.
                unsafe { write(1, junk.as_ptr() as *const c_void, junk.len() as _) };
                println!("plug-in banner: loaded");
            }
            Mode::SpawnChildHang => {
                #[cfg(unix)]
                let (program, args) = ("sleep", ["300"]);
                #[cfg(windows)]
                let (program, args) = ("ping", ["-n", "300", "127.0.0.1"]);
                if let Ok(child) = std::process::Command::new(program).args(args).spawn() {
                    // the test reads the child's id from next to the module binary
                    if let Some(p) = module_path() {
                        let _ = std::fs::write(format!("{p}.child.pid"), child.id().to_string());
                    }
                    std::mem::forget(child);
                }
                hang()
            }
            _ => {}
        }
    }
    pub fn on_factory() {
        match mode() {
            Mode::CrashInFactory => segv(),
            Mode::HangInFactory => hang(),
            _ => {}
        }
    }
    pub fn on_create(gain: bool) {
        if mode() == Mode::CrashOnGain && gain {
            segv()
        }
        if mode() == Mode::CrashOnCreate || (mode() == Mode::Tripwire && wire() == "load") {
            segv()
        }
    }
    pub fn on_process() {
        match mode() {
            Mode::CrashOnProcess => segv(),
            Mode::Tripwire => trip(),
            _ => {}
        }
    }
    /// Called by the timer of the editor window: while the wire says so a dialog of the plug-in is open, which keeps the thread
    /// of the window in a loop of the plug-in's own.
    pub fn on_editor_timer() {
        while mode() == Mode::Tripwire && wire() == "dialog" {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    pub fn bad_metadata() -> bool {
        mode() == Mode::BadMetadata
    }
    pub fn blank_state() -> bool {
        mode() == Mode::BlankState
    }
    pub fn refuses_state() -> bool {
        mode() == Mode::RefusesState
    }
}
#[cfg(yamaar_variants)]
pub use on::*;
