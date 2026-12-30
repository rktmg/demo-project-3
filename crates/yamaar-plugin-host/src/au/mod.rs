//! Audio Units, version 2 (`.component` bundles), on macOS. Version 3 units live inside applications and are run by the
//! system in processes of its own; they are not supported.
//!
//! The components of a bundle are read from its `Info.plist` (`AudioComponents`), without running its code. One is opened by
//! loading exactly that bundle and registering its factory function in this process, so the unit that runs is the file the
//! project names, whatever else the system knows under the same codes, and any folder can be searched. Bundles older than
//! that key (before Mac OS X 10.6) are refused with a sentence.
//!
//! NOT RUN on a Mac: it is compiled for Apple Silicon and Intel, and the host logic (`instance.rs`) is unit-tested against a
//! stand-in for the framework.
#[cfg(not(target_os = "macos"))]
use crate::hosted::{OpenError, Opened};
use crate::scan::PluginDescription;
use crate::vst3::abi::Tuid;
use std::path::Path;

#[cfg(any(target_os = "macos", test))]
mod ffi;
#[cfg(any(target_os = "macos", test))]
mod instance;
#[cfg(target_os = "macos")]
mod load;
#[cfg(any(target_os = "macos", test))]
mod midi_out;
#[cfg(target_os = "macos")]
mod view;

#[cfg(all(test, not(target_os = "macos")))]
mod fake;

/// One entry of `AudioComponents`. The codes are four characters each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
    pub ty: [u8; 4],
    pub subtype: [u8; 4],
    pub manufacturer: [u8; 4],
    /// `Maker: Name` by convention.
    pub name: String,
    /// `0xMMMMmmbb`.
    pub version: u32,
    pub factory: String,
}

/// The unit's codes and a tag: its id in projects, the same everywhere and always.
pub fn class_id(c: &Component) -> Tuid {
    let mut id = *b"............AU2 ";
    id[..4].copy_from_slice(&c.ty);
    id[4..8].copy_from_slice(&c.subtype);
    id[8..12].copy_from_slice(&c.manufacturer);
    id
}

/// The kinds of unit that fit a track: effects, effects that take notes, instruments, generators.
pub fn usable(ty: &[u8; 4]) -> bool {
    matches!(ty, b"aufx" | b"aumf" | b"aumu" | b"augn")
}

pub fn describe(c: &Component, file: &Path) -> PluginDescription {
    let (vendor, name) = match c.name.split_once(':') {
        Some((v, n)) if !n.trim().is_empty() => (v.trim(), n.trim()),
        _ => ("", c.name.trim()),
    };
    PluginDescription {
        name: name.to_string(),
        vendor: vendor.to_string(),
        version: format!(
            "{}.{}.{}",
            c.version >> 16,
            c.version >> 8 & 255,
            c.version & 255
        ),
        sub_categories: match &c.ty {
            b"aumu" => "Instrument",
            b"augn" => "Fx|Generator",
            _ => "Fx",
        }
        .to_string(),
        uid: crate::vst3::abi::tuid_hex(&class_id(c)),
        file: file.to_path_buf(),
        is_instrument: &c.ty == b"aumu",
    }
}

#[cfg(target_os = "macos")]
pub use load::{open, scan};

#[cfg(not(target_os = "macos"))]
const ELSEWHERE: &str = "Audio Units exist only on macOS";
#[cfg(not(target_os = "macos"))]
pub fn open(_: &Path, _: &Tuid) -> Result<Opened, OpenError> {
    Err(OpenError::Load(ELSEWHERE.into()))
}
#[cfg(not(target_os = "macos"))]
pub fn scan(_: &Path) -> Result<Vec<PluginDescription>, String> {
    Err(ELSEWHERE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_component_becomes_a_description_with_a_lasting_id() {
        let c = Component {
            ty: *b"aumu",
            subtype: *b"Poly",
            manufacturer: *b"YmAr",
            name: "YamAar: Poly Synth".into(),
            version: 0x0001_0203,
            factory: "PolyFactory".into(),
        };
        let d = describe(&c, Path::new("/x/Poly.component"));
        assert_eq!(
            (
                d.vendor.as_str(),
                d.name.as_str(),
                d.version.as_str(),
                d.is_instrument
            ),
            ("YamAar", "Poly Synth", "1.2.3", true)
        );
        // "aumu" "Poly" "YmAr" "AU2 "; projects depend on it
        assert_eq!(d.uid, "61756d75506f6c79596d417241553220");
        let plain = Component {
            name: "NoMaker".into(),
            ty: *b"aufx",
            ..c
        };
        let d = describe(&plain, Path::new("/x"));
        assert_eq!((d.vendor.as_str(), d.name.as_str()), ("", "NoMaker"));
        assert!(usable(b"aufx") && !usable(b"auou") && !usable(b"aumi"));
    }
}
