//! Builds the fixture plug-in module (`yamaar-test-plugins`) with rustc, once per test binary, and hands every test its own
//! copy of the binary: a copy is a separate library for the dynamic loader, so the fixture's global counters belong to one
//! test only and tests can run in parallel.
#![allow(dead_code, unsafe_code)]
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use yamaar_plugin_host::vst3::abi::Tuid;
use yamaar_plugin_host::vst3::module::Module;

/// The folder of a bundle that holds the module on this system.
pub const ARCH_DIR: &str = if cfg!(target_os = "macos") {
    "MacOS"
} else {
    match (cfg!(windows), cfg!(target_arch = "x86_64")) {
        (false, true) => "x86_64-linux",
        (false, false) => "aarch64-linux",
        (true, true) => "x86_64-win",
        (true, false) => "arm64-win",
    }
};
/// The module's file name in it.
pub fn module_file(name: &str) -> String {
    match std::env::consts::OS {
        "windows" => format!("{name}.vst3"),
        "macos" => name.to_string(),
        _ => format!("{name}.so"),
    }
}
/// What macOS needs to see a bundle in a folder.
fn write_info(bundle: &Path, name: &str) {
    if cfg!(target_os = "macos") {
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>{name}</string>\
             <key>CFBundleIdentifier</key><string>org.yamaar.test.{name}</string>\
             <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n"
        );
        std::fs::write(bundle.join("Contents/Info.plist"), text).unwrap();
    }
}
/// A fixture module compiled beforehand (`--crate-type cdylib --cfg yamaar_variants`), for running the tests where no compiler
/// runs: a Windows build of them under Wine.
const PREBUILT: &str = "YAMAAR_TEST_FIXTURE";

pub fn temp_root() -> &'static Path {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        let r = std::env::temp_dir().join(format!("yamaar-host-tests-{}", std::process::id()));
        std::fs::create_dir_all(&r).unwrap();
        r
    })
}

/// The compiled fixture (with the broken / split variants) as a plain `.so`.
fn compiled_variants() -> &'static Path {
    static B: OnceLock<PathBuf> = OnceLock::new();
    B.get_or_init(|| {
        let out = temp_root().join("variants.so");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/src/lib.rs");
        if let Some(p) = std::env::var_os(PREBUILT) {
            return PathBuf::from(p);
        }
        let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
            .args([
                "--crate-type",
                "cdylib",
                "--edition",
                "2021",
                "-O",
                "-A",
                "warnings",
                "--cfg",
                "yamaar_variants",
                "-o",
            ])
            .arg(&out)
            .arg(&src)
            .status()
            .unwrap();
        assert!(st.success(), "the fixture did not compile");
        out
    })
}

/// A bundle holding a private copy of the fixture.
pub fn fresh_bundle(name: &str) -> PathBuf {
    let bundle = temp_root().join(format!("{name}.vst3"));
    let dir = bundle.join("Contents").join(ARCH_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(compiled_variants(), dir.join(module_file(name))).unwrap();
    write_info(&bundle, name);
    bundle
}

/// Counter indices of the fixture (`plugin.rs`).
pub const LIVE: i32 = 0;
pub const INITIALIZE: i32 = 1;
pub const TERMINATE: i32 = 2;
pub const ACTIVATE: i32 = 3;
pub const DEACTIVATE: i32 = 4;
pub const CONNECT: i32 = 5;
pub const DISCONNECT: i32 = 6;
pub const VIOLATIONS: i32 = 7;
pub const SETUP: i32 = 8;
pub const ACTIVATE_BUS: i32 = 9;
pub const PROCESS: i32 = 10;
pub const PROCESSING_ON: i32 = 11;
pub const PROCESSING_OFF: i32 = 12;
/// Blocks the Ducker got with its key bus delivered / without one.
pub const KEY_BLOCKS: i32 = 13;
pub const NO_KEY_BLOCKS: i32 = 14;

pub fn settings() -> yamaar_plugin_host::vst3::prepare::ProcessSettings {
    yamaar_plugin_host::vst3::prepare::ProcessSettings {
        sample_rate: 48_000.0,
        max_block: 512,
        offline: false,
    }
}

pub struct Fixture {
    pub module: Arc<Module>,
    bundle: PathBuf,
}

impl Drop for Fixture {
    /// Removes the test's private copy of the binary (the loaded library stays usable until it is closed).
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.bundle);
    }
}

impl Fixture {
    pub fn new(test: &str) -> Fixture {
        let bundle = fresh_bundle(test);
        Fixture {
            module: Arc::new(Module::load(&bundle).unwrap()),
            bundle,
        }
    }
    pub fn cid(&self, class_name: &str) -> Tuid {
        self.module
            .classes()
            .into_iter()
            .find(|c| c.name == class_name)
            .unwrap_or_else(|| panic!("no class {class_name}"))
            .cid
    }
    /// What the plug-in's last `setupProcessing` received: 0 sample rate, 1 block size, 2 process mode.
    pub fn setup_value(&self, index: i32) -> f64 {
        // SAFETY: the fixture exports `yamaar_test_setup(i32) -> f64`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32) -> f64>("yamaar_test_setup")
        }
        .unwrap();
        f(index)
    }
    /// The plug-in's editor moves a parameter (begin / perform / end on the host's handler); -100 without a handler.
    pub fn editor_edit(&self, id: u32, value: f64) -> i32 {
        // SAFETY: the fixture exports `yamaar_test_edit(u32, f64) -> i32`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(u32, f64) -> i32>("yamaar_test_edit")
        }
        .unwrap();
        f(id, value)
    }
    /// The plug-in raises `restartComponent(flags)`.
    pub fn editor_restart(&self, flags: i32) -> i32 {
        // SAFETY: the fixture exports `yamaar_test_restart(i32) -> i32`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32) -> i32>("yamaar_test_restart")
        }
        .unwrap();
        f(flags)
    }
    /// The Gain controller's own saved value (`Some` stores it first).
    pub fn slot(&self, set: Option<u32>) -> u32 {
        // SAFETY: the fixture exports `yamaar_test_slot(i32, u32) -> u32`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32, u32) -> u32>("yamaar_test_slot")
        }
        .unwrap();
        f(set.is_some() as i32, set.unwrap_or(0))
    }
    /// What the Synth received (see the fixture's `event_value`).
    pub fn event(&self, index: i32) -> i64 {
        // SAFETY: the fixture exports `yamaar_test_event(i32) -> i64`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32) -> i64>("yamaar_test_event")
        }
        .unwrap();
        f(index)
    }
    /// While on, the Synth adds every note it receives to its output list, one octave up.
    pub fn echo(&self, on: bool) {
        // SAFETY: the fixture exports `yamaar_test_echo(i32)`.
        let f = unsafe { self.module.symbol::<extern "C" fn(i32)>("yamaar_test_echo") }.unwrap();
        f(on as i32)
    }
    /// The Gain editor's counters: 0 attached, 1 removed, 2 timer ticks, 3 clicks, 4 run-loop registrations alive,
    /// 5 last background colour, 6 child window id.
    pub fn editor_stat(&self, index: i32) -> i64 {
        // SAFETY: the fixture exports `yamaar_test_editor(i32) -> i64`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32) -> i64>("yamaar_test_editor")
        }
        .unwrap();
        f(index)
    }
    pub fn counter(&self, index: i32) -> i64 {
        // SAFETY: the fixture exports `yamaar_test_counter(i32) -> i64`.
        let f = unsafe {
            self.module
                .symbol::<extern "C" fn(i32) -> i64>("yamaar_test_counter")
        }
        .unwrap();
        f(index)
    }
}
