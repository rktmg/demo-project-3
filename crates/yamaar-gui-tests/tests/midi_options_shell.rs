//! MIDI page options through the real shell (sidebar completion, part C): input channel, MIDI clock output, MIDI thru.
//!
//! AUTOMATED tests only. Back-ends = `ManualBackend` + `Scripted` MIDI (TEST DOUBLES). They prove the wiring, routing rules,
//! clock timing arithmetic, persistence and failure handling; they say NOTHING about real MIDI hardware or about the timing
//! jitter of a real operating-system scheduler (NOT VERIFIED on hardware).

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::{port, Scripted};
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

mod support;
use support::mic::Mic;

struct Rig {
    sh: StudioShell,
    midi: Scripted,
    cfg: PathBuf,
}

/// Input "Keystation"; outputs: out1 "Synth A" (the Keys track plays to it), out2 "Synth B", out3 "Keystation" (same name as the
/// input: a loopback). `fresh` wipes the settings folder.
fn rig(name: &str, fresh: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mopt-{name}-{}", std::process::id()));
    if fresh {
        let _ = std::fs::remove_dir_all(&dir);
    }
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("cfg");
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    midi.add_output("out1", "Synth A");
    midi.add_output("out2", "Synth B");
    midi.add_output("out3", "Keystation");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(ManualBackend::default(), 11)),
        Box::new(midi.clone()),
        Some(cfg.clone()),
    ));
    let mut p = Project::new("min", "Min");
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.armed = true;
    keys.midi_output = "out1".into();
    p.tracks = vec![keys, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    Rig { sh, midi, cfg }
}

impl Rig {
    fn set(&mut self, r: R) {
        self.sh.app.studio.settings.requests.push(r);
        self.sh.pump(Some(Duration::ZERO));
        self.sh.pump_devices();
    }
    /// Pumps for `ms` milliseconds.
    fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.sh.pump_devices();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn until(&mut self, port: &str, n: usize) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            self.sh.pump_devices();
            let s = self.midi.sent_to(port);
            if s.len() >= n || Instant::now() > end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn the_input_channel_lets_only_that_channel_reach_the_route_and_thru() {
    let mut r = rig("chan", true);
    r.set(R::SetMidiThru(true));
    r.set(R::SetMidiChannel(3));
    assert_eq!(r.sh.app.studio.settings.midi.channel, 3);
    r.midi.inject("k", &[0x90, 60, 100]); // channel 1: refused
    r.midi.inject("k", &[0x92, 61, 100]); // channel 3: accepted
    assert_eq!(
        r.until("out2", 1),
        vec![vec![0x92, 61, 100]],
        "thru carries channel 3 only"
    );
    r.wait(150);
    assert_eq!(r.midi.sent_to("out2"), vec![vec![0x92, 61, 100]]);
    // the armed Keys track plays the accepted note to its own output (on its own channel), the refused one never arrived
    let out1 = r.midi.sent_to("out1");
    assert_eq!(out1.len(), 1, "{out1:?}");
    assert_eq!(out1[0][1], 61);
    // back to all channels
    r.set(R::SetMidiChannel(0));
    r.midi.inject("k", &[0x95, 70, 90]);
    r.wait(150);
    assert!(
        r.midi.sent_to("out2").contains(&vec![0x95, 70, 90]),
        "{:?}",
        r.midi.sent_to("out2")
    );
}

#[test]
fn thru_forwards_once_never_loops_back_and_never_doubles_a_routed_output() {
    let mut r = rig("thru", true);
    r.midi.inject("k", &[0x90, 60, 100]);
    r.wait(100);
    assert!(r.midi.sent_to("out2").is_empty(), "thru is off by default");
    r.set(R::SetMidiThru(true));
    r.midi.inject("k", &[0x90, 62, 100]);
    r.midi.inject("k", &[0xC0, 5]); // a program change is two bytes
    assert_eq!(r.until("out2", 2), vec![vec![0x90, 62, 100], vec![0xC0, 5]]);
    r.wait(150);
    assert_eq!(r.midi.sent_to("out2").len(), 2, "once each, no duplicates");
    assert!(
        r.midi.sent_to("out3").is_empty(),
        "an output named like an enabled input is a loopback: skipped"
    );
    // out1 is the Keys track's route: it gets the track's note of pitch 62 once, not the raw thru copy as well
    let out1 = r.midi.sent_to("out1");
    assert_eq!(
        out1.iter()
            .filter(|m| m[0] & 0xf0 == 0x90 && m[1] == 62)
            .count(),
        1,
        "{out1:?}"
    );
    assert!(!out1.contains(&vec![0xC0, 5]));
}

#[test]
fn switching_thru_off_releases_the_notes_it_was_holding() {
    let mut r = rig("hold", true);
    r.set(R::SetMidiThru(true));
    r.midi.inject("k", &[0x91, 64, 100]);
    assert_eq!(r.until("out2", 1).len(), 1);
    r.set(R::SetMidiThru(false));
    assert!(
        r.until("out2", 2).contains(&vec![0x81, 64, 0]),
        "{:?}",
        r.midi.sent_to("out2")
    );
    r.midi.inject("k", &[0x91, 65, 100]);
    r.wait(150);
    assert!(!r.midi.sent_to("out2").contains(&vec![0x91, 65, 100]));
}

#[test]
fn the_options_survive_a_restart() {
    let mut r = rig("persist", true);
    r.set(R::SetMidiChannel(7));
    r.set(R::SetMidiClock(true));
    r.set(R::SetMidiThru(true));
    let cfg = r.cfg.clone();
    assert!(cfg.join("midi-options.json").exists());
    drop(r);
    let r2 = rig("persist", false);
    assert_eq!(r2.cfg, cfg);
    let v = &r2.sh.app.studio.settings.midi;
    assert_eq!((v.channel, v.send_clock, v.thru), (7, true, true));
    // a damaged file falls back to the defaults instead of failing
    std::fs::write(cfg.join("midi-options.json"), b"{ not json").unwrap();
    drop(r2);
    let r3 = rig("persist", false);
    let v = &r3.sh.app.studio.settings.midi;
    assert_eq!((v.channel, v.send_clock, v.thru), (0, false, false));
}

#[test]
fn clock_follows_the_transport_at_its_tempo_and_stops_with_it() {
    let mut r = rig("clock", true);
    r.set(R::SetMidiClock(true));
    r.sh.app.studio.header.bpm = "240".into(); // 96 ticks a second
    r.sh.app.studio.view.playhead_beats = 0.0;
    r.sh.app.studio.header.playing = true;
    r.wait(500);
    r.sh.app.studio.header.playing = false;
    r.wait(100);
    let s = r.midi.sent_to("out2");
    assert_eq!(s.first(), Some(&vec![0xFA]), "Start first");
    assert_eq!(s.last(), Some(&vec![0xFC]), "Stop last");
    let ticks = s.iter().filter(|m| **m == vec![0xF8]).count();
    assert!(
        (38..=58).contains(&ticks),
        "{ticks} ticks in ~0.5 s at 240 BPM (about 48)"
    );
    assert!(
        r.midi.sent_to("out3").is_empty() && r.midi.sent_to("out1").is_empty(),
        "no loopback, no routed output"
    );
    // clock off: nothing more is sent even while playing
    r.set(R::SetMidiClock(false));
    let before = r.midi.sent_to("out2").len();
    r.sh.app.studio.header.playing = true;
    r.wait(150);
    assert_eq!(r.midi.sent_to("out2").len(), before);
}

#[test]
fn an_unplugged_output_is_dropped_and_picked_up_again_when_it_returns() {
    let mut r = rig("unplug", true);
    r.set(R::SetMidiThru(true));
    r.midi.inject("k", &[0x90, 60, 100]);
    assert_eq!(r.until("out2", 1).len(), 1);
    let gone = r.midi.remove_output("out2").unwrap();
    r.sh.pump_devices();
    r.midi.inject("k", &[0x90, 61, 100]); // goes nowhere, does not crash
    r.wait(100);
    assert_eq!(r.midi.sent_to("out2").len(), 1);
    r.midi.readd_output(gone);
    r.sh.pump_devices();
    r.sh.pump_devices();
    r.midi.inject("k", &[0x90, 62, 100]);
    assert!(
        r.until("out2", 2).contains(&vec![0x90, 62, 100]),
        "{:?}",
        r.midi.sent_to("out2")
    );
}

#[test]
fn a_failing_output_does_not_stop_the_others_or_the_shell() {
    let mut r = rig("fail", true);
    r.midi.add_output("out4", "Synth C");
    r.set(R::SetMidiThru(true));
    r.midi.fail_sends("out2", true);
    r.midi.inject("k", &[0x90, 60, 100]);
    assert_eq!(r.until("out4", 1), vec![vec![0x90, 60, 100]]);
    assert!(r.midi.sent_to("out2").is_empty());
    r.midi.fail_sends("out2", false);
    r.midi.inject("k", &[0x90, 61, 100]);
    assert!(r.until("out2", 1).contains(&vec![0x90, 61, 100]));
    let _ = port("x", "y");
}
