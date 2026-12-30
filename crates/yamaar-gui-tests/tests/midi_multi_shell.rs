//! Several MIDI tracks hearing the MIDI input at once through the real shell (checkpoint 08cl): each live track (armed, or
//! playing its input without arming) listens with its own device filter and sends to its own MIDI output. AUTOMATED tests only: back-ends = `ManualBackend` + `Scripted` MIDI
//! (TEST DOUBLES); they say NOTHING about real MIDI hardware. The observable is what reaches the track's MIDI output.

use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Project, Track, TrackKind};

mod support;
use support::mic::Mic;

struct Rig {
    sh: StudioShell,
    midi: Scripted,
    manual: ManualBackend,
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-multi-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    midi.add_input("p", "Pad Controller");
    midi.add_output("out1", "Synth A");
    midi.add_output("out2", "Synth B");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("min", "Min");
    // two live tracks: Keys is armed and listens to the Keystation only, Pads plays its input without arming and listens to the
    // Pad Controller only; each has its own MIDI output
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.armed = true;
    keys.midi_input = "k".into();
    keys.midi_output = "out1".into();
    let mut pads = Track::new(3, "Pads", TrackKind::Midi);
    pads.monitor_input = true;
    pads.midi_input = "p".into();
    pads.midi_output = "out2".into();
    let mut quiet = Track::new(4, "Quiet", TrackKind::Midi);
    quiet.midi_output = "out1".into();
    p.tracks = vec![
        keys,
        pads,
        quiet,
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    sh.app.clear_history();
    Rig { sh, midi, manual }
}

impl Rig {
    /// What the audio device plays in the next `blocks` blocks: the loudest sample left and right.
    fn heard(&self, blocks: usize) -> (f32, f32) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut peak = (0.0f32, 0.0f32);
        for _ in 0..blocks {
            let mut out = vec![0.0f32; 512];
            cb.lock().unwrap().process(&mut out, 2);
            for f in out.chunks(2) {
                peak = (peak.0.max(f[0].abs()), peak.1.max(f[1].abs()));
            }
        }
        peak
    }

    /// What the output has received once `n` messages arrived or 3 s passed.
    fn sent(&mut self, port: &str, n: usize) -> Vec<Vec<u8>> {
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
    /// A short wait that is expected to bring nothing.
    fn quiet(&mut self, port: &str) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {
            self.sh.pump_devices();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.midi.sent_to(port)
    }
}

#[test]
fn each_live_track_gets_only_what_its_own_filter_lets_through() {
    let mut r = rig("filters");
    r.midi.inject("k", &[0x90, 60, 100]);
    r.midi.inject("p", &[0x90, 62, 100]);
    assert_eq!(r.sent("out1", 1), vec![vec![0x90, 60, 100]]);
    assert_eq!(r.sent("out2", 1), vec![vec![0x90, 62, 100]]);
    // and nothing crosses over
    assert_eq!(r.quiet("out1").len(), 1);
    assert_eq!(r.quiet("out2").len(), 1);
}

#[test]
fn a_track_that_is_neither_armed_nor_monitoring_hears_nothing() {
    let mut r = rig("quiet");
    assert_eq!(
        r.sh.app
            .live_midi_tracks()
            .iter()
            .map(|t| t.name)
            .collect::<Vec<_>>(),
        vec!["Keys", "Pads"]
    );
    // "Quiet" would send to out1 too: only the Keystation's note is there
    r.midi.inject("k", &[0x90, 64, 90]);
    assert_eq!(r.sent("out1", 1), vec![vec![0x90, 64, 90]]);
    assert_eq!(r.quiet("out1").len(), 1);
}

#[test]
fn taking_a_track_out_lets_go_of_its_held_note() {
    let mut r = rig("release");
    r.midi.inject("p", &[0x90, 70, 100]);
    assert_eq!(r.sent("out2", 1).len(), 1);
    // Pads stops monitoring: its output gets the note-off and nothing more arrives from the Pad Controller
    r.sh.app.studio.tracks[1].lane.input.monitor = false;
    r.sh.pump_devices();
    assert!(r.sent("out2", 2).contains(&vec![0x80, 70, 0]));
    r.midi.inject("p", &[0x90, 71, 100]);
    assert!(!r.quiet("out2").contains(&vec![0x90, 71, 100]));
}

/// ADR-0031: a device plays the instrument of the track that listens to it, through that track's strip.
#[test]
fn each_device_is_heard_through_the_strip_of_its_own_track() {
    let mut r = rig("sound");
    // Keys (the Keystation) stands on the left, Pads (the Pad Controller) on the right
    r.sh.app
        .edit_project(|p| {
            p.track_mut(1).unwrap().pan = -1.0;
            p.track_mut(3).unwrap().pan = 1.0;
        })
        .unwrap();
    // the renderer of the changed project is built on another thread and swapped in
    for _ in 0..100 {
        r.sh.pump(Some(Duration::ZERO));
        r.sh.pump_devices();
        r.heard(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(r.heard(20), (0.0, 0.0));
    r.midi.inject("k", &[0x90, 60, 100]);
    std::thread::sleep(Duration::from_millis(50));
    let (left, right) = r.heard(40);
    assert!(left > 0.01 && right < 1e-6, "Keys: {left} {right}");
    r.midi.inject("k", &[0x80, 60, 0]);
    std::thread::sleep(Duration::from_millis(50));
    r.heard(40);
    assert_eq!(r.heard(20), (0.0, 0.0), "the key is up");
    r.midi.inject("p", &[0x90, 62, 100]);
    std::thread::sleep(Duration::from_millis(50));
    let (left, right) = r.heard(40);
    assert!(right > 0.01 && left < 1e-6, "Pads: {left} {right}");
}
