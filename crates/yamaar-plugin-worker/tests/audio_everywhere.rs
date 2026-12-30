//! The worker's audio mode on every system, driven over the real shared memory the way the application does it: blocks,
//! values, notes, settings, the plug-in's window, a render, crashes. Each story is told twice: with the worker as it runs on
//! this system, and with control work on the main thread beside the audio (`split`), which is how Windows and macOS always
//! run it - so Linux checks that arrangement too. Our own fixture.
mod common;
use common::*;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::time::{Duration, Instant};
use yamaar_plugin_host::midi::MidiEvent;
use yamaar_plugin_host::state::PluginState;
use yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID;
use yamaar_shm::link::*;

const CFG: Config = Config {
    slots: 4,
    max_frames: 256,
    max_events: 16,
    max_points: 16,
};
const WAIT: Duration = Duration::from_secs(20);
const GAIN: &[u8; 16] = b"YamAarTestGain01";
const SYNTH: &[u8; 16] = b"YamAarTestSynth1";
const P_GAIN: u32 = 100;

struct Host {
    link: Link,
    worker: Child,
    bundle: std::path::PathBuf,
    head: u32,
    position: i64,
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < WAIT, "{what}: nothing in {WAIT:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Host {
    fn start(dir: &str, bundle_name: &str, class: &[u8; 16], flags: &[&str]) -> Host {
        let name = format!("{dir}-{}", flags.join("-"));
        let d = test_dir(&name);
        let b = bundle(&d, bundle_name);
        let link = Link::create(&d.join("link"), CFG).unwrap();
        link.set_build(W_HOST_BUILD, WORKER_BUILD_ID);
        let uid: String = class.iter().map(|b| format!("{b:02x}")).collect();
        let worker = Command::new(worker_path())
            .arg("audio")
            .arg(link.path())
            .arg(&b)
            .args([&uid, "48000"])
            .args(flags)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Host {
            link,
            worker,
            bundle: b,
            head: 0,
            position: 0,
        }
    }
    fn ready(mut self) -> Host {
        until("ready", || {
            assert_ne!(
                self.link.word(W_STATE).load(Acquire),
                STATE_FAILED,
                "{}",
                String::from_utf8_lossy(&self.link.read_blob())
            );
            assert!(self.worker.try_wait().unwrap().is_none(), "it ended");
            self.link.word(W_STATE).load(Acquire) == STATE_READY
        });
        self
    }
    /// One block of a constant input; the left output, or the failure status.
    fn block(&mut self, x: f32, events: &[MidiEvent]) -> Result<Vec<f32>, u32> {
        let seq = self.head;
        let input = [x; 256];
        let words: Vec<[u32; 4]> = events.iter().map(MidiEvent::to_words).collect();
        self.link.write_slot(
            seq,
            &SlotMeta {
                frames: 256,
                position: self.position,
                playing: true,
                tempo: 120.0,
                numerator: 4,
                denominator: 4,
                ..SlotMeta::default()
            },
            &input,
            &input,
            &words,
            &[],
        );
        self.head += 1;
        self.position += 256;
        self.link.publish(seq);
        let head = self.head;
        until("the block", || self.link.word(W_DONE).load(Acquire) == head);
        let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
        self.link.read_audio(seq, &mut l, &mut r);
        match self.link.status(seq) {
            0 => Ok(l),
            e => Err(e),
        }
    }
    fn command(&self, cmd: u32, arg: u32, blob: &[u8]) -> Result<Vec<u8>, String> {
        self.link.write_blob(blob);
        self.link.word(W_CMD).store(cmd, Relaxed);
        self.link.word(W_CMD_ARG).store(arg, Relaxed);
        let seq = self.link.word(W_CMD_SEQ).load(Relaxed) + 1;
        self.link.word(W_CMD_SEQ).store(seq, Release);
        self.link.ring_bell();
        until("the command", || {
            self.link.word(W_ACK_SEQ).load(Acquire) == seq
        });
        let b = self.link.read_blob();
        match self.link.word(W_RESULT).load(Acquire) {
            0 => Ok(b),
            _ => Err(String::from_utf8_lossy(&b).into_owned()),
        }
    }
    fn stop(mut self) {
        self.link.word(W_STOP).store(1, Release);
        self.link.ring_bell();
        let t = Instant::now();
        until("the end", || self.worker.try_wait().unwrap().is_some());
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.worker.kill();
        let _ = self.worker.wait();
    }
}

/// Both arrangements.
const WAYS: [&[&str]; 2] = [&[], &["split"]];

fn value(b: &[u8]) -> f64 {
    f64::from_bits(u64::from_le_bytes(b[..8].try_into().unwrap()))
}

#[test]
fn audio_values_and_settings() {
    for way in WAYS {
        let mut h = Host::start("values", "Fixture", GAIN, way).ready();
        let first = h.block(0.5, &[]).unwrap()[255];
        h.command(CMD_SET_PARAM, P_GAIN, &0.125f64.to_bits().to_le_bytes())
            .unwrap();
        assert_eq!(
            value(&h.command(CMD_GET_PARAM, P_GAIN, b"").unwrap()),
            0.125
        );
        let quiet = h.block(0.5, &[]).unwrap()[255];
        assert!(quiet > 0.0 && quiet < first, "{way:?}: {first} -> {quiet}");
        let text = h
            .command(CMD_VALUE_STRING, P_GAIN, &0.125f64.to_bits().to_le_bytes())
            .unwrap();
        assert!(!text.is_empty());
        // saved, changed, brought back
        let saved = h.command(CMD_SAVE_STATE, 0, b"").unwrap();
        let s = PluginState::from_bytes(&saved).unwrap();
        assert_eq!(&s.class_id, GAIN, "named the same on every system");
        h.command(CMD_SET_PARAM, P_GAIN, &1.0f64.to_bits().to_le_bytes())
            .unwrap();
        assert_ne!(h.block(0.5, &[]).unwrap()[255], quiet);
        h.command(CMD_LOAD_STATE, 0, &saved).unwrap();
        assert_eq!(h.block(0.5, &[]).unwrap()[255], quiet);
        assert!(h.command(CMD_LOAD_STATE, 0, b"rubbish").is_err());
        assert_eq!(h.block(0.5, &[]).unwrap()[255], quiet, "it goes on");
        h.stop();
    }
}

#[test]
fn notes_and_a_reset() {
    for way in WAYS {
        let mut h = Host::start("notes", "Fixture", SYNTH, way).ready();
        let silent = |b: &[f32]| b.iter().all(|x| *x == 0.0);
        assert!(silent(&h.block(0.0, &[]).unwrap()));
        let b = h
            .block(0.0, &[MidiEvent::note_on(100, 0, 69, 127)])
            .unwrap();
        assert!(silent(&b[..100]) && !silent(&b[101..]));
        assert_eq!(h.link.word(W_SOUNDING).load(Relaxed), 1);
        h.command(CMD_RESET, 0, b"").unwrap();
        h.block(0.0, &[]).unwrap();
        assert!(silent(&h.block(0.0, &[]).unwrap()), "{way:?}");
        h.stop();
    }
}

#[test]
fn a_render_is_the_same_every_time() {
    for way in WAYS {
        let mut flags = vec!["offline"];
        flags.extend(way);
        let mut all = Vec::new();
        for _ in 0..2 {
            let mut h = Host::start("render", "Fixture", SYNTH, &flags).ready();
            let mut out = h.block(0.0, &[MidiEvent::note_on(7, 0, 60, 90)]).unwrap();
            for _ in 0..20 {
                out.extend(h.block(0.0, &[]).unwrap());
            }
            h.stop();
            all.push(out);
        }
        assert!(all[0].iter().any(|x| *x != 0.0));
        assert_eq!(all[0], all[1], "{way:?}");
    }
}

/// The window opens beside the audio, runs its timer, closes when told; a second one opens; the worker ends with one open.
#[test]
fn the_plugins_window() {
    if !cfg!(windows) && std::env::var_os("DISPLAY").is_none() {
        eprintln!("no display: run this test under xvfb-run");
        return;
    }
    for way in WAYS {
        let mut h = Host::start("window", "Fixture", GAIN, way).ready();
        let shown = |h: &Host| h.link.word(W_EDITOR).load(Acquire) == 1;
        for _ in 0..2 {
            h.command(CMD_EDITOR_OPEN, 0, b"Gain window")
                .unwrap_or_else(|e| panic!("{way:?}: {e}"));
            assert!(shown(&h));
            for _ in 0..20 {
                h.block(0.1, &[]).unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
            // control work while the window is open
            h.command(CMD_SET_PARAM, P_GAIN, &0.5f64.to_bits().to_le_bytes())
                .unwrap();
            h.command(CMD_SAVE_STATE, 0, b"").unwrap();
            assert!(shown(&h));
            h.command(CMD_EDITOR_CLOSE, 0, b"").unwrap();
            assert!(!shown(&h));
        }
        h.command(CMD_EDITOR_OPEN, 0, b"again").unwrap();
        h.stop();
    }
}

/// A plug-in's own file dialog keeps the thread of its window for as long as a person takes. The audio must go on, a command
/// must be answered (the application ends a worker that does not), and afterwards everything works as before.
#[test]
fn a_dialog_of_the_plugin_holds_up_neither_the_audio_nor_the_application() {
    if !cfg!(windows) && std::env::var_os("DISPLAY").is_none() {
        eprintln!("no display: run this test under xvfb-run");
        return;
    }
    for way in WAYS {
        let mut h = Host::start("dialog", "Tripwire", GAIN, way).ready();
        let wire = h.bundle.with_extension("vst3.trip");
        h.command(CMD_EDITOR_OPEN, 0, b"Gain window").unwrap();
        std::fs::write(&wire, "dialog").unwrap();
        std::thread::sleep(Duration::from_millis(200)); // it is open now
        let zero = 0.0f64.to_bits().to_le_bytes();
        if let Err(e) = h.command(CMD_SET_PARAM, P_GAIN, &zero) {
            assert!(e.contains("busy"), "{e}");
        }
        let t = Instant::now();
        let mut last = Vec::new();
        for _ in 0..50 {
            last = h.block(0.1, &[]).unwrap();
        }
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        assert_eq!(last[255], 0.0, "{way:?}: the value reached the sound");
        // the audio goes on also while a command waits for the plug-in
        h.link.word(W_CMD).store(CMD_SAVE_STATE, Relaxed);
        let seq = h.link.word(W_CMD_SEQ).load(Relaxed) + 1;
        h.link.word(W_CMD_SEQ).store(seq, Release);
        let t = Instant::now();
        let mut slowest = Duration::ZERO;
        while h.link.word(W_ACK_SEQ).load(Acquire) != seq {
            let b = Instant::now();
            h.block(0.1, &[]).unwrap();
            slowest = slowest.max(b.elapsed());
            assert!(t.elapsed() < Duration::from_secs(8), "{way:?}: no answer");
        }
        assert!(slowest < Duration::from_millis(300), "{slowest:?}");
        if h.link.word(W_RESULT).load(Acquire) != 0 {
            let why = String::from_utf8_lossy(&h.link.read_blob()).into_owned();
            assert!(why.contains("busy"), "{why}");
        }
        // the dialog is closed
        std::fs::write(&wire, "").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let s = h.command(CMD_SAVE_STATE, 0, b"").unwrap();
        assert!(PluginState::from_bytes(&s).is_ok());
        assert_eq!(value(&h.command(CMD_GET_PARAM, P_GAIN, b"").unwrap()), 0.0);
        // and one that is open at the end does not keep the worker alive
        std::fs::write(&wire, "dialog").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        h.stop();
    }
}

#[test]
fn a_crash_in_a_block_ends_the_worker_and_says_how() {
    for way in WAYS {
        let mut h = Host::start("crash", "CrashOnProcess", GAIN, way).ready();
        h.link.write_slot(
            0,
            &SlotMeta {
                frames: 256,
                tempo: 120.0,
                ..SlotMeta::default()
            },
            &[0.0; 256],
            &[0.0; 256],
            &[],
            &[],
        );
        h.link.publish(0);
        let mut st = None;
        until("the crash", || {
            st = h.worker.try_wait().unwrap();
            st.is_some()
        });
        let st = st.unwrap();
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&st),
            Some(SEGV)
        );
        #[cfg(windows)]
        assert_eq!(st.code(), Some(SEGV));
        assert_eq!(h.link.word(W_DONE).load(Acquire), 0, "nothing was answered");
    }
}

#[test]
fn a_host_of_another_build_and_a_missing_plugin_are_refused_with_a_reason() {
    let h = Host::start("no-class", "Fixture", b"NoSuchPluginHere", &[]);
    until("the refusal", || {
        h.link.word(W_STATE).load(Acquire) == STATE_FAILED
    });
    let why = String::from_utf8_lossy(&h.link.read_blob()).into_owned();
    assert!(why.contains("cannot create the plug-in"), "{why}");
    let d = test_dir("other-build");
    let b = bundle(&d, "CrashOnEntry");
    let link = Link::create(&d.join("link"), CFG).unwrap();
    link.set_build(W_HOST_BUILD, WORKER_BUILD_ID ^ 1);
    let st = Command::new(worker_path())
        .arg("audio")
        .arg(link.path())
        .arg(&b)
        .args(["59616d416172546573744761696e3031", "48000"])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(1), "refused before the plug-in's code ran");
    assert_eq!(link.word(W_STATE).load(Acquire), STATE_FAILED);
    assert_eq!(link.build(W_WORKER_BUILD), WORKER_BUILD_ID);
}
