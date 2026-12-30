//! CP09d phase A / resource tests: where plug-in instances are destroyed. The drop log is global, so every test in this
//! file runs under one lock (and no other test file shares this process).
mod common;
use common::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use yamaar_engine::Renderer;
use yamaar_plugin_engine::{droplog, OfflineState};

static LOCK: Mutex<()> = Mutex::new(());

fn ramp_sources() -> yamaar_engine::MemorySources {
    let src: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.01).sin() * 0.4).collect();
    sources("a", stereo(src.clone(), src))
}

struct Project0;
impl Project0 {
    fn plain() -> yamaar_model::Project {
        base_project()
    }
}

#[test]
fn a_plugin_is_never_destroyed_on_the_audio_thread() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _c) = registry("dropthread");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    droplog::clear();
    droplog::enable(true);
    // the audio thread owns the renderer and drops each old one it replaces (the worst case for the handover)
    let (tx, rx) = mpsc::channel::<Renderer<'static>>();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = Arc::clone(&stop);
    let audio = std::thread::Builder::new()
        .name("test-audio".into())
        .spawn(move || {
            let mut cur: Option<Renderer<'static>> = None;
            let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
            let mut pos = 0i64;
            while !stop2.load(Ordering::Relaxed) {
                if let Ok(n) = rx.try_recv() {
                    cur = Some(n); // the previous renderer is dropped HERE, on the audio thread
                }
                if let Some(r) = cur.as_mut() {
                    r.render_live(pos, 1024, &[], true, &mut l, &mut rr);
                    pos += 1024;
                }
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            let id = std::thread::current().id();
            drop(cur);
            id
        })
        .unwrap();
    for _ in 0..60 {
        tx.send(reg.live_renderer(&p, &s, &settings(0.0))).unwrap(); // rebuild storm
        std::thread::sleep(std::time::Duration::from_micros(300));
    }
    // 1. the effect is deleted: the instance goes on the control thread
    let removed = track_mut(&mut p, 1).effects.remove(0);
    tx.send(reg.live_renderer(&p, &s, &settings(0.0))).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    // 2. an instance whose last reference is a renderer on the audio thread (handed over, not destroyed here)
    track_mut(&mut p, 1).effects.push(removed);
    tx.send(reg.live_renderer(&p, &s, &settings(0.0))).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert!(reg.detach((1, 1)));
    tx.send(reg.live_renderer(&Project0::plain(), &s, &settings(0.0)))
        .unwrap(); // the audio thread now drops the last user
    std::thread::sleep(std::time::Duration::from_millis(50));
    stop.store(true, Ordering::Relaxed);
    let audio_id = audio.join().unwrap();
    reg.shutdown();
    // the reaper thread works asynchronously: give it a moment
    for _ in 0..100 {
        if droplog::entries().len() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    droplog::enable(false);
    let log = droplog::entries();
    assert!(
        log.len() >= 2,
        "expected the removed and the handed-over instance to be destroyed, saw {log:?}"
    );
    for d in &log {
        assert_ne!(
            d.thread, audio_id,
            "plug-in '{}' was destroyed on the audio thread",
            d.plugin
        );
    }
    assert!(
        log.iter()
            .any(|d| d.thread_name.as_deref() == Some("yamaar-plugin-reaper")),
        "the handed-over instance must be destroyed by the reaper: {log:?}"
    );
    assert!(
        log.iter()
            .any(|d| d.thread != audio_id
                && d.thread_name.as_deref() != Some("yamaar-plugin-reaper")),
        "the removed instance must be destroyed on the control thread: {log:?}"
    );
}

#[test]
fn a_rebuild_storm_keeps_one_instance_and_its_state() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _c) = registry("storm");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    droplog::clear();
    droplog::enable(true);
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.5).unwrap();
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);
    for i in 0..400 {
        r = reg.live_renderer(&p, &s, &settings(0.0)); // 400 edits in a row
        r.render_chunk(1024 * (i % 80 + 1), 1024, &mut l, &mut rr);
    }
    assert_eq!(reg.keys(), vec![(1, 1)]);
    assert_eq!(
        droplog::entries().len(),
        0,
        "a rebuild must not destroy or recreate the instance"
    );
    // the gain set before the storm is still in force (1.0x): the instance, not a copy of the project, holds it
    let src: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.01).sin() * 0.4).collect();
    assert!((l[500] - src[1024 * (399 % 80 + 1) + 500]).abs() < 1e-4);
    drop(r);
    reg.shutdown();
    assert_eq!(droplog::entries().len(), 1);
    droplog::enable(false);
}

#[test]
fn removing_a_plugin_while_it_plays_passes_the_signal_through() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _c) = registry("removewhileplaying");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);
    r.render_chunk(1024, 1024, &mut l, &mut rr);
    let src: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.01).sin() * 0.4).collect();
    assert!((l[300] - src[1024 + 300] * 0.5).abs() < 1e-4);
    droplog::clear();
    droplog::enable(true);
    assert!(reg.remove((1, 1)));
    droplog::enable(false);
    assert_eq!(
        droplog::entries()[0].thread,
        std::thread::current().id(),
        "destroyed on the control thread"
    );
    // the old renderer is still running while the new one is being built: dry, no crash
    r.render_chunk(2048, 1024, &mut l, &mut rr);
    assert!(
        (l[300] - src[2048 + 300]).abs() < 1e-6,
        "dry passthrough expected after removal"
    );
}

#[test]
fn offline_instances_clean_up_after_themselves() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (reg, _c) = registry("cleanup");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 2.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    droplog::clear();
    droplog::enable(true);
    for _ in 0..5 {
        let off = reg.offline_provider(OfflineState::FromProject);
        let _ = yamaar_engine::render_project_with(&p, &s, &settings(0.0), Some(&off));
    }
    droplog::enable(false);
    assert_eq!(
        droplog::entries().len(),
        5,
        "every offline render must release its own instance"
    );
    assert!(reg.keys().is_empty());
}
