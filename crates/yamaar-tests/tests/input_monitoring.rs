//! Input monitoring: an armed audio track with the monitor switch on lets the player hear the live input through the
//! track's strip (inserts, fader, pan), while stopped as well as while playing, and never in an export.
mod common;
use common::*;
use yamaar_audio_io::{AudioCallback, LiveEngine};
use yamaar_engine::{render_project, MemorySources, RenderSettings, Renderer};
use yamaar_model::Project;

const N: usize = 256;

fn project(armed: bool, monitor: bool) -> (Project, MemorySources) {
    let src = sine(220.0, 0.25, 4800, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1.0);
    p.tracks[1].armed = armed;
    p.tracks[1].monitor_input = monitor;
    (p, srcs)
}

fn renderer(p: &Project, srcs: &MemorySources, inputs: usize) -> Renderer<'static> {
    let mut r = Renderer::new_shared(
        p,
        srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    r.enable_monitoring(p, inputs);
    r
}

fn ramp(from: usize) -> Vec<f32> {
    (from..from + N)
        .map(|i| (i as f32 * 0.001).sin() * 0.5)
        .collect()
}

#[test]
fn stopped_transport_hears_only_the_input_through_fader_and_pan() {
    let (mut p, srcs) = project(true, true);
    p.tracks[1].volume = 0.5;
    p.tracks[1].pan = 0.5;
    p.tracks[1].input_stereo = true;
    let mut r = renderer(&p, &srcs, 2);
    assert!(r.has_monitoring());
    let (inl, inr) = (ramp(0), ramp(7));
    let (mut l, mut rr) = (vec![0.0; N], vec![0.0; N]);
    r.render_live(0, N, &[&inl, &inr], false, &mut l, &mut rr);
    let far = (0.5f32 * std::f32::consts::FRAC_PI_2).cos() * 0.5;
    for i in (0..N).step_by(13) {
        assert!((l[i] - inl[i] * far).abs() < 1e-7, "left at {i}");
        assert!((rr[i] - inr[i] * 0.5).abs() < 1e-7, "right at {i}");
    }
}

#[test]
fn a_mono_input_is_heard_on_both_sides() {
    let (mut p, srcs) = project(true, true);
    p.tracks[1].input_channel = 1;
    let mut r = renderer(&p, &srcs, 2);
    let (inl, inr) = (vec![0.9; N], ramp(0));
    let (mut l, mut rr) = (vec![0.0; N], vec![0.0; N]);
    r.render_live(0, N, &[&inl, &inr], false, &mut l, &mut rr);
    assert_eq!(l, inr, "channel 2 is what this track listens to");
    assert_eq!(rr, inr);
}

#[test]
fn playing_adds_the_input_to_the_clips() {
    let (p, srcs) = project(true, true);
    let mut r = renderer(&p, &srcs, 2);
    let (inl, inr) = (ramp(0), ramp(0));
    let (mut a, mut b) = (vec![0.0; N], vec![0.0; N]);
    let (mut c, mut d) = (vec![0.0; N], vec![0.0; N]);
    r.render_live(100, N, &[&inl, &inr], true, &mut a, &mut b);
    r.render_chunk(100, N, &mut c, &mut d);
    for i in 0..N {
        assert!((a[i] - c[i] - inl[i]).abs() < 1e-6, "clip + input at {i}");
    }
}

#[test]
fn nothing_is_heard_unless_armed_and_monitored() {
    for (armed, monitor) in [(false, true), (true, false), (false, false)] {
        let (p, srcs) = project(armed, monitor);
        let mut r = renderer(&p, &srcs, 2);
        assert!(!r.has_monitoring(), "armed={armed} monitor={monitor}");
        let inl = ramp(0);
        let (mut l, mut rr) = (vec![1.0; N], vec![1.0; N]);
        r.render_live(0, N, &[&inl, &inl], false, &mut l, &mut rr);
        assert!(l.iter().chain(&rr).all(|x| *x == 0.0));
    }
}

#[test]
fn an_export_never_contains_the_input() {
    let (p, srcs) = project(true, true);
    let with = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    let (q, _) = project(false, false);
    let without = render_project(
        &q,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert_eq!(with.audio.channels, without.audio.channels);
}

fn run(eng: &mut LiveEngine, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    eng.process(&mut out, 2);
    out
}

#[test]
fn the_live_engine_plays_the_ring_while_stopped_and_while_playing() {
    let (p, srcs) = project(true, true);
    let (mut eng, ctl) = LiveEngine::new(Some(renderer(&p, &srcs, 2)), FS);
    ctl.monitor.set_prefill(0);
    let input: Vec<f32> = ramp(0).iter().flat_map(|x| [*x, *x]).collect();
    ctl.monitor.push(&input, 2);
    let out = run(&mut eng, N);
    for i in (0..N).step_by(11) {
        assert!(
            (out[i * 2] - input[i * 2]).abs() < 1e-6,
            "stopped, left {i}"
        );
        assert!(
            (out[i * 2 + 1] - input[i * 2]).abs() < 1e-6,
            "stopped, right {i}"
        );
    }
    ctl.transport.play();
    ctl.monitor.push(&input, 2);
    let out = run(&mut eng, N);
    let late: f32 = out[N..].iter().map(|x| x.abs()).sum(); // after the 5 ms fade-in the clip is audible too
    let only_input: f32 = input[N..].iter().map(|x| x.abs()).sum();
    assert!(
        late > only_input,
        "clip and input together are louder than the input alone"
    );
}

#[test]
fn a_renderer_swapped_in_later_starts_the_monitoring() {
    let (p, srcs) = project(true, false);
    let (mut eng, ctl) = LiveEngine::new(Some(renderer(&p, &srcs, 2)), FS);
    ctl.monitor.set_prefill(0);
    let input: Vec<f32> = ramp(0).iter().flat_map(|x| [*x, *x]).collect();
    ctl.monitor.push(&input, 2);
    assert!(
        run(&mut eng, N).iter().all(|x| *x == 0.0),
        "monitor switch is off"
    );
    let (mut q, _) = project(true, true);
    q.id = p.id.clone();
    ctl.swap.submit(renderer(&q, &srcs, 2));
    ctl.monitor.clear(); // what piled up while nobody listened
    ctl.monitor.push(&input, 2);
    assert!(
        run(&mut eng, N).iter().any(|x| *x != 0.0),
        "switch turned on"
    );
}
