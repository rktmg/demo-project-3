//! CP09f: plug-ins in a separate worker process. Everything is real: our fixture module in a `.vst3` bundle, the real worker
//! binary, a real shared-memory file, real signals (SIGKILL / SIGSTOP). NOT third-party plug-ins; Linux only.
mod common;
use common::*;
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_engine::ParamPoint;
use yamaar_plugin_engine::{
    Backend, LocalProcessor, PluginProcessor, RemoteProcessor, RemoteSettings, StartError,
};
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;
use yamaar_plugin_host::vst3::process::Transport;

const BLOCK: usize = 256;

fn uid(b: &[u8; 16]) -> [u8; 16] {
    *b
}

fn settings_for(name: &str, id: &[u8; 16]) -> RemoteSettings {
    let b = bundle(&test_dir(&format!("{name}-b")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, uid(id), FS, 1024);
    s.hang_timeout = Duration::from_millis(600);
    s.command_timeout = Duration::from_secs(5);
    s
}

fn remote(name: &str) -> RemoteProcessor {
    RemoteProcessor::create(settings_for(name, b"YamAarTestGain01"), "Gain", false).unwrap()
}

/// Feeds `input` through `p` in real-time-like blocks (a short pause each, so the worker is never starved by the test).
fn run(p: &mut dyn PluginProcessor, input: &[f32]) -> Vec<f32> {
    let mut out = Vec::new();
    for c in input.chunks(BLOCK) {
        let (mut l, mut r) = (c.to_vec(), c.to_vec());
        let _ = p.process(&mut l, &mut r, Transport::default(), &[], &[]);
        out.extend_from_slice(&l);
        std::thread::sleep(Duration::from_millis(3));
    }
    out
}

fn signal(n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f32 * 0.02).sin() * 0.5).collect()
}

fn local(name: &str, id: &[u8; 16]) -> LocalProcessor {
    let b = bundle(&test_dir(&format!("{name}-lb")), "Fixture");
    let m = std::sync::Arc::new(Module::load(&b).unwrap());
    LocalProcessor::create(
        &m,
        id,
        "Gain",
        false,
        &ProcessSettings {
            sample_rate: FS as f64,
            max_block: 1024,
            offline: false,
        },
    )
    .unwrap()
}

#[test]
fn remote_output_equals_in_process_output_delayed_by_the_reported_delay() {
    let mut rp = remote("eq");
    let mut lp = local("eq", b"YamAarTestGain01");
    let delay = (rp.latency() - lp.latency()) as usize;
    assert_eq!(
        delay, 1024,
        "the pipeline delay is part of the reported latency"
    );
    let input = signal(BLOCK * 40);
    let a = run(&mut rp, &input);
    let b = run(&mut lp, &input);
    for i in 0..delay {
        assert_eq!(a[i], 0.0, "silence while the pipeline fills (frame {i})");
    }
    for i in delay..a.len() {
        assert!(
            (a[i] - b[i - delay]).abs() < 1e-6,
            "frame {i}: {} vs {}",
            a[i],
            b[i - delay]
        );
    }
    let st = rp.backend_stats().unwrap();
    assert!(st.alive && st.underruns == 0 && st.saturated == 0, "{st:?}");
    assert!(rp.isolation().contains("out-of-process"));
}

#[test]
fn an_impulse_arrives_exactly_latency_frames_later() {
    let mut rp = remote("imp");
    let mut input = vec![0.0f32; BLOCK * 20];
    input[300] = 1.0;
    let out = run(&mut rp, &input);
    let hits: Vec<usize> = out
        .iter()
        .enumerate()
        .filter(|(_, x)| x.abs() > 0.1)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(hits, vec![300 + rp.latency() as usize]);
    assert!((out[hits[0]] - 0.5).abs() < 1e-6, "default gain 0.5");
}

#[test]
fn parameters_state_and_plugin_values_work_across_the_process_boundary() {
    let mut rp = remote("par");
    assert!(rp
        .parameters()
        .iter()
        .any(|d| d.id == P_GAIN && d.title == "Gain"));
    // the controller's value follows what the in-process host reports for the same operations (a posted value reaches the
    // processor, not necessarily the controller): compare both backends step by step
    let mut lp = local("par", b"YamAarTestGain01");
    assert_eq!(rp.get_normalized(P_GAIN), Some(0.25));
    assert_eq!(rp.get_normalized(P_GAIN), lp.get_normalized(P_GAIN));
    // through the lock-free handle (what the UI / automation use)
    assert!(rp.param_handle().set_normalized(P_GAIN, 0.5));
    let out = run(&mut rp, &signal(BLOCK * 12));
    let src = signal(BLOCK * 12);
    let d = rp.latency() as usize;
    for i in (d + 100)..out.len() {
        assert!((out[i] - src[i - d]).abs() < 1e-5, "gain 1.0 at frame {i}");
    }
    lp.param_handle().set_normalized(P_GAIN, 0.5);
    run(&mut lp, &signal(BLOCK * 12));
    assert_eq!(rp.get_normalized(P_GAIN), lp.get_normalized(P_GAIN));
    // an automation point
    let (mut l, mut r) = (vec![0.5f32; BLOCK], vec![0.5f32; BLOCK]);
    let _ = rp.process(
        &mut l,
        &mut r,
        Transport::default(),
        &[],
        &[ParamPoint {
            id: P_GAIN,
            offset: 0,
            value: 0.125,
        }],
    );
    std::thread::sleep(Duration::from_millis(50));
    let (mut l2, mut r2) = (vec![0.5f32; BLOCK], vec![0.5f32; BLOCK]);
    let _ = lp.process(
        &mut l2,
        &mut r2,
        Transport::default(),
        &[],
        &[ParamPoint {
            id: P_GAIN,
            offset: 0,
            value: 0.125,
        }],
    );
    assert_eq!(rp.get_normalized(P_GAIN), lp.get_normalized(P_GAIN));
    // state round trip: the saved state of both backends restores the same controller value
    let s = rp.save_state().unwrap();
    let sl = lp.save_state().unwrap();
    assert_eq!(
        s.component, sl.component,
        "same plug-in state bytes in both backends"
    );
    rp.param_handle().set_normalized(P_GAIN, 0.9);
    run(&mut rp, &signal(BLOCK * 4));
    rp.load_state(&s).unwrap();
    lp.load_state(&sl).unwrap();
    assert_eq!(rp.get_normalized(P_GAIN), lp.get_normalized(P_GAIN));
    // bad input is an error, not a crash
    let (mut l, mut r) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
    assert!(rp
        .process(&mut l, &mut r, Transport::default(), &[], &[])
        .is_err());
    assert_eq!(rp.get_normalized(99999), None);
}

#[test]
fn a_killed_worker_does_not_stop_the_host_and_restart_restores_state_and_values() {
    let mut rp = remote("kill");
    rp.param_handle().set_normalized(P_GAIN, 0.5);
    run(&mut rp, &signal(BLOCK * 8));
    let saved = rp.save_state().unwrap(); // gain 1.0
    let pid = rp.backend_stats().unwrap().worker_pid;
    kill(pid, "-KILL");
    // the audio side keeps being called and never blocks: bounded time, silence at the end
    let t0 = Instant::now();
    let out = run(&mut rp, &signal(BLOCK * 40));
    assert!(
        t0.elapsed() < Duration::from_secs(3),
        "the audio path must not wait for a dead worker"
    );
    assert!(
        out[out.len() - BLOCK..].iter().all(|x| *x == 0.0),
        "silence once the pipeline has drained"
    );
    // the control side notices
    let why = {
        let t = Instant::now();
        loop {
            if let Some(w) = rp.poll_health() {
                break w;
            }
            assert!(t.elapsed() < Duration::from_secs(2), "death not noticed");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(why.contains("ended unexpectedly"), "{why}");
    assert!(rp.poll_health().is_none(), "reported once");
    assert!(!rp.backend_stats().unwrap().alive);
    assert!(rp.take_problem());
    let (mut l, mut r) = (vec![0.3f32; BLOCK], vec![0.3f32; BLOCK]);
    assert!(rp
        .process(&mut l, &mut r, Transport::default(), &[], &[])
        .is_err());
    assert!(
        l.iter().all(|x| *x == 0.0),
        "a lost plug-in is silent, never another processor"
    );
    assert!(rp.save_state().is_err() || rp.lost_reason().is_some());
    // restart: a NEW process, last saved state restored
    rp.restart().unwrap();
    let st = rp.backend_stats().unwrap();
    assert!(
        st.alive && st.restarts == 1 && st.worker_pid != pid,
        "{st:?}"
    );
    let src = signal(BLOCK * 14);
    let out = run(&mut rp, &src);
    let d = rp.latency() as usize;
    for i in (d + 50)..out.len() {
        assert!(
            (out[i] - src[i - d]).abs() < 1e-5,
            "restored gain 1.0 at {i}"
        );
    }
    let _ = saved;
}

#[test]
fn a_stopped_worker_is_detected_as_hung_ended_and_replaced_on_restart() {
    let mut rp = remote("hang");
    run(&mut rp, &signal(BLOCK * 6));
    let pid = rp.backend_stats().unwrap().worker_pid;
    assert!(rp.poll_health().is_none());
    kill(pid, "-STOP");
    let t = Instant::now();
    // the audio side is not blocked while the worker is frozen (it just runs out of output)
    let t0 = Instant::now();
    let _ = run(&mut rp, &signal(BLOCK * 30));
    assert!(t0.elapsed() < Duration::from_secs(3));
    let st = rp.backend_stats().unwrap();
    assert!(st.saturated > 0 || st.underruns > 0, "{st:?}");
    let why = loop {
        if let Some(w) = rp.poll_health() {
            break w;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "hang not detected");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(why.contains("stopped responding"), "{why}");
    rp.restart().unwrap();
    assert!(rp.backend_stats().unwrap().alive);
    let out = run(&mut rp, &signal(BLOCK * 12));
    assert!(out.iter().any(|x| x.abs() > 0.05), "audio flows again");
}

#[test]
fn a_worker_that_cannot_open_the_plugin_is_an_error_not_a_fallback() {
    let mut s = settings_for("bad", b"NoSuchClassAtAll");
    let e = RemoteProcessor::create(s.clone(), "x", false)
        .err()
        .unwrap();
    assert!(e.contains("could not open the plug-in"), "{e}");
    s = settings_for("bad2", b"YamAarTestGain01");
    s.worker = "/nonexistent/yamaar-plugin-worker".into();
    let e = RemoteProcessor::create(s, "x", false).err().unwrap();
    assert!(e.contains("cannot start"), "{e}");
}

#[test]
fn dropping_the_processor_ends_the_worker() {
    let rp = remote("drop");
    let pid = rp.backend_stats().unwrap().worker_pid;
    assert!(alive(pid));
    drop(rp);
    let t = Instant::now();
    while alive(pid) {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "the worker is still running"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn through_the_registry_the_mixer_output_matches_in_process_and_a_killed_worker_is_reported_and_reactivated(
) {
    let src: Vec<f32> = (0..30000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    let render = |reg: &std::sync::Arc<yamaar_plugin_engine::PluginRegistry>, chunks: usize| {
        let mut p = base_project();
        audio_track(&mut p, 1, "a", 8.0);
        track_mut(&mut p, 1)
            .effects
            .push(new_fx(reg, 1, &gain_uid()));
        let srcs = sources("a", stereo(src.clone(), src.clone()));
        let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
        let mut out = Vec::new();
        for c in 0..chunks {
            r.render_chunk(c as i64 * 1024, 1024, &mut l, &mut rr);
            out.extend_from_slice(&l);
            std::thread::sleep(Duration::from_millis(8));
        }
        (r, out)
    };
    let (reg_a, _) = registry("regA");
    let (_ra, a) = render(&reg_a, 24);
    // A real-time pipeline can run dry when the machine is starved; such a run says nothing about correctness, so it is
    // repeated (up to 4 times) and the number of attempts is not hidden: every attempt that had under-runs is reported.
    let mut attempt = 0;
    let (reg_b, rb, b) = loop {
        attempt += 1;
        let (reg_b, _) = registry(&format!("regB{attempt}"));
        reg_b.set_backend(Backend::OutOfProcess { worker: worker() });
        let (rb, b) = render(&reg_b, 24);
        let st = reg_b.report((1, 1)).unwrap().backend.unwrap();
        if st.underruns == 0 && st.saturated == 0 {
            break (reg_b, rb, b);
        }
        eprintln!(
            "attempt {attempt}: {} under-runs, {} saturated (machine busy); repeating",
            st.underruns, st.saturated
        );
        assert!(attempt < 4, "the pipeline ran dry in every attempt");
    };
    // the mixer compensates the reported latency, so both backends line up with the timeline
    let mut worst = 0.0f32;
    for i in 2048..a.len() {
        worst = worst.max((a[i] - b[i]).abs());
    }
    assert!(
        worst < 1e-5,
        "in-process and out-of-process outputs differ by {worst}"
    );
    let rep = reg_b.report((1, 1)).unwrap();
    assert!(
        rep.isolation.contains("out-of-process"),
        "{}",
        rep.isolation
    );
    assert_eq!(
        reg_a.report((1, 1)).unwrap().isolation,
        "in-process (a crash in the plug-in ends the application)"
    );
    let st = rep.backend.unwrap();
    assert!(st.alive && st.delay_frames == 1024);
    // crash it while the project is playing
    kill(st.worker_pid, "-KILL");
    let t = Instant::now();
    let mut rb = rb;
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let mut c = 24i64;
    let faulted = loop {
        rb.render_chunk(c * 1024, 1024, &mut l, &mut rr);
        c += 1;
        let _ = reg_b.service();
        if reg_b.report((1, 1)).unwrap().faulted {
            break true;
        }
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "the dead worker was not noticed"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(faulted);
    let msgs = reg_b.take_messages();
    assert!(
        msgs.iter()
            .any(|m| m.text.contains("worker")
                && matches!(m.level, yamaar_plugin_engine::Level::Error)),
        "{msgs:?}"
    );
    // reactivate = new worker
    reg_b.reactivate((1, 1)).unwrap();
    let rep = reg_b.report((1, 1)).unwrap();
    assert!(!rep.faulted && rep.backend.unwrap().restarts == 1);
    let mut energy = 0.0f32;
    for _ in 0..16 {
        rb.render_chunk(c * 1024, 1024, &mut l, &mut rr);
        c += 1;
        energy += l.iter().map(|x| x.abs()).sum::<f32>();
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(energy > 1.0, "audio flows through the new worker");
}

/// CP09j: a value the host sent to the processor reaches the edit controller only through `sync_controller`; the worker
/// does it for the out-of-process backend, with the same result as in-process.
#[test]
fn sync_controller_makes_the_plugins_controller_agree_across_the_process_boundary() {
    let mut rp = remote("sync");
    let mut lp = local("sync", b"YamAarTestGain01");
    assert_eq!(rp.get_normalized(P_GAIN), Some(0.25));
    // the lock-free post alone leaves the controller where it was (this is why the sync exists)
    rp.param_handle().set_normalized(P_GAIN, 0.75);
    lp.param_handle().set_normalized(P_GAIN, 0.75);
    run(&mut rp, &signal(BLOCK * 4));
    run(&mut lp, &signal(BLOCK * 4));
    assert_eq!(rp.get_normalized(P_GAIN), Some(0.25));
    assert_eq!(lp.get_normalized(P_GAIN), Some(0.25));
    // after the sync both controllers hold it
    rp.sync_controller(P_GAIN, 0.75).unwrap();
    lp.sync_controller(P_GAIN, 0.75).unwrap();
    assert_eq!(rp.get_normalized(P_GAIN), Some(0.75));
    assert_eq!(lp.get_normalized(P_GAIN), Some(0.75));
    // unknown parameters and numbers that are no numbers are refused by both
    assert!(rp.sync_controller(99999, 0.5).is_err());
    assert!(lp.sync_controller(99999, 0.5).is_err());
    assert!(rp.sync_controller(P_GAIN, f64::NAN).is_err());
    // the worker still answers after a refusal
    assert_eq!(rp.get_normalized(P_GAIN), Some(0.75));
}

/// CP09k: lane breakpoints reach an out-of-process plug-in at their exact frames too (points travel through shared memory).
#[test]
fn hosted_lane_breakpoints_keep_their_exact_frames_across_the_process_boundary() {
    let rate = settings(0.0).sample_rate as f64;
    let jumps: [i64; 3] = [5003, 7777, 9001];
    let lane_for = |p: &mut yamaar_model::Project| {
        let mk = |f: i64, v: f64| {
            let mut pt = yamaar_core::Obj::new();
            pt.set(
                "beat",
                yamaar_core::Value::Num(f as f64 / rate * 120.0 / 60.0),
            );
            pt.set("value", yamaar_core::Value::Num(v));
            pt.set("curve", yamaar_core::Value::Str("hold".into()));
            yamaar_core::Value::Obj(pt)
        };
        let mut pts = vec![mk(0, 0.25)];
        for (i, f) in jumps.iter().enumerate() {
            pts.push(mk(*f, if i % 2 == 0 { 0.5 } else { 0.25 }));
        }
        let mut lane = yamaar_core::Obj::new();
        lane.set("paramId", yamaar_core::Value::Num(P_GAIN as f64));
        lane.set("points", yamaar_core::Value::Arr(pts));
        track_mut(p, 1).effects[0].raw.set(
            "automation",
            yamaar_core::Value::Arr(vec![yamaar_core::Value::Obj(lane)]),
        );
    };
    let render = |reg: &std::sync::Arc<yamaar_plugin_engine::PluginRegistry>| {
        let mut p = base_project();
        audio_track(&mut p, 1, "a", 8.0);
        track_mut(&mut p, 1)
            .effects
            .push(new_fx(reg, 1, &gain_uid()));
        lane_for(&mut p);
        let srcs = sources("a", stereo(vec![0.5; 30000], vec![0.5; 30000]));
        let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
        let mut out = Vec::new();
        for c in 0..14 {
            r.render_chunk(c * 1024, 1024, &mut l, &mut rr);
            out.extend_from_slice(&l);
            std::thread::sleep(Duration::from_millis(8));
        }
        out
    };
    let (reg_a, _) = registry("bpA");
    let a = render(&reg_a);
    let mut attempt = 0;
    let b = loop {
        attempt += 1;
        let (reg_b, _) = registry(&format!("bpB{attempt}"));
        reg_b.set_backend(Backend::OutOfProcess { worker: worker() });
        let b = render(&reg_b);
        let st = reg_b.report((1, 1)).unwrap().backend.unwrap();
        if st.underruns == 0 && st.saturated == 0 {
            break b;
        }
        eprintln!("attempt {attempt}: pipeline ran dry (machine busy); repeating");
        assert!(attempt < 4, "the pipeline ran dry in every attempt");
    };
    // DC 0.5 through the gain fixture: the output equals the normalised lane value (gain = value x 2)
    for (name, o) in [("in-process", &a), ("out-of-process", &b)] {
        let mut before = 0.25f32;
        for (i, j) in jumps.iter().enumerate() {
            let j = *j as usize;
            let after = if i % 2 == 0 { 0.5f32 } else { 0.25 };
            assert!(
                (o[j - 1] - before).abs() < 1e-5,
                "{name}: frame {} = {} (want {before})",
                j - 1,
                o[j - 1]
            );
            assert!(
                (o[j] - after).abs() < 1e-5,
                "{name}: jump {i} at frame {j} = {} (want {after})",
                o[j]
            );
            assert!((o[j + 40] - after).abs() < 1e-5, "{name}: after jump {i}");
            before = after;
        }
    }
}

/// Campaign 9: shutting down while the worker is frozen (SIGSTOP, so it never sees the stop request) must still end it, and
/// quickly, and must leave no process behind. REAL process and signals (Linux); a fixture plug-in, not a third-party one.
#[test]
fn dropping_a_frozen_worker_kills_it_within_a_bounded_time_and_leaves_nothing_behind() {
    let mut rp = remote("dropstop");
    run(&mut rp, &signal(BLOCK * 6));
    let pid = rp.backend_stats().unwrap().worker_pid;
    kill(pid, "-STOP");
    let t = Instant::now();
    drop(rp);
    assert!(
        t.elapsed() < Duration::from_millis(1500),
        "the shutdown waited {:?} for a frozen worker",
        t.elapsed()
    );
    let gone = Instant::now();
    while alive(pid) {
        assert!(
            gone.elapsed() < Duration::from_secs(3),
            "the frozen worker is still there"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Campaign 9: dropping while audio is flowing (the transport "playing") ends the worker too.
#[test]
fn dropping_in_the_middle_of_playback_ends_the_worker() {
    let mut rp = remote("dropplay");
    let pid = rp.backend_stats().unwrap().worker_pid;
    let _ = run(&mut rp, &signal(BLOCK * 20));
    // a block is submitted and not yet collected when the drop comes
    let (mut l, mut r) = (vec![0.1f32; BLOCK], vec![0.1f32; BLOCK]);
    let _ = rp.process(&mut l, &mut r, Transport::default(), &[], &[]);
    drop(rp);
    let t = Instant::now();
    while alive(pid) {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "the worker is still running"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Campaign 9: the shared-memory file of a processor exists only while it is needed: it is unlinked once both sides have it
/// mapped, so neither a clean drop nor a killed worker leaves a `yamaar-link-<our pid>-*` file behind.
#[test]
fn no_shared_memory_file_is_left_behind_after_a_clean_drop_or_a_killed_worker() {
    fn leftovers() -> usize {
        let me = format!("yamaar-link-{}-", std::process::id());
        ["/dev/shm", &std::env::temp_dir().to_string_lossy()]
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|r| r.filter_map(|e| e.ok()))
            .filter(|e| e.file_name().to_string_lossy().starts_with(&me))
            .count()
    }
    let mut a = remote("shm-a");
    let b = remote("shm-b");
    run(&mut a, &signal(BLOCK * 4));
    assert_eq!(leftovers(), 0, "while running");
    kill(b.backend_stats().unwrap().worker_pid, "-KILL");
    std::thread::sleep(Duration::from_millis(100));
    drop(a);
    drop(b);
    assert_eq!(leftovers(), 0, "after a clean drop and a killed worker");
}

/// CP09f: a worker that goes down **while the plug-in is in use** must be recorded, not only reported in the window: the
/// bundle becomes a suspect in the saved scan list, so the plug-in manager lists it under Problems and the user has a way
/// back. The record must name that bundle alone, and the project must keep the plug-in's settings.
#[test]
fn a_worker_that_dies_in_use_makes_its_bundle_a_suspect_and_leaves_everything_else_alone() {
    use yamaar_plugin_sandbox::store::{Store, TAG_CRASHED, TAG_OK};
    let (reg, cfg) = registry("crash-mark");
    reg.set_backend(Backend::OutOfProcess { worker: worker() });
    // a second bundle nobody touches: its entry must come through the crash unchanged
    let mut store = Store::load(&cfg).0;
    let bundle = store.entries[0].path.clone();
    let mut other = store.entries[0].clone();
    other.path = format!("{bundle}-other");
    other.detail = "untouched".into();
    store.update(&cfg, |s| s.put_scan(other.clone())).unwrap();
    reg.with_catalog(|c| c.refresh());

    let src: Vec<f32> = (0..30000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 8.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let srcs = sources("a", stereo(src.clone(), src));
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(0, 1024, &mut l, &mut rr);
    // a setting of the user's, saved before the crash
    reg.set_parameter((1, 1), P_GAIN, 0.7).unwrap();
    assert!(reg.capture_state(&mut p).is_empty());
    let saved_before = p.tracks[1].effects[0].raw.clone();
    assert!(
        Store::load(&cfg).0.find(&bundle).unwrap().in_use,
        "a loaded bundle is marked while it is in use"
    );

    // the worker is killed while the project plays
    let pid = reg.report((1, 1)).unwrap().backend.unwrap().worker_pid;
    kill(pid, "-KILL");
    let t = Instant::now();
    let mut c = 1i64;
    loop {
        r.render_chunk(c * 1024, 1024, &mut l, &mut rr);
        c += 1;
        let rep = reg.service();
        if rep.crashed.contains(&(1, 1)) {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "the dead worker was not noticed"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(reg.report((1, 1)).unwrap().faulted);

    // 1. the bundle is a suspect in the saved list, with the reason
    let saved = Store::load(&cfg).0;
    let e = saved.find(&bundle).expect("the entry is still there");
    assert_eq!(e.tag, TAG_CRASHED, "{:?}", e);
    assert!(e.detail.contains("worker"), "{}", e.detail);
    assert!(e.is_suspect());
    assert!(!e.in_use, "the dead instance holds nothing");
    assert!(!e.classes.is_empty(), "the scan result is not thrown away");
    // 2. nothing else was touched
    let o = saved.find(&other.path).expect("the other entry");
    assert_eq!((o.tag.as_str(), o.detail.as_str()), (TAG_OK, "untouched"));
    assert!(!o.is_suspect());
    // 3. the project keeps the settings that were saved before the crash: a save now reads nothing from the dead instance
    let notes = reg.capture_state(&mut p);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        p.tracks[1].effects[0].raw, saved_before,
        "a crashed plug-in must not overwrite the settings in the project"
    );
    // 4. the user's way back: Reactivate starts a new worker and clears the record
    reg.reactivate((1, 1)).unwrap();
    assert!(!reg.report((1, 1)).unwrap().faulted);
    let e = Store::load(&cfg).0.find(&bundle).unwrap().clone();
    assert_eq!(
        e.tag, TAG_OK,
        "the crash record is undone once it runs again"
    );
    assert!(e.in_use, "and the bundle is held again");
    let mut energy = 0.0f32;
    for _ in 0..8 {
        r.render_chunk(c * 1024, 1024, &mut l, &mut rr);
        c += 1;
        energy += l.iter().map(|x| x.abs()).sum::<f32>();
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(energy > 1.0, "audio flows through the new worker");
    drop(r);
    reg.shutdown();
}

/// A plug-in that starts a program of its own and then hangs while it is loaded: when the application gives up, by itself or
/// because the user cancelled, that program goes too.
#[test]
fn a_start_that_is_given_up_leaves_nothing_the_plugin_started() {
    for cancelled in [false, true] {
        let name = "SpawnChildHang";
        let d = test_dir(&format!("given-up-{cancelled}"));
        let b = bundle(&d, name);
        let note = b
            .join("Contents")
            .join(ARCH_DIR)
            .join(format!("{}.child.pid", module_file(name)));
        let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", 48_000, 256);
        s.start_timeout = Duration::from_secs(if cancelled { 30 } else { 2 });
        if cancelled {
            let note = note.clone();
            s.cancel = Some(Arc::new(move || note.exists()));
        }
        let e = RemoteProcessor::start(s, name, false).err().unwrap();
        match e {
            StartError::Cancelled => assert!(cancelled),
            e => assert!(!cancelled && e.to_string().contains("in time"), "{e}"),
        }
        let child: u32 = std::fs::read_to_string(&note).unwrap().parse().unwrap();
        let t = Instant::now();
        while alive(child) {
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "the plug-in's program {child} was left behind"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
