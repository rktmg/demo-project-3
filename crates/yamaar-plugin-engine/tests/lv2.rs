//! LV2 plug-ins through the whole path the application uses: scan and validation by the real worker program, live instances
//! and renders in workers of their own, notes, automation, settings in the project, crashes, hangs and Reactivate. Our own
//! fixture library (`yamaar-test-plugins/lv2`), not a third-party plug-in (those: `third_party.rs`). Linux only.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_engine::{render_project_with, MemorySources};
use yamaar_model::Project;
use yamaar_plugin_engine::{Backend, Catalog, OfflineState, PluginRegistry, ValidationPolicy};
use yamaar_plugin_host::project_ref::HostedPluginRef;
use yamaar_plugin_sandbox::store::{Store, TAG_OK};

const GAIN: u32 = 4;

fn open(name: &str) -> (Arc<PluginRegistry>, PathBuf, PathBuf) {
    let b = lv2_bundle(&test_dir(&format!("{name}-bundles")), "Fixture");
    let cfg = scan_into(&format!("{name}-cfg"), std::slice::from_ref(&b));
    let reg = PluginRegistry::new(Catalog::load(&cfg, ValidationPolicy::RequirePassed));
    reg.set_backend(Backend::OutOfProcess { worker: worker() });
    (reg, cfg, b)
}

/// One audio track (constant 0.5) with one insert.
fn insert(reg: &PluginRegistry, which: &str) -> (Project, MemorySources) {
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    let fx = reg.new_effect(1, &lv2_uid(which)).unwrap();
    track_mut(&mut p, 1).effects.push(fx);
    let x = vec![0.5; 96_000];
    (p, sources("a", stereo(x.clone(), x)))
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Renders `n` live blocks from frame `at`; the last sample.
fn play(r: &mut yamaar_engine::Renderer<'_>, at: &mut i64, n: usize) -> f32 {
    let (mut a, mut b) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    for _ in 0..n {
        r.render_chunk(*at, 256, &mut a, &mut b);
        *at += 256;
        std::thread::sleep(Duration::from_millis(2));
    }
    a[255]
}

#[test]
fn a_bundle_is_scanned_and_validated_and_what_cannot_run_says_why() {
    let (reg, cfg, b) = open("lv2-scan");
    let (s, _) = Store::load(&cfg);
    let e = s.find(&b.to_string_lossy()).unwrap();
    assert_eq!(e.tag, TAG_OK);
    let v = |name: &str| {
        e.classes
            .iter()
            .find(|c| c.record.name == name)
            .unwrap_or_else(|| panic!("{name}"))
    };
    for good in ["Gain", "Synth", "Worker", "Ducker"] {
        assert_eq!(v(&format!("YamAar LV2 {good}")).validation, "passed");
    }
    assert!(v("YamAar LV2 Synth").record.is_instrument);
    let magic = &v("YamAar LV2 Magic").validation;
    assert!(magic.contains("urn:yamaar:test:unicorn"), "{magic}");
    // and it cannot be inserted
    assert!(reg.new_effect(1, &lv2_uid("magic")).is_err());
    assert_eq!(reg.format_name(&lv2_uid("gain")), "LV2");
}

#[test]
fn an_effect_plays_live_and_its_settings_travel_with_the_project() {
    let (reg, _, _) = open("lv2-live");
    let (mut p, srcs) = insert(&reg, "gain");
    let r0 = HostedPluginRef::read(&p.tracks[1].effects[0].raw).unwrap();
    assert_eq!(r0.format, "LV2");
    assert!(r0.identifier.starts_with("LV2-YamAar LV2 Gain-"));
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let mut at = 0;
    until("the default gain", || {
        (play(&mut r, &mut at, 8) - 0.25).abs() < 1e-3
    });
    reg.set_parameter((1, 1), GAIN, 0.75).unwrap();
    until("the new gain", || {
        (play(&mut r, &mut at, 8) - 0.75).abs() < 1e-3
    });
    assert_eq!(
        reg.parameter_text((1, 1), GAIN, 0.75).as_deref(),
        Some("1.50"),
        "the plug-in's own range"
    );
    let rep = reg.report((1, 1)).unwrap();
    assert!(rep.backend.unwrap().worker_pid != std::process::id());
    assert_eq!((rep.faulted, rep.errors), (false, 0));
    // saved with the project, read by the next program run (another registry)
    assert!(reg.capture_state(&mut p).is_empty());
    let saved = p.clone();
    reg.shutdown();
    let (reg2, _, _) = open("lv2-live2");
    let mut r = reg2.live_renderer(&saved, &srcs, &settings(0.0));
    let mut at = 0;
    until("the saved gain", || {
        (play(&mut r, &mut at, 8) - 0.75).abs() < 1e-3
    });
    // another project whose insert has the same numbers starts with its own settings
    reg2.new_project();
    let (fresh, _) = insert(&reg2, "gain");
    let mut r = reg2.live_renderer(&fresh, &srcs, &settings(0.0));
    let mut at = 0;
    until("the default again", || {
        (play(&mut r, &mut at, 8) - 0.25).abs() < 1e-3
    });
    reg2.shutdown();
}

#[test]
fn renders_have_their_own_worker_are_repeatable_and_equal_the_in_process_result() {
    let (reg, cfg, _) = open("lv2-render");
    let mut p = base_project();
    midi_track(&mut p, 1, &[(60, 0.25, 0.5), (64, 1.0, 0.5)]);
    let fx = reg.new_effect(1, &lv2_uid("synth")).unwrap();
    track_mut(&mut p, 1).effects.push(fx);
    let srcs = MemorySources::new();
    let render = |reg: &Arc<PluginRegistry>| {
        let prov = reg.offline_provider(OfflineState::FromProject);
        let r = render_project_with(&p, &srcs, &settings(0.5), Some(&prov));
        assert!(r.failure.is_none(), "{:?}", r.failure);
        r.audio
    };
    let a = render(&reg);
    assert_eq!(a, render(&reg));
    let first = a.channels[0].iter().position(|x| *x != 0.0).unwrap();
    assert_eq!(first, 6000, "a quarter beat at 120 bpm");
    assert_eq!(a, render(&in_process(&cfg)), "the worker changes nothing");
}

#[test]
fn a_crash_and_a_hang_end_the_worker_only_and_reactivate_brings_the_settings_back() {
    let (reg, _, b) = open("lv2-crash");
    let (p, srcs) = insert(&reg, "gain");
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let mut at = 0;
    reg.set_parameter((1, 1), GAIN, 0.9).unwrap();
    until("sound", || (play(&mut r, &mut at, 8) - 0.9).abs() < 1e-3);
    for what in ["crash", "abort", "hang"] {
        trip(&b, what);
        until(what, || {
            play(&mut r, &mut at, 2);
            !reg.service().crashed.is_empty()
        });
        trip(&b, "");
        assert!(reg.report((1, 1)).unwrap().faulted, "{what}");
        reg.reactivate((1, 1)).unwrap();
        until("sound again", || {
            (play(&mut r, &mut at, 8) - 0.9).abs() < 1e-3
        });
    }
    // a render that meets a crash fails; it does not come out without the plug-in
    trip(&b, "crash");
    let prov = reg.offline_provider(OfflineState::FromProject);
    let f = render_project_with(&p, &srcs, &settings(0.0), Some(&prov));
    trip(&b, "");
    assert!(f.failure.is_some(), "a silent, incomplete render");
    drop(prov);
    // samples that are not numbers become silence and are counted
    let _ = reg.reactivate((1, 1));
    trip(&b, "nan");
    until("the problem", || {
        play(&mut r, &mut at, 2);
        reg.report((1, 1)).unwrap().errors > 0
    });
    assert_eq!(play(&mut r, &mut at, 4), 0.0);
    trip(&b, "");
    reg.shutdown();
}
