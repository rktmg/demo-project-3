//! What the Plugin Manager page says when the worker program is missing, wrong or from another build, and that it recovers
//! without a restart once a good one is there. The real page back end and the real worker; headless; one test, because the
//! worker is found through the environment.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_app::plugin_manager::PmHost;
use yamaar_plugin_engine::Backend;
use yamaar_ui::pluginmgr::{PmAction, PmState};
use yamaar_ui::settings::plugins::PluginsView;

fn worker() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile = exe
        .ancestors()
        .find(|d| d.ends_with("debug") || d.ends_with("release"))
        .expect("a test runs from target/<profile>")
        .to_path_buf();
    let mut c = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
    c.args(["build", "--offline", "-p", "yamaar-plugin-worker"])
        .arg("--target-dir")
        .arg(profile.parent().unwrap());
    if profile.file_name().unwrap() == "release" {
        c.arg("--release");
    }
    assert!(c.status().unwrap().success(), "could not build the worker");
    profile.join("yamaar-plugin-worker")
}

fn plugin(dir: &Path) {
    let arch = format!("{}-linux", std::env::consts::ARCH);
    let d = dir.join("Fixture.vst3").join("Contents").join(arch);
    std::fs::create_dir_all(&d).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/src/lib.rs");
    let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
        .args(["--crate-type", "cdylib", "--edition", "2021", "-O"])
        .args(["-A", "warnings", "-o"])
        .arg(d.join("Fixture.so"))
        .arg(&src)
        .status()
        .unwrap();
    assert!(st.success(), "the fixture did not compile");
}

fn gain(st: &PmState) -> &yamaar_ui::pluginmgr::PmRow {
    st.rows
        .iter()
        .find(|r| r.name == "YamAar Test Gain")
        .expect("the row stays in the list")
}

#[test]
fn a_missing_wrong_or_old_worker_is_named_nothing_looks_healthy_and_a_good_one_is_picked_up() {
    let root = std::env::temp_dir().join(format!("yamaar-app-worker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    plugin(&root.join("plugs"));
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    std::env::set_var("YAMAAR_VST3_FOLDERS", root.join("plugs"));
    let good = worker();
    std::env::set_var("YAMAAR_PLUGIN_WORKER", &good);

    // a good worker first, so that there is a scanned plug-in
    let mut st = PmState::default();
    let mut h = PmHost::open(&cfg);
    h.drive(&mut st);
    st.actions.push(PmAction::Scan { full: true });
    let t = Instant::now();
    while !st.scan.status.starts_with("Scan finished") {
        h.drive(&mut st);
        assert!(t.elapsed() < Duration::from_secs(60), "{:?}", st.scan);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(gain(&st).usable && gain(&st).status == "ready");
    drop(h);

    let script = |name: &str, body: &str| {
        let p = root.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let cases = [
        (root.join("nowhere"), "does not exist"),
        (cfg.clone(), "not a program"),
        (
            script("other", "echo hello"),
            "is not a YamAarStudio plug-in worker",
        ),
    ];
    let mut st = PmState::default();
    let mut h = PmHost::open(&cfg);
    for (path, says) in &cases {
        std::env::set_var("YAMAAR_PLUGIN_WORKER", path);
        h = PmHost::open(&cfg);
        st = PmState::default();
        h.drive(&mut st);
        assert!(!st.can_scan);
        assert!(st.scan.status.contains(says), "{}", st.scan.status);
        assert!(st.scan.status.contains(&path.display().to_string()));
        assert_eq!(
            PluginsView::from_pm(&st).scan_text(),
            st.scan.status,
            "both pages say the same"
        );
        let g = gain(&st);
        assert!(
            !g.usable && g.status.contains("no plug-in can run"),
            "a plug-in that cannot run must not look ready: {}",
            g.status
        );
        // a scan asked for all the same says why it does not start, and starts nothing
        st.actions.push(PmAction::Scan { full: false });
        h.drive(&mut st);
        assert!(!st.scan.running && st.note.contains(says), "{}", st.note);
    }
    // the registry is in the same state: refused, not run in here
    let reg = yamaar_app::plugins::ensure();
    assert!(matches!(reg.backend(), Backend::Unavailable { .. }));

    // the user puts it right and opens the page again
    std::env::set_var("YAMAAR_PLUGIN_WORKER", &good);
    h.left_page();
    h.drive(&mut st);
    assert!(st.can_scan && st.scan.status.is_empty(), "{:?}", st.scan);
    assert!(gain(&st).usable && gain(&st).status == "ready");
    assert!(matches!(reg.backend(), Backend::OutOfProcess { .. }));
    assert!(h.take_gate_changed(), "the open project is built again");
    yamaar_app::plugins::shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
