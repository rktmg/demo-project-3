//! Shared by the CP09d tests. Everything is real: the fixture plug-ins (`yamaar-test-plugins`) are compiled into a real
//! `.vst3` bundle, scanned and validated by the real CP09c worker process, and hosted in-process. No mocks.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use yamaar_engine::{MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::{Clip, ClipKind, Effect, Note, Project, Track, TrackKind};
use yamaar_plugin_engine::{Catalog, PluginRegistry, ValidationPolicy};
use yamaar_plugin_sandbox::client::WorkerConfig;
use yamaar_plugin_sandbox::scan::{scan_bundles, ScanOptions};
use yamaar_plugin_sandbox::store::Store;

pub const FS: u32 = 48000;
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

pub fn hex(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn gain_uid() -> String {
    hex(b"YamAarTestGain01")
}
pub fn latency_uid() -> String {
    hex(b"YamAarTestLatenc")
}
pub fn ducker_uid() -> String {
    hex(b"YamAarTestDuck01")
}
pub fn synth_uid() -> String {
    hex(b"YamAarTestSynth1")
}
pub fn bad_process_uid() -> String {
    hex(b"YamAarTestProcFl")
}
pub fn nan_uid() -> String {
    hex(b"YamAarTestNanOut")
}
/// Fixture parameter ids (see yamaar-test-plugins).
pub const P_GAIN: u32 = 100;
pub const P_DELAY: u32 = 200;
pub const MAX_DELAY: f64 = 128.0;

pub fn root() -> &'static Path {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        let r =
            std::env::temp_dir().join(format!("yamaar-plugin-engine-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(&r).unwrap();
        r
    })
}

/// No standard plug-in folder is searched: a test sees its own bundles only, whatever the machine has installed.
pub fn isolate_from_installed_plugins() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var("YAMAAR_VST3_FOLDERS", ""));
}

pub fn test_dir(name: &str) -> PathBuf {
    isolate_from_installed_plugins();
    let d = root().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn compiled_fixture() -> &'static Path {
    static B: OnceLock<PathBuf> = OnceLock::new();
    B.get_or_init(|| {
        let out = root().join("fixture.so");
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

/// `<dir>/<name>.vst3` holding the fixture module (the name picks a CP09c crash mode if it is one).
pub fn bundle(dir: &Path, name: &str) -> PathBuf {
    let b = dir.join(format!("{name}.vst3"));
    let d = b.join("Contents").join(ARCH_DIR);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(compiled_fixture(), d.join(module_file(name))).unwrap();
    write_info(&b, name);
    b
}

/// `<dir>/<name>.lv2` holding the LV2 fixture (`yamaar-test-plugins/lv2`); LV2 is hosted on Linux only.
pub fn lv2_bundle(dir: &Path, name: &str) -> PathBuf {
    static B: OnceLock<PathBuf> = OnceLock::new();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/lv2");
    let module = B.get_or_init(|| {
        let out = root().join("lv2-fixture.so");
        let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
            .args(["--crate-type", "cdylib", "--edition", "2021", "-O"])
            .args(["-A", "warnings", "-o"])
            .arg(&out)
            .arg(src.join("fixture.rs"))
            .status()
            .unwrap();
        assert!(st.success(), "the LV2 fixture did not compile");
        out
    });
    let b = dir.join(format!("{name}.lv2"));
    std::fs::create_dir_all(&b).unwrap();
    for f in ["manifest.ttl", "plugins.ttl"] {
        std::fs::copy(src.join(f), b.join(f)).unwrap();
    }
    std::fs::copy(module, b.join("fixture.so")).unwrap();
    b
}
/// The id of a plug-in of the LV2 fixture (`gain`, `synth`, `works`, `duck`, `magic`).
pub fn lv2_uid(which: &str) -> String {
    hex(&yamaar_plugin_host::lv2::class_id(&format!(
        "urn:yamaar:test:{which}"
    )))
}

/// Makes the `Tripwire` fixture `b` do `what` (`crash`, `abort`, `hang`) in its next block, or crash when the next instance is made (`load`); "" = behave again. The file is
/// outside the bundle, so the bundle counts as unchanged.
pub fn trip(b: &Path, what: &str) {
    let wire = PathBuf::from(format!("{}.trip", b.display()));
    if what.is_empty() {
        let _ = std::fs::remove_file(wire);
    } else {
        std::fs::write(wire, what).unwrap();
    }
}

/// A registry with the real worker over the scanned and validated bundles `names`.
pub fn out_of_process(name: &str, names: &[&str]) -> (Arc<PluginRegistry>, PathBuf, Vec<PathBuf>) {
    let d = test_dir(&format!("{name}-bundles"));
    let bundles: Vec<PathBuf> = names.iter().map(|n| bundle(&d, n)).collect();
    let cfg = scan_into(&format!("{name}-cfg"), &bundles);
    let reg = PluginRegistry::new(Catalog::load(&cfg, ValidationPolicy::RequirePassed));
    reg.set_backend(yamaar_plugin_engine::Backend::OutOfProcess { worker: worker() });
    (reg, cfg, bundles)
}

/// Child processes of this test program that are plug-in workers.
pub fn workers_of_this_process() -> Vec<u32> {
    let me = std::process::id().to_string();
    let mut v = Vec::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let stat = std::fs::read_to_string(e.path().join("stat")).unwrap_or_default();
        // "pid (name) state ppid ..."; the kernel cuts the name to 15 characters
        let Some((head, tail)) = stat.rsplit_once(") ") else {
            continue;
        };
        if head.contains("(yamaar-plugin-w") && tail.split(' ').nth(1) == Some(me.as_str()) {
            v.push(pid);
        }
    }
    v
}

/// The CP09c worker binary; built next to the test binaries when it is missing.
pub fn worker() -> PathBuf {
    static W: OnceLock<PathBuf> = OnceLock::new();
    W.get_or_init(|| {
        if let Some(w) = std::env::var_os("YAMAAR_PLUGIN_WORKER") {
            return PathBuf::from(w);
        }
        let exe = std::env::current_exe().unwrap();
        let profile_dir = exe
            .ancestors()
            .find(|d| d.ends_with("debug") || d.ends_with("release"))
            .expect("a test runs from target/<profile>")
            .to_path_buf(); // target/<profile>
        let w = profile_dir.join(format!(
            "yamaar-plugin-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        // always: cargo rebuilds a stale worker and does nothing for a current one
        let target = profile_dir.parent().unwrap();
        let release = profile_dir.file_name().unwrap() == "release";
        let mut c = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
        c.args([
            "build",
            "--offline",
            "-p",
            "yamaar-plugin-worker",
            "--target-dir",
        ])
        .arg(target);
        if release {
            c.arg("--release");
        }
        assert!(c.status().unwrap().success(), "could not build the worker");
        assert!(w.is_file(), "worker missing at {}", w.display());
        w
    })
    .clone()
}

pub fn scan_options() -> ScanOptions {
    let mut w = WorkerConfig::new(worker());
    w.hello_timeout = Duration::from_secs(10);
    w.scan_timeout = Duration::from_secs(30);
    w.validate_timeout = Duration::from_secs(30);
    ScanOptions::new(w)
}

/// Scans (and validates) `bundles` with the real worker and saves the list in a fresh config folder.
pub fn scan_into(name: &str, bundles: &[PathBuf]) -> PathBuf {
    let dir = test_dir(name);
    let mut store = Store::default();
    let mut opts = scan_options();
    opts.validate = true;
    let rep = scan_bundles(
        bundles,
        &opts,
        Some((&mut store, &dir)),
        &AtomicBool::new(false),
    );
    assert!(rep.aborted.is_none(), "{:?}", rep.aborted);
    dir
}

/// A registry over a freshly scanned and validated fixture bundle.
pub fn registry(name: &str) -> (Arc<PluginRegistry>, PathBuf) {
    let b = bundle(&test_dir(&format!("{name}-bundles")), "Fixture");
    let cfg = scan_into(&format!("{name}-cfg"), &[b]);
    (in_process(&cfg), cfg)
}

/// A registry that hosts plug-ins in this process, as the user can ask for.
pub fn in_process(cfg: &Path) -> Arc<PluginRegistry> {
    let reg = PluginRegistry::new(Catalog::load(cfg, ValidationPolicy::RequirePassed));
    reg.set_backend(yamaar_plugin_engine::Backend::InProcess);
    reg
}

pub fn stereo(l: Vec<f32>, r: Vec<f32>) -> AudioBuffer {
    AudioBuffer {
        sample_rate: FS,
        channels: vec![l, r],
    }
}

pub fn base_project() -> Project {
    let mut p = Project::new("t", "T");
    p.settings.bpm = 120.0; // 2 beats = 1 s
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p
}

pub fn audio_track(p: &mut Project, id: i64, asset: &str, beats: f64) {
    p.tracks
        .push(Track::new(id, &format!("T{id}"), TrackKind::Audio));
    p.clips
        .push(Clip::new_audio(id * 10, id, asset, 0.0, beats));
}

pub fn return_track(p: &mut Project, id: i64) {
    p.tracks
        .push(Track::new(id, &format!("R{id}"), TrackKind::Return));
}

pub fn midi_track(p: &mut Project, id: i64, notes: &[(i64, f64, f64)]) {
    p.tracks
        .push(Track::new(id, &format!("M{id}"), TrackKind::Midi));
    let mut c = Clip::new_audio(id * 10, id, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    for (i, (pitch, start, len)) in notes.iter().enumerate() {
        c.notes.push(Note {
            id: i as i64 + 1,
            pitch: *pitch,
            velocity: 0.8,
            start: *start,
            length: *len,
            raw: Default::default(),
        });
    }
    p.clips.push(c);
}

pub fn track_mut(p: &mut Project, id: i64) -> &mut Track {
    p.tracks.iter_mut().find(|t| t.id == id).unwrap()
}

pub fn settings(tail: f64) -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        tail_seconds: tail,
        ..Default::default()
    }
}

/// A mono impulse of amplitude `a` at frame `at`, `frames` long.
pub fn impulse(at: usize, a: f32, frames: usize) -> AudioBuffer {
    let mut v = vec![0.0f32; frames];
    v[at] = a;
    stereo(v.clone(), v)
}

pub fn sources(id: &str, a: AudioBuffer) -> MemorySources {
    let mut s = MemorySources::new();
    s.insert(id, a);
    s
}

/// Frames at which |x| > thr.
pub fn peaks(ch: &[f32], thr: f32) -> Vec<usize> {
    ch.iter()
        .enumerate()
        .filter(|(_, x)| x.abs() > thr)
        .map(|(i, _)| i)
        .collect()
}

pub fn new_fx(reg: &PluginRegistry, id: i64, uid: &str) -> Effect {
    reg.new_effect(id, uid).unwrap()
}

pub fn set_param(fx: &mut Effect, _: ()) {
    let _ = fx;
}

/// Switches the fixture Synth's echo (every note it gets is also written to its output list, one octave up) for the registry
/// made by `registry(name)`: loads that bundle's module again (the same library, so the same flag). Keep the result alive.
// This crate denies unsafe code (Cargo.toml); looking up the fixture's C symbol is the one exception here.
#[allow(unsafe_code)]
pub fn echo(name: &str, on: bool) -> yamaar_plugin_host::vst3::module::Module {
    let b = root().join(format!("{name}-bundles")).join("Fixture.vst3");
    let m = yamaar_plugin_host::vst3::module::Module::load(&b).unwrap();
    // SAFETY: the fixture exports `yamaar_test_echo(i32)`.
    let f = unsafe { m.symbol::<extern "C" fn(i32)>("yamaar_test_echo") }.unwrap();
    f(on as i32);
    m
}

/// Ends (`-KILL`), freezes (`-STOP`) or wakes (`-CONT`) a process from outside, as no plug-in could prevent.
#[cfg(unix)]
pub fn kill(pid: u32, sig: &str) {
    assert!(std::process::Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .unwrap()
        .success());
}
#[cfg(windows)]
#[allow(unused_imports)] // not every test program needs them
pub use windows::{alive, kill};

/// True while the process exists, a zombie included: an ended worker must have been collected.
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn TerminateProcess(h: *mut c_void, code: u32) -> i32;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn NtSuspendProcess(h: *mut c_void) -> i32;
        fn NtResumeProcess(h: *mut c_void) -> i32;
    }
    const ALL: u32 = 0x001F_FFFF;
    pub fn kill(pid: u32, sig: &str) {
        // SAFETY: a handle opened and closed here.
        unsafe {
            let h = OpenProcess(ALL, 0, pid);
            assert!(!h.is_null(), "no process {pid}");
            let ok = match sig {
                "-KILL" | "-ABRT" => TerminateProcess(h, 9) != 0,
                "-STOP" => NtSuspendProcess(h) >= 0,
                "-CONT" => NtResumeProcess(h) >= 0,
                other => panic!("{other}"),
            };
            CloseHandle(h);
            assert!(ok, "{sig} {pid}");
        }
    }
    pub fn alive(pid: u32) -> bool {
        // SAFETY: as above.
        unsafe {
            let h = OpenProcess(ALL, 0, pid);
            if h.is_null() {
                return false;
            }
            let ended = WaitForSingleObject(h, 0) == 0;
            CloseHandle(h);
            !ended
        }
    }
}
