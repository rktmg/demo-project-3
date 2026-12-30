//! CP09c: after scans that crash, hang, exit and are cancelled, this process has NO child left (a worker that was not reaped
//! would show as a zombie child). Its own test binary with one test, so no other test's workers are children of this process.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::sync::atomic::AtomicBool;
use yamaar_plugin_sandbox::scan::scan_bundles;

#[test]
fn no_child_process_and_no_zombie_is_left_behind() {
    let d = test_dir("leaks");
    let names = [
        "GoodA",
        "CrashOnEntry",
        "HangOnEntry",
        "ExitInEntry",
        "AbortOnEntry",
        "StackOverflow",
        "SpawnChildHang",
        "CrashOnCreate",
        "GoodB",
    ];
    let bundles: Vec<_> = names.iter().map(|n| bundle(&d, n)).collect();
    let mut o = options(1.0);
    o.validate = true;
    let r = scan_bundles(&bundles, &o, None, &AtomicBool::new(false));
    assert_eq!(r.bundles.len(), names.len());
    assert!(r.unreaped.is_empty(), "{:?}", r.unreaped);
    let me = std::process::id();
    let left = children_of(me);
    assert!(
        left.is_empty(),
        "children left over: {left:?} states {:?}",
        left.iter().map(|p| proc_state(*p)).collect::<Vec<_>>()
    );
    // and again after a cancelled session
    let cancel = AtomicBool::new(true);
    let r2 = scan_bundles(&bundles, &options(1.0), None, &cancel);
    assert!(r2.cancelled);
    assert!(children_of(me).is_empty());
}
