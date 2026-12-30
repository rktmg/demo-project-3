//! CP09b step 7: a plug-in whose latency can change. The fixture Latency plug-in delays audio by a parameter (0..=128 frames,
//! default 64); changing it from the host's control side makes the plug-in's controller call `restartComponent(
//! kLatencyChanged)`, which the host keeps as a flag; `refresh_latency` then reads the new value. Fixture = our own code.
mod common;
use common::*;
use yamaar_plugin_host::vst3::abi::RESTART_LATENCY_CHANGED;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

const DELAY: u32 = 200;

fn create(f: &Fixture) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid("YamAar Test Latency")).unwrap();
    i.prepare(&settings()).unwrap();
    i
}

/// Feeds a single impulse (1.0 at frame 0 of the first block), runs `blocks` blocks of 64 frames, returns every output
/// frame of the left channel.
fn impulse_response(i: &mut Instance, blocks: usize) -> Vec<f32> {
    let mut all = Vec::new();
    for b in 0..blocks {
        let mut input = vec![0.0f32; 64];
        if b == 0 {
            input[0] = 1.0;
        }
        let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
        i.process(&mut Block {
            input: &[&input, &input],
            output: &mut outs,
            transport: Transport::default(),
        })
        .unwrap();
        all.extend(l);
    }
    all
}

fn position_of_impulse(x: &[f32]) -> Option<usize> {
    let hits: Vec<usize> = x
        .iter()
        .enumerate()
        .filter(|(_, v)| **v != 0.0)
        .map(|(k, _)| k)
        .collect();
    assert!(hits.len() <= 1, "one impulse in, one out: {hits:?}");
    hits.first().copied()
}

#[test]
fn the_plugin_reports_its_default_latency_and_really_delays_by_it() {
    let f = Fixture::new("lat_default");
    let mut i = create(&f);
    assert_eq!(i.prepared().unwrap().latency, 64);
    let p = i.parameter(DELAY).unwrap();
    assert_eq!(
        (p.title.as_str(), p.default_normalized, p.step_count),
        ("Delay", 0.5, 128)
    );
    assert_eq!(i.normalized_to_plain(DELAY, 0.5), Some(64.0));
    assert_eq!(position_of_impulse(&impulse_response(&mut i, 4)), Some(64));
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_control_side_change_raises_the_restart_flag_and_the_new_latency_is_read_back() {
    let f = Fixture::new("lat_control");
    let mut i = create(&f);
    assert_eq!(i.take_restart_flags(), 0);
    i.set_normalized(DELAY, 0.25).unwrap(); // 32 frames
    assert!(i.take_restart_flags() & RESTART_LATENCY_CHANGED as u32 != 0);
    assert_eq!(i.take_restart_flags(), 0, "read once");
    assert_eq!(
        i.prepared().unwrap().latency,
        64,
        "unchanged until the host asks again"
    );
    assert_eq!(i.refresh_latency(), Some(32));
    assert_eq!(i.prepared().unwrap().latency, 32);
    assert_eq!(
        position_of_impulse(&impulse_response(&mut i, 4)),
        Some(32),
        "the audio is delayed by what was reported"
    );
    // setting the same value again is not a change: no restart
    i.set_normalized(DELAY, 0.25).unwrap();
    assert_eq!(i.take_restart_flags() & RESTART_LATENCY_CHANGED as u32, 0);
}

#[test]
fn the_extremes_work_and_values_outside_are_limited() {
    let f = Fixture::new("lat_extremes");
    for (norm, frames) in [(0.0, 0usize), (1.0, 128), (7.0, 128), (-3.0, 0)] {
        let mut i = create(&f);
        i.set_normalized(DELAY, norm)
            .unwrap_or_else(|e| panic!("{norm}: {e}"));
        assert_eq!(i.refresh_latency(), Some(frames as u32), "{norm}");
        assert_eq!(
            position_of_impulse(&impulse_response(&mut i, 5)),
            Some(frames),
            "{norm}"
        );
    }
    let mut i = create(&f);
    assert!(i.set_normalized(DELAY, f64::NAN).is_err());
}

#[test]
fn a_change_from_the_audio_side_is_applied_at_the_next_block_without_a_restart() {
    let f = Fixture::new("lat_audio_side");
    let mut i = create(&f);
    let sender = i.param_sender();
    assert!(sender.set_normalized(DELAY, 0.125)); // 16 frames, any thread
    assert_eq!(
        i.take_restart_flags(),
        0,
        "a plug-in only asks for a restart from its controller"
    );
    let out = impulse_response(&mut i, 3);
    assert_eq!(position_of_impulse(&out), Some(16));
    assert_eq!(i.refresh_latency(), Some(16));
}

#[test]
fn a_change_the_plugin_makes_itself_is_picked_up() {
    let f = Fixture::new("lat_plugin_side");
    let mut i = create(&f);
    // the plug-in's editor moves the delay (performEdit) and asks for a restart
    assert_eq!(f.editor_edit(DELAY, 0.0625), 0); // 8 frames
    assert_eq!(f.editor_restart(RESTART_LATENCY_CHANGED), 0);
    assert!(i.take_restart_flags() & RESTART_LATENCY_CHANGED as u32 != 0);
    let out = impulse_response(&mut i, 3);
    assert_eq!(position_of_impulse(&out), Some(8));
    assert_eq!(i.refresh_latency(), Some(8));
    let mut edits = Vec::new();
    i.poll_plugin_edits(|id, v| edits.push((id, v)));
    assert!(edits.contains(&(DELAY, 0.0625)));
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn changing_the_delay_while_audio_runs_keeps_the_stream_going() {
    let f = Fixture::new("lat_running");
    let mut i = create(&f);
    let sine: Vec<f32> = (0..64).map(|k| (k as f32 * 0.2).sin()).collect();
    for b in 0..20 {
        if b == 5 {
            i.set_normalized(DELAY, 0.75).unwrap();
        }
        if b == 12 {
            i.set_normalized(DELAY, 0.1).unwrap();
        }
        let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
        i.process(&mut Block {
            input: &[&sine, &sine],
            output: &mut outs,
            transport: Transport::default(),
        })
        .unwrap();
        assert!(l.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
    assert!(!i.take_problem());
    assert_eq!(f.counter(VIOLATIONS), 0);
}
