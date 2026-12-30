//! CP09q: the side-chain input of a hosted VST3 effect, through the real registry, mixer, PDC and (for the out-of-process
//! case) the worker's shared-memory link. The fixture is our Ducker (own code): it turns its input down to 10 % on every
//! frame whose key (second input bus) is louder than 0.05. It ducks sample-accurately, so the tests measure the key's alignment to the frame.
mod common;
use common::*;
use std::sync::Arc;
use std::time::Duration;
use yamaar_engine::render_project_with;
use yamaar_model::{Effect, EffectKind, Project};
use yamaar_plugin_engine::{Backend, OfflineState, PluginRegistry};

const N: usize = 24000;
const KEY_AT: usize = 9600;
const PAD: f32 = 0.2;
const CHUNK: usize = 1024;

fn sources_for() -> yamaar_engine::MemorySources {
    let mut srcs = yamaar_engine::MemorySources::new();
    srcs.insert("pad", stereo(vec![PAD; N], vec![PAD; N]));
    let mut key = vec![0.0f32; N];
    for v in key.iter_mut().skip(KEY_AT) {
        *v = 0.9;
    }
    srcs.insert("key", stereo(key.clone(), key));
    srcs.insert("quiet", stereo(vec![0.0; N], vec![0.0; N]));
    srcs
}

fn set_sidechain(fx: &mut Effect, track: i64, enabled: bool) {
    let mut o = yamaar_core::Obj::new();
    o.set("track", yamaar_core::Value::Num(track as f64));
    o.set("enabled", yamaar_core::Value::Bool(enabled));
    fx.raw.set("sidechain", yamaar_core::Value::Obj(o));
}

/// Track 1 plays the pad through `uid`, track 2 (muted) is the key; `sc` = (key track, enabled) of the effect.
fn project(reg: &PluginRegistry, uid: &str, sc: Option<(i64, bool)>, key_asset: &str) -> Project {
    let mut p = base_project();
    audio_track(&mut p, 1, "pad", 1.0);
    audio_track(&mut p, 2, key_asset, 1.0);
    track_mut(&mut p, 2).mute = true;
    let mut fx = new_fx(reg, 3, uid);
    if let Some((t, on)) = sc {
        set_sidechain(&mut fx, t, on);
    }
    track_mut(&mut p, 1).effects.push(fx);
    p
}

fn render_offline(reg: &Arc<PluginRegistry>, p: &Project) -> (Vec<f32>, Vec<String>) {
    let off = reg.offline_provider(OfflineState::FromProject);
    let r = render_project_with(p, &sources_for(), &settings(0.0), Some(&off));
    (r.audio.channels[0].clone(), r.warnings)
}

fn onset(l: &[f32]) -> Option<usize> {
    let base = l[KEY_AT - 3000];
    assert!(base > 0.05, "the pad plays before the key: {base}");
    l.iter()
        .enumerate()
        .skip(KEY_AT - 2 * CHUNK)
        .find(|(_, x)| **x < base * 0.5)
        .map(|(i, _)| i)
}

#[test]
fn a_hosted_effects_key_input_is_fed_by_the_chosen_track_and_ducks_exactly_when_the_key_starts() {
    let (reg, _c) = registry("sc_off");
    let p = project(&reg, &ducker_uid(), Some((2, true)), "key");
    let (l, w) = render_offline(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    let before = l[KEY_AT - 3000];
    let at = onset(&l).expect("the key ducks the pad");
    // the fixture ducks the very frame the key gets loud
    assert_eq!(at, KEY_AT, "ducked from {at}, key starts at {KEY_AT}");
    let after = l[KEY_AT + 3000];
    assert!(
        (after - before * 0.1).abs() < before * 0.02,
        "ducked to 10 %: {before} -> {after}"
    );
    assert!(l[..at].iter().skip(300).all(|v| (*v - before).abs() < 1e-5));
}

#[test]
fn negative_controls_no_key_no_duck() {
    let (reg, _c) = registry("sc_neg");
    // (a) no side chain configured: the plug-in's key bus is not activated and nothing ducks
    let p = project(&reg, &ducker_uid(), None, "key");
    let (l, w) = render_offline(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    assert!(
        l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5),
        "no sidechain, no ducking"
    );
    // (b) configured but switched off
    let p = project(&reg, &ducker_uid(), Some((2, false)), "key");
    let (l, _) = render_offline(&reg, &p);
    assert!(l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5));
    // (c) configured, but the key track is silent: the key bus is live and silent, so nothing ducks
    let p = project(&reg, &ducker_uid(), Some((2, true)), "quiet");
    let (l, w) = render_offline(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    assert!(l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5));
    // (d) a key that does not exist: the engine says so and the plug-in hears no key
    let p = project(&reg, &ducker_uid(), Some((77, true)), "key");
    let (l, w) = render_offline(&reg, &p);
    assert!(w.iter().any(|m| m.contains("sidechain")), "{w:?}");
    assert!(l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5));
    // (e) an effect that has no key input: the setting is refused with a warning, the audio passes through
    let p = project(&reg, &gain_uid(), Some((2, true)), "key");
    let (l, w) = render_offline(&reg, &p);
    assert!(
        w.iter().any(|m| m.contains("no active side-chain input")),
        "{w:?}"
    );
    assert!(l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5));
}

#[test]
fn the_key_stays_lined_up_when_plugins_with_latency_surround_it() {
    let (reg, _c) = registry("sc_pdc");
    let plain = {
        let p = project(&reg, &ducker_uid(), Some((2, true)), "key");
        onset(&render_offline(&reg, &p).0).unwrap()
    };
    // the key's source sits in a folder with a 64-frame plug-in: its key is further ahead and must be delayed
    let mut p = project(&reg, &ducker_uid(), Some((2, true)), "key");
    p.tracks.push(yamaar_model::Track::new(
        10,
        "F",
        yamaar_model::TrackKind::Folder,
    ));
    track_mut(&mut p, 2).parent_id = 10;
    track_mut(&mut p, 10)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    let (l, w) = render_offline(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        onset(&l).unwrap(),
        plain,
        "key delayed to the listener's input"
    );
    // a latency plug-in AFTER the ducker on its own strip: the key's source starts earlier instead
    let mut p = project(&reg, &ducker_uid(), Some((2, true)), "key");
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 4, &latency_uid()));
    let (l, w) = render_offline(&reg, &p);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(onset(&l).unwrap(), plain, "key source moved earlier");
}

#[test]
fn the_key_travels_through_the_worker_and_the_result_matches_in_process() {
    let live = |reg: &Arc<PluginRegistry>| {
        let p = project(reg, &ducker_uid(), Some((2, true)), "key");
        let mut r = reg.live_renderer(&p, &sources_for(), &settings(0.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let (mut l, mut rr) = (vec![0.0f32; CHUNK], vec![0.0f32; CHUNK]);
        let mut out = Vec::new();
        for c in 0..24 {
            r.render_chunk(c as i64 * CHUNK as i64, CHUNK, &mut l, &mut rr);
            out.extend_from_slice(&l);
            std::thread::sleep(Duration::from_millis(8));
        }
        out
    };
    let (reg_a, _) = registry("sc_a");
    let a = live(&reg_a);
    let mut attempt = 0;
    let (reg_b, b) = loop {
        attempt += 1;
        let (reg_b, _) = registry(&format!("sc_b{attempt}"));
        reg_b.set_backend(Backend::OutOfProcess { worker: worker() });
        let b = live(&reg_b);
        let st = reg_b.report((1, 3)).unwrap().backend.unwrap();
        if st.underruns == 0 && st.saturated == 0 {
            break (reg_b, b);
        }
        eprintln!("attempt {attempt}: pipeline ran dry (machine busy); repeating");
        assert!(attempt < 4, "the pipeline ran dry in every attempt");
    };
    let at = onset(&b).expect("the key reached the worker and ducked the pad");
    assert_eq!(Some(at), onset(&a), "same onset in and out of process");
    let mut worst = 0.0f32;
    for i in 2048..a.len() {
        worst = worst.max((a[i] - b[i]).abs());
    }
    assert!(worst < 1e-5, "in and out of process differ by {worst}");
    assert!(reg_b
        .report((1, 3))
        .unwrap()
        .isolation
        .contains("out-of-process"));
    // negative control through the worker: without a configured side chain the same plug-in never ducks
    let (reg_c, _) = registry("sc_c");
    reg_c.set_backend(Backend::OutOfProcess { worker: worker() });
    let p = project(&reg_c, &ducker_uid(), None, "key");
    let mut r = reg_c.live_renderer(&p, &sources_for(), &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; CHUNK], vec![0.0f32; CHUNK]);
    let mut out = Vec::new();
    for c in 0..24 {
        r.render_chunk(c as i64 * CHUNK as i64, CHUNK, &mut l, &mut rr);
        out.extend_from_slice(&l);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(out[3000..20000]
        .iter()
        .all(|v| (*v - out[3000]).abs() < 1e-5));
    let _ = EffectKind::Plugin;
}

#[test]
fn the_key_choice_survives_save_and_load_and_still_ducks() {
    let (reg, _c) = registry("sc_save");
    let p = project(&reg, &ducker_uid(), Some((2, true)), "key");
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_bytes(text.as_bytes()).unwrap();
    let fx = &back.tracks.iter().find(|t| t.id == 1).unwrap().effects[0];
    assert_eq!(fx.kind, EffectKind::Plugin);
    assert_eq!(fx.sidechain_source(), Some(2));
    assert!(yamaar_plugin_engine::hosted_summary(fx).is_some());
    let (l, w) = render_offline(&reg, &back);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(onset(&l), Some(KEY_AT));
    // switched off in the file: kept as data, not applied
    let mut off = back.clone();
    set_sidechain(
        &mut off.tracks.iter_mut().find(|t| t.id == 1).unwrap().effects[0],
        2,
        false,
    );
    let again =
        yamaar_project::read_project_bytes(yamaar_project::write_project_string(&off).as_bytes())
            .unwrap();
    let fx = &again.tracks.iter().find(|t| t.id == 1).unwrap().effects[0];
    assert_eq!(fx.sidechain_source(), None);
    assert!(
        fx.raw.get("sidechain").is_some(),
        "the record stays in the file"
    );
    let (l, _) = render_offline(&reg, &again);
    assert!(l[2000..20000].iter().all(|v| (*v - l[3000]).abs() < 1e-5));
}
