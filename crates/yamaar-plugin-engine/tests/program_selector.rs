//! CP09q: the program selector's data. A plug-in's program names are its own text for the values of its program-change
//! parameter (`getParamStringByValue`), read in-process and through the worker; a chosen program survives the plug-in's
//! saved state. The fixture Synth (our own code, NOT a third-party plug-in) names five programs and, with
//! `YAMAAR_TEST_PROGRAM_STATE` set, keeps the selected one in its state. This file runs in its own process for that variable.
mod common;
use common::*;
use std::sync::Arc;
use std::time::Duration;
use yamaar_plugin_engine::{LocalProcessor, PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;

const P_PROGRAM: u32 = 303;
const NAMES: [&str; 5] = ["Init", "Warm", "Bright", "Bass", "Pad"];

fn local(name: &str) -> LocalProcessor {
    std::env::set_var("YAMAAR_TEST_PROGRAM_STATE", "1");
    let b = bundle(&test_dir(&format!("{name}-lb")), "Fixture");
    let m = Arc::new(Module::load(&b).unwrap());
    LocalProcessor::create(
        &m,
        b"YamAarTestSynth1",
        "Synth",
        true,
        &ProcessSettings {
            sample_rate: FS as f64,
            max_block: 512,
            offline: false,
        },
    )
    .unwrap()
}

fn remote(name: &str) -> RemoteProcessor {
    std::env::set_var("YAMAAR_TEST_PROGRAM_STATE", "1");
    let b = bundle(&test_dir(&format!("{name}-rb")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestSynth1", FS, 512);
    s.command_timeout = Duration::from_secs(10);
    RemoteProcessor::create(s, "Synth", true).unwrap()
}

fn check_names(p: &dyn PluginProcessor) {
    let d = p
        .parameters()
        .iter()
        .find(|d| d.id == P_PROGRAM)
        .expect("the program parameter is listed");
    assert!(d.is_program_change() && d.step_count == 4, "{d:?}");
    for (i, want) in NAMES.iter().enumerate() {
        assert_eq!(
            p.value_text(P_PROGRAM, i as f64 / d.step_count as f64)
                .as_deref(),
            Some(*want)
        );
    }
    // another parameter of this plug-in has its own text, and a parameter it does not have gets none (nothing is made up)
    assert!(p.value_text(300, 0.5).is_some());
    assert_eq!(p.value_text(100, 0.5), None);
    assert_eq!(p.value_text(99_999, 0.5), None);
}

#[test]
fn program_names_are_the_plugins_own_text_in_process_and_through_the_worker() {
    check_names(&local("names"));
    check_names(&remote("names"));
}

fn persist(mut a: Box<dyn PluginProcessor>, mut b: Box<dyn PluginProcessor>) {
    assert_eq!(a.get_normalized(P_PROGRAM), Some(0.0));
    a.sync_controller(P_PROGRAM, 0.75).unwrap(); // the user chose program 3 ("Bass")
    assert_eq!(a.get_normalized(P_PROGRAM), Some(0.75));
    let state = a
        .save_state()
        .expect("the plug-in keeps the program in its state");
    // a fresh instance (a project opened again) starts at program 0 and is put back by the state
    assert_eq!(b.get_normalized(P_PROGRAM), Some(0.0));
    b.load_state(&state).unwrap();
    assert_eq!(b.get_normalized(P_PROGRAM), Some(0.75));
    assert_eq!(b.value_text(P_PROGRAM, 0.75).as_deref(), Some("Bass"));
    // the selector shows what the plug-in really has: the name of the restored value
    let v = b.get_normalized(P_PROGRAM).unwrap();
    assert_eq!(b.value_text(P_PROGRAM, v).as_deref(), Some("Bass"));
}

#[test]
fn the_selected_program_survives_the_plugins_saved_state() {
    persist(Box::new(local("persist-a")), Box::new(local("persist-b")));
    persist(Box::new(remote("persist-a")), Box::new(remote("persist-b")));
}
