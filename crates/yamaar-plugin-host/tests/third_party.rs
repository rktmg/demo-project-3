//! CP09b step 8: the third-party compatibility check. It is OFF by default: it loads and RUNS a plug-in that this project did
//! not write, so it only happens when the person asks for it by naming the bundle:
//!
//! ```text
//! YAMAAR_THIRD_PARTY_VST3=/path/to/Some.vst3 cargo test --offline -p yamaar-plugin-host --test third_party -- --ignored --nocapture
//! ```
//!
//! Nothing here installs or downloads anything. The test is `#[ignore]`d, so a normal run reports it as ignored, never as
//! passed: no third-party plug-in has been verified by this project (see `docs/PLUGIN_THIRD_PARTY_COMPAT.md`).
mod common;
use common::settings;
use std::path::PathBuf;
use std::sync::Arc;
use yamaar_plugin_host::midi::MidiEvent;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::process::{Block, Transport};

/// The two checks load the same module and take turns: a plug-in may keep state for its whole module and need not stand being
/// loaded and used by two unrelated threads of one process at once (DPF plug-ins crashed about once in a hundred runs). The
/// application does not do that either: a worker process holds one instance.
fn turn() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
#[ignore = "runs a third-party plug-in: set YAMAAR_THIRD_PARTY_VST3=<bundle> and pass --ignored"]
fn third_party_bundle_loads_processes_and_keeps_its_state() {
    let _turn = turn();
    let Some(path) = std::env::var_os("YAMAAR_THIRD_PARTY_VST3").map(PathBuf::from) else {
        panic!("YAMAAR_THIRD_PARTY_VST3 is not set: nothing to check (this is NOT a pass)");
    };
    let module =
        Arc::new(Module::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
    let classes: Vec<_> = module
        .classes()
        .into_iter()
        .filter(|c| c.category == "Audio Module Class")
        .collect();
    assert!(
        !classes.is_empty(),
        "no audio module class in {}",
        path.display()
    );
    for c in classes {
        let instrument = c.sub_categories.contains("Instrument");
        println!(
            "== {} ({}) by '{}', sub-categories '{}'",
            c.name,
            if instrument { "instrument" } else { "effect" },
            c.vendor,
            c.sub_categories
        );
        let mut i = Instance::create(&module, &c.cid).unwrap_or_else(|e| panic!("create: {e}"));
        let p = i
            .prepare(&settings())
            .unwrap_or_else(|e| panic!("prepare: {e}"))
            .clone();
        println!(
            "   buses in/out {}/{}, main channels {}/{}, event inputs {}, latency {} frames, {} parameters",
            p.inputs.len(), p.outputs.len(), p.main_in_channels(), p.main_out_channels(), p.event_inputs, p.latency, i.parameters().len()
        );
        let tone: Vec<f32> = (0..512).map(|k| (k as f32 * 0.05).sin() * 0.5).collect();
        let notes = [MidiEvent::note_on(0, 0, 60, 100)];
        let mut heard = 0.0f32;
        for b in 0..40 {
            let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
            let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
            let events: &[MidiEvent] = if instrument && b == 0 { &notes } else { &[] };
            let tone_in = [tone.as_slice(), tone.as_slice()];
            i.process_with_events(
                &mut Block {
                    input: if instrument { &[] } else { &tone_in },
                    output: &mut outs,
                    transport: Transport::default(),
                },
                events,
            )
            .unwrap_or_else(|e| panic!("process block {b}: {e:?}"));
            assert!(
                l.iter().chain(&r).all(|v| v.is_finite()),
                "block {b} not finite"
            );
            heard = heard.max(l.iter().fold(0.0, |a, v| a.max(v.abs())));
        }
        assert!(!i.take_problem(), "the host had to silence a block");
        println!("   peak output over 40 blocks: {heard}");
        let saved = i.save_state().unwrap_or_else(|e| panic!("save_state: {e}"));
        println!(
            "   state: component {} bytes, controller {:?}",
            saved.component.len(),
            saved.controller.as_ref().map(|c| c.len())
        );
        let mut j = Instance::create(&module, &c.cid).unwrap();
        j.prepare(&settings()).unwrap();
        j.load_state(&saved)
            .unwrap_or_else(|e| panic!("load_state: {e}"));
        drop(j);
        drop(i);
    }
}

/// A parameter changed while **no audio is processed at all** must be in the saved state, and must come back when that state
/// is loaded into a fresh instance. Values reach a processor only inside `process`, so `save_state` hands the waiting ones
/// over in a `process` call of one frame; this checks that real plug-ins take them from it. Opt-in like the test above.
#[test]
#[ignore = "runs a third-party plug-in: set YAMAAR_THIRD_PARTY_VST3=<bundle> and pass --ignored"]
fn third_party_keeps_a_parameter_changed_while_nothing_plays() {
    let _turn = turn();
    let Some(path) = std::env::var_os("YAMAAR_THIRD_PARTY_VST3").map(PathBuf::from) else {
        panic!("YAMAAR_THIRD_PARTY_VST3 is not set: nothing to check (this is NOT a pass)");
    };
    let module =
        Arc::new(Module::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
    let classes: Vec<_> = module
        .classes()
        .into_iter()
        .filter(|c| c.category == "Audio Module Class")
        .collect();
    assert!(!classes.is_empty(), "no audio module class");
    let mut checked = 0;
    for c in classes {
        let mut i = Instance::create(&module, &c.cid).unwrap_or_else(|e| panic!("create: {e}"));
        i.prepare(&settings())
            .unwrap_or_else(|e| panic!("prepare: {e}"));
        // a parameter that can hold a value of our choosing, and that the plug-in lets the host set at all
        let wanted: Vec<(u32, f64)> = i
            .parameters()
            .iter()
            .filter(|p| !p.is_bypass() && !p.read_only() && !p.is_program_change())
            .filter_map(|p| {
                let away = if p.default_normalized > 0.5 {
                    0.25
                } else {
                    0.75
                };
                let away = match p.step_count {
                    0 => away,
                    n => (away * n as f64).round() / n as f64,
                };
                (away != p.default_normalized).then_some((p.id, away))
            })
            .collect();
        let mut refused = Vec::new();
        let mut set = None;
        for (id, target) in wanted {
            match i.set_normalized(id, target) {
                Ok(()) => {
                    set = Some((id, target));
                    break;
                }
                // the plug-in itself will not take this parameter from the host; that is not what this test is about
                Err(e) => refused.push(format!("{id} ({e})")),
            }
        }
        let Some((id, target)) = set else {
            println!(
                "== {}: NOT CHECKED - no parameter this host can change{}",
                c.name,
                if refused.is_empty() {
                    String::new()
                } else {
                    format!("; the plug-in refused {}", refused.join(", "))
                }
            );
            continue;
        };
        checked += 1;
        // NOTHING is processed between the change and the save: this is the case the fix is about
        let saved = i
            .save_state()
            .unwrap_or_else(|e| panic!("{}: save_state: {e}", c.name));
        let mut j = Instance::create(&module, &c.cid).unwrap();
        j.prepare(&settings()).unwrap();
        j.load_state(&saved)
            .unwrap_or_else(|e| panic!("{}: load_state: {e}", c.name));
        let got = j
            .get_normalized(id)
            .unwrap_or_else(|| panic!("{}: parameter {id} is gone", c.name));
        println!(
            "== {}: parameter {id} set to {target} while nothing played, read back {got}",
            c.name
        );
        assert!(
            (got - target).abs() < 1e-3,
            "{}: parameter {id} was {target} before saving and {got} after loading: a change made while nothing plays is lost",
            c.name
        );
        drop(j);
        drop(i);
    }
    // a bundle whose parameters the host cannot change has no value to lose here; the lines above say so in full
    if checked == 0 {
        println!("NOT CHECKED: no class of this bundle has a parameter this host can change");
    }
}
