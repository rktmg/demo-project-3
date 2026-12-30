//! Loading a VST3 module (`.vst3` bundle) and reading its class factory (`IPluginFactory`, `2`, `3`).
//! Which file of a bundle is the module: [`module_binary`]; how it is opened on each system: `native.rs`.
//! Unsafe: the calls through the function pointers the module exports; the module stays loaded while a `Module` lives.
#![allow(unsafe_code)]

use super::abi::*;
use super::com::ComPtr;
use super::native::NativeModule;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use yamaar_core::plugin_formats as formats;

/// What the factory says about the vendor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactoryInfo {
    pub vendor: String,
    pub url: String,
    pub email: String,
    pub flags: i32,
}

/// One class a module exports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassInfo {
    pub cid: Tuid,
    pub category: String,
    pub name: String,
    pub class_flags: u32,
    pub sub_categories: String,
    /// Empty when the factory only knows the first version of the class record.
    pub vendor: String,
    pub version: String,
    pub sdk_version: String,
}

/// The binary inside a bundle (on Linux `Contents/<arch>-linux/<stem>.so`), or the file itself for a single-file module.
/// The name is the bundle's; a bundle that was renamed still has exactly one module in that folder, which is then taken.
pub fn module_binary(bundle: &Path) -> Option<PathBuf> {
    if bundle.is_file() {
        return Some(bundle.to_path_buf());
    }
    let (os, arch) = (formats::Os::current(), std::env::consts::ARCH);
    let named = bundle.join(formats::vst3_module(
        os,
        arch,
        bundle.file_stem()?.to_str()?,
    ));
    if named.is_file() {
        return Some(named);
    }
    let want = named.extension();
    let mut found = std::fs::read_dir(bundle.join(formats::vst3_module_dir(os, arch)))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension() == want);
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// Why there is no module: usually the bundle holds builds for other systems or processors only.
fn no_module(bundle: &Path) -> String {
    let mut have: Vec<String> = std::fs::read_dir(bundle.join("Contents"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n == "MacOS" || n.ends_with("-win") || n.ends_with("-linux"))
        .collect();
    have.sort();
    if have.is_empty() {
        return format!("{}: no module binary found", bundle.display());
    }
    format!(
        "{}: no module binary found for this computer (wanted {}; the bundle has {})",
        bundle.display(),
        formats::vst3_module_dir(formats::Os::current(), std::env::consts::ARCH).display(),
        have.join(", ")
    )
}

type FactoryFn = unsafe extern "C" fn() -> *mut c_void;

/// A loaded module and the factory it handed out.
pub struct Module {
    factory: *mut Com<PluginFactoryVtbl>,
    /// The factory seen as version 2 / 3 (owned references), null when it does not offer them.
    factory2: *mut Com<PluginFactory2Vtbl>,
    factory3: *mut Com<PluginFactory3Vtbl>,
    path: PathBuf,
    /// Last field: the module is left after everything above is gone (`Drop` releases the factories first).
    native: NativeModule,
}

// SAFETY: a module is used from one thread at a time by the code that owns it (the host moves it between threads whole).
unsafe impl Send for Module {}
// SAFETY: after loading, a module is only used through `&self` calls on its factory, which the interface requires to be
// callable from any thread, and through `dlsym`, which is thread safe.
unsafe impl Sync for Module {}

impl Module {
    /// Loads the module of a bundle (or single file) and gets its factory.
    pub fn load(bundle: &Path) -> Result<Module, String> {
        let binary = module_binary(bundle).ok_or_else(|| no_module(bundle))?;
        let native = NativeModule::enter(bundle, &binary).map_err(|e| {
            if e.contains(&*binary.to_string_lossy()) {
                e
            } else {
                format!("{}: {e}", binary.display())
            }
        })?;
        let get = native.symbol("GetPluginFactory");
        if get.is_null() {
            return Err(format!(
                "{}: the module does not export GetPluginFactory",
                binary.display()
            ));
        }
        // SAFETY: the exported function has the signature the VST3 module interface defines.
        let f = unsafe { std::mem::transmute::<*mut c_void, FactoryFn>(get)() };
        if f.is_null() {
            return Err(format!(
                "{}: GetPluginFactory returned nothing",
                binary.display()
            ));
        }
        let mut m = Module {
            factory: f.cast(),
            factory2: std::ptr::null_mut(),
            factory3: std::ptr::null_mut(),
            path: binary,
            native,
        };
        m.factory3 = m.query(&PLUGIN_FACTORY3_IID).cast();
        m.factory2 = m.query(&PLUGIN_FACTORY2_IID).cast();
        Ok(m)
    }

    /// `queryInterface` on the factory: an owned reference, or null.
    fn query(&self, iid: &Tuid) -> *mut c_void {
        let mut out: *mut c_void = std::ptr::null_mut();
        // SAFETY: the factory pointer is a live COM object; its table starts with the FUnknown members.
        let r = unsafe {
            ((*(*self.factory).vtbl).base.query_interface)(
                self.factory.cast(),
                iid.as_ptr(),
                &mut out,
            )
        };
        if r == RESULT_OK {
            out
        } else {
            std::ptr::null_mut()
        }
    }

    /// Creates an object of class `cid` and asks it for interface `iid`; the result is an owned reference.
    pub fn create_instance<V>(&self, cid: &Tuid, iid: &Tuid) -> Result<ComPtr<V>, String> {
        let cid = &canonical(cid); // back to the order this system's modules use
        let mut obj: *mut c_void = std::ptr::null_mut();
        // SAFETY: live factory; both ids are 16 bytes; `obj` is a valid out pointer.
        let r = unsafe {
            ((*(*self.factory).vtbl).create_instance)(
                self.factory.cast(),
                cid.as_ptr(),
                iid.as_ptr(),
                &mut obj,
            )
        };
        if r != RESULT_OK {
            return Err(format!("createInstance failed (result {r})"));
        }
        // SAFETY: kResultOk means an owned reference to an interface with id `iid`, whose table the caller chose as `V`.
        unsafe { ComPtr::from_raw(obj) }
            .ok_or_else(|| "createInstance returned no object".to_string())
    }

    /// An exported function of the module (tests use it to read the fixture's counters).
    ///
    /// # Safety
    /// `T` must be the exact function pointer type the module exports under `name`.
    pub unsafe fn symbol<T: Copy>(&self, name: &str) -> Option<T> {
        assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<*mut c_void>());
        let p = self.native.symbol(name);
        // SAFETY: size checked above; the caller vouches for the type.
        (!p.is_null()).then(|| std::mem::transmute_copy::<*mut c_void, T>(&p))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn factory_info(&self) -> FactoryInfo {
        let mut info = PFactoryInfo {
            vendor: [0; 64],
            url: [0; 256],
            email: [0; 128],
            flags: 0,
        };
        // SAFETY: the factory is live; `info` has the size the interface defines.
        let r =
            unsafe { ((*(*self.factory).vtbl).get_factory_info)(self.factory.cast(), &mut info) };
        if r != RESULT_OK {
            return FactoryInfo::default();
        }
        FactoryInfo {
            vendor: text8(&info.vendor),
            url: text8(&info.url),
            email: text8(&info.email),
            flags: info.flags,
        }
    }

    pub fn class_count(&self) -> usize {
        // SAFETY: the factory is live.
        unsafe { ((*(*self.factory).vtbl).count_classes)(self.factory.cast()) }.max(0) as usize
    }

    /// Every class, using the newest class record the factory offers (unicode, version 2, or the first).
    pub fn classes(&self) -> Vec<ClassInfo> {
        (0..self.class_count())
            .filter_map(|i| self.class_at(i as i32))
            .collect()
    }

    fn class_at(&self, i: i32) -> Option<ClassInfo> {
        // SAFETY (all three branches): the factory objects are live; each record has the size the interface defines and is
        // filled in by the plug-in only when the call returns kResultOk.
        if !self.factory3.is_null() {
            let mut w: PClassInfoW = unsafe { std::mem::zeroed() };
            let r = unsafe {
                ((*(*self.factory3).vtbl).get_class_info_unicode)(self.factory3.cast(), i, &mut w)
            };
            if r == RESULT_OK {
                return Some(ClassInfo {
                    cid: canonical(&w.cid),
                    category: text8(&w.category),
                    name: text16(&w.name),
                    class_flags: w.class_flags,
                    sub_categories: text8(&w.sub_categories),
                    vendor: text16(&w.vendor),
                    version: text16(&w.version),
                    sdk_version: text16(&w.sdk_version),
                });
            }
        }
        if !self.factory2.is_null() {
            let mut c: PClassInfo2 = unsafe { std::mem::zeroed() };
            let r = unsafe {
                ((*(*self.factory2).vtbl).get_class_info2)(self.factory2.cast(), i, &mut c)
            };
            if r == RESULT_OK {
                return Some(ClassInfo {
                    cid: canonical(&c.cid),
                    category: text8(&c.category),
                    name: text8(&c.name),
                    class_flags: c.class_flags,
                    sub_categories: text8(&c.sub_categories),
                    vendor: text8(&c.vendor),
                    version: text8(&c.version),
                    sdk_version: text8(&c.sdk_version),
                });
            }
        }
        let mut c: PClassInfo = unsafe { std::mem::zeroed() };
        let r = unsafe { ((*(*self.factory).vtbl).get_class_info)(self.factory.cast(), i, &mut c) };
        (r == RESULT_OK).then(|| ClassInfo {
            cid: canonical(&c.cid),
            category: text8(&c.category),
            name: text8(&c.name),
            class_flags: 0,
            sub_categories: String::new(),
            vendor: String::new(),
            version: String::new(),
            sdk_version: String::new(),
        })
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: release every reference taken from the factory; the module itself is left when `native` drops, after this.
        unsafe {
            for p in [self.factory3.cast::<c_void>(), self.factory2.cast()] {
                if !p.is_null() {
                    let c: *mut Com<FUnknownVtbl> = p.cast();
                    ((*(*c).vtbl).release)(p);
                }
            }
            let c: *mut Com<FUnknownVtbl> = self.factory.cast();
            ((*(*c).vtbl).release)(self.factory.cast());
        }
    }
}
