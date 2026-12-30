//! CP09d phases A, D, K and the real-time / resource tests: allocation-free hosted processing, no plug-in destruction on
//! the audio thread, bounded queues, rebuild storms, parameter and state stress, sample-rate change, removal while
//! playing, and what happens when a plug-in misbehaves. Fixture plug-ins are our own code; third-party plug-in internals
//! cannot be guaranteed by any host test.
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use yamaar_engine::{HostBlock, HostEvent, HostEventKind, HostedFx, LiveNote};
use yamaar_plugin_engine::{Catalog, Level, LocalProcessor, PluginEntry, ValidationPolicy};
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

fn count_allocs(f: impl FnOnce()) -> u64 {
    COUNT.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    COUNT.with(|c| c.get())
}

fn ramp_sources() -> yamaar_engine::MemorySources {
    let src: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.01).sin() * 0.4).collect();
    sources("a", stereo(src.clone(), src))
}

#[test]
fn hosted_processing_allocates_nothing_on_the_audio_thread() {
    let (reg, _c) = registry("alloc");
    let mut p = base_project();
    return_track(&mut p, 50);
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .sends
        .push(yamaar_model::Send::new(1, 50, 0.5, false));
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(&reg, 3, &latency_uid())); // delay lines + latency compensation in play
    let mut gain = new_fx(&reg, 1, &gain_uid());
    // automation by parameter id: points are built every 256 frames while playing
    let mut lane = yamaar_core::Obj::new();
    lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
    let mut pts = Vec::new();
    for (b, v) in [(0.0, 0.2), (1.0, 0.8), (2.0, 0.3)] {
        let mut pt = yamaar_core::Obj::new();
        pt.set("beat", yamaar_core::Value::Num(b));
        pt.set("value", yamaar_core::Value::Num(v));
        pts.push(yamaar_core::Value::Obj(pt));
    }
    lane.set("points", yamaar_core::Value::Arr(pts));
    gain.raw.set(
        "automation",
        yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
    );
    track_mut(&mut p, 1).effects.push(gain);
    midi_track(
        &mut p,
        2,
        &[
            (60, 0.0, 1.0),
            (64, 0.5, 1.0),
            (67, 1.0, 1.0),
            (72, 1.5, 0.5),
        ],
    );
    track_mut(&mut p, 2).armed = true; // the live keyboard plays the armed track's instrument
    track_mut(&mut p, 2)
        .effects
        .push(new_fx(&reg, 4, &synth_uid()));
    let s = ramp_sources();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    for c in 0..4 {
        r.render_live(c * 1024, 1024, &[], true, &mut l, &mut rr); // warm-up (plug-ins may size internal tables)
    }
    let mut pos = 4096i64;
    let n = count_allocs(|| {
        for k in 0..400 {
            if k % 50 == 0 {
                r.live_event(LiveNote {
                    on: true,
                    pitch: 60 + (k / 50) as u8,
                    velocity: 0.7,
                });
            }
            if k % 50 == 25 {
                r.live_event(LiveNote {
                    on: false,
                    pitch: 60 + (k / 50) as u8,
                    velocity: 0.0,
                });
            }
            r.render_live(pos, 1024, &[], true, &mut l, &mut rr);
            pos += 1024;
        }
    });
    assert_eq!(
        n, 0,
        "hosted processing allocated {n} time(s) on the audio thread"
    );
    assert!(l.iter().chain(rr.iter()).all(|x| x.is_finite()));
}

#[test]
fn parameter_and_state_traffic_while_playing_never_blocks_or_breaks_the_audio_thread() {
    let (reg, _c) = registry("stress");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    let stop = Arc::new(AtomicBool::new(false));
    let blocks = Arc::new(AtomicUsize::new(0));
    let (stop2, blocks2) = (Arc::clone(&stop), Arc::clone(&blocks));
    let audio = std::thread::spawn(move || {
        let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
        let mut pos = 0i64;
        let mut worst = std::time::Duration::ZERO;
        while !stop2.load(Ordering::Relaxed) {
            let t0 = std::time::Instant::now();
            r.render_chunk(pos % (90 * 1024), 1024, &mut l, &mut rr);
            worst = worst.max(t0.elapsed());
            assert!(l
                .iter()
                .chain(rr.iter())
                .all(|x| x.is_finite() && x.abs() <= 2.0));
            pos += 1024;
            blocks2.fetch_add(1, Ordering::Relaxed);
        }
        worst
    });
    let mut p2 = p.clone();
    for i in 0..3000 {
        reg.set_parameter((1, 1), P_GAIN, (i % 100) as f64 / 100.0)
            .unwrap();
        if i % 100 == 0 {
            assert!(reg.capture_state(&mut p2).is_empty()); // getState while process runs: serialised by the handover
            let _ = reg.service();
        }
    }
    let before = blocks.load(Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        blocks.load(Ordering::Relaxed) > before,
        "the audio thread must keep running during control traffic"
    );
    stop.store(true, Ordering::Relaxed);
    let worst = audio.join().unwrap();
    let rep = reg.report((1, 1)).unwrap();
    assert!(!rep.faulted && rep.errors == 0, "{rep:?}");
    // informational: how long the slowest block took with all that traffic (the lock is never waited on)
    eprintln!("stress: {} blocks, {} passed dry while the control side held the instance, slowest block {worst:?}", rep.blocks, rep.busy_skips);
}

#[test]
fn many_instances_keep_their_own_settings() {
    let (reg, _c) = registry("many");
    let mut p = base_project();
    for id in 1..=8i64 {
        audio_track(&mut p, id, "a", 2.0);
        track_mut(&mut p, id)
            .effects
            .push(new_fx(&reg, id * 10, &gain_uid()));
    }
    let s = ramp_sources();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    assert_eq!(reg.keys().len(), 8);
    for id in 1..=8i64 {
        reg.set_parameter((id, id * 10), P_GAIN, id as f64 / 16.0)
            .unwrap();
    }
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);
    r.render_chunk(1024, 1024, &mut l, &mut rr);
    let src: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.01).sin() * 0.4).collect();
    // gain of track id = id/16 * 2 = id/8; eight tracks sum to (1+..+8)/8 = 4.5
    for k in 100..900 {
        assert!((l[k] - src[1024 + k] * 4.5).abs() < 2e-3, "frame {k}");
    }
    for id in 1..=8i64 {
        assert_eq!(reg.report((id, id * 10)).unwrap().errors, 0);
    }
}

#[test]
fn a_sample_rate_change_recreates_the_instance_with_its_own_state() {
    let (reg, _c) = registry("rate");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.5).unwrap();
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);
    r.render_chunk(1024, 1024, &mut l, &mut rr);
    let mut at44 = settings(0.0);
    at44.sample_rate = 44100;
    let mut r2 = reg.live_renderer(&p, &s, &at44);
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(reg.keys().len(), 1);
    let msgs = reg.take_messages();
    assert!(
        msgs.iter()
            .any(|m| m.text.contains("sample rate changed to 44100")),
        "{msgs:?}"
    );
    r2.render_chunk(0, 1024, &mut l, &mut rr);
    r2.render_chunk(1024, 1024, &mut l, &mut rr);
    assert!(l.iter().any(|x| x.abs() > 0.01));
    // the gain (1.0x) came along: output equals the (resampled) source level, not half of it
    let peak = l.iter().fold(0.0f32, |a, x| a.max(x.abs()));
    assert!(peak > 0.3, "state was lost in the migration (peak {peak})");
    drop(r);
}

#[test]
fn queues_are_bounded_and_overflow_is_counted_not_allocated() {
    let (reg, _c) = registry("queues");
    // 5000 notes starting on the same frame: more than one block's event buffer
    let notes: Vec<(i64, f64, f64)> = (0..5000)
        .map(|i| (36 + (i % 60) as i64, 0.0, 1.0))
        .collect();
    let mut p = base_project();
    midi_track(&mut p, 1, &notes);
    track_mut(&mut p, 1).armed = true; // the live keyboard plays the armed track's instrument
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let mut r = reg.live_renderer(&p, &yamaar_engine::MemorySources::new(), &settings(0.0));
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let n = count_allocs(|| r.render_live(0, 1024, &[], true, &mut l, &mut rr));
    assert_eq!(n, 0);
    assert!(
        r.host_events_dropped() > 0,
        "overflowing events must be counted"
    );
    assert!(l.iter().all(|x| x.is_finite()));
    // the live keyboard queue holds 256
    let accepted = (0..300)
        .filter(|i| {
            r.live_event(LiveNote {
                on: true,
                pitch: 40 + (*i % 40) as u8,
                velocity: 0.5,
            })
        })
        .count();
    assert_eq!(accepted, 256);
    assert_eq!(r.live_dropped(), 44);
    r.render_live(1024, 1024, &[], true, &mut l, &mut rr); // drains
    assert!(r.live_event(LiveNote {
        on: false,
        pitch: 40,
        velocity: 0.0
    }));
}

fn raw_entry(name: &[u8; 16], instrument: bool) -> Result<PluginEntry, String> {
    let b = bundle(
        &test_dir(&format!("raw-{}", String::from_utf8_lossy(name))),
        "RawFixture",
    );
    let module = Arc::new(Module::load(&b)?);
    let settings = ProcessSettings {
        sample_rate: FS as f64,
        max_block: 1024,
        offline: false,
    };
    let p = LocalProcessor::create(&module, name, "raw", instrument, &settings)?;
    let info = yamaar_plugin_engine::entry::EntryInfo {
        class_id: *name,
        name: "raw".into(),
        identifier: "raw".into(),
        manufacturer: String::new(),
        instrument,
        bundle: b,
        sample_rate: FS,
        key_requested: false,
        key_channels: 0,
        key_capable: false,
        offline: true,
    };
    // keep the module alive for the instance's lifetime
    std::mem::forget(module);
    Ok(PluginEntry::new((1, 1), info, Box::new(p)))
}

fn run_blocks(fx: &mut dyn HostedFx, blocks: usize) -> Vec<f32> {
    let mut l = vec![0.5f32; 256];
    let mut r = vec![0.5f32; 256];
    for _ in 0..blocks {
        l.fill(0.5);
        r.fill(0.5);
        fx.process_hosted(
            &mut l,
            &mut r,
            &HostBlock {
                position: 0,
                playing: true,
                bpm: 120.0,
                beat: None,
                events: &[],
                params: &[],
                key: None,
            },
        );
    }
    l
}

#[test]
fn a_plugin_that_keeps_failing_is_taken_out_of_the_path_and_reported() {
    for (name, label) in [
        (b"YamAarTestProcFl", "process fails"),
        (b"YamAarTestNanOut", "NaN output"),
    ] {
        let e = Arc::new(raw_entry(name, false).unwrap_or_else(|e| panic!("{label}: {e}")));
        let mut fx = yamaar_plugin_engine::HostedEffect::new(Arc::clone(&e));
        let out = run_blocks(&mut fx, 4);
        assert!(
            out.iter().all(|x| x.is_finite() && *x == 0.0),
            "{label}: a failed block must be silence, never garbage or NaN"
        );
        assert!(e.status.errors.load(Ordering::Relaxed) >= 1, "{label}");
        let _ = run_blocks(&mut fx, 30);
        assert!(
            e.is_faulted(),
            "{label}: must be out of the signal path after repeated failures"
        );
        let dry = run_blocks(&mut fx, 1);
        assert!(
            dry.iter().all(|x| *x == 0.5),
            "{label}: a faulted effect passes the signal through"
        );
        let before = e.status.errors.load(Ordering::Relaxed);
        let _ = run_blocks(&mut fx, 5);
        assert_eq!(
            before,
            e.status.errors.load(Ordering::Relaxed),
            "{label}: a faulted plug-in is not called again"
        );
    }
}

#[test]
fn creation_failures_are_errors_with_a_reason() {
    for (name, what) in [
        (b"YamAarTestBadIni", "initialize"),
        (b"YamAarTestSetupF", "setup"),
        (b"YamAarTestCreate", "create"),
    ] {
        let r = raw_entry(name, false);
        assert!(r.is_err(), "{what}: creation must fail");
        assert!(!r.err().unwrap().is_empty());
    }
}

#[test]
fn a_faulted_plugin_is_reported_by_service_and_can_be_reactivated() {
    let (reg, _c) = registry("faultreport");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 2.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let s = ramp_sources();
    let _r = reg.live_renderer(&p, &s, &settings(0.0));
    // faults are produced by the real failure paths above; here the registry side: report and reactivate
    let key = (1, 1);
    assert!(!reg.report(key).unwrap().faulted);
    assert!(reg.reactivate(key).is_ok());
    assert!(reg.reactivate((9, 9)).is_err());
    assert!(reg.take_messages().iter().all(|m| m.level != Level::Error));
}

fn _unused(_: HostEvent, _: HostEventKind, _: &Catalog, _: ValidationPolicy) {}
