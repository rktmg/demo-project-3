//! CP09c architecture rules, checked from the Cargo manifests and sources:
//! * the sandbox crate (client/protocol) does not depend on the plug-in host;
//! * the worker package and (CP09d) the plug-in engine are the only packages that depend on the host;
//! * only the application depends on the plug-in engine (CP09d); the UI, the engine, the audio I/O and every other crate
//!   depend on neither the plug-in engine, the host, the worker, nor the test fixtures;
//! * the plug-in engine has no unsafe code of its own;
//! * (CP09f) `yamaar-shm` has no dependencies, holds unsafe code only in `src/map.rs`, and only the plug-in engine and the
//!   worker depend on it (never the mixer engine, the audio I/O, the UI or the application);
//! * (CP09i) `yamaar-test-x11` (Xvfb probe for the editor tests) has no dependencies and is only a dev-dependency;
//! * no crate anywhere has a third-party dependency;
//! * `unsafe` appears in the worker only in `src/sys.rs`, and not at all in the sandbox crate.
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// (section, name, whole line) of every dependency line in a manifest.
fn deps(manifest: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(manifest).unwrap();
    let mut section = String::new();
    let mut v = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            section = l.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        let in_deps = section == "dependencies"
            || section == "dev-dependencies"
            || section == "build-dependencies"
            || section.starts_with("target.") && section.ends_with("dependencies");
        if in_deps && !l.starts_with('#') && !l.is_empty() {
            if let Some((name, _)) = l.split_once('=') {
                v.push((section.clone(), name.trim().to_string()));
            }
        }
    }
    v
}

fn crates() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(root().join("crates")).unwrap().flatten() {
        let m = e.path().join("Cargo.toml");
        if m.exists() {
            v.push((e.file_name().to_string_lossy().into_owned(), m));
        }
    }
    v.sort();
    v
}

fn depends_on(krate: &str, dep: &str) -> bool {
    let m = root().join("crates").join(krate).join("Cargo.toml");
    deps(&m).iter().any(|(_, n)| n == dep)
}

#[test]
fn the_sandbox_library_does_not_depend_on_the_host_or_the_worker() {
    for bad in [
        "yamaar-plugin-host",
        "yamaar-plugin-worker",
        "yamaar-test-plugins",
    ] {
        assert!(
            !depends_on("yamaar-plugin-sandbox", bad),
            "yamaar-plugin-sandbox depends on {bad}"
        );
    }
}

#[test]
fn only_the_worker_and_the_plugin_engine_know_the_host() {
    let who: Vec<String> = crates()
        .into_iter()
        .filter(|(n, m)| {
            n != "yamaar-plugin-host" && deps(m).iter().any(|(_, d)| d == "yamaar-plugin-host")
        })
        .map(|(n, _)| n)
        .collect();
    assert_eq!(
        who,
        vec![
            "yamaar-plugin-engine".to_string(),
            "yamaar-plugin-worker".to_string()
        ],
        "crates that depend on yamaar-plugin-host"
    );
    // and the worker's own dependencies are exactly these two
    let m = root().join("crates/yamaar-plugin-worker/Cargo.toml");
    let mut d: Vec<String> = deps(&m).into_iter().map(|(_, n)| n).collect();
    d.sort();
    assert_eq!(
        d,
        ["yamaar-plugin-host", "yamaar-plugin-sandbox", "yamaar-shm"]
    );
}

#[test]
fn only_the_application_depends_on_the_plugin_engine_and_the_engine_stays_independent() {
    let who: Vec<String> = crates()
        .into_iter()
        .filter(|(_, m)| deps(m).iter().any(|(_, d)| d == "yamaar-plugin-engine"))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(who, vec!["yamaar-app".to_string()]);
    // the mixer only knows the HostedFx / PluginProvider traits, never a plug-in format
    for bad in [
        "yamaar-plugin-host",
        "yamaar-plugin-sandbox",
        "yamaar-plugin-engine",
        "yamaar-plugin-worker",
    ] {
        assert!(
            !depends_on("yamaar-engine", bad),
            "yamaar-engine depends on {bad}"
        );
        assert!(
            !depends_on("yamaar-audio-io", bad),
            "yamaar-audio-io depends on {bad}"
        );
    }
    // the plug-in engine's dependencies are exactly these (no UI, no audio device, no application)
    let m = root().join("crates/yamaar-plugin-engine/Cargo.toml");
    let mut d: Vec<String> = deps(&m)
        .into_iter()
        .filter(|(sec, _)| sec == "dependencies")
        .map(|(_, n)| n)
        .collect();
    d.sort();
    assert_eq!(
        d,
        [
            "yamaar-core",
            "yamaar-engine",
            "yamaar-media",
            "yamaar-model",
            "yamaar-plugin-host",
            "yamaar-plugin-sandbox",
            "yamaar-project",
            "yamaar-shm"
        ]
    );
}

/// (CP09i) `yamaar-test-x11` is test support: no dependencies of its own, and only ever a dev-dependency.
#[test]
fn the_x11_test_support_crate_is_only_a_dev_dependency_and_has_no_dependencies() {
    assert!(deps(&root().join("crates/yamaar-test-x11/Cargo.toml")).is_empty());
    for (n, m) in crates() {
        for (sec, d) in deps(&m) {
            if d == "yamaar-test-x11" {
                assert_eq!(
                    sec, "dev-dependencies",
                    "{n} depends on the X11 test support at run time"
                );
            }
        }
    }
}

#[test]
fn nothing_depends_on_the_worker_or_on_the_fixtures() {
    for (n, m) in crates() {
        for (_, d) in deps(&m) {
            assert_ne!(d, "yamaar-plugin-worker", "{n} depends on the worker");
            assert_ne!(
                d, "yamaar-test-plugins",
                "{n} depends on the fixture module"
            );
        }
    }
}

#[test]
fn the_application_ui_and_engine_have_no_direct_plugin_dependency() {
    // the application reaches plug-ins only through the plug-in engine (CP09d); it never links the host, the worker or the
    // sandbox itself
    for bad in [
        "yamaar-plugin-host",
        "yamaar-plugin-worker",
        "yamaar-plugin-sandbox",
    ] {
        assert!(
            !depends_on("yamaar-app", bad),
            "yamaar-app depends on {bad}"
        );
    }
    for n in [
        "yamaar-ui",
        "yamaar-engine",
        "yamaar-gfx",
        "yamaar-window",
        "yamaar-audio-io",
        "yamaar-model",
        "yamaar-dsp",
    ] {
        for bad in [
            "yamaar-plugin-host",
            "yamaar-plugin-worker",
            "yamaar-plugin-sandbox",
            "yamaar-plugin-engine",
        ] {
            assert!(!depends_on(n, bad), "{n} depends on {bad}");
        }
    }
}

#[test]
fn there_is_no_third_party_dependency_anywhere() {
    for (n, m) in crates() {
        for (section, d) in deps(&m) {
            assert!(d.starts_with("yamaar-"), "{n} [{section}] depends on '{d}'");
        }
    }
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn has_unsafe(file: &Path) -> bool {
    std::fs::read_to_string(file).unwrap().lines().any(|l| {
        let code = l.split("//").next().unwrap_or("");
        code.split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| w == "unsafe")
            && !code.contains("unsafe_code")
    })
}

#[test]
fn unsafe_code_is_confined() {
    let mut f = Vec::new();
    rust_files(&root().join("crates/yamaar-plugin-sandbox/src"), &mut f);
    for p in &f {
        assert!(
            !has_unsafe(p),
            "unsafe in the sandbox crate: {}",
            p.display()
        );
    }
    let mut w = Vec::new();
    rust_files(&root().join("crates/yamaar-plugin-worker/src"), &mut w);
    for p in &w {
        assert_eq!(
            has_unsafe(p),
            ["sys.rs", "sys_windows.rs"].iter().any(|n| p.ends_with(n)),
            "{}",
            p.display()
        );
    }
    // the plug-in engine has no unsafe code (its manifest only relaxes `forbid` to `deny` for the tests' counting allocator)
    let mut e = Vec::new();
    rust_files(&root().join("crates/yamaar-plugin-engine/src"), &mut e);
    for p in &e {
        assert!(
            !has_unsafe(p),
            "unsafe in the plug-in engine: {}",
            p.display()
        );
    }
    // the sandbox manifest keeps the workspace lint (forbid)
    let t =
        std::fs::read_to_string(root().join("crates/yamaar-plugin-sandbox/Cargo.toml")).unwrap();
    assert!(t.contains("[lints]") && t.contains("workspace = true"));
}

#[test]
fn the_worker_is_a_member_and_ships_a_binary_with_the_agreed_name() {
    let t = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(t.contains("crates/yamaar-plugin-worker"));
    let w = std::fs::read_to_string(root().join("crates/yamaar-plugin-worker/Cargo.toml")).unwrap();
    assert!(w.contains("name = \"yamaar-plugin-worker\""));
    let s =
        std::fs::read_to_string(root().join("crates/yamaar-plugin-sandbox/Cargo.toml")).unwrap();
    assert!(
        s.contains("name=\"yamaar-plugin-scan\"") || s.contains("name = \"yamaar-plugin-scan\"")
    );
}

#[test]
fn shared_memory_crate_is_confined_and_known_only_to_the_engine_and_the_worker() {
    let m = root().join("crates/yamaar-shm/Cargo.toml");
    assert!(deps(&m).is_empty(), "yamaar-shm must have no dependencies");
    let who: Vec<String> = crates()
        .into_iter()
        .filter(|(n, m)| n != "yamaar-shm" && deps(m).iter().any(|(_, d)| d == "yamaar-shm"))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(
        who,
        vec![
            "yamaar-plugin-engine".to_string(),
            "yamaar-plugin-worker".to_string()
        ]
    );
    let mut f = Vec::new();
    rust_files(&root().join("crates/yamaar-shm/src"), &mut f);
    for p in &f {
        assert_eq!(
            has_unsafe(p),
            ["map_unix.rs", "map_windows.rs"]
                .iter()
                .any(|n| p.ends_with(n)),
            "{}",
            p.display()
        );
    }
}

/// `build.rs` hashes the sources that make up the worker. A crate the worker links but the list forgot would let a worker
/// from other sources pass as current, so the list is checked against the manifests.
#[test]
fn every_crate_the_worker_links_is_part_of_the_build_identity() {
    // only the saved scan list and the settings file use these (application side); the worker never runs their code
    let not_worker_code = ["yamaar-project", "yamaar-model"];
    let all: std::collections::BTreeMap<_, _> = crates().into_iter().collect();
    let mut linked = vec!["yamaar-plugin-worker".to_string()];
    let mut i = 0;
    while i < linked.len() {
        for (section, d) in deps(&all[&linked[i]]) {
            if section == "dependencies"
                && !linked.contains(&d)
                && !not_worker_code.contains(&d.as_str())
            {
                linked.push(d);
            }
        }
        i += 1;
    }
    let script =
        std::fs::read_to_string(root().join("crates/yamaar-plugin-sandbox/build.rs")).unwrap();
    let list = script
        .split("WORKER_CRATES: [")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap();
    for l in &linked {
        assert!(
            list.contains(&format!("\"{l}\"")),
            "{l} is linked by the worker but not hashed"
        );
    }
}
