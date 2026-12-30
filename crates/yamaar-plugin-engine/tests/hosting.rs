//! CP09d: plug-in effects and instruments in the mixer, parameters and automation, state, offline rendering.
mod common;
use common::*;
use std::sync::Arc;
use yamaar_engine::{render_project_with, LiveNote, PluginProvider, Renderer};
use yamaar_plugin_engine::{Catalog, Level, OfflineState, PluginRegistry, ValidationPolicy};

fn one_gain(reg: &PluginRegistry) -> (yamaar_model::Project, yamaar_engine::MemorySources) {
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(reg, 1, &gain_uid()));
    (p, sources("a", stereo(src.clone(), src)))
}

#[test]
fn the_gate_refuses_unknown_suspect_failed_and_unvalidated_plugins() {
    // unknown class
    let (reg, _cfg) = registry("gate1");
    assert!(reg
        .new_effect(1, &hex(b"NotInTheScanList"))
        .unwrap_err()
        .contains("not in the scan list"));
    // known and validated: accepted
    assert!(reg.new_effect(1, &gain_uid()).is_ok());
    assert!(reg.new_effect(1, &synth_uid()).is_ok());
    // the broken fixture class failed validation in the worker: refused
    let bad = reg.new_effect(1, &bad_process_uid());
    assert!(
        bad.is_err(),
        "a class that fails validation must not be activated"
    );
    // a suspect bundle (an in-process session that died leaves in_progress) is refused until rescanned
    let (reg2, cfg2) = registry("gate2");
    drop(reg2);
    let mut store = yamaar_plugin_sandbox::store::Store::load(&cfg2).0;
    let mut e = store.entries[0].clone();
    e.tag = yamaar_plugin_sandbox::store::TAG_IN_PROGRESS.into();
    e.detail = "died".into();
    store.upsert(e);
    store.save(&cfg2).unwrap();
    let reg3 = PluginRegistry::new(Catalog::load(&cfg2, ValidationPolicy::RequirePassed));
    let err = reg3.new_effect(1, &gain_uid()).unwrap_err();
    assert!(err.contains("suspect"), "{err}");
    // an empty / missing list activates nothing
    let reg4 = PluginRegistry::new(Catalog::load(
        &test_dir("gate-empty"),
        ValidationPolicy::RequirePassed,
    ));
    assert!(reg4.new_effect(1, &gain_uid()).is_err());
}

#[test]
fn a_changed_bundle_is_refused_until_rescanned() {
    let (reg, cfg) = registry("gate-changed");
    let b = reg.with_catalog(|c| c.store().entries[0].path.clone());
    let so = std::path::Path::new(&b)
        .join("Contents")
        .join(ARCH_DIR)
        .join(module_file("Fixture"));
    let mut bytes = std::fs::read(&so).unwrap();
    bytes.push(0);
    std::fs::write(&so, bytes).unwrap();
    let reg2 = PluginRegistry::new(Catalog::load(&cfg, ValidationPolicy::RequirePassed));
    assert!(reg2
        .new_effect(1, &gain_uid())
        .unwrap_err()
        .contains("changed since"));
}

#[test]
fn live_activation_marks_the_scan_list_and_a_clean_release_clears_it() {
    let (reg, cfg) = registry("mark");
    let (p, srcs) = one_gain(&reg);
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // while in use: a crash right now would leave a suspect
    let during = yamaar_plugin_sandbox::store::Store::load(&cfg).0;
    assert!(
        during.entries[0].is_suspect(),
        "the bundle must be marked while a plug-in runs in the process"
    );
    drop(r);
    reg.shutdown();
    let after = yamaar_plugin_sandbox::store::Store::load(&cfg).0;
    assert!(!after.entries[0].is_suspect(), "{:?}", after.entries[0].tag);
}

#[test]
fn gain_effect_processes_and_follows_a_parameter_in_the_live_path() {
    let (reg, _cfg) = registry("gainlive");
    let (p, srcs) = one_gain(&reg);
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let key = (1, 1);
    let params = reg.parameters(key).unwrap();
    assert!(params.iter().any(|d| d.id == P_GAIN && d.title == "Gain"));
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let play = |r: &mut Renderer, pos: i64, l: &mut [f32], rr: &mut [f32]| {
        r.render_chunk(pos, 1024, l, rr)
    };
    // default gain: normalised 0.25 * GAIN_RANGE 2 = 0.5
    play(&mut r, 0, &mut l, &mut rr);
    play(&mut r, 1024, &mut l, &mut rr);
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    for k in 10..1000 {
        assert!(
            (l[k] - src[1024 + k] * 0.5).abs() < 1e-4,
            "frame {k}: {} vs {}",
            l[k],
            src[1024 + k] * 0.5
        );
    }
    // normalised 0.5 -> gain 1.0, posted lock-free, applied at the start of the next block
    reg.set_parameter(key, P_GAIN, 0.5).unwrap();
    play(&mut r, 2048, &mut l, &mut rr);
    play(&mut r, 3072, &mut l, &mut rr);
    for k in 10..1000 {
        assert!((l[k] - src[3072 + k]).abs() < 1e-4);
    }
    assert!(reg.set_parameter(key, 99999, 0.5).is_err());
    assert!(reg.set_parameter(key, P_GAIN, f64::NAN).is_err());
}

#[test]
fn automation_lane_by_stable_parameter_id_changes_the_gain() {
    let (reg, _cfg) = registry("auto");
    let (mut p, srcs) = one_gain(&reg);
    // a lane keyed by the plug-in's parameter id: gain normalised 0.5 (= 1.0x) for the whole clip
    let fx = &mut track_mut(&mut p, 1).effects[0];
    let mut lane = yamaar_core::Obj::new();
    lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
    let mut pt = yamaar_core::Obj::new();
    pt.set("beat", yamaar_core::Value::Num(0.0));
    pt.set("value", yamaar_core::Value::Num(0.5));
    lane.set(
        "points",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(pt)]),
    );
    fx.raw.set(
        "automation",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
    );
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    // after the first piece the automated value (1.0x) is in force; without automation it would be 0.5x
    for k in 2048..2200 {
        assert!(
            (res.audio.channels[0][k] - src[k]).abs() < 1e-3,
            "frame {k}"
        );
    }
    // a lane for a parameter that does not exist is reported and ignored
    let fx = &mut track_mut(&mut p, 1).effects[0];
    let mut bad = yamaar_core::Obj::new();
    bad.set("paramId", yamaar_core::Value::Num(777777.0));
    fx.raw.set(
        "automation",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(bad)]),
    );
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("unknown parameter id")),
        "{:?}",
        res.warnings
    );
}

#[test]
fn a_plugin_that_cannot_be_created_is_reported_and_never_replaced_by_a_builtin() {
    let (reg, _cfg) = registry("missing");
    let (mut p, srcs) = one_gain(&reg);
    // identity of a plug-in that is not in the scan list
    let fx = &mut track_mut(&mut p, 1).effects[0];
    let mut pref = yamaar_plugin_host::project_ref::HostedPluginRef::read(&fx.raw).unwrap();
    pref.identifier = format!("VST3-Gone-{}", hex(b"NotInTheScanList"));
    pref.write(&mut fx.raw);
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("not in the scan list") && w.contains("nothing is substituted")),
        "{:?}",
        res.warnings
    );
    // the dry signal is what comes out: no built-in effect was invented
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    assert_eq!(res.audio.channels[0][..9600], src[..]);
    // with no provider at all the old message is unchanged
    let res = yamaar_engine::render_project(&p, &srcs, &settings(0.0));
    assert!(res
        .warnings
        .iter()
        .any(|w| w.contains("not implemented in this build")));
}

#[test]
fn state_survives_save_close_reload_and_unknown_fields_are_kept() {
    let (reg, cfg) = registry("persist");
    let (mut p, srcs) = one_gain(&reg);
    // keep an unknown field inside the plug-in object, as a future version might write
    {
        let fx = &mut track_mut(&mut p, 1).effects[0];
        let mut o = fx.raw.get("plugin").unwrap().as_obj().unwrap().clone();
        o.set("futureKey", yamaar_core::Value::Num(7.0));
        fx.raw.set("plugin", yamaar_core::Value::Obj(o));
    }
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.5).unwrap();
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr); // the audio thread takes the value
    r.render_chunk(1024, 1024, &mut l, &mut rr);
    let notes = reg.capture_state(&mut p);
    assert!(notes.is_empty(), "{notes:?}");
    let text = yamaar_project::write_project_string(&p);
    assert!(
        text.contains("futureKey"),
        "an unknown field of the plug-in object was dropped"
    );
    drop(r);
    drop(reg);
    // new process-like start: a new registry, the project read back from text
    let reg2 = in_process(&cfg);
    let p2 = yamaar_project::read_project_str(&text).unwrap();
    let mut r2 = reg2.live_renderer(&p2, &srcs, &settings(0.0));
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    r2.render_chunk(0, 1024, &mut l, &mut rr);
    r2.render_chunk(1024, 1024, &mut l, &mut rr);
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    for k in 10..1000 {
        assert!(
            (l[k] - src[1024 + k]).abs() < 1e-4,
            "restored gain must be 1.0x (saved), not the default 0.5x"
        );
    }
}

#[test]
fn damaged_and_foreign_state_warn_start_default_and_stay_in_the_project() {
    let (reg, _cfg) = registry("badstate");
    let (mut p, srcs) = one_gain(&reg);
    for (state, what) in [
        ("***not base64***", "damaged"),
        ("SGVsbG8gSlVDRSBibG9i", "foreign"),
    ] {
        let fx = &mut track_mut(&mut p, 1).effects[0];
        let mut pref = yamaar_plugin_host::project_ref::HostedPluginRef::read(&fx.raw).unwrap();
        pref.state = state.to_string();
        pref.write(&mut fx.raw);
        let off = reg.offline_provider(OfflineState::FromProject);
        let res = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
        assert!(
            res.warnings
                .iter()
                .any(|w| w.contains(what) && w.contains("stays in the project")),
            "{what}: {:?}",
            res.warnings
        );
        // default gain 0.5x: the plug-in still works
        let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        assert!((res.audio.channels[0][3000] - src[3000] * 0.5).abs() < 1e-4);
        let kept = yamaar_plugin_host::project_ref::HostedPluginRef::read(
            &track_mut(&mut p, 1).effects[0].raw,
        )
        .unwrap();
        assert_eq!(kept.state, state, "the saved data must not be discarded");
    }
}

#[test]
fn instrument_plays_midi_notes_with_block_offsets_and_the_builtin_synth_stays_off() {
    let (reg, _cfg) = registry("synth");
    let mut p = base_project();
    // one note: C4, beats 1.0 .. 2.0 = frames 24000 .. 48000
    midi_track(&mut p, 1, &[(60, 1.0, 1.0)]);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(
        &p,
        &yamaar_engine::MemorySources::new(),
        &settings(0.5),
        Some(&off),
    );
    assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    let l = &res.audio.channels[0];
    let loud = peaks(l, 1e-4);
    assert!(!loud.is_empty(), "the instrument produced no sound");
    assert!(
        loud[0] >= 24000 && loud[0] < 24000 + 8,
        "note-on must land on its frame, got {}",
        loud[0]
    );
    assert!(
        *loud.last().unwrap() < 48000 + 2000,
        "sound must stop after the note-off (+release), got {}",
        loud.last().unwrap()
    );
    // a built-in note renderer would have written the same notes: compare with a track that has no plug-in
    let mut q = base_project();
    midi_track(&mut q, 1, &[(60, 1.0, 1.0)]);
    let builtin =
        yamaar_engine::render_project(&q, &yamaar_engine::MemorySources::new(), &settings(0.0));
    assert!(!peaks(&builtin.audio.channels[0], 1e-4).is_empty());
    assert_ne!(
        l[24100..24200],
        builtin.audio.channels[0][24100..24200],
        "the built-in synth must not be playing instead"
    );
}

#[test]
fn a_failed_instrument_is_silent_with_a_warning_not_the_builtin_synth() {
    let (reg, _cfg) = registry("synthfail");
    let mut p = base_project();
    midi_track(&mut p, 1, &[(60, 0.0, 2.0)]);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let fx = &mut track_mut(&mut p, 1).effects[0];
    let mut pref = yamaar_plugin_host::project_ref::HostedPluginRef::read(&fx.raw).unwrap();
    pref.identifier = format!("VST3-Gone-{}", hex(b"NotInTheScanList"));
    pref.write(&mut fx.raw);
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(
        &p,
        &yamaar_engine::MemorySources::new(),
        &settings(0.0),
        Some(&off),
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("not in the scan list")),
        "{:?}",
        res.warnings
    );
    assert!(
        res.audio.channels[0].iter().all(|x| *x == 0.0),
        "no built-in substitute may play"
    );
}

#[test]
fn live_keyboard_notes_reach_the_hosted_instrument() {
    let (reg, _cfg) = registry("livekeys");
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    track_mut(&mut p, 1).armed = true; // the live keyboard plays the armed track's instrument
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    assert!(r.has_live_instrument());
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    r.render_live(0, 512, &[], false, &mut l, &mut rr);
    assert!(l.iter().all(|x| *x == 0.0));
    assert!(r.live_event(LiveNote {
        on: true,
        pitch: 69,
        velocity: 0.9
    }));
    r.render_live(0, 512, &[], false, &mut l, &mut rr);
    assert!(
        l.iter().any(|x| x.abs() > 1e-3),
        "the live note must sound even while the transport is stopped"
    );
    assert!(r.live_event(LiveNote {
        on: false,
        pitch: 69,
        velocity: 0.0
    }));
    for _ in 0..8 {
        r.render_live(0, 512, &[], false, &mut l, &mut rr);
    }
    assert!(
        l.iter().all(|x| x.abs() < 1e-4),
        "note-off must end the sound"
    );
}

/// Frequency from rising zero crossings of `x` (48 kHz).
fn hz(x: &[f32]) -> f64 {
    x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / (x.len() as f64 / 48_000.0)
}

#[test]
fn live_midi_controllers_reach_the_hosted_instrument_and_are_reported_when_unmapped() {
    use yamaar_engine::HostEventKind as K;
    let (reg, _cfg) = registry("livectl");
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    track_mut(&mut p, 1).armed = true; // the live keyboard plays the armed track's instrument
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut run = |r: &mut yamaar_engine::Renderer, blocks: usize| {
        let mut all = Vec::new();
        for _ in 0..blocks {
            r.render_live(0, 512, &[], false, &mut l, &mut rr);
            all.extend_from_slice(&l);
        }
        all
    };
    assert!(r.live_event(LiveNote {
        on: true,
        pitch: 69,
        velocity: 1.0
    }));
    let centre = hz(&run(&mut r, 40)[600..]);
    assert!((centre - 440.0).abs() < 12.0, "{centre}");
    // bend up by the full range (+2 semitones for this plug-in)
    assert!(r.live_midi(0, K::PitchBend { value: 16383 }));
    let up = hz(&run(&mut r, 40)[600..]);
    assert!(
        (up / centre - 2f64.powf(2.0 / 12.0)).abs() < 0.02,
        "{up} vs {centre}"
    );
    // back to centre
    assert!(r.live_midi(0, K::PitchBend { value: 8192 }));
    let back = hz(&run(&mut r, 40)[600..]);
    assert!((back - centre).abs() < 5.0, "{back}");
    // a controller this plug-in does not map (the sustain pedal) is counted, not invented
    assert_eq!(reg.report((1, 1)).unwrap().unmapped_events, 0);
    assert!(r.live_midi(0, K::ControlChange { cc: 64, value: 127 }));
    run(&mut r, 2);
    assert_eq!(reg.report((1, 1)).unwrap().unmapped_events, 1);
}

#[test]
fn a_live_program_change_selects_the_instruments_program() {
    use yamaar_engine::HostEventKind as K;
    let (reg, _cfg) = registry("liveprog");
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    track_mut(&mut p, 1).armed = true;
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    assert_eq!(reg.parameter_value((1, 1), 303), Some(0.0));
    assert!(r.live_midi(0, K::ProgramChange { program: 2 }));
    r.render_live(0, 512, &[], false, &mut l, &mut rr);
    assert_eq!(reg.parameter_value((1, 1), 303), Some(0.5));
    assert_eq!(reg.report((1, 1)).unwrap().unmapped_events, 0);
}

#[test]
fn a_hosted_instruments_output_notes_go_to_its_tracks_midi_output() {
    let _echo_lock = ECHO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _cfg) = registry("plugmidiout");
    let _m = echo("plugmidiout", true);
    let mut p = base_project();
    // C4 for one beat at beat 0; the Synth echoes it an octave up
    midi_track(&mut p, 1, &[(60, 0.0, 1.0)]);
    {
        let t = track_mut(&mut p, 1);
        t.midi_output = "out-A".into();
        t.midi_channel = 3;
        t.effects.push(new_fx(&reg, 1, &synth_uid()));
    }
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let routes = yamaar_engine::midi_out::OutRoutes::new();
    r.attach_midi_out(&p, &routes);
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut got: Vec<[u8; 3]> = Vec::new();
    // the clip's own notes also go out (60 on, channel 3); the plug-in's note (72) arrives with it
    for b in 0..4 {
        r.render_live(b * 512, 512, &[], true, &mut l, &mut rr);
        r.drain_midi_out(|e| {
            assert_eq!(routes.name(e.route).as_deref(), Some("out-A"));
            got.push(e.bytes);
        });
    }
    assert!(
        got.contains(&[0x92, 60, 100]) || got.iter().any(|b| b[0] == 0x92 && b[1] == 60),
        "{got:?}"
    );
    assert!(
        got.iter().any(|b| b[0] == 0x92 && b[1] == 72),
        "the plug-in's note on, on the track's channel: {got:?}"
    );
    // stop: the plug-in's note is released, once
    r.release_midi_out();
    let mut after = Vec::new();
    r.drain_midi_out(|e| after.push(e.bytes));
    assert!(
        after.iter().any(|b| b[0] == 0x82 && b[1] == 72),
        "{after:?}"
    );
    r.release_midi_out();
    let mut again = Vec::new();
    r.drain_midi_out(|e| again.push(e.bytes));
    assert!(again.is_empty(), "nothing is released twice: {again:?}");
    // no output route: nothing is sent
    let mut q = p.clone();
    track_mut(&mut q, 1).midi_output.clear();
    let mut r2 = reg.live_renderer(&q, &yamaar_engine::MemorySources::new(), &settings(0.0));
    r2.attach_midi_out(&q, &routes);
    r2.render_live(0, 512, &[], true, &mut l, &mut rr);
    let mut none = 0;
    r2.drain_midi_out(|_| none += 1);
    assert_eq!(none, 0);
    // control: with the plug-in's echo off, the same project sends no note 72 (the clip's own notes still go out)
    let _ = echo("plugmidiout", false);
    let mut r3 = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    r3.attach_midi_out(&p, &routes);
    let mut seen = Vec::new();
    for b in 0..4 {
        r3.render_live(b * 512, 512, &[], true, &mut l, &mut rr);
        r3.drain_midi_out(|e| seen.push(e.bytes));
    }
    assert!(seen.iter().any(|b| b[0] == 0x92 && b[1] == 60), "{seen:?}");
    assert!(!seen.iter().any(|b| b[1] == 72), "{seen:?}");
}

static ECHO_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn offline_instances_are_independent_repeatable_and_leave_the_live_ones_alone() {
    let (reg, _cfg) = registry("offline");
    let (p, srcs) = one_gain(&reg);
    let live = reg.live_renderer(&p, &srcs, &settings(0.0));
    let before = reg.report((1, 1)).unwrap();
    let off = reg.offline_provider(OfflineState::FromProject);
    let a = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    let b = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert_eq!(
        a.audio.channels, b.audio.channels,
        "two offline renders of the same project must be identical"
    );
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let after = reg.report((1, 1)).unwrap();
    assert_eq!(
        before.blocks, after.blocks,
        "an offline render must not run the live instance"
    );
    assert_eq!(
        reg.keys(),
        vec![(1, 1)],
        "offline instances are not registered"
    );
    drop(live);
}

#[test]
fn removing_an_effect_releases_its_instance_and_parks_the_settings() {
    let (reg, _cfg) = registry("remove");
    let (mut p, srcs) = one_gain(&reg);
    let _r = reg.live_renderer(&p, &srcs, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.5).unwrap();
    assert_eq!(reg.keys().len(), 1);
    // the user deletes the effect: the next build no longer asks for it
    let saved = track_mut(&mut p, 1).effects.remove(0);
    let _r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(
        reg.keys().is_empty(),
        "the instance of a removed effect must be released"
    );
    let msgs = reg.take_messages();
    assert!(
        msgs.iter()
            .any(|m| m.level == Level::Info && m.text.contains("no longer used")),
        "{msgs:?}"
    );
    // adding it back (undo) finds its settings again
    track_mut(&mut p, 1).effects.push(saved);
    let _r3 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(reg.keys().len(), 1);
}

#[test]
fn providers_are_usable_through_the_engine_trait() {
    let (reg, _cfg) = registry("trait");
    let e = new_fx(&reg, 5, &gain_uid());
    let prov: Arc<dyn PluginProvider> = Arc::new(reg.offline_provider(OfflineState::FromProject));
    let req = yamaar_engine::HostedRequest {
        track_id: 1,
        effect: &e,
        sample_rate: FS,
        max_block: 1024,
    };
    let fx = prov.create(&req).unwrap();
    assert!(!fx.is_instrument());
    assert!(fx.has_param(P_GAIN));
    assert_eq!(fx.param_id_at(0), Some(P_GAIN));
    assert_eq!(fx.latency_frames(), 0);
}

#[test]
fn hosted_automation_is_evaluated_every_few_dozen_frames_not_every_256() {
    // DC through the Gain fixture with a ramp lane: the output is a staircase, one step per parameter point
    let (reg, _cfg) = registry("autostep");
    let (mut p, _) = one_gain(&reg);
    let rate = settings(0.0).sample_rate as f64;
    let beats = 9000.0 / rate * p.settings.bpm / 60.0;
    let fx = &mut track_mut(&mut p, 1).effects[0];
    let mk = |beat: f64, v: f64| {
        let mut pt = yamaar_core::Obj::new();
        pt.set("beat", yamaar_core::Value::Num(beat));
        pt.set("value", yamaar_core::Value::Num(v));
        yamaar_core::Value::Obj(pt)
    };
    let mut lane = yamaar_core::Obj::new();
    lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
    lane.set(
        "points",
        yamaar_core::Value::Arr(vec![mk(0.0, 0.0), mk(beats, 1.0)]),
    );
    fx.raw.set(
        "automation",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
    );
    let dc = stereo(vec![0.5; 9600], vec![0.5; 9600]);
    let srcs = sources("a", dc);
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(&p, &srcs, &settings(0.0), Some(&off));
    assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    let out = &res.audio.channels[0][..9000];
    // lengths of the runs of one value (the staircase treads)
    let mut runs = Vec::new();
    let mut len = 1usize;
    for w in out.windows(2) {
        if (w[1] - w[0]).abs() < 1e-7 {
            len += 1;
        } else {
            runs.push(len);
            len = 1;
        }
    }
    runs.sort_unstable();
    let median = runs[runs.len() / 2];
    assert!(
        runs.len() > 100,
        "a ramp over 9000 frames has many steps, got {}",
        runs.len()
    );
    assert!(
        median <= 80,
        "steps are at most ~69 frames wide now (was 256), median {median}"
    );
    assert!(
        median >= 16,
        "and are still steps, not per-sample (NOT sample accurate), median {median}"
    );
    // the ramp itself rises monotonically from silence to full level
    assert!(
        out[0].abs() < 0.02 && out[8990] > 0.45,
        "{} .. {}",
        out[0],
        out[8990]
    );
}

#[test]
fn sync_parameter_tells_the_controller_what_set_parameter_posted() {
    let (reg, _cfg) = registry("syncparam");
    let (p, srcs) = one_gain(&reg);
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let key = (1, 1);
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    assert_eq!(reg.parameter_value(key, P_GAIN), Some(0.25));
    reg.set_parameter(key, P_GAIN, 0.6).unwrap();
    r.render_chunk(0, 1024, &mut l, &mut rr);
    // the processor has it, the controller (and so the plug-in's editor) does not yet
    assert_eq!(reg.parameter_value(key, P_GAIN), Some(0.25));
    reg.sync_parameter(key, P_GAIN, 0.6).unwrap();
    assert_eq!(reg.parameter_value(key, P_GAIN), Some(0.6));
    assert!(reg.sync_parameter(key, 99999, 0.5).is_err());
    assert!(reg.sync_parameter((9, 9), P_GAIN, 0.5).is_err());
}

/// A lane of `(frame, value, curve)` points on the Gain parameter of the only effect (frames at 120 bpm: 24000 per beat).
fn set_gain_lane(p: &mut yamaar_model::Project, pts: &[(i64, f64, &str)]) {
    let rate = settings(0.0).sample_rate as f64;
    let fx = &mut track_mut(p, 1).effects[0];
    let arr = pts
        .iter()
        .map(|(f, v, c)| {
            let mut pt = yamaar_core::Obj::new();
            pt.set(
                "beat",
                yamaar_core::Value::Num(*f as f64 / rate * 120.0 / 60.0),
            );
            pt.set("value", yamaar_core::Value::Num(*v));
            pt.set("curve", yamaar_core::Value::Str((*c).into()));
            yamaar_core::Value::Obj(pt)
        })
        .collect();
    let mut lane = yamaar_core::Obj::new();
    lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
    lane.set("points", yamaar_core::Value::Arr(arr));
    fx.raw.set(
        "automation",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
    );
}

fn dc_render(reg: &Arc<PluginRegistry>, p: &yamaar_model::Project) -> Vec<f32> {
    let srcs = sources("a", stereo(vec![0.5; 9600], vec![0.5; 9600]));
    let off = reg.offline_provider(OfflineState::FromProject);
    let res = render_project_with(p, &srcs, &settings(0.0), Some(&off));
    assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    res.audio.channels[0][..9000].to_vec()
}

#[test]
fn a_hold_jump_of_a_hosted_lane_lands_on_its_exact_frame() {
    let (reg, _cfg) = registry("autohold");
    let (mut p, _) = one_gain(&reg);
    // gain 0.25 (x0.5) then 0.5 (x1.0) from frame 3001: not on any grid, in the third 1024-frame chunk
    set_gain_lane(&mut p, &[(0, 0.25, "hold"), (3001, 0.5, "linear")]);
    let out = dc_render(&reg, &p);
    for (k, v) in out.iter().enumerate().take(3001).skip(100) {
        assert!((v - 0.25).abs() < 1e-5, "frame {k}: {v} before the jump");
    }
    for (k, v) in out.iter().enumerate().take(5000).skip(3001) {
        assert!((v - 0.5).abs() < 1e-5, "frame {k}: {v} after the jump");
    }
}

#[test]
fn a_corner_of_a_hosted_ramp_is_at_its_exact_frame() {
    let (reg, _cfg) = registry("autocorner");
    let (mut p, _) = one_gain(&reg);
    // up from gain 0 to 1.0x over 4999 frames, then flat: the flat part must begin at frame 4999, not at a grid point
    set_gain_lane(&mut p, &[(0, 0.0, "linear"), (4999, 0.5, "linear")]);
    let out = dc_render(&reg, &p);
    assert!(out[4998] < 0.5 - 1e-4, "{}", out[4998]);
    for (k, v) in out.iter().enumerate().take(8000).skip(4999) {
        assert!((v - 0.5).abs() < 1e-5, "frame {k}: {v}");
    }
    // the ramp before it rises monotonically
    for w in out[..4999].windows(2) {
        assert!(w[1] >= w[0] - 1e-6);
    }
}

#[test]
fn many_breakpoints_in_one_block_all_keep_their_frames_within_the_point_limit() {
    let (reg, _cfg) = registry("autodense");
    let (mut p, _) = one_gain(&reg);
    // 20 jumps inside one 1024-frame chunk, alternating 0.25 / 0.5, at frames that fit no grid
    let mut pts: Vec<(i64, f64, &str)> = vec![(0, 0.25, "hold")];
    for i in 0..20 {
        let f = 2100 + i * 37 + 3;
        pts.push((f, if i % 2 == 0 { 0.5 } else { 0.25 }, "hold"));
    }
    set_gain_lane(&mut p, &pts);
    let out = dc_render(&reg, &p);
    for i in 0..20usize {
        let f = 2100 + i * 37 + 3;
        let want_after = if i % 2 == 0 { 0.5 } else { 0.25 };
        assert!(
            (out[f] - want_after).abs() < 1e-5,
            "jump {i}: frame {f} = {}",
            out[f]
        );
        let before = if i % 2 == 0 { 0.25 } else { 0.5 };
        assert!(
            (out[f - 1] - before).abs() < 1e-5,
            "jump {i}: frame {} = {}",
            f - 1,
            out[f - 1]
        );
    }
}

#[test]
fn a_gain_lane_next_to_a_latency_plugin_changes_on_the_timeline_frame_in_either_order() {
    // Gain with a hold-jump lane at frame 3001 and a Latency plug-in (64 frames; the mixer starts the clip 64 frames early),
    // in both orders. Ahead of the Latency plug-in the Gain sees audio that is 64 frames further along the timeline, behind
    // it the audio is already back in time: in both cases the jump must be at frame 3001 of the aligned output.
    for gain_first in [true, false] {
        let (reg, _cfg) = registry(if gain_first { "autolat1" } else { "autolat2" });
        let (mut p, _) = one_gain(&reg);
        {
            let fx = &mut track_mut(&mut p, 1).effects;
            if gain_first {
                fx.push(new_fx(&reg, 7, &latency_uid()));
            } else {
                let gain = fx.remove(0);
                fx.push(new_fx(&reg, 7, &latency_uid()));
                fx.push(gain);
            }
        }
        let rate = settings(0.0).sample_rate as f64;
        let mk = |f: i64, v: f64, c: &str| {
            let mut pt = yamaar_core::Obj::new();
            pt.set(
                "beat",
                yamaar_core::Value::Num(f as f64 / rate * 120.0 / 60.0),
            );
            pt.set("value", yamaar_core::Value::Num(v));
            pt.set("curve", yamaar_core::Value::Str(c.into()));
            yamaar_core::Value::Obj(pt)
        };
        let mut lane = yamaar_core::Obj::new();
        lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
        lane.set(
            "points",
            yamaar_core::Value::Arr(vec![mk(0, 0.25, "hold"), mk(3001, 0.5, "linear")]),
        );
        let gain_at = if gain_first { 0 } else { 1 };
        track_mut(&mut p, 1).effects[gain_at].raw.set(
            "automation",
            yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
        );
        let out = dc_render(&reg, &p);
        for (k, v) in out.iter().enumerate().take(3001).skip(300) {
            assert!(
                (v - 0.25).abs() < 1e-5,
                "gain_first={gain_first} frame {k}: {v}"
            );
        }
        for (k, v) in out.iter().enumerate().take(5000).skip(3001) {
            assert!(
                (v - 0.5).abs() < 1e-5,
                "gain_first={gain_first} frame {k}: {v}"
            );
        }
    }
}

#[test]
fn the_live_keyboard_goes_to_the_armed_tracks_hosted_instrument_only() {
    let (reg, _cfg) = registry("livetarget");
    let build = |armed1: bool, armed2: bool, hosted_on_2: bool| {
        let mut p = base_project();
        midi_track(&mut p, 1, &[]);
        midi_track(&mut p, 2, &[]);
        track_mut(&mut p, 1)
            .effects
            .push(new_fx(&reg, 1, &synth_uid()));
        if hosted_on_2 {
            track_mut(&mut p, 2)
                .effects
                .push(new_fx(&reg, 2, &synth_uid()));
        }
        track_mut(&mut p, 1).armed = armed1;
        track_mut(&mut p, 2).armed = armed2;
        reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0))
    };
    // nothing armed: the built-in voices play the keyboard (no hosted target), even though a hosted instrument exists
    assert!(!build(false, false, false).has_live_instrument());
    // the armed track has the hosted instrument
    assert!(build(true, false, false).has_live_instrument());
    // the armed track has none (its instrument is the built-in one): the other track's hosted instrument stays silent
    assert!(!build(false, true, false).has_live_instrument());
    // an armed track listening to no input is not the keyboard's track
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    track_mut(&mut p, 1).armed = true;
    track_mut(&mut p, 1).midi_input = "none".into();
    let r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    assert!(!r.has_live_instrument());
    // two tracks with instruments, both armed: the first one is the target
    let r = build(true, true, true);
    assert!(r.has_live_instrument());
}

#[test]
fn a_hosted_instruments_cc_bend_pressure_and_program_go_to_its_midi_output_and_are_undone_on_release(
) {
    use yamaar_engine::HostEventKind as K;
    let _echo_lock = ECHO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _cfg) = registry("plugctlout");
    let _m = echo("plugctlout", true);
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    {
        let t = track_mut(&mut p, 1);
        t.armed = true;
        t.midi_output = "out-A".into();
        t.midi_channel = 5; // 1-based: wire channel 4
        t.effects.push(new_fx(&reg, 1, &synth_uid()));
    }
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let routes = yamaar_engine::midi_out::OutRoutes::new();
    r.attach_midi_out(&p, &routes);
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut got: Vec<[u8; 3]> = Vec::new();
    let block =
        |r: &mut yamaar_engine::Renderer, got: &mut Vec<[u8; 3]>, l: &mut [f32], rr: &mut [f32]| {
            r.render_live(0, 512, &[], false, l, rr);
            r.drain_midi_out(|e| {
                assert_eq!(routes.name(e.route).as_deref(), Some("out-A"));
                got.push(e.bytes);
            });
        };
    assert!(r.live_midi(0, K::ControlChange { cc: 1, value: 64 }));
    assert!(r.live_midi(0, K::PitchBend { value: 12000 }));
    assert!(r.live_midi(0, K::ChannelPressure { value: 90 }));
    assert!(r.live_midi(0, K::ProgramChange { program: 2 }));
    block(&mut r, &mut got, &mut l, &mut rr);
    block(&mut r, &mut got, &mut l, &mut rr);
    // wire channel 4 = 0x?3; bend 12000 = 0x2EE0 -> lsb 0x60, msb 0x5D
    assert!(got.contains(&[0xB4, 1, 64]), "{got:?}");
    assert!(
        got.contains(&[0xE4, (12000u16 & 0x7f) as u8, (12000u16 >> 7) as u8]),
        "{got:?}"
    );
    assert!(got.contains(&[0xD4, 90, 0]), "{got:?}");
    assert!(got.contains(&[0xC4, 2, 0]), "{got:?}");
    // each once: nothing is repeated or invented
    assert_eq!(got.len(), 4, "{got:?}");
    // release (transport stop): the pitch wheel is put back to the centre, once
    r.release_midi_out();
    let mut after = Vec::new();
    r.drain_midi_out(|e| after.push(e.bytes));
    assert_eq!(after, vec![[0xE4, 0, 64]], "{after:?}");
    r.release_midi_out();
    let mut again = Vec::new();
    r.drain_midi_out(|e| again.push(e.bytes));
    assert!(again.is_empty(), "{again:?}");
    // control: with the echo off the same input produces no controller output
    let _ = echo("plugctlout", false);
    let before = got.len();
    assert!(r.live_midi(0, K::PitchBend { value: 100 }));
    block(&mut r, &mut got, &mut l, &mut rr);
    block(&mut r, &mut got, &mut l, &mut rr);
    assert_eq!(got.len(), before, "{got:?}");
}

fn clip_program(id: i64, beat: f64, program: i64, channel: i64) -> yamaar_model::ProgramEvent {
    yamaar_model::ProgramEvent {
        id,
        beat,
        program,
        channel,
        raw: Default::default(),
    }
}

/// Program changes stored in a MIDI clip reach a hosted instrument in the block that holds their frame, and a seek, a loop or
/// a restart puts back the program the clip had last set (chase). 120 bpm at 48 kHz: one beat = 24000 frames.
#[test]
fn a_clips_program_changes_reach_the_hosted_instrument_at_their_frame_and_are_chased_on_a_seek() {
    let (reg, _cfg) = registry("clipprog");
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    p.clips[0].programs = vec![
        clip_program(1, 2.0, 1, 0),  // frame 48000 -> param 1/4
        clip_program(2, 4.0, 3, 0),  // frame 96000 -> param 3/4
        clip_program(3, 9.0, 2, 0),  // beyond the clip (8 beats): never sent
        clip_program(4, -1.0, 2, 0), // before the clip: never sent
    ]
    .into();
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let value = || reg.parameter_value((1, 1), 303).unwrap();
    assert_eq!(value(), 0.0);
    // play block by block from 0: the value changes exactly in the block that holds the frame
    let mut changes = Vec::new();
    let mut last = value();
    let mut pos = 0i64;
    while pos < 110_000 {
        r.render_live(pos, 512, &[], true, &mut l, &mut rr);
        if value() != last {
            changes.push((pos, value()));
            last = value();
        }
        pos += 512;
    }
    assert_eq!(
        changes,
        vec![(47616, 0.25), (95744, 0.75)],
        "frame 48000 is in block 47616..48128, frame 96000 in 95744..96256"
    );
    assert_eq!(reg.report((1, 1)).unwrap().unmapped_events, 0);
    // a seek back into the middle: the program of the last event before it (1) is put back
    r.render_live(60_000, 512, &[], true, &mut l, &mut rr);
    assert_eq!(value(), 0.25, "chase to the program in force at 60000");
    // a loop back to the start: no event is before it, so the plug-in keeps what it has (nothing is invented)
    r.render_live(0, 512, &[], true, &mut l, &mut rr);
    assert_eq!(value(), 0.25);
    // a restart after the second event: chased to program 3
    r.render_live(100_000, 512, &[], true, &mut l, &mut rr);
    assert_eq!(value(), 0.75);
    // a stopped transport sends nothing, even over an event
    r.render_live(0, 512, &[], true, &mut l, &mut rr); // (value stays 0.75 -> no event at 0)
    let before = value();
    r.render_live(47_700, 512, &[], false, &mut l, &mut rr);
    assert_eq!(value(), before, "no program change while stopped");
}

/// The same events go to a track's MIDI output on the track's channel (or the channel the event names), and a seek chases them.
#[test]
fn a_clips_program_changes_go_to_the_tracks_midi_output_and_are_chased_on_a_seek() {
    let (reg, _cfg) = registry("clipprogout");
    let mut p = base_project();
    midi_track(&mut p, 1, &[]);
    {
        let t = track_mut(&mut p, 1);
        t.midi_output = "out-A".into();
        t.midi_channel = 3; // wire channel 2
    }
    p.clips[0].programs = vec![
        clip_program(1, 1.0, 10, 0), // track channel
        clip_program(2, 2.0, 20, 6), // channel 6 -> wire 5
        clip_program(3, 3.0, 11, 0),
    ]
    .into();
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let routes = yamaar_engine::midi_out::OutRoutes::new();
    r.attach_midi_out(&p, &routes);
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut run = |r: &mut yamaar_engine::Renderer, from: i64, to: i64| {
        let mut got: Vec<(i64, [u8; 3])> = Vec::new();
        let mut pos = from;
        while pos < to {
            r.render_live(pos, 512, &[], true, &mut l, &mut rr);
            r.drain_midi_out(|e| {
                assert_eq!(routes.name(e.route).as_deref(), Some("out-A"));
                got.push((pos, e.bytes));
            });
            pos += 512;
        }
        got
    };
    let all: Vec<[u8; 3]> = run(&mut r, 0, 90_000)
        .into_iter()
        .map(|x| x.1)
        .filter(|b| b[0] & 0xF0 == 0xC0)
        .collect();
    assert_eq!(all, vec![[0xC2, 10, 0], [0xC5, 20, 0], [0xC2, 11, 0]]);
    // a seek to between the first and second event: the program set before it is chased on its channel
    let chased: Vec<[u8; 3]> = run(&mut r, 30_000, 30_512)
        .into_iter()
        .map(|x| x.1)
        .filter(|b| b[0] & 0xF0 == 0xC0)
        .collect();
    assert_eq!(chased, vec![[0xC2, 10, 0]], "{chased:?}");
    // a seek past all of them chases the last program of each channel
    let mut chased: Vec<[u8; 3]> = run(&mut r, 80_000, 80_512)
        .into_iter()
        .map(|x| x.1)
        .filter(|b| b[0] & 0xF0 == 0xC0)
        .collect();
    chased.sort();
    assert_eq!(chased, vec![[0xC2, 11, 0], [0xC5, 20, 0]], "{chased:?}");
}

#[test]
fn a_parameter_changed_while_nothing_plays_is_in_the_saved_project() {
    for out_of_process in [false, true] {
        let name = format!("stopped-param-{out_of_process}");
        let (reg, _cfg) = registry(&name);
        if out_of_process {
            reg.set_backend(yamaar_plugin_engine::Backend::OutOfProcess { worker: worker() });
        }
        let (mut p, srcs) = one_gain(&reg);
        let r = reg.live_renderer(&p, &srcs, &settings(0.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(reg.capture_state(&mut p).is_empty());
        let before = p.clone();
        // no block is rendered between the change and the save: the transport is stopped
        reg.set_parameter((1, 1), P_GAIN, 0.9).unwrap();
        assert!(reg.capture_state(&mut p).is_empty());
        assert_ne!(
            p.tracks[1].effects[0].raw, before.tracks[1].effects[0].raw,
            "out of process: {out_of_process}"
        );
        drop(r);
        reg.shutdown();
        // and a fresh instance made from the saved project has it
        let r = reg.live_renderer(&p, &srcs, &settings(0.0));
        let v = reg.parameter_value((1, 1), P_GAIN).unwrap();
        assert!(
            (v - 0.9).abs() < 1e-6,
            "out of process: {out_of_process}: {v}"
        );
        drop(r);
        reg.shutdown();
    }
}

#[test]
fn without_a_worker_a_live_plugin_is_refused_and_the_insert_says_why() {
    let (reg, _cfg) = registry("no-worker");
    let uid = gain_uid();
    reg.set_backend(yamaar_plugin_engine::Backend::Unavailable {
        reason: yamaar_plugin_engine::MISSING_WORKER.to_string(),
    });
    let (p, srcs) = one_gain(&reg);
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    // nothing is loaded, and it is not loaded inside the application either
    assert!(reg.keys().is_empty(), "no instance may exist");
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("yamaar-plugin-worker")),
        "{:?}",
        r.warnings
    );
    // the mixer strip and the Device tab read this
    let why = reg.problem((1, 1), &uid);
    assert!(why.contains("yamaar-plugin-worker"), "{why}");
    assert!(why.contains("cargo build --release"), "{why}");
    drop(r);
    // with a backend it loads again: the refusal is about the worker, not about the plug-in
    reg.set_backend(yamaar_plugin_engine::Backend::InProcess);
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(reg.keys().len(), 1);
    assert_eq!(reg.problem((1, 1), &uid), "");
    drop(r);
    reg.shutdown();
}

#[test]
fn saving_while_blocks_flow_costs_the_plugin_no_frame() {
    let (reg, _cfg) = registry("flush-count");
    let (mut p, srcs) = one_gain(&reg);
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);

    // nothing is playing: the save hands the value over itself, which costs the plug-in one frame
    reg.set_parameter((1, 1), P_GAIN, 0.8).unwrap();
    assert!(reg.capture_state(&mut p).is_empty());
    let flushes = reg.report((1, 1)).unwrap().parameter_flushes;
    assert_eq!(
        flushes, 1,
        "a value waiting with nothing playing is handed over by the save"
    );

    // blocks are flowing: the audio thread takes the value first and the save adds no frame at all. The value is posted
    // right after a block, so it is certainly still waiting when the save starts - what used to make the save hand it over.
    let before = p.clone();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (s2, d2) = (std::sync::Arc::clone(&stop), std::sync::Arc::clone(&done));
    let saved = std::thread::scope(|sc| {
        sc.spawn(move || {
            let (mut l, mut rr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
            let mut at = 1024;
            while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                r.render_chunk(at, 256, &mut l, &mut rr);
                at += 256;
                d2.fetch_add(1, std::sync::atomic::Ordering::Release);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        let seen = done.load(std::sync::atomic::Ordering::Acquire);
        while done.load(std::sync::atomic::Ordering::Acquire) == seen {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        reg.set_parameter((1, 1), P_GAIN, 0.3).unwrap();
        let notes = reg.capture_state(&mut p);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        notes
    });
    assert!(saved.is_empty(), "{saved:?}");
    assert_eq!(
        reg.report((1, 1)).unwrap().parameter_flushes,
        flushes,
        "while blocks flow the audio thread takes the value; the save must insert nothing"
    );
    // and the value is in the saved project either way
    assert_ne!(
        p.tracks[1].effects[0].raw, before.tracks[1].effects[0].raw,
        "the value must be in the saved project"
    );
    reg.shutdown();
}
