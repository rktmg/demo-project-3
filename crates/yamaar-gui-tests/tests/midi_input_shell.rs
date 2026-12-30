//! MIDI input choice of a MIDI track through the real shell (checkpoint 08bz): the track menu's "MIDI input" and "MIDI input
//! channel", the filter on the live notes (device and channel), the computer keyboard only playing a track that listens to
//! all inputs, and the choice saved in the project. AUTOMATED tests only: back-ends = `ManualBackend` + `Scripted` MIDI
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

fn rig(name: &str, input: &str, input_channel: i64) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-min-{name}-{}", std::process::id()));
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
    keys.armed = true;
    keys.midi_output = "out1".into();
    keys.midi_input = input.into();
    keys.midi_input_channel = input_channel;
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

#[test]
fn a_track_that_listens_to_one_device_ignores_the_others() {
    let mut r = rig("dev", "p", 0);
    r.midi.inject("k", &[0x90, 60, 100]);
    assert!(
        r.quiet().is_empty(),
        "the Keystation is not the chosen input"
    );
    r.midi.inject("p", &[0x90, 40, 90]);
    assert_eq!(r.sent(1), vec![vec![0x90, 40, 90]]);
}

#[test]
fn a_track_that_listens_to_one_channel_ignores_the_others() {
    let mut r = rig("ch", "all", 3);
    r.midi.inject("k", &[0x90, 60, 100]); // channel 1
    assert!(r.quiet().is_empty());
    r.midi.inject("k", &[0x92, 61, 100]); // channel 3
    assert_eq!(
        r.sent(1),
        vec![vec![0x90, 61, 100]],
        "sent on the track's own channel 1"
    );
}

#[test]
fn no_input_hears_nothing_and_all_hears_everything() {
    let mut r = rig("none", "none", 0);
    r.midi.inject("k", &[0x90, 60, 100]);
    r.midi.inject("p", &[0x90, 62, 100]);
    assert!(r.quiet().is_empty());
    let mut r = rig("all", "all", 0);
    r.midi.inject("k", &[0x90, 60, 100]);
    r.midi.inject("p", &[0x90, 62, 100]);
    assert_eq!(r.sent(2).len(), 2);
}

#[test]
fn the_menu_choice_changes_the_filter_is_undoable_and_saved() {
    let mut r = rig("menu", "all", 0);
    r.sh.devices_mut().unwrap().refresh_now();
    r.sh.sync_device_views();
    assert_eq!(r.sh.app.studio.midi_inputs.len(), 2);
    let app = &mut r.sh.app;
    let pick = |app: &mut yamaar_ui::app::StudioApp, sub: &str, item: &str| {
        assert!(app.context_click(420.0, 170.0));
        let e = app
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == sub)
            .expect(sub);
        app.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
        let s = app.submenu_entries();
        let it = s
            .iter()
            .find(|e| e.0 == item)
            .unwrap_or_else(|| panic!("{item}: {s:?}"));
        assert!(app.mouse_down(it.2.x + 10.0, it.2.y + 10.0));
    };
    pick(app, "MIDI input", "Pad Controller");
    pick(app, "MIDI input channel", "Channel 7");
    let m = &r.sh.app.studio.tracks[0].lane.midi;
    assert_eq!((m.input.as_str(), m.input_channel), ("p", 7));
    // it filters at once: the Pad Controller on channel 7 passes, channel 1 does not
    r.sh.pump_devices();
    r.midi.inject("p", &[0x90, 50, 80]);
    assert!(r.quiet().is_empty());
    r.midi.inject("p", &[0x96, 51, 80]);
    assert_eq!(r.sent(1), vec![vec![0x90, 51, 80]]);
    // undo goes back one step at a time
    assert!(r.sh.app.undo());
    assert_eq!(r.sh.app.studio.tracks[0].lane.midi.input_channel, 0);
    assert!(r.sh.app.undo());
    assert_eq!(r.sh.app.studio.tracks[0].lane.midi.input, "all");
    assert!(r.sh.app.redo());
    assert!(r.sh.app.redo());
    // saved: the project the engine works on carries the choice
    r.sh.pump(Some(Duration::ZERO));
    let t = &r.sh.project().unwrap().tracks[0];
    assert_eq!((t.midi_input.as_str(), t.midi_input_channel), ("p", 7));
}

#[test]
fn the_computer_keyboard_only_plays_a_track_that_listens_to_all_inputs() {
    let mut r = rig("kbd", "p", 0);
    r.sh.pump_devices();
    assert_eq!(r.sh.app.keyboard_midi_track(), None);
    assert!(
        r.sh.app.armed_midi_track().is_some(),
        "still armed for the hardware"
    );
    r.sh.app.studio.tracks[0].lane.midi.input = "all".into();
    assert_eq!(r.sh.app.keyboard_midi_track(), Some("Keys"));
}
