//! Reading a `.component` bundle and making a unit from it. macOS only. NOT RUN on a Mac.
//! Unsafe: CoreFoundation dictionaries of the bundle, and the component registry of this process.
#![allow(unsafe_code)]
use super::ffi::*;
use super::instance::Instance;
use super::{class_id, describe, usable, Component};
use crate::cf::{self, CfRef};
use crate::hosted::{OpenError, Opened};
use crate::mac::bundle::Bundle;
use crate::scan::PluginDescription;
use crate::vst3::abi::Tuid;
use std::path::Path;

/// A value of a dictionary, if it has the type.
unsafe fn value(d: CfRef, key: &str, ty: usize) -> Option<CfRef> {
    let k = cf::new_string(key)?;
    let v = cf::CFDictionaryGetValue(d, k.get());
    (!v.is_null() && cf::CFGetTypeID(v) == ty).then_some(v)
}
unsafe fn text(d: CfRef, key: &str) -> Option<String> {
    cf::string(value(d, key, cf::CFStringGetTypeID())?)
}
/// Four characters of the system's old Roman character set, one byte each; letters outside ASCII do not occur in practice.
unsafe fn four(d: CfRef, key: &str) -> Option<[u8; 4]> {
    let t = text(d, key)?;
    let b: Vec<u8> = t.chars().map(|c| u8::try_from(c).unwrap_or(b'?')).collect();
    b.try_into().ok()
}

fn components(b: &Bundle) -> Result<Vec<Component>, String> {
    let info = b.info();
    if info.is_null() {
        return Err("it has no Info.plist".into());
    }
    // SAFETY: the dictionary belongs to the bundle, which outlives this; every value's type is checked before use.
    unsafe {
        let list = value(info, "AudioComponents", cf::CFArrayGetTypeID())
            .ok_or("it does not say which Audio Units it holds (made for Mac OS X before 10.6)")?;
        let mut out = Vec::new();
        for i in 0..cf::CFArrayGetCount(list) {
            let d = cf::CFArrayGetValueAtIndex(list, i);
            if d.is_null() || cf::CFGetTypeID(d) != cf::CFDictionaryGetTypeID() {
                continue;
            }
            let (Some(ty), Some(subtype), Some(manufacturer), Some(factory)) = (
                four(d, "type"),
                four(d, "subtype"),
                four(d, "manufacturer"),
                text(d, "factoryFunction"),
            ) else {
                continue;
            };
            let mut version = 0i64;
            if let Some(n) = value(d, "version", cf::CFNumberGetTypeID()) {
                cf::CFNumberGetValue(n, 4, (&mut version as *mut i64).cast()); // kCFNumberSInt64Type
            }
            out.push(Component {
                ty,
                subtype,
                manufacturer,
                name: text(d, "name").unwrap_or_default(),
                version: version as u32,
                factory,
            });
        }
        Ok(out)
    }
}

pub fn scan(path: &Path) -> Result<Vec<PluginDescription>, String> {
    let say = |e: String| format!("{}: {e}", path.display());
    let b = Bundle::open(path).map_err(say)?;
    let all = components(&b).map_err(say)?;
    let v: Vec<PluginDescription> = all
        .iter()
        .filter(|c| usable(&c.ty))
        .map(|c| describe(c, path))
        .collect();
    if v.is_empty() {
        return Err(say("it holds no effect, instrument or generator".into()));
    }
    Ok(v)
}

pub fn open(path: &Path, class: &Tuid) -> Result<Opened, OpenError> {
    let say = |e: String| OpenError::Load(format!("{}: {e}", path.display()));
    let c = components(&Bundle::open(path).map_err(say)?)
        .map_err(say)?
        .into_iter()
        .find(|c| class_id(c) == *class)
        .ok_or_else(|| {
            OpenError::Create(format!(
                "{}: this plug-in is not in the bundle",
                path.display()
            ))
        })?;
    // a clear word about the processor before macOS gives its own
    for f in std::fs::read_dir(path.join("Contents/MacOS"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if f.path().is_file() {
            crate::dl::check_arch(&f.path()).map_err(OpenError::Load)?;
        }
    }
    let b = Bundle::load(path).map_err(say)?;
    let factory = b.symbol(&c.factory);
    if factory.is_null() {
        return Err(say(format!("its function {} is missing", c.factory)));
    }
    let name = cf::new_string(&c.name).ok_or_else(|| say("its name cannot be used".into()))?;
    let d = ComponentDescription {
        ty: code(&c.ty),
        subtype: code(&c.subtype),
        manufacturer: code(&c.manufacturer),
        flags: 0,
        mask: 0,
    };
    // SAFETY: the factory function of a loaded bundle that is never unloaded; valid pointers.
    let unit = unsafe {
        let component = AudioComponentRegister(&d, name.get(), c.version, factory);
        if component.is_null() {
            return Err(OpenError::Create("macOS did not take the plug-in".into()));
        }
        let mut u: Unit = std::ptr::null_mut();
        let e = AudioComponentInstanceNew(component, &mut u);
        if e != 0 || u.is_null() {
            return Err(OpenError::Create(format!("{} (error {e})", c.name)));
        }
        u
    };
    let about = describe(&c, path);
    Ok(Opened {
        name: about.name,
        is_instrument: about.is_instrument,
        instance: Box::new(Instance::new(unit, d.ty, *class, Box::new(b))),
    })
}
