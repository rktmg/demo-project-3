//! Finding plug-ins on disk and listing what a bundle holds, whatever its format ([`Format::of_bundle`]). Listing a VST3
//! bundle runs code of it, so it belongs in the worker process; LV2 bundles and Audio Units are listed from their text files
//! and their `Info.plist`.
//! A bundle that cannot be listed is a problem of that bundle and does not stop a scan.
use crate::vst3::abi::{tuid_hex, AUDIO_MODULE_CLASS};
use crate::vst3::module::Module;
use std::path::{Path, PathBuf};
use yamaar_core::plugin_formats::{search_folders, Format, Os};

/// One plug-in class found by a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginDescription {
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// Sub categories as the plug-in wrote them, e.g. `Fx|Delay`.
    pub sub_categories: String,
    /// Class id, 32 lower-case hex characters.
    pub uid: String,
    pub file: PathBuf,
    pub is_instrument: bool,
}

/// A module that could not be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanProblem {
    pub file: PathBuf,
    pub message: String,
}

#[derive(Default, Debug)]
pub struct ScanResult {
    pub found: Vec<PluginDescription>,
    pub problems: Vec<ScanProblem>,
}

/// The folders searched by default on this system, for every format it has.
pub fn default_folders(home: Option<&Path>) -> Vec<PathBuf> {
    search_folders(Os::current(), home, |n| std::env::var_os(n))
}

/// Every bundle of a format this system has under `folder` (a bundle is not searched inside), sorted.
pub fn find_bundles(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(folder, 0, &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if Format::of_bundle(&p).is_some_and(|f| Os::current().formats().contains(&f)) {
            out.push(p);
        } else if depth < 4 && p.is_dir() {
            walk(&p, depth + 1, out);
        }
    }
}

/// Lists the plug-ins of one bundle.
pub fn scan_bundle(bundle: &Path) -> Result<Vec<PluginDescription>, String> {
    match crate::hosted::loadable_format(bundle)? {
        Format::Vst3 => scan_vst3(bundle),
        Format::Lv2 => crate::lv2::scan(bundle),
        Format::Au => crate::au::scan(bundle),
    }
}

fn scan_vst3(bundle: &Path) -> Result<Vec<PluginDescription>, String> {
    let module = Module::load(bundle)?;
    let mut v = Vec::new();
    for c in module.classes() {
        if c.category != AUDIO_MODULE_CLASS {
            continue;
        }
        v.push(PluginDescription {
            is_instrument: c.sub_categories.split('|').any(|s| s == "Instrument"),
            name: c.name,
            vendor: c.vendor,
            version: c.version,
            sub_categories: c.sub_categories,
            uid: tuid_hex(&c.cid),
            file: bundle.to_path_buf(),
        });
    }
    Ok(v)
}

/// Scans every folder; each failing bundle becomes a problem.
pub fn scan_folders(folders: &[PathBuf]) -> ScanResult {
    let mut r = ScanResult::default();
    for f in folders {
        for b in find_bundles(f) {
            match scan_bundle(&b) {
                Ok(mut d) => r.found.append(&mut d),
                Err(message) => r.problems.push(ScanProblem { file: b, message }),
            }
        }
    }
    r
}
