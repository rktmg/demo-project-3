//! The worker's audio mode as a program: which build it accepts, and that it never outlives the application. Our fixture, a
//! real shared-memory link, real signals; Linux only.
#![cfg(unix)]
mod common;
use common::*;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering::{Acquire, Release};
use std::time::{Duration, Instant};
use yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID;
use yamaar_shm::link::*;

const CFG: Config = Config {
    slots: 4,
    max_frames: 256,
    max_events: 16,
    max_points: 16,
};
const GAIN: &str = "59616d416172546573744761696e3031"; // "YamAarTestGain01"

/// Runs the worker over `bundle` with a link whose host says it is from build `host`.
fn run_until_ready_or_ended(
    name: &str,
    bundle_name: &str,
    host: u64,
) -> (Link, Option<ExitStatus>) {
    let d = test_dir(name);
    let b = bundle(&d, bundle_name);
    let link = Link::create(&d.join("link"), CFG).unwrap();
    link.set_build(W_HOST_BUILD, host);
    let mut w = Command::new(worker_path())
        .arg("audio")
        .arg(link.path())
        .arg(&b)
        .args([GAIN, "48000"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    loop {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "neither ready nor ended"
        );
        if let Some(st) = w.try_wait().unwrap() {
            return (link, Some(st));
        }
        if link.word(W_STATE).load(Acquire) == STATE_READY {
            link.word(W_STOP).store(1, Release);
            link.ring_bell();
            w.wait().unwrap();
            return (link, None);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_host_from_another_build_is_refused_before_any_plugin_code_runs() {
    // the control: with the right build this bundle's code runs, and takes the worker down
    let (_, st) = run_until_ready_or_ended("audio-same", "CrashOnEntry", WORKER_BUILD_ID);
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(st.unwrap().signal(), Some(11), "{st:?}");
    // another build: an orderly refusal with a reason, and the worker says which build it is
    for host in [WORKER_BUILD_ID ^ 1, 0] {
        let (link, st) = run_until_ready_or_ended("audio-other", "CrashOnEntry", host);
        assert_eq!(st.unwrap().signal(), None, "the plug-in was loaded: {st:?}");
        assert_eq!(link.word(W_STATE).load(Acquire), STATE_FAILED);
        assert_eq!(link.build(W_WORKER_BUILD), WORKER_BUILD_ID);
        assert!(!link.read_blob().is_empty());
    }
    let (link, st) = run_until_ready_or_ended("audio-good", "GoodAudio", WORKER_BUILD_ID);
    assert!(st.is_none(), "{st:?}");
    assert_eq!(link.build(W_WORKER_BUILD), WORKER_BUILD_ID);
}

/// The application is killed (no destructor runs) while a plug-in is loading and has started a program of its own: the
/// worker and that program go too.
#[test]
fn the_audio_worker_and_the_plugins_child_die_with_a_killed_application() {
    let d = test_dir("audio-orphan");
    let name = "SpawnChildHang";
    let b = bundle(&d, name);
    let link = Link::create(&d.join("link"), CFG).unwrap();
    link.set_build(W_HOST_BUILD, WORKER_BUILD_ID);
    // a shell stands in for the application; the worker leads a process group of its own, as the application starts it
    let mut app = Command::new("sh")
        .arg("-c")
        .arg("setsid \"$@\" & wait")
        .arg("sh")
        .arg(worker_path())
        .arg("audio")
        .arg(link.path())
        .arg(&b)
        .args([GAIN, "48000"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let child =
        wait_child_pid(&b, name, Duration::from_secs(15)).expect("the plug-in started its child");
    let worker = link.word(W_PID).load(Acquire);
    assert!(worker != 0 && !is_dead(worker) && !is_dead(child));
    kill9(app.id());
    app.wait().unwrap();
    assert!(
        wait_dead(worker, Duration::from_secs(5)),
        "the worker outlived its application"
    );
    assert!(
        wait_dead(child, Duration::from_secs(5)),
        "the plug-in's child outlived the application"
    );
}
