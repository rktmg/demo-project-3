//! CP09c: scanning and validating in the worker, against the crash fixtures (our own code: what is proven is the isolation
//! machinery against OUR reading of how plug-ins fail, not against third-party plug-ins).
mod common;
use common::*;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use yamaar_plugin_sandbox::scan::{scan_bundles, BundleStatus, ClassResult, Phase, Validation};
use yamaar_plugin_sandbox::store::{self, Store};

fn run(
    name: &str,
    scan_s: f64,
    validate: bool,
) -> (
    yamaar_plugin_sandbox::scan::BundleReport,
    yamaar_plugin_sandbox::scan::ScanReport,
) {
    // one folder for each case: tests run side by side, and on Windows a module that a worker holds cannot be written over
    let d = test_dir(&format!("single-{name}-{validate}-{scan_s}"));
    let b = bundle(&d, name);
    let mut o = options(scan_s);
    o.validate = validate;
    let r = scan_bundles(&[b], &o, None, &AtomicBool::new(false));
    assert!(r.unreaped.is_empty(), "{:?}", r.unreaped);
    assert_eq!(r.bundles.len(), 1);
    (r.bundles[0].clone(), r)
}

#[test]
fn the_ordinary_fixture_is_listed_and_validated() {
    let (b, r) = run("Ordinary", 20.0, true);
    assert_eq!(b.status, BundleStatus::Ok);
    assert_eq!(b.classes.len(), 15, "all classes of the variants build");
    let by_name = |n: &str| b.classes.iter().find(|c| c.record.name == n).unwrap();
    match &by_name("YamAar Test Synth").validation {
        Validation::Passed(rep) => {
            assert!(rep.instrument);
            assert_eq!(rep.event_inputs, 1);
            assert!(rep.peak > 0.01, "the note made sound: {}", rep.peak);
        }
        v => panic!("{v:?}"),
    }
    assert!(matches!(
        by_name("YamAar Test Gain").validation,
        Validation::Passed(_)
    ));
    assert!(
        matches!(
            by_name("Bad Process Fails").validation,
            Validation::Failed(_)
        ),
        "a refusal is not a crash"
    );
    assert_eq!(
        r.workers_started, 1,
        "ordinary refusals do not cost a worker"
    );
}

#[test]
fn crash_on_entry() {
    let (b, _) = run("CrashOnEntry", 5.0, false);
    assert_eq!(
        b.status,
        BundleStatus::Crashed {
            signal: SEGV,
            phase: Phase::Scan
        }
    );
    assert!(b.status.is_suspect());
}
#[test]
fn abort_on_entry() {
    let (b, _) = run("AbortOnEntry", 5.0, false);
    if cfg!(windows) {
        // what `abort` does there depends on the plug-in's C runtime: an exception, or exit code 3
        assert!(b.status.is_suspect(), "{:?}", b.status);
        return;
    }
    assert_eq!(
        b.status,
        BundleStatus::Crashed {
            signal: 6,
            phase: Phase::Scan
        }
    );
}
#[test]
fn crash_in_factory() {
    let (b, _) = run("CrashInFactory", 5.0, false);
    assert_eq!(
        b.status,
        BundleStatus::Crashed {
            signal: SEGV,
            phase: Phase::Scan
        }
    );
}
#[test]
fn hang_on_entry() {
    let t = std::time::Instant::now();
    let (b, _) = run("HangOnEntry", 1.0, false);
    assert_eq!(b.status, BundleStatus::TimedOut { phase: Phase::Scan });
    assert!(
        t.elapsed() < Duration::from_secs(8),
        "bounded: {:?}",
        t.elapsed()
    );
}
#[test]
fn hang_in_factory() {
    let (b, _) = run("HangInFactory", 1.0, false);
    assert_eq!(b.status, BundleStatus::TimedOut { phase: Phase::Scan });
}
#[test]
fn exit_in_entry() {
    let (b, _) = run("ExitInEntry", 5.0, false);
    assert_eq!(
        b.status,
        BundleStatus::ExitedEarly {
            code: Some(7),
            phase: Phase::Scan
        }
    );
}
#[test]
fn stack_overflow() {
    let (b, _) = run("StackOverflow", 10.0, false);
    if cfg!(windows) {
        assert!(b.status.is_suspect(), "{:?}", b.status);
        return;
    }
    // Rust's runtime turns the guard-page fault into an abort with a message on stderr
    assert!(
        matches!(b.status, BundleStatus::Crashed { signal: 6 | 11, .. }),
        "{:?}",
        b.status
    );
    assert!(
        b.stderr_tail.contains("overflowed its stack")
            || matches!(b.status, BundleStatus::Crashed { signal: 11, .. }),
        "{}",
        b.stderr_tail
    );
}
#[test]
fn stdout_noise_does_not_disturb_the_protocol() {
    let (b, _) = run("StdoutNoise", 10.0, true);
    assert_eq!(
        b.status,
        BundleStatus::Ok,
        "bytes that look like a frame, written to fd 1 by the plug-in, never reached the pipe"
    );
}
#[test]
fn slow_but_ok() {
    let (b, _) = run("SlowButOk", 15.0, false);
    assert_eq!(b.status, BundleStatus::Ok);
}
#[test]
fn slow_module_is_cut_off_by_a_short_timeout() {
    let (b, _) = run("SlowButOk", 0.5, false);
    assert_eq!(b.status, BundleStatus::TimedOut { phase: Phase::Scan });
}
#[test]
fn bad_metadata_is_refused_class_by_class() {
    let (b, _) = run("BadMetadata", 10.0, false);
    assert_eq!(b.status, BundleStatus::Ok, "one good class is enough");
    assert_eq!(b.classes.len(), 1);
    assert_eq!(b.classes[0].record.name, "Good One");
    assert_eq!(b.refused.len(), 4, "{:#?}", b.refused);
    assert!(b.refused.iter().any(|r| r.contains("repeated")));
    assert!(b.refused.iter().any(|r| r.contains("empty")));
    assert!(
        b.refused
            .iter()
            .filter(|r| r.contains("control or invalid"))
            .count()
            == 2
    );
}
#[test]
fn crash_on_create_during_validation_keeps_the_listed_classes() {
    let (b, _) = run("CrashOnCreate", 10.0, true);
    assert_eq!(
        b.status,
        BundleStatus::Crashed {
            signal: SEGV,
            phase: Phase::Validate
        }
    );
    assert_eq!(
        b.classes.len(),
        15,
        "the classes were found before the crash"
    );
    assert!(b.classes.iter().all(|c| c.validation == Validation::NotRun
        || matches!(c.validation, Validation::Passed(_) | Validation::Failed(_))));
}
#[test]
fn crash_on_process_during_validation() {
    let (b, _) = run("CrashOnProcess", 10.0, true);
    assert_eq!(
        b.status,
        BundleStatus::Crashed {
            signal: SEGV,
            phase: Phase::Validate
        }
    );
}
/// An LV2 bundle may hold fifty plug-ins (Calf); one that crashes must not take the others away.
#[test]
fn one_class_that_crashes_is_its_own_failure_and_the_others_can_be_used() {
    let (b, _) = run("CrashOnGain", 10.0, true);
    assert_eq!(b.status, BundleStatus::Ok);
    let of = |name: &str| {
        let c = b.classes.iter().find(|c| c.record.name == name);
        c.unwrap().validation.clone()
    };
    let gain = of("YamAar Test Gain");
    assert!(
        matches!(&gain, Validation::Failed(w) if w.contains("crashed") && w.contains("checked")),
        "{gain:?}"
    );
    // checked before and after it, each in a worker that is alive
    let passed = |c: &&ClassResult| matches!(c.validation, Validation::Passed(_));
    assert!(b.classes.iter().filter(passed).count() >= 3);
    assert!(!b.classes.iter().any(|c| c.validation == Validation::NotRun));
}
#[test]
fn crash_on_create_is_not_seen_by_a_scan_alone() {
    let (b, _) = run("CrashOnCreate", 10.0, false);
    assert_eq!(
        b.status,
        BundleStatus::Ok,
        "scanning does not create instances"
    );
}

#[test]
fn three_good_bundles_survive_many_crashing_ones() {
    let d = test_dir("mixed");
    let names = [
        "GoodA",
        "CrashOnEntry",
        "GoodB",
        "HangOnEntry",
        "AbortOnEntry",
        "GoodC",
        "ExitInEntry",
        "CrashInFactory",
        "StackOverflow",
        "HangInFactory",
        "StdoutNoise",
    ];
    let bundles: Vec<_> = names.iter().map(|n| bundle(&d, n)).collect();
    let o = options(1.5);
    let r = scan_bundles(&bundles, &o, None, &AtomicBool::new(false));
    assert!(r.unreaped.is_empty());
    assert_eq!(r.aborted, None);
    assert_eq!(
        r.bundles.len(),
        names.len(),
        "every bundle has a result, in order"
    );
    for (b, n) in r.bundles.iter().zip(names) {
        assert!(b.path.to_string_lossy().ends_with(&format!("{n}.vst3")));
        match n {
            "GoodA" | "GoodB" | "GoodC" | "StdoutNoise" => {
                assert_eq!(b.status, BundleStatus::Ok, "{n}");
                assert_eq!(b.classes.len(), 15, "{n}");
            }
            _ => assert!(b.status.is_suspect(), "{n}: {:?}", b.status),
        }
    }
    assert!(
        r.workers_started >= 7,
        "a new worker after every crash: {}",
        r.workers_started
    );
}

#[test]
fn a_suspect_is_not_retried_until_it_changes_or_is_asked_for() {
    let d = test_dir("suspect");
    let cfg = test_dir("suspect-cfg");
    let crasher = bundle(&d, "CrashOnEntry");
    let good = bundle(&d, "GoodOne");
    let list = [crasher.clone(), good.clone()];
    let o = options(5.0);
    let cancel = AtomicBool::new(false);

    let mut st = Store::default();
    let r1 = scan_bundles(&list, &o, Some((&mut st, &cfg)), &cancel);
    assert_eq!(
        r1.bundles[0].status,
        BundleStatus::Crashed {
            signal: SEGV,
            phase: Phase::Scan
        }
    );
    assert_eq!(r1.bundles[1].status, BundleStatus::Ok);
    assert!(r1.persist_errors.is_empty());

    // "restart": a new Store from the file
    let (mut st2, note) = Store::load(&cfg);
    assert_eq!(note, None);
    assert_eq!(
        st2.find(&crasher.to_string_lossy()).unwrap().tag,
        store::TAG_CRASHED
    );
    let r2 = scan_bundles(&list, &o, Some((&mut st2, &cfg)), &cancel);
    assert!(
        matches!(r2.bundles[0].status, BundleStatus::SkippedSuspect(_)),
        "{:?}",
        r2.bundles[0].status
    );
    assert!(r2.bundles[0].cached);
    assert_eq!(r2.bundles[1].status, BundleStatus::Ok);
    assert!(
        r2.bundles[1].cached,
        "the good result came from the saved list"
    );
    assert_eq!(r2.workers_started, 0, "nothing needed a worker");

    // asked to retry: tried again, attempts counted
    let mut o3 = options(5.0);
    o3.rescan_suspects = true;
    let r3 = scan_bundles(&list, &o3, Some((&mut st2, &cfg)), &cancel);
    assert!(matches!(r3.bundles[0].status, BundleStatus::Crashed { .. }));
    assert_eq!(st2.find(&crasher.to_string_lossy()).unwrap().attempts, 2);

    // the plug-in is repaired (a marker file next to its binary: the fixture then behaves like the ordinary module): the
    // bundle's files changed, so the fingerprint differs, the suspect is tried again and recovers
    let crash_so = crasher
        .join("Contents")
        .join(ARCH_DIR)
        .join(module_file("CrashOnEntry"));
    std::fs::write(format!("{}.fixed", crash_so.display()), b"x").unwrap();
    let r4 = scan_bundles(&list, &o, Some((&mut st2, &cfg)), &cancel);
    assert_eq!(
        r4.bundles[0].status,
        BundleStatus::Ok,
        "{:?}",
        r4.bundles[0].status
    );
    assert!(!r4.bundles[0].cached);
    assert_eq!(
        st2.find(&crasher.to_string_lossy()).unwrap().tag,
        store::TAG_OK
    );
}

#[test]
fn an_application_that_died_mid_scan_leaves_a_suspect_behind() {
    let d = test_dir("midscan");
    let cfg = test_dir("midscan-cfg");
    let b = bundle(&d, "GoodX");
    let mut st = Store::default();
    st.upsert(store::Entry {
        path: b.to_string_lossy().into_owned(),
        fingerprint: store::fingerprint(&b).unwrap(),
        tag: store::TAG_IN_PROGRESS.into(),
        detail: "scan started".into(),
        attempts: 1,
        in_use: false,
        classes: Vec::new(),
    });
    st.save(&cfg).unwrap();
    let (mut st2, _) = Store::load(&cfg);
    let r = scan_bundles(
        std::slice::from_ref(&b),
        &options(5.0),
        Some((&mut st2, &cfg)),
        &AtomicBool::new(false),
    );
    match &r.bundles[0].status {
        BundleStatus::SkippedSuspect(why) => assert!(
            why.contains("ended while this bundle was being scanned"),
            "{why}"
        ),
        s => panic!("{s:?}"),
    }
}

#[test]
fn workers_that_cannot_start_do_not_loop_forever() {
    let d = test_dir("noworker");
    let list: Vec<_> = (0..8).map(|i| bundle(&d, &format!("B{i}"))).collect();
    let mut o = options(2.0);
    o.worker.worker_path = d.join("there-is-no-worker");
    let r = scan_bundles(&list, &o, None, &AtomicBool::new(false));
    assert_eq!(r.workers_started, 0);
    assert!(r.aborted.is_some());
    assert!(
        r.bundles.len() <= 3,
        "stopped after three failures, not after {}",
        r.bundles.len()
    );
    assert!(r
        .bundles
        .iter()
        .all(|b| matches!(b.status, BundleStatus::WorkerUnavailable(_))));
}

#[cfg(target_os = "linux")] // finds the worker through /proc
#[test]
fn killing_the_worker_from_outside_is_a_crash_not_a_hang() {
    let d = test_dir("extkill");
    let b = bundle(&d, "HangOnEntry");
    let o = options(30.0);
    let me = std::process::id();
    let t = std::thread::spawn(move || scan_bundles(&[b], &o, None, &AtomicBool::new(false)));
    let w = wait_for_worker_with(me, &d.to_string_lossy(), Duration::from_secs(10))
        .expect("the worker appeared and loaded the module");
    kill9(w);
    let r = t.join().unwrap();
    assert_eq!(
        r.bundles[0].status,
        BundleStatus::Crashed {
            signal: 9,
            phase: Phase::Scan
        }
    );
    assert!(wait_dead(w, Duration::from_secs(2)));
}

#[test]
fn cancelling_stops_a_hung_scan_quickly() {
    let d = test_dir("cancel");
    let b = bundle(&d, "HangOnEntry");
    let o = options(60.0);
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = std::thread::spawn(move || scan_bundles(&[b], &o, None, &c2));
    std::thread::sleep(Duration::from_millis(800));
    let t0 = std::time::Instant::now();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let r = t.join().unwrap();
    assert!(r.cancelled);
    assert_eq!(r.bundles[0].status, BundleStatus::Cancelled);
    assert!(t0.elapsed() < Duration::from_secs(6), "{:?}", t0.elapsed());
}

#[test]
fn what_the_plugin_started_is_ended_with_the_worker() {
    let d = test_dir("group");
    let name = "SpawnChildHang";
    let b = bundle(&d, name);
    let o = options(1.0);
    let b2 = b.clone();
    let t = std::thread::spawn(move || scan_bundles(&[b2], &o, None, &AtomicBool::new(false)));
    let child =
        wait_child_pid(&b, name, Duration::from_secs(10)).expect("the plug-in started a child");
    assert!(!is_dead(child), "alive while the scan runs");
    let r = t.join().unwrap();
    assert_eq!(
        r.bundles[0].status,
        BundleStatus::TimedOut { phase: Phase::Scan }
    );
    assert!(
        wait_dead(child, Duration::from_secs(3)),
        "the plug-in's own child was ended with the worker's process group"
    );
}

#[test]
fn a_one_byte_blank_state_that_is_refused_does_not_fail_validation() {
    // DPF plug-ins with nothing to save write one zero byte and refuse to read it back (seen with real plug-ins)
    let (b, _) = run("BlankState", 20.0, true);
    let gain = b
        .classes
        .iter()
        .find(|c| c.record.name == "YamAar Test Gain")
        .unwrap();
    assert!(
        matches!(gain.validation, Validation::Passed(_)),
        "{:?}",
        gain.validation
    );
}

#[test]
fn a_refused_state_that_holds_settings_still_fails_validation() {
    let (b, _) = run("RefusesState", 20.0, true);
    let gain = b
        .classes
        .iter()
        .find(|c| c.record.name == "YamAar Test Gain")
        .unwrap();
    assert!(
        matches!(&gain.validation, Validation::Failed(w) if w.contains("setState")),
        "{:?}",
        gain.validation
    );
}

#[test]
fn a_saved_pass_is_reported_as_a_pass() {
    let d = test_dir("cached-pass");
    let b = bundle(&d, "Ordinary");
    let mut o = options(20.0);
    o.validate = true;
    let mut st = Store::default();
    let cancel = AtomicBool::new(false);
    for cached in [false, true] {
        let r = scan_bundles(std::slice::from_ref(&b), &o, Some((&mut st, &d)), &cancel);
        assert_eq!(r.bundles[0].cached, cached);
        let gain = r.bundles[0]
            .classes
            .iter()
            .find(|c| c.record.name == "YamAar Test Gain")
            .unwrap();
        assert_eq!(
            matches!(gain.validation, Validation::PassedEarlier),
            cached,
            "{:?}",
            gain.validation
        );
    }
}
