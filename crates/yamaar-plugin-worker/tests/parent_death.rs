//! CP09c: when the application dies without any cleanup (SIGKILL), the worker and what the plug-in started die too: the
//! worker sees its input end and ends its process group. Run through the `yamaar-plugin-scan` program as the "application".
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn the_worker_and_the_plugins_child_die_with_a_killed_application() {
    let d = test_dir("parentdeath");
    let name = "SpawnChildHang";
    let b = bundle(&d, name);
    let mut app = Command::new(scan_program())
        .args(["--no-store", "--scan-timeout", "120", "--worker"])
        .arg(worker_path())
        .arg(&b)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let plugin_child =
        wait_child_pid(&b, name, Duration::from_secs(15)).expect("the plug-in started its child");
    let worker =
        wait_for_child(app.id(), Duration::from_secs(5)).expect("the application has a worker");
    assert!(!is_dead(worker) && !is_dead(plugin_child));

    // the application dies at once, no destructor, no goodbye
    app.kill().unwrap();
    app.wait().unwrap();
    assert!(
        wait_dead(worker, Duration::from_secs(5)),
        "the worker outlived its application"
    );
    assert!(
        wait_dead(plugin_child, Duration::from_secs(5)),
        "the plug-in's child outlived the application"
    );
}

#[test]
fn an_application_that_ends_normally_leaves_nothing() {
    let d = test_dir("normalend");
    let b = bundle(&d, "GoodN");
    let out = Command::new(scan_program())
        .args(["--no-store", "--worker"])
        .arg(worker_path())
        .arg(&b)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 bundle(s), 0 not ok"));
}
