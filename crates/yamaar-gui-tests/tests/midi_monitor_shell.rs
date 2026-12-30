//! "Play the MIDI input without arming (monitor)" through the real shell (checkpoint 08ck): a MIDI track that is not armed
//! hears its MIDI input once the menu item is ticked, and only then; the choice is undoable and saved. AUTOMATED tests only: back-ends = `ManualBackend` + `Scripted` MIDI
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
}

fn rig(name: &str, armed: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    midi.add_input("p", "Pad Controller");
    midi.add_output("out1", "Synth A");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("min", "Min");
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.armed = armed;
    keys.midi_output = "out1".into();
    keys.midi_input = "all".into();
    p.tracks = vec![keys, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    sh.app.clear_history();
    Rig { sh, midi }
}

impl Rig {
    /// What the output has received once `n` messages arrived or 3 s passed.
    fn sent(&mut self, n: usize) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            self.sh.pump_devices();
            let s = self.midi.sent_to("out1");
            if s.len() >= n || Instant::now() > end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// A short wait that is expected to bring nothing.
    fn quiet(&mut self) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {
            self.sh.pump_devices();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.midi.sent_to("out1")
    }
}

fn toggle_monitor(r: &mut Rig) {
    let app = &mut r.sh.app;
    assert!(app.context_click(420.0, 170.0));
    let e = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Play the MIDI input without arming (monitor)")
        .expect("the monitor entry");
    assert!(app.mouse_down(e.2.x + 10.0, e.2.y + 8.0));
    r.sh.pump_devices();
}

#[test]
fn an_unarmed_track_is_silent_until_the_monitor_is_ticked_and_silent_again_after() {
    let mut r = rig("toggle", false);
    r.midi.inject("k", &[0x90, 60, 100]);
    assert!(r.quiet().is_empty(), "not armed, not monitoring");
    toggle_monitor(&mut r);
    assert!(r.sh.app.studio.tracks[0].lane.input.monitor);
    assert_eq!(
        r.sh.app.studio.status_message,
        "\"Keys\" plays its MIDI input."
    );
    r.midi.inject("k", &[0x90, 61, 100]);
    assert_eq!(r.sent(1), vec![vec![0x90, 61, 100]]);
    toggle_monitor(&mut r);
    assert!(!r.sh.app.studio.tracks[0].lane.input.monitor);
    assert_eq!(
        r.sh.app.studio.status_message,
        "\"Keys\" plays its MIDI input only while armed."
    );
    r.midi.inject("k", &[0x90, 62, 100]);
    assert!(
        !r.quiet().contains(&vec![0x90, 62, 100]),
        "the note after switching off does not arrive"
    );
}

#[test]
fn the_monitor_is_one_undo_step_and_is_saved() {
    let mut r = rig("undo", false);
    toggle_monitor(&mut r);
    r.sh.pump(Some(Duration::ZERO));
    let saved = r.sh.project().unwrap().tracks[0].monitor_input;
    assert!(saved, "monitorInput reaches the project");
    assert!(r.sh.app.undo());
    assert!(!r.sh.app.studio.tracks[0].lane.input.monitor);
}

#[test]
fn the_computer_keyboard_plays_a_monitoring_track_that_listens_to_all_inputs() {
    let mut r = rig("kbd", false);
    assert_eq!(r.sh.app.keyboard_midi_track(), None);
    toggle_monitor(&mut r);
    assert_eq!(r.sh.app.keyboard_midi_track(), Some("Keys"));
}
