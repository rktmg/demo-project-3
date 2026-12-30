//! Scans a bundle built from the `yamaar-test-plugins` source (compiled with rustc, as cargo does not hand a dependency's
//! cdylib to another crate's tests). Evidence is against our own fixture only - no third-party plug-in was loaded.
#![cfg(target_os = "linux")] // other systems: the worker's `cli_scan.rs` and `crash_suite.rs`
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use yamaar_plugin_host::scan::{find_bundles, scan_bundle, scan_folders};

fn root() -> &'static Path {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        let r = std::env::temp_dir().join(format!("yamaar-scan-fixture-{}", std::process::id()));
        let dir = r.join("Test.vst3/Contents/x86_64-linux");
        std::fs::create_dir_all(&dir).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/src/lib.rs");
        let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
            .args([
                "--crate-type",
                "cdylib",
                "--edition",
                "2021",
                "-O",
                "-A",
                "warnings",
                "-o",
            ])
            .arg(dir.join("Test.so"))
            .arg(&src)
            .status()
            .unwrap();
        assert!(st.success());
        let bad = r.join("Garbage.vst3/Contents/x86_64-linux");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("Garbage.so"), b"not an elf file").unwrap();
        r
    })
}

#[test]
fn finds_both_bundles() {
    assert_eq!(find_bundles(root()).len(), 2);
}

#[test]
fn lists_the_fixture_classes() {
    let d = scan_bundle(&root().join("Test.vst3")).unwrap();
    let names: Vec<_> = d.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "YamAar Test Gain",
            "YamAar Test Latency",
            "YamAar Test Synth",
            "YamAar Test Ducker"
        ]
    );
    assert!(d
        .iter()
        .all(|p| p.vendor == "YamAar" && p.version == "1.0.0"));
}

#[test]
fn instrument_flag_and_uid() {
    let d = scan_bundle(&root().join("Test.vst3")).unwrap();
    assert!(!d[0].is_instrument && !d[1].is_instrument && d[2].is_instrument);
    assert_eq!(d[0].uid, "59616d416172546573744761696e3031");
    assert_eq!(d[0].sub_categories, "Fx");
}

#[test]
fn garbage_module_is_a_problem_not_a_stop() {
    let r = scan_folders(&[root().to_path_buf()]);
    assert_eq!(r.found.len(), 4); // Gain, Latency, Synth, Ducker
    assert_eq!(r.problems.len(), 1);
    assert!(r.problems[0].file.ends_with("Garbage.vst3"));
}

#[test]
fn missing_folder_is_empty() {
    assert!(scan_folders(&[PathBuf::from("/nonexistent-yamaar")])
        .found
        .is_empty());
}
