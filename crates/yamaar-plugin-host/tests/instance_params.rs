//! CP09b step 4: parameter discovery, conversion, host -> plug-in changes (latest value, sample-accurate points), plug-in ->
//! host notifications (editor edits, output parameters, restart flags). Against the fixture plug-in (our own code).
mod common;
use common::*;
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

const GAIN: u32 = 100;
const BYPASS: u32 = 101;
const LEVEL: u32 = 102;

fn create(f: &Fixture, name: &str) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    i.prepare(&settings()).unwrap();
    i
}

/// One mono-valued block (every input sample `x`), returns the left output channel.
fn block(i: &mut Instance, x: f32, n: usize) -> Vec<f32> {
    let input = vec![x; n];
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    i.process(&mut Block {
        input: &[&input, &input],
        output: &mut outs,
        transport: Transport::default(),
    })
    .unwrap();
    l
}

fn edits(i: &Instance) -> Vec<(u32, f64)> {
    let mut v = Vec::new();
    i.poll_plugin_edits(|id, x| v.push((id, x)));
    v
}

#[test]
fn parameters_are_discovered_with_ids_names_defaults_and_flags() {
    let f = Fixture::new("par_discover");
    let i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    let p = i.parameters();
    assert_eq!(
        p.iter().map(|p| p.id).collect::<Vec<_>>(),
        [GAIN, BYPASS, LEVEL]
    );
    assert_eq!(
        (
            p[0].title.as_str(),
            p[0].short_title.as_str(),
            p[0].units.as_str()
        ),
        ("Gain", "Gain", "x")
    );
    assert_eq!((p[0].default_normalized, p[0].step_count), (0.25, 0));
    assert!(p[0].can_automate() && !p[0].read_only() && !p[0].is_bypass());
    assert!(p[1].is_bypass() && p[1].can_automate() && p[1].step_count == 1);
    assert!(p[2].read_only() && !p[2].can_automate());
    assert_eq!(i.parameter(BYPASS).unwrap().title, "Bypass");
    assert!(i.parameter(7).is_none());
    // ids are stable: a second instance reports the same
    let j = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(i.parameters(), j.parameters());
    // the Synth has exactly four parameters (CP09e: bend, mod wheel, pressure; CP09l: the program selector); the Latency plug-in
    // has one (its delay)
    let synth = Instance::create(&f.module, &f.cid("YamAar Test Synth")).unwrap();
    assert_eq!(
        synth.parameters().iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![300, 301, 302, 303]
    );
    let prog = synth.parameter(303).unwrap();
    assert!(prog.is_program_change() && prog.step_count == 4 && prog.can_automate());
    let lat = Instance::create(&f.module, &f.cid("YamAar Test Latency")).unwrap();
    assert_eq!(
        lat.parameters().iter().map(|p| p.id).collect::<Vec<_>>(),
        [200]
    );
}

#[test]
fn normalized_and_plain_values_and_text() {
    let f = Fixture::new("par_convert");
    let i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(i.normalized_to_plain(GAIN, 0.25), Some(0.5));
    assert_eq!(i.plain_to_normalized(GAIN, 1.0), Some(0.5));
    assert_eq!(i.value_string(GAIN, 0.25).as_deref(), Some("0.50 x"));
    assert_eq!(i.value_string(BYPASS, 1.0).as_deref(), Some("On"));
    assert_eq!(i.value_string(BYPASS, 0.0).as_deref(), Some("Off"));
    assert_eq!(
        (i.normalized_to_plain(7, 0.5), i.value_string(7, 0.5)),
        (None, None)
    );
}

#[test]
fn controller_values_are_read_and_set_with_limits() {
    let f = Fixture::new("par_set");
    let mut i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(i.get_normalized(GAIN), Some(0.25));
    i.set_normalized(GAIN, 0.5).unwrap();
    assert_eq!(i.get_normalized(GAIN), Some(0.5));
    i.set_normalized(GAIN, 1.5).unwrap();
    assert_eq!(i.get_normalized(GAIN), Some(1.0), "limited to 0..1");
    assert!(i.set_normalized(GAIN, f64::NAN).is_err());
    assert!(i.set_normalized(7, 0.5).is_err(), "unknown id");
    assert!(
        i.set_normalized(LEVEL, 0.5).is_err(),
        "the plug-in refuses a read-only parameter"
    );
    assert_eq!(i.get_normalized(7), None);
}

#[test]
fn a_value_from_any_thread_reaches_the_processor_in_the_next_block() {
    let f = Fixture::new("par_sender");
    let mut i = create(&f, "YamAar Test Gain");
    assert_eq!(block(&mut i, 1.0, 8), vec![0.5; 8]);
    let sender = i.param_sender();
    std::thread::spawn(move || assert!(sender.set_normalized(GAIN, 0.5)))
        .join()
        .unwrap();
    assert_eq!(block(&mut i, 1.0, 8), vec![1.0; 8]);
    assert_eq!(block(&mut i, 1.0, 8), vec![1.0; 8], "it stays");
    assert!(
        !i.param_sender().set_normalized(7, 0.5)
            && !i.param_sender().set_normalized(GAIN, f64::NAN)
    );
    i.set_normalized(GAIN, 1.0).unwrap(); // control thread: controller and processor
    assert_eq!(block(&mut i, 1.0, 8), vec![2.0; 8]);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn explicit_points_change_the_value_at_the_right_frame() {
    let f = Fixture::new("par_points");
    let mut i = create(&f, "YamAar Test Gain");
    assert!(i.queue_param_point(GAIN, 32, 0.5));
    let out = block(&mut i, 1.0, 64);
    assert!(
        out[..32].iter().all(|v| *v == 0.5) && out[32..].iter().all(|v| *v == 1.0),
        "{out:?}"
    );
    assert_eq!(
        block(&mut i, 1.0, 8),
        vec![1.0; 8],
        "the value was kept after the block"
    );
    // several points in one block
    assert!(
        i.queue_param_point(GAIN, 0, 0.25)
            && i.queue_param_point(GAIN, 10, 0.5)
            && i.queue_param_point(GAIN, 20, 1.0)
    );
    let out = block(&mut i, 1.0, 30);
    assert_eq!(
        (out[0], out[9], out[10], out[19], out[20], out[29]),
        (0.5, 0.5, 1.0, 1.0, 2.0, 2.0)
    );
}

#[test]
fn automation_wins_over_a_pending_manual_value_and_bad_points_are_refused() {
    let f = Fixture::new("par_wins");
    let mut i = create(&f, "YamAar Test Gain");
    i.param_sender().set_normalized(GAIN, 1.0); // would be gain 2.0
    assert!(i.queue_param_point(GAIN, 16, 0.5));
    let out = block(&mut i, 1.0, 32);
    assert!(
        out[..16].iter().all(|v| *v == 0.5) && out[16..].iter().all(|v| *v == 1.0),
        "{out:?}"
    );

    assert!(i.queue_param_point(GAIN, 10, 0.5));
    assert!(!i.queue_param_point(GAIN, 5, 0.5), "backwards");
    assert!(!i.queue_param_point(7, 0, 0.5), "unknown id");
    assert!(
        !i.queue_param_point(GAIN, 512, 0.5),
        "not inside the block size"
    );
    assert!(!i.queue_param_point(GAIN, 11, f64::NAN));
    // a queue holds 64 points (CP09k: 16 before); the point at 10 is the first of them
    for k in 0..63 {
        assert!(i.queue_param_point(GAIN, 11 + k, 0.5), "point {k}");
    }
    assert!(
        !i.queue_param_point(GAIN, 100, 0.5),
        "a queue holds 64 points"
    );
    block(&mut i, 1.0, 8);
    assert!(i.queue_param_point(GAIN, 0, 0.5), "cleared after the block");
}

#[test]
fn the_plugins_bypass_switch_passes_audio_through() {
    let f = Fixture::new("par_bypass");
    let mut i = create(&f, "YamAar Test Gain");
    i.param_sender().set_normalized(BYPASS, 1.0);
    assert_eq!(block(&mut i, 0.8, 4), vec![0.8; 4]);
    i.param_sender().set_normalized(BYPASS, 0.0);
    assert_eq!(block(&mut i, 0.8, 4), vec![0.4; 4]);
}

#[test]
fn an_edit_in_the_plugins_editor_reaches_the_host_and_the_processor() {
    let f = Fixture::new("par_editor");
    let mut i = create(&f, "YamAar Test Gain");
    assert_eq!(f.editor_edit(GAIN, 0.5), 0);
    assert_eq!(edits(&i), vec![(GAIN, 0.5)]);
    assert!(edits(&i).is_empty(), "each notification once");
    assert_eq!(
        block(&mut i, 1.0, 4),
        vec![1.0; 4],
        "the processor was told too"
    );
    assert_eq!(
        edits(&i),
        vec![(LEVEL, 1.0)],
        "only the output level of that block"
    );
    assert_ne!(f.editor_edit(7, 0.5), 0, "an unknown id is refused");
    // only the newest value of a parameter is kept
    f.editor_edit(GAIN, 0.1);
    f.editor_edit(GAIN, 0.2);
    assert_eq!(edits(&i), vec![(GAIN, 0.2)]);
}

#[test]
fn output_parameters_written_during_processing_reach_the_host() {
    let f = Fixture::new("par_output");
    let mut i = create(&f, "YamAar Test Gain");
    block(&mut i, 0.8, 16);
    let e = edits(&i);
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].0, LEVEL);
    assert!(
        (e[0].1 - 0.4).abs() < 1e-6,
        "peak of the output: {}",
        e[0].1
    );
}

#[test]
fn restart_flags_are_kept_until_taken() {
    let f = Fixture::new("par_restart");
    let i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(i.take_restart_flags(), 0);
    f.editor_restart(8);
    f.editor_restart(4);
    assert_eq!(i.take_restart_flags(), 12);
    assert_eq!(i.take_restart_flags(), 0);
}

#[test]
fn the_handler_is_taken_back_before_shutdown() {
    let f = Fixture::new("par_handler");
    let i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    assert_eq!(f.editor_edit(GAIN, 0.5), 0);
    drop(i);
    assert_eq!(
        f.editor_edit(GAIN, 0.5),
        -100,
        "the plug-in no longer holds the host's handler"
    );
    assert_eq!((f.counter(LIVE), f.counter(VIOLATIONS)), (0, 0));
}

#[test]
fn a_plugin_without_a_controller_parameter_list_refuses_values() {
    let f = Fixture::new("par_none");
    let mut i = create(&f, "YamAar Test Synth");
    assert!(!i.param_sender().set_normalized(GAIN, 0.5));
    assert!(i.set_normalized(GAIN, 0.5).is_err());
    assert!(!i.queue_param_point(GAIN, 0, 0.5));
}
