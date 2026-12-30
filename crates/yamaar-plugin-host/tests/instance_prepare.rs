//! CP09b step 2: bus negotiation, sample format, `setupProcessing`, bus activation, activation, latency - against the
//! fixture plug-in (our own code). The fixture counts every call made out of order; the tests expect none.
mod common;
use common::*;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;

fn create(f: &Fixture, name: &str) -> Instance {
    Instance::create(&f.module, &f.cid(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn an_effect_gets_a_stereo_in_and_out_and_the_requested_setup() {
    let f = Fixture::new("prep_fx");
    let mut i = create(&f, "YamAar Test Gain");
    let p = i
        .prepare(&ProcessSettings {
            sample_rate: 44_100.0,
            max_block: 256,
            offline: false,
        })
        .unwrap()
        .clone();
    assert_eq!((p.main_in_channels(), p.main_out_channels()), (2, 2));
    assert_eq!(p.event_inputs, 0);
    assert_eq!(p.latency, 0);
    assert!(p.inputs[0].active && p.outputs[0].active && p.inputs[0].main);
    assert_eq!(p.outputs[0].name, "Main Out");
    assert_eq!(
        (f.setup_value(0), f.setup_value(1), f.setup_value(2)),
        (44_100.0, 256.0, 0.0)
    );
    assert!(i.is_active());
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn an_offline_render_tells_the_plugin() {
    let f = Fixture::new("prep_off");
    let mut i = create(&f, "YamAar Test Gain");
    i.prepare(&ProcessSettings {
        sample_rate: 96_000.0,
        max_block: 1024,
        offline: true,
    })
    .unwrap();
    assert_eq!((f.setup_value(0), f.setup_value(2)), (96_000.0, 2.0));
}

#[test]
fn an_instrument_has_no_input_and_one_event_input() {
    let f = Fixture::new("prep_synth");
    let mut i = create(&f, "YamAar Test Synth");
    let p = i.prepare(&settings()).unwrap();
    assert!(p.inputs.is_empty());
    assert_eq!(
        (p.main_in_channels(), p.main_out_channels(), p.event_inputs),
        (0, 2, 1)
    );
    assert_eq!(
        f.counter(ACTIVATE_BUS),
        2,
        "the audio output and the event input"
    );
}

#[test]
fn reported_latency_is_read_after_activation() {
    let f = Fixture::new("prep_lat");
    let mut i = create(&f, "YamAar Test Latency");
    assert_eq!(i.prepare(&settings()).unwrap().latency, 64);
    assert_eq!(i.refresh_latency(), Some(64));
}

#[test]
fn a_mono_only_plugin_is_accepted_with_its_own_layout() {
    let f = Fixture::new("prep_mono");
    let mut i = create(&f, "Mono Only Effect");
    let p = i.prepare(&settings()).unwrap();
    assert_eq!((p.main_in_channels(), p.main_out_channels()), (1, 1));
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn preparing_again_changes_the_setup_and_never_repeats_a_state() {
    let f = Fixture::new("prep_again");
    let mut i = create(&f, "YamAar Test Gain");
    i.prepare(&settings()).unwrap();
    i.prepare(&ProcessSettings {
        sample_rate: 22_050.0,
        max_block: 64,
        offline: false,
    })
    .unwrap();
    assert_eq!((f.setup_value(0), f.setup_value(1)), (22_050.0, 64.0));
    assert_eq!(
        (f.counter(SETUP), f.counter(ACTIVATE), f.counter(DEACTIVATE)),
        (2, 2, 1)
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_failing_setup_leaves_the_instance_inactive_and_unprepared() {
    let f = Fixture::new("prep_fail");
    let mut i = create(&f, "Bad Setup Fails");
    let e = i.prepare(&settings()).err().unwrap();
    assert!(e.contains("setupProcessing"), "{e}");
    assert!(!i.is_active() && i.prepared().is_none());
    assert_eq!(f.counter(ACTIVATE), 0);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_plugin_that_cannot_process_float_is_refused() {
    let f = Fixture::new("prep_nofloat");
    let mut i = create(&f, "Bad No Float");
    let e = i.prepare(&settings()).err().unwrap();
    assert!(e.contains("32-bit"), "{e}");
    assert_eq!(f.counter(SETUP), 0);
}

#[test]
fn unusable_settings_are_refused_before_the_plugin_is_called() {
    let f = Fixture::new("prep_bad_settings");
    let mut i = create(&f, "YamAar Test Gain");
    for (rate, block) in [
        (0.0, 512),
        (f64::NAN, 512),
        (48_000.0, 0),
        (48_000.0, 1 << 20),
        (f64::INFINITY, 64),
    ] {
        assert!(i
            .prepare(&ProcessSettings {
                sample_rate: rate,
                max_block: block,
                offline: false
            })
            .is_err());
    }
    assert_eq!(f.counter(SETUP), 0);
}
