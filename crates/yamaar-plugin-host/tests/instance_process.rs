//! CP09b step 3: audio through the plug-in. The Gain / Latency fixtures do real arithmetic on the samples (gain 0.5; a
//! 64-frame delay line), so the tests compare actual output samples. Fixture = our own code: this proves the host's buffer
//! handling against our reading of the interface, not against any third-party plug-in.
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use yamaar_plugin_host::vst3::abi::INTERNAL_ERROR;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, ProcessError, Transport};

/// Counts the allocations made by the thread that switched counting on (the real-time check).
struct Counting;
// per-thread count: tests run in parallel, and one test's counted allocations must never reach another test's assertion
thread_local! { static ALLOCATIONS: Cell<usize> = const { Cell::new(0) }; }
thread_local! { static COUNTING: Cell<bool> = const { Cell::new(false) }; }
// SAFETY: forwards to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if COUNTING.try_with(|c| c.get()).unwrap_or(false) {
            let _ = ALLOCATIONS.try_with(|a| a.set(a.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static A: Counting = Counting;

fn create(f: &Fixture, name: &str) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    i.prepare(&settings()).unwrap();
    i
}

/// Runs one block; `input` has one vector per caller input channel, the result one per caller output channel.
fn run(
    i: &mut Instance,
    input: &[Vec<f32>],
    out_channels: usize,
    frames: usize,
) -> Result<Vec<Vec<f32>>, ProcessError> {
    let ins: Vec<&[f32]> = input.iter().map(|v| v.as_slice()).collect();
    let mut out = vec![vec![9.0f32; frames]; out_channels];
    let mut outs: Vec<&mut [f32]> = out.iter_mut().map(|v| v.as_mut_slice()).collect();
    i.process(&mut Block {
        input: &ins,
        output: &mut outs,
        transport: Transport::default(),
    })?;
    Ok(out)
}

fn ramp(n: usize, scale: f32) -> Vec<f32> {
    (0..n).map(|k| (k as f32 * 0.37).sin() * scale).collect()
}

#[test]
fn gain_halves_every_sample_and_is_deterministic() {
    let f = Fixture::new("proc_gain");
    let mut i = create(&f, "YamAar Test Gain");
    let input = [ramp(64, 0.8), ramp(64, -0.3)];
    let first = run(&mut i, &input, 2, 64).unwrap();
    for c in 0..2 {
        for k in 0..64 {
            assert_eq!(first[c][k], input[c][k] * 0.5, "channel {c} frame {k}");
        }
    }
    assert_eq!(
        run(&mut i, &input, 2, 64).unwrap(),
        first,
        "same input, same output"
    );
    assert_eq!(
        (
            f.counter(PROCESS),
            f.counter(PROCESSING_ON),
            f.counter(VIOLATIONS)
        ),
        (2, 1, 0)
    );
}

#[test]
fn latency_plugin_delays_by_its_reported_frames_across_blocks() {
    let f = Fixture::new("proc_latency");
    let mut i = create(&f, "YamAar Test Latency");
    assert_eq!(i.prepared().unwrap().latency, 64);
    let mut heard = Vec::new();
    for b in 0..5 {
        let mut l = vec![0.0f32; 50];
        if b == 0 {
            l[0] = 1.0;
        }
        let out = run(&mut i, &[l.clone(), l], 2, 50).unwrap();
        heard.extend_from_slice(&out[0]);
    }
    let at: Vec<usize> = heard
        .iter()
        .enumerate()
        .filter(|(_, v)| **v != 0.0)
        .map(|(k, _)| k)
        .collect();
    assert_eq!(at, [64], "the impulse comes out exactly 64 frames later");
    assert_eq!(heard[64], 1.0);
}

#[test]
fn mono_plugin_is_fed_the_average_and_copied_to_both_channels() {
    let f = Fixture::new("proc_mono");
    let mut i = Instance::create(&f.module, &f.cid("Mono Only Effect")).unwrap();
    i.prepare(&settings()).unwrap();
    let out = run(&mut i, &[vec![1.0; 8], vec![3.0; 8]], 2, 8).unwrap();
    assert!(
        out[0].iter().all(|v| *v == 1.0) && out[1] == out[0],
        "(1 + 3) / 2 * 0.5"
    );
}

#[test]
fn channel_counts_are_adapted_both_ways() {
    let f = Fixture::new("proc_adapt");
    let mut i = create(&f, "YamAar Test Gain");
    let mono_in = run(&mut i, &[vec![1.0; 4]], 2, 4).unwrap();
    assert_eq!(
        (mono_in[0].clone(), mono_in[1].clone()),
        (vec![0.5; 4], vec![0.5; 4])
    );
    let mono_out = run(&mut i, &[vec![1.0; 4], vec![3.0; 4]], 1, 4).unwrap();
    assert_eq!(mono_out[0], vec![1.0; 4], "(0.5 + 1.5) / 2");
    let no_input = run(&mut i, &[], 2, 4).unwrap();
    assert_eq!(no_input[0], vec![0.0; 4]);
}

#[test]
fn silence_flags_are_set_for_silent_input_and_honoured_for_output() {
    let f = Fixture::new("proc_silence");
    let mut gain = create(&f, "YamAar Test Gain");
    assert_eq!(
        run(&mut gain, &[vec![0.0; 16], vec![0.0; 16]], 2, 16).unwrap(),
        vec![vec![0.0; 16]; 2]
    );
    // a plug-in that writes garbage but says "silent": the host writes zeros
    let mut liar = create(&f, "Bad Silent Garbage");
    assert_eq!(
        run(&mut liar, &vec![vec![0.3; 16]; 2], 2, 16).unwrap(),
        vec![vec![0.0; 16]; 2]
    );
}

#[test]
fn nan_output_and_plugin_errors_become_silence_with_a_problem_flag() {
    let f = Fixture::new("proc_bad");
    let mut nan = create(&f, "Bad NaN Output");
    let mut out = vec![vec![7.0f32; 8]; 2];
    let ins = [vec![0.1f32; 8], vec![0.1f32; 8]];
    let ins: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
    let mut outs: Vec<&mut [f32]> = out.iter_mut().map(|v| v.as_mut_slice()).collect();
    let r = nan.process(&mut Block {
        input: &ins,
        output: &mut outs,
        transport: Transport::default(),
    });
    assert_eq!(r, Err(ProcessError::BadOutput));
    assert!(out.iter().all(|c| c.iter().all(|v| *v == 0.0)));
    assert!(
        nan.take_problem() && !nan.take_problem(),
        "the flag is taken once"
    );

    let mut fail = create(&f, "Bad Process Fails");
    assert_eq!(
        run(&mut fail, &vec![vec![0.1; 8]; 2], 2, 8),
        Err(ProcessError::PluginFailed(INTERNAL_ERROR))
    );
    assert!(fail.take_problem());
}

#[test]
fn misuse_is_an_error_and_output_is_silence() {
    let f = Fixture::new("proc_misuse");
    let mut i = create(&f, "YamAar Test Gain");
    assert_eq!(
        run(&mut i, &vec![vec![0.1; 1024]; 2], 2, 1024),
        Err(ProcessError::BlockTooLarge),
        "prepared for 512"
    );
    assert_eq!(
        run(&mut i, &vec![vec![0.1; 8]; 3], 2, 8),
        Err(ProcessError::BadBlock)
    );
    assert_eq!(
        run(&mut i, &vec![vec![0.1; 7]; 2], 2, 8),
        Err(ProcessError::BadBlock)
    );
    assert_eq!(run(&mut i, &[], 3, 8), Err(ProcessError::BadBlock));
    assert_eq!(
        run(&mut i, &vec![vec![0.1; 0]; 2], 2, 0).unwrap(),
        vec![Vec::<f32>::new(); 2]
    );
    i.unprepare().unwrap();
    assert_eq!(
        run(&mut i, &vec![vec![0.1; 8]; 2], 2, 8),
        Err(ProcessError::NotPrepared)
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn processing_is_stopped_before_the_plugin_is_deactivated() {
    let f = Fixture::new("proc_stop");
    let mut i = create(&f, "YamAar Test Gain");
    run(&mut i, &vec![vec![0.1; 8]; 2], 2, 8).unwrap();
    drop(i);
    assert_eq!(
        (
            f.counter(PROCESSING_OFF),
            f.counter(DEACTIVATE),
            f.counter(LIVE)
        ),
        (1, 1, 0)
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
    let mut j = create(&f, "YamAar Test Gain");
    run(&mut j, &vec![vec![0.1; 8]; 2], 2, 8).unwrap();
    j.prepare(&settings()).unwrap(); // re-preparing stops processing first, too
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn an_instrument_without_notes_renders_silence() {
    let f = Fixture::new("proc_synth_idle");
    let mut i = create(&f, "YamAar Test Synth");
    assert_eq!(run(&mut i, &[], 2, 32).unwrap(), vec![vec![0.0; 32]; 2]);
}

#[test]
fn the_process_call_allocates_nothing() {
    // the counter itself works: a deliberate allocation is seen
    ALLOCATIONS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    let probe = std::hint::black_box(vec![1u8; 16]);
    COUNTING.with(|c| c.set(false));
    assert!(ALLOCATIONS.with(|a| a.get()) >= 1 && probe.len() == 16);
    let f = Fixture::new("proc_alloc");
    for name in [
        "YamAar Test Gain",
        "YamAar Test Latency",
        "Mono Only Effect",
    ] {
        let mut i = create(&f, name);
        let (l, r) = (ramp(256, 0.5), ramp(256, 0.4));
        let mut ol = vec![0.0f32; 256];
        let mut or = vec![0.0f32; 256];
        let ins = [l.as_slice(), r.as_slice()];
        let mut warm = [ol.as_mut_slice(), or.as_mut_slice()];
        i.process(&mut Block {
            input: &ins,
            output: &mut warm,
            transport: Transport::default(),
        })
        .unwrap();
        ALLOCATIONS.with(|a| a.set(0));
        COUNTING.with(|c| c.set(true));
        for k in 0..200 {
            let mut outs = [ol.as_mut_slice(), or.as_mut_slice()];
            let t = Transport {
                playing: true,
                position_frames: k * 256,
                ..Transport::default()
            };
            i.process(&mut Block {
                input: &ins,
                output: &mut outs,
                transport: t,
            })
            .unwrap();
        }
        COUNTING.with(|c| c.set(false));
        assert_eq!(ALLOCATIONS.with(|a| a.get()), 0, "{name}");
    }
}

#[test]
fn parameter_traffic_during_processing_allocates_nothing() {
    let f = Fixture::new("proc_alloc_params");
    let mut i = create(&f, "YamAar Test Gain");
    let sender = i.param_sender();
    let l = ramp(256, 0.5);
    let (mut ol, mut or) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    let ins = [l.as_slice(), l.as_slice()];
    {
        let mut warm = [ol.as_mut_slice(), or.as_mut_slice()];
        i.process(&mut Block {
            input: &ins,
            output: &mut warm,
            transport: Transport::default(),
        })
        .unwrap();
    }
    ALLOCATIONS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    for k in 0..200u32 {
        sender.set_normalized(100, (k % 7) as f64 / 7.0); // manual value
        i.queue_param_point(101, 3, (k % 2) as f64); // explicit points
        i.queue_param_point(101, 100, 0.0);
        let mut outs = [ol.as_mut_slice(), or.as_mut_slice()];
        i.process(&mut Block {
            input: &ins,
            output: &mut outs,
            transport: Transport::default(),
        })
        .unwrap();
        i.poll_plugin_edits(|_, _| {}); // the output level comes back every block
    }
    COUNTING.with(|c| c.set(false));
    assert_eq!(ALLOCATIONS.with(|a| a.get()), 0);
}
