//! How a VST3 module is opened, entered and left on each system:
//! * Linux: `dlopen`, `ModuleEntry(handle)`, `ModuleExit()`; the entry function is required.
//! * Windows: `LoadLibrary`, `InitDll()`, `ExitDll()`; both are optional.
//! * macOS: the bundle is opened with CoreFoundation, `bundleEntry(CFBundleRef)`, `bundleExit()`.
//!
//! Unsafe: calls through the module's exported functions, whose signatures the VST3 module interface defines.
#![allow(unsafe_code)]
use std::ffi::c_void;
use std::path::Path;

type ExitFn = unsafe extern "C" fn() -> bool;

/// A module that was entered; left and closed when dropped.
pub struct NativeModule {
    exit: Option<ExitFn>,
    #[cfg(not(target_os = "macos"))]
    lib: crate::dl::Library,
    #[cfg(target_os = "macos")]
    lib: crate::mac::bundle::Bundle,
}

impl NativeModule {
    /// `bundle` is what the user has (a bundle or a single file), `binary` the module in it.
    pub fn enter(bundle: &Path, binary: &Path) -> Result<NativeModule, String> {
        #[cfg(target_os = "macos")]
        {
            crate::dl::check_arch(binary)?;
            let lib = crate::mac::bundle::Bundle::load(bundle)?;
            let (entry, exit) = (lib.symbol("bundleEntry"), lib.symbol("bundleExit"));
            if entry.is_null() || exit.is_null() {
                return Err("the module does not export bundleEntry and bundleExit".into());
            }
            // SAFETY: the signatures the module interface defines; the bundle reference stays valid while `lib` lives.
            unsafe {
                let entry: unsafe extern "C" fn(*const c_void) -> bool = std::mem::transmute(entry);
                if !entry(lib.as_ptr()) {
                    return Err("bundleEntry failed".into());
                }
                Ok(NativeModule {
                    exit: Some(std::mem::transmute::<*mut c_void, ExitFn>(exit)),
                    lib,
                })
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = bundle;
            let lib = crate::dl::Library::open(binary)?;
            let (entry_name, exit_name) = if cfg!(windows) {
                ("InitDll", "ExitDll")
            } else {
                ("ModuleEntry", "ModuleExit")
            };
            let (entry, exit) = (lib.symbol(entry_name), lib.symbol(exit_name));
            if entry.is_null() && !cfg!(windows) {
                return Err(format!("the module does not export {entry_name}"));
            }
            if !entry.is_null() {
                // SAFETY: the signatures the module interface defines. `InitDll` takes no argument; one that is passed all
                // the same is not looked at by the C calling convention.
                let ok = unsafe {
                    let f: unsafe extern "C" fn(*mut c_void) -> bool = std::mem::transmute(entry);
                    f(lib.handle())
                };
                if !ok {
                    return Err(format!("{entry_name} failed"));
                }
            }
            // SAFETY: as above.
            let exit = (!exit.is_null())
                .then(|| unsafe { std::mem::transmute::<*mut c_void, ExitFn>(exit) });
            Ok(NativeModule { exit, lib })
        }
    }

    pub fn symbol(&self, name: &str) -> *mut c_void {
        self.lib.symbol(name)
    }
}

impl Drop for NativeModule {
    fn drop(&mut self) {
        if let Some(x) = self.exit {
            // SAFETY: entered once, left once; the caller has released everything it got from the module.
            unsafe { x() };
        }
    }
}
