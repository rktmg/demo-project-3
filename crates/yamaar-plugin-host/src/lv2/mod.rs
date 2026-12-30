//! LV2 hosting: metadata (`turtle.rs`, `bundle.rs`), the C interface (`abi.rs`), what the host offers a plug-in (`host.rs`), a
//! running instance (`instance.rs`), its saved settings (`settings.rs`) and its X11 window (`ui.rs`).
//!
//! What a plug-in needs is known from its metadata before its code is loaded. A plug-in that needs something this host does
//! not have is refused with a sentence naming it ([`Plugin::refusal`]); it is never loaded half-working.
//!
//! Supported: audio ports (one or two channels in and out, a side chain), control ports, atom sequence ports with MIDI and
//! `time:Position`, `urid`, `options`, `buf-size` (bounded), `worker`, `state` (with default state), `log`, latency, and
//! `ui:X11UI` windows. Not supported: CV ports, more than two main channels, dynamic manifests, fixed or power-of-two block
//! lengths, `state:makePath`, the long deprecated `event` and `uri-map` extensions, Gtk and Qt windows, and listing the
//! presets that come with a plug-in.
#[cfg(all(unix, not(target_os = "macos")))]
mod abi;
pub mod bundle;
#[cfg(all(unix, not(target_os = "macos")))]
mod host;
#[cfg(all(unix, not(target_os = "macos")))]
mod instance;
#[cfg(all(unix, not(target_os = "macos")))]
mod settings;
pub mod turtle;
#[cfg(all(unix, not(target_os = "macos")))]
mod ui;

use crate::hosted::{OpenError, Opened};
use crate::scan::PluginDescription;
use crate::vst3::abi::{tuid_hex, Tuid};
use bundle::Plugin;
use std::path::Path;

/// The 16 bytes that name an LV2 plug-in in projects and in the scan list: FNV-1a (128 bit) of its URI, which is what LV2
/// itself identifies plug-ins by. It must never change.
pub fn class_id(uri: &str) -> Tuid {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in uri.bytes() {
        h ^= u128::from(b);
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
    h.to_be_bytes()
}

/// The plug-ins of a bundle, from its metadata alone: no code of the plug-in runs.
pub fn scan(dir: &Path) -> Result<Vec<PluginDescription>, String> {
    Ok(bundle::read(dir)?
        .into_iter()
        .map(|p| PluginDescription {
            uid: tuid_hex(&class_id(&p.uri)),
            is_instrument: p.instrument,
            sub_categories: p.categories(),
            name: p.name,
            vendor: p.author,
            version: p.version,
            file: dir.to_path_buf(),
        })
        .collect())
}

/// The plug-in of a bundle, loaded. Its metadata is checked first: one this host cannot run is refused before its code runs.
pub fn open(dir: &Path, class: &Tuid) -> Result<Opened, OpenError> {
    let p: Plugin = bundle::read(dir)
        .map_err(OpenError::Load)?
        .into_iter()
        .find(|p| class_id(&p.uri) == *class)
        .ok_or_else(|| {
            OpenError::Create(format!(
                "{}: this plug-in is not in the bundle",
                dir.display()
            ))
        })?;
    if let Some(why) = p.refusal() {
        return Err(OpenError::Create(format!("{}: {why}", p.name)));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    return {
        let (name, is_instrument) = (p.name.clone(), p.instrument);
        instance::Instance::create(p, *class).map(|i| Opened {
            name,
            is_instrument,
            instance: Box::new(i),
        })
    };
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    Err(OpenError::Load(
        "LV2 plug-ins are loaded on Linux only".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_keeps_its_id_for_ever() {
        // the published check values of FNV-1a 128; projects depend on them
        assert_eq!(tuid_hex(&class_id("")), "6c62272e07bb014262b821756295c58d");
        assert_eq!(tuid_hex(&class_id("a")), "d228cb696f1a8caf78912b704e4a8964");
        assert_ne!(class_id("http://a/amp"), class_id("http://a/amp2"));
    }
}
