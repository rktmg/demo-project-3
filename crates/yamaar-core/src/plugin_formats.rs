//! Which plug-in formats exist on which operating system, and which of them this host can really use there. The one place
//! that says so: the plug-in manager's text, the standard folders, what counts as a bundle and the layout of a VST3 bundle
//! all come from here.
//!
//! [`Support::evidence`] says how far a row was checked. It is part of what the user is told: code that was written and
//! compiled but never run on its system is not presented as working.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Vst3,
    /// Audio Unit, version 2 interface (macOS only).
    Au,
    /// LV2 (Linux).
    Lv2,
}

/// How a format was checked on a system. Raise it only together with a record of the run in `docs/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    /// Not implemented.
    None,
    /// Written and compiled for the system; never run there.
    Compiled,
    /// The program for that system was run, but under an emulation of it (Wine), not on the system itself.
    Emulated,
    /// Run on the system itself.
    Native,
}

/// What this host can do with a format on a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support {
    /// The standard folders are searched and bundles are listed.
    pub discover: bool,
    /// Modules are loaded, validated and run in a worker process.
    pub load: bool,
    /// The plug-in's own window can be opened.
    pub editor: bool,
    pub evidence: Evidence,
}

impl Support {
    const NONE: Support = Support {
        discover: false,
        load: false,
        editor: false,
        evidence: Evidence::None,
    };
    const fn all(evidence: Evidence) -> Support {
        Support {
            discover: true,
            load: true,
            editor: true,
            evidence,
        }
    }
}

impl Os {
    /// The system this program was built for. Any other Unix counts as Linux: the same module layout and loader calls.
    pub const fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Os::Linux => "Linux",
            Os::MacOs => "macOS",
            Os::Windows => "Windows",
        }
    }
    /// The formats plug-ins for this system come in and this project wants to host.
    pub const fn formats(self) -> &'static [Format] {
        match self {
            Os::Linux => &[Format::Vst3, Format::Lv2],
            Os::MacOs => &[Format::Vst3, Format::Au],
            Os::Windows => &[Format::Vst3],
        }
    }
    pub const fn support(self, f: Format) -> Support {
        match (self, f) {
            // windows are X11 (also under XWayland)
            (Os::Linux, Format::Vst3 | Format::Lv2) => Support::all(Evidence::Native),
            (Os::Windows, Format::Vst3) => Support::all(Evidence::Emulated),
            (Os::MacOs, Format::Vst3 | Format::Au) => Support::all(Evidence::Compiled),
            _ => Support::NONE,
        }
    }
    pub const fn loads(self, f: Format) -> bool {
        self.support(f).load
    }
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Vst3, Format::Au, Format::Lv2];

    /// The name shown to the user and written into projects (`plugin.format`).
    pub const fn name(self) -> &'static str {
        match self {
            Format::Vst3 => "VST3",
            Format::Au => "AU",
            Format::Lv2 => "LV2",
        }
    }
    pub fn from_name(name: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.name() == name)
    }
    /// The extension of a bundle of this format.
    pub const fn extension(self) -> &'static str {
        match self {
            Format::Vst3 => "vst3",
            Format::Au => "component",
            Format::Lv2 => "lv2",
        }
    }
    /// The format of a bundle, by its extension (any case).
    pub fn of_bundle(path: &Path) -> Option<Format> {
        let e = path.extension()?.to_str()?;
        Format::ALL
            .into_iter()
            .find(|f| e.eq_ignore_ascii_case(f.extension()))
    }
    /// The environment variable that names the folders to search for this format instead of the standard ones.
    pub const fn folders_variable(self) -> &'static str {
        match self {
            Format::Vst3 => "YAMAAR_VST3_FOLDERS",
            Format::Au => "YAMAAR_AU_FOLDERS",
            Format::Lv2 => "YAMAAR_LV2_FOLDERS",
        }
    }
}

/// The standard folders of a format, the user's own first. `env` looks up an environment variable.
pub fn standard_folders(
    os: Os,
    f: Format,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    match (os, f) {
        (Os::Linux, Format::Vst3) => {
            v.extend(home.map(|h| h.join(".vst3")));
            v.push("/usr/lib/vst3".into());
            v.push("/usr/local/lib/vst3".into());
        }
        // `LV2_PATH` replaces the list, as in every LV2 host
        (Os::Linux, Format::Lv2) => match env("LV2_PATH").filter(|p| !p.is_empty()) {
            Some(p) => v.extend(std::env::split_paths(&p).filter(|p| p.is_absolute())),
            None => {
                v.extend(home.map(|h| h.join(".lv2")));
                v.push("/usr/local/lib/lv2".into());
                v.push("/usr/lib/lv2".into());
                v.push(format!("/usr/lib/{}-linux-gnu/lv2", std::env::consts::ARCH).into());
                v.push("/usr/lib64/lv2".into());
            }
        },
        (Os::MacOs, Format::Vst3) => {
            v.extend(home.map(|h| h.join("Library/Audio/Plug-Ins/VST3")));
            v.push("/Library/Audio/Plug-Ins/VST3".into());
        }
        (Os::MacOs, Format::Au) => {
            v.extend(home.map(|h| h.join("Library/Audio/Plug-Ins/Components")));
            v.push("/Library/Audio/Plug-Ins/Components".into());
        }
        (Os::Windows, Format::Vst3) => {
            v.extend(env("LOCALAPPDATA").map(|p| Path::new(&p).join("Programs/Common/VST3")));
            v.extend(env("CommonProgramFiles").map(|p| Path::new(&p).join("VST3")));
        }
        _ => {}
    }
    v
}

/// The folders to search on `os`: the standard ones of every format it has. If the folders of any format are named by its
/// variable ([`Format::folders_variable`], a path list like `PATH`), only those named are searched; set but empty means none.
/// That is for a system that keeps plug-ins elsewhere, and for tests, which must not depend on what a machine has installed.
pub fn search_folders(
    os: Os,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let named: Vec<_> = os
        .formats()
        .iter()
        .map(|f| env(f.folders_variable()))
        .collect();
    if named.iter().any(Option::is_some) {
        return named
            .iter()
            .flatten()
            .flat_map(std::env::split_paths)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
    }
    os.formats()
        .iter()
        .flat_map(|f| standard_folders(os, *f, home, &env))
        .collect()
}

/// The folder of a VST3 bundle that holds the module for a processor (`arch` is Rust's name, `std::env::consts::ARCH`).
pub fn vst3_module_dir(os: Os, arch: &str) -> PathBuf {
    let cpu = match (os, arch) {
        (Os::Windows, "x86") => "x86",
        (Os::Windows, "aarch64") => "arm64",
        (_, "x86") => "i386",
        (_, "arm") => "armv7l",
        (_, other) => other,
    };
    let contents = Path::new("Contents");
    match os {
        Os::Linux => contents.join(format!("{cpu}-linux")),
        // one binary for every processor
        Os::MacOs => contents.join("MacOS"),
        Os::Windows => contents.join(format!("{cpu}-win")),
    }
}

/// Where the module of a VST3 bundle is, relative to the bundle.
pub fn vst3_module(os: Os, arch: &str, stem: &str) -> PathBuf {
    vst3_module_dir(os, arch).join(match os {
        Os::Linux => format!("{stem}.so"),
        Os::MacOs => stem.to_string(),
        Os::Windows => format!("{stem}.vst3"),
    })
}

/// Why plug-ins of a format cannot be loaded on `os`; `None` where they are loaded.
pub fn cannot_load(os: Os, f: Format) -> Option<String> {
    (!os.loads(f)).then(|| format!("{} plug-ins cannot be loaded on {}", f.name(), os.name()))
}

/// Why no plug-in of any format can be loaded on `os`; `None` where some can.
pub fn loads_nothing(os: Os) -> Option<String> {
    (!os.formats().iter().any(|f| os.loads(*f)))
        .then(|| format!("plug-ins cannot be loaded on {}", os.name()))
}

/// One sentence or two for the plug-in manager.
pub fn summary(os: Os) -> String {
    let can: Vec<&str> = os
        .formats()
        .iter()
        .filter(|f| os.loads(**f))
        .map(|f| f.name())
        .collect();
    let mut s = format!(
        "Formats this build can load on this computer: {}. Other formats (for example CLAP, AAX) are not supported.",
        can.join(", ")
    );
    let weakest = os
        .formats()
        .iter()
        .map(|f| os.support(*f).evidence)
        .min()
        .unwrap_or(Evidence::None);
    if weakest < Evidence::Native {
        s.push_str(&format!(
            " Plug-in hosting on {} is experimental: it has not been tested on that system yet.",
            os.name()
        ));
    }
    s
}

/// The processors an executable file holds code for, by Rust's names, read from its header (ELF, PE, Mach-O; a universal
/// Mach-O holds several). `None` for a file that is none of these. `head` is the start of the file, 4 KiB are enough.
pub fn binary_archs(head: &[u8]) -> Option<Vec<&'static str>> {
    let u16le = |at: usize| Some(u16::from_le_bytes(head.get(at..at + 2)?.try_into().ok()?));
    let u32le = |at: usize| Some(u32::from_le_bytes(head.get(at..at + 4)?.try_into().ok()?));
    let u32be = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
    let mach = |cpu: u32| match cpu {
        0x0100_0007 => "x86_64",
        0x0100_000C => "aarch64",
        7 => "x86",
        12 => "arm",
        _ => "another processor",
    };
    if head.starts_with(b"\x7fELF") {
        return Some(vec![match u16le(18)? {
            62 => "x86_64",
            183 => "aarch64",
            3 => "x86",
            40 => "arm",
            243 => "riscv64",
            _ => "another processor",
        }]);
    }
    if head.starts_with(b"MZ") {
        let pe = u32le(0x3c)? as usize;
        if head.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        return Some(vec![match u16le(pe + 4)? {
            0x8664 => "x86_64",
            0xAA64 => "aarch64",
            0x014C => "x86",
            _ => "another processor",
        }]);
    }
    match u32be(0)? {
        0xCFFA_EDFE | 0xCEFA_EDFE => Some(vec![mach(u32le(4)?)]),
        // a universal file: big-endian table. Java class files share the number; they never claim so few "architectures".
        0xCAFE_BABE => {
            let n = u32be(4)?;
            (1..=16).contains(&n).then(|| {
                (0..n as usize)
                    .map_while(|i| u32be(8 + i * 20).map(mach))
                    .collect()
            })
        }
        _ => None,
    }
}

/// Why a module cannot run in a program built for `arch`; `None` when it can, or when its kind is not recognised (the
/// system's loader then has the last word).
pub fn wrong_arch(head: &[u8], arch: &str) -> Option<String> {
    let have = binary_archs(head)?;
    (!have.contains(&arch)).then(|| {
        format!(
            "it is built for {}, this program for {arch}",
            have.join(" and ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_claims_what_was_checked_and_no_more() {
        for os in [Os::Linux, Os::MacOs, Os::Windows] {
            for f in Format::ALL {
                let s = os.support(f);
                assert!(s.discover || !s.load, "what is not found cannot be loaded");
                assert!(s.load || !s.editor, "what is not loaded has no window");
                assert_eq!(s.load, s.evidence > Evidence::None);
                assert_eq!(s.load, os.formats().contains(&f), "{os:?} {f:?}");
                assert_eq!(cannot_load(os, f).is_none(), s.load);
            }
        }
        // no run on a real Windows or macOS computer has been recorded: change this together with docs/platforms
        assert_eq!(
            Os::Windows.support(Format::Vst3).evidence,
            Evidence::Emulated
        );
        for f in [Format::Vst3, Format::Au] {
            assert_eq!(Os::MacOs.support(f).evidence, Evidence::Compiled);
        }
        assert!(summary(Os::Linux).contains("can load on this computer: VST3, LV2."));
        assert!(!summary(Os::Linux).contains("experimental"));
        for os in [Os::MacOs, Os::Windows] {
            assert!(summary(os).contains("not been tested"), "{}", summary(os));
        }
    }

    #[test]
    fn a_bundle_is_recognised_by_its_extension_and_a_format_by_its_name() {
        for (p, f) in [
            ("/a/Synth.vst3", Some(Format::Vst3)),
            ("/a/Synth.VST3", Some(Format::Vst3)),
            ("/a/eg-amp.lv2", Some(Format::Lv2)),
            ("/a/X.component", Some(Format::Au)),
            ("/a/X.so", None),
            ("/a/vst3", None),
        ] {
            assert_eq!(Format::of_bundle(Path::new(p)), f, "{p}");
        }
        for f in Format::ALL {
            assert_eq!(Format::from_name(f.name()), Some(f));
        }
        assert_eq!(Format::from_name("CLAP"), None);
    }

    #[test]
    fn folders_and_module_paths_follow_each_system() {
        let home = Some(Path::new("/h"));
        let none = |_: &str| None;
        let p = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            standard_folders(Os::Linux, Format::Vst3, home, none),
            p(&["/h/.vst3", "/usr/lib/vst3", "/usr/local/lib/vst3"])
        );
        let lv2 = standard_folders(Os::Linux, Format::Lv2, home, none);
        assert_eq!(
            lv2[..3],
            p(&["/h/.lv2", "/usr/local/lib/lv2", "/usr/lib/lv2"])
        );
        assert_eq!(
            standard_folders(Os::MacOs, Format::Vst3, home, none),
            p(&[
                "/h/Library/Audio/Plug-Ins/VST3",
                "/Library/Audio/Plug-Ins/VST3"
            ])
        );
        assert_eq!(
            standard_folders(Os::MacOs, Format::Au, home, none),
            p(&[
                "/h/Library/Audio/Plug-Ins/Components",
                "/Library/Audio/Plug-Ins/Components"
            ])
        );
        let win = |n: &str| (n == "CommonProgramFiles").then(|| "cf".into());
        assert_eq!(
            standard_folders(Os::Windows, Format::Vst3, home, win),
            [Path::new("cf").join("VST3")]
        );
        assert!(standard_folders(Os::Windows, Format::Vst3, home, none).is_empty());
        assert!(standard_folders(Os::Windows, Format::Lv2, home, win).is_empty());
        let m = |os, arch| vst3_module(os, arch, "Synth");
        for (os, arch, want) in [
            (Os::Linux, "x86_64", "Contents/x86_64-linux/Synth.so"),
            (Os::Linux, "aarch64", "Contents/aarch64-linux/Synth.so"),
            (Os::Linux, "x86", "Contents/i386-linux/Synth.so"),
            (Os::MacOs, "aarch64", "Contents/MacOS/Synth"),
            (Os::Windows, "x86_64", "Contents/x86_64-win/Synth.vst3"),
            (Os::Windows, "aarch64", "Contents/arm64-win/Synth.vst3"),
        ] {
            assert_eq!(m(os, arch), Path::new(want));
        }
    }

    #[cfg(unix)]
    #[test]
    fn lv2_path_replaces_the_standard_folders() {
        let env = |n: &str| (n == "LV2_PATH").then(|| "/one:/two:relative".into());
        assert_eq!(
            standard_folders(Os::Linux, Format::Lv2, Some(Path::new("/h")), env),
            [PathBuf::from("/one"), PathBuf::from("/two")]
        );
    }

    #[test]
    #[cfg(not(windows))] // the lists below are written with this system's separator
    fn the_standard_folders_can_be_replaced() {
        let home = Some(Path::new("/h"));
        let folders = |vars: &[(&str, &str)]| {
            search_folders(Os::Linux, home, |n| {
                vars.iter().find(|v| v.0 == n).map(|v| v.1.into())
            })
        };
        let all = folders(&[]);
        assert!(all.contains(&"/h/.vst3".into()) && all.contains(&"/usr/lib/lv2".into()));
        // one of them set: only what is named, for every format
        assert_eq!(
            folders(&[("YAMAAR_VST3_FOLDERS", "/a:/b")]),
            ["/a", "/b"].map(PathBuf::from)
        );
        assert!(folders(&[("YAMAAR_LV2_FOLDERS", "")]).is_empty());
        assert_eq!(
            folders(&[("YAMAAR_LV2_FOLDERS", "/l"), ("YAMAAR_VST3_FOLDERS", "/v")]),
            ["/v", "/l"].map(PathBuf::from)
        );
        // a variable of a format this system does not have says nothing
        assert_eq!(folders(&[("YAMAAR_AU_FOLDERS", "/x")]), all);
    }

    #[test]
    fn the_processor_of_a_module_is_read_from_its_header() {
        let mut elf = vec![0u8; 64];
        elf[..4].copy_from_slice(b"\x7fELF");
        elf[18] = 62;
        assert_eq!(binary_archs(&elf), Some(vec!["x86_64"]));
        elf[18] = 183;
        assert_eq!(wrong_arch(&elf, "aarch64"), None);
        assert!(wrong_arch(&elf, "x86_64").unwrap().contains("aarch64"));
        let mut pe = vec![0u8; 256];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        assert!(wrong_arch(&pe, "x86_64").unwrap().contains("x86,"));
        let mut fat = 0xCAFE_BABEu32.to_be_bytes().to_vec();
        fat.extend(2u32.to_be_bytes());
        for cpu in [0x0100_0007u32, 0x0100_000C] {
            fat.extend(cpu.to_be_bytes());
            fat.extend([0; 16]);
        }
        assert_eq!(binary_archs(&fat), Some(vec!["x86_64", "aarch64"]));
        let mut thin = 0xFEED_FACFu32.to_le_bytes().to_vec();
        thin.extend(0x0100_0007u32.to_le_bytes());
        // an Intel-only plug-in in a program for Apple Silicon
        assert!(wrong_arch(&thin, "aarch64").unwrap().contains("x86_64"));
        // cut short, or something else: never a panic, never a false accusation
        for full in [&elf, &pe, &fat, &thin] {
            for n in 0..full.len() {
                let _ = binary_archs(&full[..n]);
            }
        }
        assert_eq!(wrong_arch(b"#!/bin/sh\n", "x86_64"), None);
        assert_eq!(wrong_arch(b"", "x86_64"), None);
    }
}
