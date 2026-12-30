//! Architecture guards: the GUI crates are independent of the audio engine, third-party-free and unsafe-free where promised.
use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}
fn manifest(name: &str) -> String {
    fs::read_to_string(root().join("crates").join(name).join("Cargo.toml")).unwrap()
}
fn deps(m: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deps = false;
    for l in m.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_deps = t == "[dependencies]"
                || t.starts_with("[dependencies.")
                || t == "[target.'cfg(windows)'.dependencies]";
            continue;
        }
        if in_deps && !t.is_empty() && !t.starts_with('#') {
            if let Some((k, _)) = t.split_once('=') {
                out.push(k.trim().to_string());
            }
        }
    }
    out
}

#[test]
fn gui_crates_do_not_depend_on_the_audio_engine_or_io() {
    // `yamaar-midi` (note maths, chords, scales; depends only on yamaar-core, no audio or I/O) was removed from this list on
    // purpose in P5: the MIDI Editor in yamaar-ui runs its note operations through it. The audio-facing crates stay banned.
    for c in ["yamaar-gfx", "yamaar-ui", "yamaar-window"] {
        let d = deps(&manifest(c));
        for banned in [
            "yamaar-engine",
            "yamaar-audio-io",
            "yamaar-dsp",
            "yamaar-media",
            "yamaar-plugin-host",
            "yamaar-project",
        ] {
            assert!(
                !d.iter().any(|x| x == banned),
                "{c} must not depend on {banned}: {d:?}"
            );
        }
    }
}

#[test]
fn only_workspace_crates_are_dependencies_no_third_party() {
    for c in [
        "yamaar-gfx",
        "yamaar-ui",
        "yamaar-window",
        "yamaar-app",
        "yamaar-gui-tests",
    ] {
        for d in deps(&manifest(c)) {
            assert!(
                d.starts_with("yamaar-"),
                "{c} has a third-party dependency {d}: it needs an approved licence audit first"
            );
        }
    }
}

#[test]
fn no_juce_dependency_or_reference_in_the_gui_crates() {
    for c in ["yamaar-gfx", "yamaar-ui", "yamaar-window"] {
        let dir = root().join("crates").join(c).join("src");
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let s = fs::read_to_string(&p).unwrap().to_lowercase();
                    assert!(
                        !s.contains("juce::") && !s.contains("#include"),
                        "{p:?} looks like ported JUCE code"
                    );
                }
            }
        }
    }
}

#[test]
fn unsafe_code_is_confined_to_the_platform_modules() {
    let src = root().join("crates");
    let allowed = [
        "yamaar-window/src/x11.rs",
        "yamaar-window/src/win32.rs",
        // the system's file dialogs: calls of Windows only, behind one safe function
        "yamaar-window/src/win32_dialog.rs",
        "yamaar-window/src/cocoa.rs",
    ];
    for c in ["yamaar-gfx", "yamaar-ui", "yamaar-window", "yamaar-app"] {
        let mut stack = vec![src.join(c).join("src")];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let rel = p
                    .strip_prefix(&src)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = fs::read_to_string(&p).unwrap();
                let uses_unsafe = text.lines().any(|l| {
                    let t = l.trim_start();
                    !t.starts_with("//")
                        && (t.contains("unsafe {")
                            || t.contains("unsafe fn")
                            || t.contains("unsafe impl"))
                });
                if uses_unsafe {
                    assert!(
                        allowed.iter().any(|a| rel == *a),
                        "unexpected unsafe code in {rel}"
                    );
                }
            }
        }
    }
}

#[test]
fn protected_audio_crates_do_not_depend_on_the_gui() {
    for c in [
        "yamaar-core",
        "yamaar-model",
        "yamaar-project",
        "yamaar-dsp",
        "yamaar-engine",
        "yamaar-media",
        "yamaar-audio-io",
        "yamaar-midi",
        "yamaar-plugin-host",
        "yamaar-plugin-sandbox",
    ] {
        let d = deps(&manifest(c));
        for g in ["yamaar-gfx", "yamaar-ui", "yamaar-window", "yamaar-app"] {
            assert!(!d.iter().any(|x| x == g), "{c} depends on GUI crate {g}");
        }
    }
}

#[test]
fn the_documented_release_builds_include_the_plugin_worker() {
    // `cargo build -p yamaar-app` alone does not build the worker, and without it the program cannot scan for plug-ins
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for f in [
        "README.md",
        "scripts/check_platform.sh",
        "scripts/check_platform.ps1",
    ] {
        let text = std::fs::read_to_string(root.join(f)).unwrap();
        for line in text.lines() {
            if line.contains("cargo build") && line.contains("-p yamaar-app") {
                assert!(line.contains("-p yamaar-plugin-worker"), "{f}: {line}");
            }
        }
    }
}
