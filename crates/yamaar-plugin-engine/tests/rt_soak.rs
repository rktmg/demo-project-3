//! CP09n real-time soak of the whole live mixer: hosted instrument with MIDI output, hosted effects with delay compensation and
//! automation, a send, a sidechain, live input monitoring, live notes and program changes, repeated seeks. Measures, per
//! block: render time against the block's budget, allocations on the audio thread, and the process's resident memory over
//! the run. The numbers are evidence for THIS machine and the fixture plug-ins; they are not a guarantee for other
//! machines or third-party plug-ins, and there is no audio device in this test (a device round trip is NOT measured).
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;
use yamaar_engine::{HostEventKind, LiveNote};
use yamaar_model::Send;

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

/// Resident set size in bytes (Linux).
fn rss() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .nth(1)
                .and_then(|x| x.parse::<u64>().ok())
        })
        .map_or(0, |pages| pages * 4096)
}

const BLOCK: usize = 512;
const WARM: usize = 1500;
const BLOCKS: usize = 20_000;
const LOOP_FRAMES: i64 = 96_000;

#[test]
fn the_whole_live_mixer_runs_allocation_free_within_budget_and_without_memory_growth() {
    let (reg, _c) = registry("soak");
    let mut p = base_project();
    return_track(&mut p, 50);
    // 1: audio clip -> latency plug-in, gain plug-in, built-in compressor listening to track 3, send to a return with latency
    audio_track(&mut p, 1, "a", 4.0);
    {
        let t = track_mut(&mut p, 1);
        t.sends.push(Send::new(1, 50, 0.5, false));
        t.effects.push(new_fx(&reg, 1, &latency_uid()));
        t.effects.push(new_fx(&reg, 2, &gain_uid()));
        let mut comp = yamaar_model::Effect::new(
            5,
            yamaar_model::EffectKind::Compressor,
            vec![0.85, 1.0, 0.0, 0.3, 0.0, 0.0],
        );
        let mut o = yamaar_core::Obj::new();
        o.set("track", yamaar_core::Value::Num(3.0));
        o.set("enabled", yamaar_core::Value::Bool(true));
        comp.raw.set("sidechain", yamaar_core::Value::Obj(o));
        t.effects.push(comp);
        // a hosted effect with a side-chain input, keyed by the same live input track
        let mut duck = new_fx(&reg, 6, &ducker_uid());
        let mut o = yamaar_core::Obj::new();
        o.set("track", yamaar_core::Value::Num(3.0));
        o.set("enabled", yamaar_core::Value::Bool(true));
        duck.raw.set("sidechain", yamaar_core::Value::Obj(o));
        t.effects.push(duck);
    }
    track_mut(&mut p, 50)
        .effects
        .push(new_fx(&reg, 3, &latency_uid()));
    // 2: MIDI clip -> hosted synth, armed (live keyboard), routed to a MIDI output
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
    {
        let t = track_mut(&mut p, 2);
        t.armed = true;
        t.midi_output = "soak-out".into();
        t.effects.push(new_fx(&reg, 4, &synth_uid()));
    }
    // 3: armed, monitored live input (also the sidechain key)
    p.tracks.push(yamaar_model::Track::new(
        3,
        "In",
        yamaar_model::TrackKind::Audio,
    ));
    {
        let t = track_mut(&mut p, 3);
        t.armed = true;
        t.monitor_input = true;
        t.input_channel = 0;
    }
    let src: Vec<f32> = (0..LOOP_FRAMES as usize)
        .map(|i| (i as f32 * 0.01).sin() * 0.4)
        .collect();
    let s = sources("a", stereo(src.clone(), src));
    let mut r = reg.live_renderer(&p, &s, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r.enable_monitoring(&p, 1);
    let routes = yamaar_engine::midi_out::OutRoutes::new();
    r.attach_midi_out(&p, &routes);
    let input: Vec<f32> = (0..BLOCK)
        .map(|i| ((i * 37 % 101) as f32 / 101.0 - 0.5) * 0.3)
        .collect();
    let (mut l, mut rr) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let budget_us = BLOCK as f64 / FS as f64 * 1e6;
    let mut pos = 0i64;
    let step = |k: usize,
                r: &mut yamaar_engine::Renderer,
                l: &mut [f32],
                rr: &mut [f32],
                pos: &mut i64| {
        if k.is_multiple_of(40) {
            r.live_event(LiveNote {
                on: true,
                pitch: 48 + (k / 40 % 24) as u8,
                velocity: 0.7,
            });
        }
        if k % 40 == 20 {
            r.live_event(LiveNote {
                on: false,
                pitch: 48 + (k / 40 % 24) as u8,
                velocity: 0.0,
            });
        }
        if k.is_multiple_of(97) {
            r.live_midi(
                0,
                HostEventKind::ProgramChange {
                    program: (k / 97 % 5) as u8,
                },
            );
        }
        if k.is_multiple_of(61) {
            r.live_midi(
                0,
                HostEventKind::ControlChange {
                    cc: 1,
                    value: (k % 128) as u8,
                },
            );
        }
        r.render_live(*pos, BLOCK, &[&input], true, l, rr);
        r.drain_midi_out(|_| {});
        *pos += BLOCK as i64;
        if *pos >= LOOP_FRAMES {
            *pos = 0; // a seek back to the start about every two seconds
        }
    };
    for k in 0..WARM {
        step(k, &mut r, &mut l, &mut rr, &mut pos);
    }
    let rss0 = rss();
    let mut times: Vec<u64> = Vec::with_capacity(BLOCKS);
    let mut allocs = 0u64;
    for k in WARM..WARM + BLOCKS {
        let t = Instant::now();
        COUNT.with(|c| c.set(0));
        ARMED.with(|a| a.set(true));
        step(k, &mut r, &mut l, &mut rr, &mut pos);
        ARMED.with(|a| a.set(false));
        allocs += COUNT.with(|c| c.get());
        times.push(t.elapsed().as_nanos() as u64);
    }
    let rss1 = rss();
    assert!(l.iter().chain(rr.iter()).all(|x| x.is_finite()));
    assert_eq!(allocs, 0, "the audio thread allocated {allocs} time(s)");
    assert_eq!(r.midi_out_dropped(), 0, "MIDI output messages were dropped");
    let misses = times
        .iter()
        .filter(|t| **t as f64 / 1000.0 > budget_us)
        .count();
    times.sort_unstable();
    let q = |x: f64| times[((times.len() - 1) as f64 * x) as usize] as f64 / 1000.0;
    let growth = rss1 as i64 - rss0 as i64;
    let report = format!(
        "blocks={BLOCKS} frames/block={BLOCK} rate={FS} (audio time {:.0} s)\n\
         chain: 5 hosted plug-ins (2 latency, gain, ducker with a side-chain key, synth with MIDI out), compressor sidechain, 1 send, live input, live notes / program changes / CC, seek every {} blocks\n\
         render_live time us: p50={:.1} p99={:.1} p99.9={:.1} max={:.1}\n\
         block budget: {:.0} us; blocks over budget (deadline misses in this run): {misses}\n\
         allocations on the audio thread: {allocs}\n\
         resident memory: {:.1} MiB after warm-up, {:.1} MiB at the end (growth {:+.2} MiB)\n",
        BLOCKS as f64 * BLOCK as f64 / FS as f64,
        LOOP_FRAMES as usize / BLOCK,
        q(0.5),
        q(0.99),
        q(0.999),
        q(1.0),
        budget_us,
        rss0 as f64 / 1048576.0,
        rss1 as f64 / 1048576.0,
        growth as f64 / 1048576.0,
    );
    eprintln!("{report}");
    if let Ok(dir) = std::env::var("YAMAAR_EVIDENCE_DIR") {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(std::path::Path::new(&dir).join("live-soak.txt"), &report);
    }
    assert!(
        q(0.5) < budget_us / 2.0,
        "median render time above half a block: {}",
        q(0.5)
    );
    assert!(
        q(0.99) < budget_us,
        "p99 render time above the block budget: {}",
        q(0.99)
    );
    assert!(
        growth < 8 * 1048576,
        "resident memory grew by {growth} bytes over the run"
    );
}
