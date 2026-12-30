//! OPT-IN: installed third-party plug-ins (VST3 or LV2) through the engine's own path - scan and validation, a live instance in a
//! worker, audio, MIDI, a parameter, saving and restoring, a render, a killed worker and Reactivate. Not part of a normal
//! run (`#[ignore]`): what it finds depends on the machine. Prints one line per plug-in; nothing is opened on a screen and
//! nobody listens, so it says nothing about editors or sound quality.
//!
//! ```sh
//! YAMAAR_THIRD_PARTY_DIR=/usr/lib/vst3 cargo test -p yamaar-plugin-engine --test third_party -- --ignored --nocapture
//! ```
mod common;
use common::*;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use yamaar_engine::render_project_with;
use yamaar_plugin_engine::{Backend, Catalog, OfflineState, PluginRegistry, ValidationPolicy};
use yamaar_plugin_sandbox::scan::{find_bundles, scan_bundles};
use yamaar_plugin_sandbox::store::{Store, TAG_CRASHED};

type Step = Result<String, String>;

fn energy(b: &[f32]) -> f64 {
    b.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt()
}

/// Every step for one class. The first `Err` ends it.
fn story(
    reg: &std::sync::Arc<PluginRegistry>,
    uid: &str,
    instrument: bool,
) -> Vec<(&'static str, Step)> {
    let mut out: Vec<(&'static str, Step)> = Vec::new();
    let mut p = base_project();
    if instrument {
        midi_track(&mut p, 1, &[(60, 0.0, 1.0), (67, 0.5, 1.0)]);
    } else {
        audio_track(&mut p, 1, "a", 4.0);
    }
    let fx = match reg.new_effect(1, uid) {
        Ok(f) => f,
        Err(e) => return vec![("load", Err(e))],
    };
    track_mut(&mut p, 1).effects.push(fx);
    let t: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
    let srcs = sources("a", stereo(t.clone(), t));
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let Some(rep) = reg.report((1, 1)) else {
        return vec![("load", Err(r.warnings.join("; ")))];
    };
    out.push(("load", Ok(format!("latency {}", rep.latency))));
    let (mut l, mut rr) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut at = 0i64;
    let mut play = |blocks: i64| {
        let mut sum = 0.0;
        for _ in 0..blocks {
            r.render_chunk(at, 512, &mut l, &mut rr);
            sum += energy(&l) + energy(&rr);
            at += 512;
            std::thread::sleep(Duration::from_millis(3));
        }
        sum
    };
    let heard = play(60);
    let rep = reg.report((1, 1)).unwrap();
    out.push((
        "audio",
        if rep.faulted || !heard.is_finite() {
            Err(format!("stopped, {} bad blocks", rep.errors))
        } else {
            Ok(format!("energy {heard:.2}"))
        },
    ));
    // the first ordinary parameter the user could turn
    let par = reg
        .parameters((1, 1))
        .unwrap_or_default()
        .into_iter()
        .find(|d| !d.read_only() && !d.is_bypass() && !d.is_program_change() && d.step_count == 0);
    let mut want = None;
    if let Some(d) = &par {
        let v = if d.default_normalized > 0.5 {
            0.25
        } else {
            0.75
        };
        reg.set_parameter((1, 1), d.id, v).unwrap();
        want = Some((d.id, v));
        play(4);
    }
    let notes = reg.capture_state(&mut p);
    out.push((
        "save",
        if notes.is_empty() {
            Ok(String::new())
        } else {
            Err(notes.join("; "))
        },
    ));
    // the live value, then the same from a new instance made from the saved project
    let read = |reg: &PluginRegistry| want.and_then(|(id, _)| reg.parameter_value((1, 1), id));
    if let Some((id, v)) = want {
        let _ = reg.sync_parameter((1, 1), id, v);
    }
    let set = read(reg);
    reg.new_project();
    let mut r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    let back = read(reg);
    out.push((
        "parameter+restore",
        match (want, set, back) {
            (None, ..) => Ok("no continuous parameter".into()),
            (Some((_, v)), Some(a), Some(b)) if (a - v).abs() < 0.02 && (b - v).abs() < 0.02 => {
                Ok(format!("{v} -> {b:.3}"))
            }
            (w, a, b) => Err(format!("set {w:?}, live {a:?}, restored {b:?}")),
        },
    ));
    // a render, with instances of its own
    let prov = reg.offline_provider(OfflineState::FromProject);
    let f = render_project_with(&p, &srcs, &settings(0.5), Some(&prov));
    drop(prov);
    out.push((
        "render",
        match f.failure {
            Some(e) => Err(e),
            None if f.audio.channels.iter().flatten().any(|x| !x.is_finite()) => {
                Err("not a number in the render".into())
            }
            None => Ok(format!("energy {:.2}", energy(&f.audio.channels[0]))),
        },
    ));
    // its worker is killed and it is brought back
    let pid = reg.report((1, 1)).unwrap().backend.unwrap().worker_pid;
    kill(pid, "-KILL");
    let t = Instant::now();
    let mut seen = false;
    while !seen && t.elapsed() < Duration::from_secs(5) {
        seen = !reg.service().crashed.is_empty();
        std::thread::sleep(Duration::from_millis(5));
    }
    let again = reg.reactivate((1, 1));
    let kept = read(reg);
    for c in 0..10 {
        r2.render_chunk(c * 512, 512, &mut l, &mut rr);
        std::thread::sleep(Duration::from_millis(3));
    }
    let ok = seen
        && again.is_ok()
        && !reg.report((1, 1)).unwrap().faulted
        && match (kept, want) {
            (Some(k), Some((_, v))) => (k - v).abs() < 0.02,
            _ => want.is_none(),
        };
    out.push((
        "crash+reactivate",
        if ok {
            Ok(String::new())
        } else {
            Err(format!("seen {seen}, {again:?}, value {kept:?}"))
        },
    ));
    out
}

#[test]
#[ignore = "runs installed third-party plug-ins: set YAMAAR_THIRD_PARTY_DIR=<folder> and pass --ignored"]
fn installed_plugins_run_in_workers_live_and_in_renders() {
    let dir = std::env::var_os("YAMAAR_THIRD_PARTY_DIR").expect("set YAMAAR_THIRD_PARTY_DIR");
    let bundles = find_bundles(dir.as_ref());
    assert!(!bundles.is_empty());
    let cfg = test_dir("third-cfg");
    let mut store = Store::default();
    let mut o = scan_options();
    o.validate = true;
    let rep = scan_bundles(
        &bundles,
        &o,
        Some((&mut store, &cfg)),
        &AtomicBool::new(false),
    );
    assert_eq!(rep.bundles.len(), bundles.len());
    let reg = PluginRegistry::new(Catalog::load(&cfg, ValidationPolicy::RequirePassed));
    reg.set_backend(Backend::OutOfProcess { worker: worker() });
    let (mut pass, mut fail, mut refused) = (0, 0, 0);
    for b in &rep.bundles {
        let name = b.path.file_stem().unwrap().to_string_lossy().to_string();
        for c in &b.classes {
            let uid = c.record.uid.clone();
            let kind = if c.record.is_instrument { "inst" } else { "fx" };
            if let Err(e) = reg.with_catalog(|k| k.check(&uid)) {
                refused += 1;
                println!("REFUSED {name} ({kind}): {e}");
                continue;
            }
            let steps = story(&reg, &uid, c.record.is_instrument);
            reg.new_project();
            let empty = base_project();
            drop(reg.live_renderer(&empty, &sources("a", impulse(0, 0.1, 10)), &settings(0.0)));
            let bad: Vec<String> = steps
                .iter()
                .filter_map(|(s, r)| r.as_ref().err().map(|e| format!("{s}: {e}")))
                .collect();
            let good: Vec<String> = steps
                .iter()
                .filter_map(|(s, r)| r.as_ref().ok().map(|t| format!("{s} {t}")))
                .collect();
            if bad.is_empty() {
                pass += 1;
                println!("PASS {name} ({kind}): {}", good.join(" | "));
            } else {
                fail += 1;
                println!("FAIL {name} ({kind}): {}", bad.join(" | "));
            }
        }
        if b.classes.is_empty() {
            refused += 1;
            println!("REFUSED {name}: {:?}", b.status);
        }
    }
    println!(
        "{pass} passed, {fail} failed, {refused} refused, of {} bundles",
        bundles.len()
    );
    let left = Store::load(&cfg).0;
    assert!(left
        .entries
        .iter()
        .all(|e| e.tag != TAG_CRASHED || fail > 0));
    assert_eq!(fail, 0, "see the lines above");
}
