//! Shared by the CP09c crash tests: builds the fixture module (with the crash modes) once, makes bundles named after a mode,
//! and reads process states from /proc (Linux).
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use yamaar_plugin_sandbox::client::WorkerConfig;
use yamaar_plugin_sandbox::scan::ScanOptions;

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

/// How a worker that touched memory it must not is reported: SIGSEGV, or the code of an access violation.
pub const SEGV: i32 = if cfg!(windows) {
    0xC000_0005_u32 as i32
} else {
    11
};

pub fn worker_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_yamaar-plugin-worker"))
}

pub fn temp_root() -> &'static Path {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        let r = std::env::temp_dir().join(format!("yamaar-worker-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(&r).unwrap();
        r
    })
}

/// A fresh empty folder for one test.
pub fn test_dir(name: &str) -> PathBuf {
    let d = temp_root().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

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

/// `<dir>/<name>.vst3` holding a copy of the fixture; the file name picks the crash mode (`CrashOnEntry`, ...) or none
/// (any other name = the ordinary fixture).
pub fn bundle(dir: &Path, name: &str) -> PathBuf {
    let b = dir.join(format!("{name}.vst3"));
    let d = b.join("Contents").join(ARCH_DIR);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(compiled_variants(), d.join(module_file(name))).unwrap();
    write_info(&b, name);
    b
}

pub fn options(scan_s: f64) -> ScanOptions {
    let mut w = WorkerConfig::new(worker_path());
    w.hello_timeout = Duration::from_secs(10);
    w.scan_timeout = Duration::from_secs_f64(scan_s);
    w.validate_timeout = Duration::from_secs_f64(scan_s);
    ScanOptions::new(w)
}

/// State letter of a process from /proc (`R`, `S`, `Z` ...), `None` when it does not exist.
pub fn proc_state(pid: u32) -> Option<char> {
    let t = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = &t[t.rfind(')')? + 2..];
    after.chars().next()
}

/// Gone, or a zombie (dead but not yet collected by whoever now owns it - in a container without a reaping init that can
/// stay for good; it runs no code).
#[cfg(windows)]
pub fn is_dead(pid: u32) -> bool {
    let list = std::process::Command::new("tasklist")
        .output()
        .expect("tasklist");
    let list = String::from_utf8_lossy(&list.stdout).into_owned();
    assert!(!list.trim().is_empty(), "tasklist listed nothing");
    let pid = pid.to_string();
    !list.split(|c: char| !c.is_ascii_digit()).any(|w| w == pid)
}
#[cfg(not(windows))]
pub fn is_dead(pid: u32) -> bool {
    matches!(proc_state(pid), None | Some('Z') | Some('X'))
}

pub fn wait_dead(pid: u32, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if is_dead(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    is_dead(pid)
}

/// Processes whose parent is `ppid`.
pub fn children_of(ppid: u32) -> Vec<u32> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Ok(t) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some(i) = t.rfind(')') else { continue };
            let f: Vec<&str> = t[i + 2..].split(' ').collect();
            if f.get(1).and_then(|p| p.parse::<u32>().ok()) == Some(ppid) {
                v.push(pid);
            }
        }
    }
    v
}

/// Waits for a child of `ppid` to appear.
pub fn wait_for_child(ppid: u32, limit: Duration) -> Option<u32> {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if let Some(p) = children_of(ppid).into_iter().next() {
            return Some(p);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

pub fn kill9(pid: u32) {
    let _ = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
}

/// Reads the id the SpawnChildHang fixture wrote next to its module binary.
pub fn wait_child_pid(bundle: &Path, name: &str, limit: Duration) -> Option<u32> {
    let f = bundle
        .join("Contents")
        .join(ARCH_DIR)
        .join(format!("{}.child.pid", module_file(name)));
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if let Some(p) = std::fs::read_to_string(&f)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return Some(p);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// A child of `ppid` that has `module_file` mapped (it loaded that plug-in): tells our worker from other tests' workers.
pub fn wait_for_worker_with(ppid: u32, module_file: &str, limit: Duration) -> Option<u32> {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        for p in children_of(ppid) {
            if std::fs::read_to_string(format!("/proc/{p}/maps"))
                .is_ok_and(|m| m.contains(module_file))
            {
                return Some(p);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// The `yamaar-plugin-scan` program (next to the test binaries; built here when only this package was built).
pub fn scan_program() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let dir = exe
        .ancestors()
        .find(|d| d.ends_with("debug") || d.ends_with("release"))
        .expect("a test runs from target/<profile>"); // target/<profile>/deps/<test> -> target/<profile>
    let p = dir.join(format!(
        "yamaar-plugin-scan{}",
        std::env::consts::EXE_SUFFIX
    ));
    if !p.exists() {
        let cargo = std::env::var("CARGO").unwrap_or("cargo".into());
        let mut c = std::process::Command::new(cargo);
        c.args([
            "build",
            "--offline",
            "-q",
            "-p",
            "yamaar-plugin-sandbox",
            "--bin",
            "yamaar-plugin-scan",
        ]);
        if dir.file_name().is_some_and(|n| n == "release") {
            c.arg("--release");
        }
        assert!(
            c.status().unwrap().success(),
            "could not build the scan program"
        );
    }
    assert!(p.exists(), "{}", p.display());
    p
}
