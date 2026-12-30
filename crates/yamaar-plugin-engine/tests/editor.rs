//! CP09i step 2: the plug-in's editor window through the processor interface, in-process AND in the worker process, on a
//! private Xvfb server. Real fixture bundle, real worker binary, real X pixels and events. NOT a third-party plug-in.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use std::time::Duration;
use yamaar_plugin_engine::{LocalProcessor, PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::vst3::module::Module;
use yamaar_plugin_host::vst3::prepare::ProcessSettings;
use yamaar_plugin_host::vst3::process::Transport;
use yamaar_test_x11::*;

const GAIN: u32 = 100;

fn local(name: &str) -> LocalProcessor {
    let b = bundle(&test_dir(&format!("{name}-lb")), "Fixture");
    let m = std::sync::Arc::new(Module::load(&b).unwrap());
    LocalProcessor::create(
        &m,
        b"YamAarTestGain01",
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

fn remote(name: &str) -> RemoteProcessor {
    let b = bundle(&test_dir(&format!("{name}-b")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 1024);
    s.command_timeout = Duration::from_secs(10);
    RemoteProcessor::create(s, "Gain", false).unwrap()
}

/// Output level of a constant input through the processor (a few real-time-like blocks).
fn level(p: &mut dyn PluginProcessor) -> f32 {
    let mut last = 0.0;
    for _ in 0..40 {
        let (mut l, mut r) = (vec![0.5f32; 256], vec![0.5f32; 256]);
        let _ = p.process(&mut l, &mut r, Transport::default(), &[], &[]);
        last = l[255];
        std::thread::sleep(Duration::from_millis(3));
    }
    last
}

/// The whole editor story for one backend; `title` is unique per test so windows of other tests are never confused.
fn story(p: &mut dyn PluginProcessor, probe: &Probe, title: &str, remote_backend: bool) {
    assert!(!p.editor_open());
    p.open_editor(title).expect("the editor opens");
    assert!(p.editor_open());
    p.open_editor(title).expect("opening twice is not an error");
    let top = {
        let mut w = None;
        wait_for("the window to appear", || {
            w = probe.find_window(title);
            w.is_some()
        });
        w.unwrap()
    };
    // the plug-in painted its own child window (default gain 0.25 -> red 63)
    wait_for("the first paint", || {
        probe.pixel(top, 10, 10) == Some(0x3F6020)
    });
    let before = level(p);

    // a click in the middle = gain 0.5; the edit reaches the plug-in (controller value, audio, the window's colour)
    let child = probe.first_child(top).expect("the editor's child window");
    probe.click(child, 160);
    wait_for("the controller value", || {
        p.get_normalized(GAIN)
            .is_some_and(|v| (v - 0.5).abs() < 0.01)
    });
    wait_for("the repaint", || probe.pixel(top, 10, 10) == Some(0x7F6020));
    let after = level(p);
    assert!(
        (after - before).abs() > 0.01,
        "the click changed the audio: {before} -> {after}"
    );

    // the user closes the window: the processor notices and the window is gone
    probe.close_request(top);
    wait_for("the editor to report closed", || !p.editor_open());
    wait_for("the window to disappear", || {
        probe.find_window(title).is_none()
    });

    // open again, then close from the host side
    p.open_editor(title).expect("reopens");
    wait_for("the second window", || probe.find_window(title).is_some());
    p.close_editor();
    assert!(!p.editor_open());
    wait_for("the window to disappear", || {
        probe.find_window(title).is_none()
    });
    if remote_backend {
        assert!(
            p.backend_stats().unwrap().alive,
            "closing the editor does not end the worker"
        );
    }
}

#[test]
fn in_process_editor_story() {
    let Some(_x) = xvfb() else { return };
    let probe = Probe::new();
    let mut p = local("ed-local");
    story(&mut p, &probe, "yamaar-editor-local", false);
}

#[test]
fn out_of_process_editor_story_and_a_killed_worker_takes_its_window_with_it() {
    let Some(_x) = xvfb() else { return };
    let probe = Probe::new();
    let mut p = remote("ed-remote");
    story(&mut p, &probe, "yamaar-editor-remote", true);

    // with the editor open, kill the worker: the window is gone, the processor says closed, a restart can open it again
    p.open_editor("yamaar-editor-killed").expect("opens");
    wait_for("the window", || {
        probe.find_window("yamaar-editor-killed").is_some()
    });
    let pid = p.backend_stats().unwrap().worker_pid;
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status();
    wait_for("the window to disappear with the worker", || {
        probe.find_window("yamaar-editor-killed").is_none()
    });
    for _ in 0..30 {
        let (mut l, mut r) = (vec![0.5f32; 256], vec![0.5f32; 256]);
        let _ = p.process(&mut l, &mut r, Transport::default(), &[], &[]);
        std::thread::sleep(Duration::from_millis(5));
        if p.poll_health().is_some() {
            break;
        }
    }
    assert!(!p.editor_open());
    assert!(
        p.open_editor("yamaar-editor-killed").is_err(),
        "a dead worker has no editor"
    );
    p.restart().expect("restart");
    p.open_editor("yamaar-editor-restarted")
        .expect("the editor opens in the new worker");
    wait_for("the window", || {
        probe.find_window("yamaar-editor-restarted").is_some()
    });
    p.close_editor();
}

#[test]
fn a_plugin_without_an_editor_says_so_on_both_backends() {
    let b = bundle(&test_dir("ed-none-lb"), "Fixture");
    let m = std::sync::Arc::new(Module::load(&b).unwrap());
    let mut l = LocalProcessor::create(
        &m,
        b"YamAarTestLatenc",
        "Latency",
        false,
        &ProcessSettings {
            sample_rate: FS as f64,
            max_block: 1024,
            offline: false,
        },
    )
    .unwrap();
    let e = l.open_editor("x").unwrap_err();
    assert!(e.contains("no editor"), "{e}");
    assert!(!l.editor_open());
    let bundle2 = bundle(&test_dir("ed-none-b"), "Fixture");
    let mut s = RemoteSettings::new(worker(), bundle2, *b"YamAarTestLatenc", FS, 1024);
    s.command_timeout = Duration::from_secs(10);
    let mut r = RemoteProcessor::create(s, "Latency", false).unwrap();
    let e = r.open_editor("x").unwrap_err();
    assert!(e.contains("no editor"), "{e}");
    assert!(!r.editor_open());
}

/// The user turns a knob in the plug-in's own window while the transport is stopped and nothing is processed: the host hears
/// of it, the project counts as changed, and a save has the value.
#[test]
fn an_edit_in_the_editor_reaches_the_host_and_the_save_while_nothing_is_processed() {
    let Some(_x) = xvfb() else { return };
    let probe = Probe::new();
    let (reg, _, _) = out_of_process("ed-idle", &["Fixture"]);
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let srcs = sources("a", impulse(0, 0.5, 4800));
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let title = "yamaar-editor-idle";
    reg.open_editor((1, 1), title).unwrap();
    let mut top = None;
    wait_for("the window", || {
        top = probe.find_window(title);
        top.is_some()
    });
    wait_for("the first paint", || {
        probe.pixel(top.unwrap(), 10, 10) == Some(0x3F6020)
    });
    reg.service();
    assert!(!reg.has_unsaved_settings(), "opening it changes nothing");
    let child = probe.first_child(top.unwrap()).unwrap();
    probe.click(child, 160); // the middle = 0.5
    let mut got = None;
    wait_for("the host to hear of the edit", || {
        let rep = reg.service();
        got = rep
            .edits
            .iter()
            .rev()
            .find(|(k, id, _)| *k == (1, 1) && *id == GAIN)
            .map(|e| e.2)
            .or(got);
        got.is_some()
    });
    assert!((got.unwrap() - 0.5).abs() < 0.01, "{got:?}");
    assert!(reg.has_unsaved_settings());
    assert!(reg.capture_state(&mut p).is_empty());
    let text = yamaar_plugin_host::project_ref::HostedPluginRef::read(&p.tracks[1].effects[0].raw)
        .unwrap()
        .state;
    let s = yamaar_plugin_host::state::PluginState::from_base64(&text).unwrap();
    let v = f64::from_le_bytes(s.component[1..9].try_into().unwrap());
    assert!((v - 0.5).abs() < 0.01, "{v}");
    // removing the insert with its window open takes the window along
    track_mut(&mut p, 1).effects.clear();
    let r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    wait_for("the window to go with the insert", || {
        probe.find_window(title).is_none()
    });
    drop((r, r2));
    reg.shutdown();
}
