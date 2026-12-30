//! CP09b step 1: creating, initialising, connecting, activating and shutting down plug-in instances, against the fixture
//! plug-in (our own code, which also counts every protocol mistake the host makes). No third-party plug-in involved.
mod common;
use common::*;
use yamaar_plugin_host::vst3::instance::{Instance, Lifecycle};

#[test]
fn effect_and_instrument_classes_all_create() {
    let f = Fixture::new("create");
    for name in [
        "YamAar Test Gain",
        "YamAar Test Latency",
        "YamAar Test Synth",
    ] {
        let inst =
            Instance::create(&f.module, &f.cid(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(inst.state(), Lifecycle::Initialized);
        assert!(inst.has_controller() && !inst.has_separate_controller() && !inst.is_connected());
    }
    assert_eq!(f.counter(LIVE), 0, "every object was released");
    assert_eq!(f.counter(INITIALIZE), 3);
    assert_eq!(f.counter(TERMINATE), 3);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn objects_stay_alive_while_the_instance_lives() {
    let f = Fixture::new("alive");
    let inst = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(f.counter(LIVE), 1);
    assert_eq!(f.counter(TERMINATE), 0);
    drop(inst);
    assert_eq!(f.counter(LIVE), 0);
}

#[test]
fn activation_and_deactivation() {
    let f = Fixture::new("activate");
    let mut inst = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    inst.prepare(&settings()).unwrap();
    inst.prepare(&settings()).unwrap(); // preparing again deactivates first, so the plug-in never sees a repeated state
    assert!(inst.is_active());
    assert_eq!(f.counter(ACTIVATE), 2);
    inst.unprepare().unwrap();
    assert_eq!(inst.state(), Lifecycle::Initialized);
    assert_eq!(f.counter(DEACTIVATE), 2);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn dropping_an_active_instance_deactivates_before_terminate() {
    let f = Fixture::new("dropactive");
    let mut inst = Instance::create(&f.module, &f.cid("YamAar Test Synth")).unwrap();
    inst.prepare(&settings()).unwrap();
    drop(inst);
    assert_eq!(
        (f.counter(DEACTIVATE), f.counter(TERMINATE), f.counter(LIVE)),
        (1, 1, 0)
    );
    assert_eq!(
        f.counter(VIOLATIONS),
        0,
        "terminate while still active would be counted"
    );
}

#[test]
fn separate_controller_is_created_initialised_and_connected() {
    let f = Fixture::new("split");
    let inst = Instance::create(&f.module, &f.cid("Split Component")).unwrap();
    assert!(inst.has_controller() && inst.has_separate_controller() && inst.is_connected());
    assert_eq!(f.counter(INITIALIZE), 2);
    assert_eq!(f.counter(CONNECT), 2);
    drop(inst);
    assert_eq!(
        (f.counter(DISCONNECT), f.counter(TERMINATE), f.counter(LIVE)),
        (2, 2, 0)
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_plugin_whose_initialize_fails_is_refused_cleanly() {
    let f = Fixture::new("badinit");
    let e = Instance::create(&f.module, &f.cid("Bad Init Fails"))
        .err()
        .unwrap();
    assert!(e.contains("initialize failed"), "{e}");
    assert_eq!(
        (f.counter(LIVE), f.counter(TERMINATE), f.counter(VIOLATIONS)),
        (0, 0, 0)
    );
}

#[test]
fn a_component_without_a_processor_is_terminated_and_released() {
    let f = Fixture::new("noproc");
    let e = Instance::create(&f.module, &f.cid("Bad No Processor"))
        .err()
        .unwrap();
    assert!(e.contains("audio processor"), "{e}");
    assert_eq!(
        (f.counter(INITIALIZE), f.counter(TERMINATE), f.counter(LIVE)),
        (1, 1, 0)
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn creation_failures_are_errors_not_crashes() {
    let f = Fixture::new("createfail");
    assert!(Instance::create(&f.module, &f.cid("Bad Create Fails")).is_err());
    let e = Instance::create(&f.module, &f.cid("Bad Null Object"))
        .err()
        .unwrap();
    assert!(e.contains("no object"), "{e}");
    assert!(
        Instance::create(&f.module, &[7; 16]).is_err(),
        "an unknown class id"
    );
    assert_eq!(f.counter(LIVE), 0);
}

#[test]
fn the_controller_class_is_not_listed_as_an_audio_plugin() {
    let f = Fixture::new("listing");
    let found = yamaar_plugin_host::scan::scan_bundle(
        f.module
            .path()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap(),
    )
    .unwrap();
    assert!(found.iter().all(|p| p.name != "Split Controller"));
    assert!(found.iter().any(|p| p.name == "Split Component"));
}
