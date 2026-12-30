//! MIDI output of a MIDI track through the real shell (checkpoint 08bv): the track menu's channel and output choices, the
//! live notes of the armed track reaching the output device, no hanging notes when the route changes, and the routing saved in
//! the project. AUTOMATED tests only: Back-ends = `ManualBackend` + `Scripted` MIDI (TEST DOUBLES); they say NOTHING about
//! real MIDI hardware, drivers or timing.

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

fn rig(name: &str, output: &str, channel: i64, armed: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mout-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    midi.add_output("out1", "Synth A");
    midi.add_output("out2", "Synth B");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("mout", "Mout");
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.armed = armed;
    keys.midi_output = output.into();
    keys.midi_channel = channel;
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
    /// Waits (the output thread is asynchronous) until `id` has received `n` messages; returns them.
    fn sent(&mut self, id: &str, n: usize) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            self.sh.pump_devices();
            let s = self.midi.sent_to(id);
            if s.len() >= n || Instant::now() > end {
                return s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn live_notes_of_the_armed_track_go_to_its_output_on_its_channel() {
    let mut r = rig("live", "out1", 5, true);
    assert!(r.midi.inject("k", &[0x90, 60, 100]));
    assert!(r.midi.inject("k", &[0x80, 60, 0]));
    let s = r.sent("out1", 2);
    assert_eq!(
        s,
        vec![vec![0x94, 60, 100], vec![0x84, 60, 0]],
        "channel 5 is status nibble 4"
    );
    assert!(r.midi.sent_to("out2").is_empty());
}

#[test]
fn nothing_is_sent_without_an_output_or_when_the_track_is_not_armed() {
    let mut r = rig("none", "", 1, true);
    r.midi.inject("k", &[0x90, 60, 100]);
    r.midi.inject("k", &[0x80, 60, 0]);
    assert!(r.sent("out1", 1).is_empty());
    let mut r = rig("unarmed", "out1", 1, false);
    r.midi.inject("k", &[0x90, 60, 100]);
    r.midi.inject("k", &[0x80, 60, 0]);
    assert!(
        r.sent("out1", 1).is_empty(),
        "the note is not played, so it is not sent"
    );
}

#[test]
fn a_changed_route_lets_go_of_the_held_note_first() {
    let mut r = rig("route", "out1", 1, true);
    r.midi.inject("k", &[0x90, 64, 90]);
    assert_eq!(r.sent("out1", 1).len(), 1);
    // the track is routed elsewhere while the note is held
    r.sh.app.studio.tracks[0].lane.midi.output = "out2".into();
    r.sh.pump_devices();
    let s = r.sent("out1", 2);
    assert_eq!(
        s.last().unwrap(),
        &vec![0x80, 64, 0],
        "no hanging note on the old output: {s:?}"
    );
}

#[test]
fn the_track_menu_lists_the_outputs_and_the_choice_is_undoable_and_saved() {
    let mut r = rig("menu", "", 1, false);
    r.sh.devices_mut().unwrap().refresh_now();
    r.sh.sync_device_views();
    assert_eq!(r.sh.app.studio.midi_outputs.len(), 2);
    let app = &mut r.sh.app;
    // the Keys row is the first row (y 144..216); right click opens its menu
    assert!(app.context_click(420.0, 170.0));
    let texts: Vec<_> = app.menu_entries().into_iter().map(|e| e.0).collect();
    assert!(texts.contains(&"MIDI channel (1)".to_string()), "{texts:?}");
    assert!(texts.contains(&"MIDI output".to_string()), "{texts:?}");
    assert!(texts.contains(&"MIDI input".to_string()), "{texts:?}");
    assert!(
        texts.contains(&"MIDI input channel".to_string()),
        "{texts:?}"
    );
    // channel 5 from the sub menu
    let e = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "MIDI channel (1)")
        .unwrap();
    app.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
    let sub = app.submenu_entries();
    let ch5 = sub.iter().find(|e| e.0 == "Channel 5").expect("channel 5");
    assert!(app.mouse_down(ch5.2.x + 10.0, ch5.2.y + 10.0));
    // output B from the sub menu
    assert!(app.context_click(420.0, 170.0));
    let e = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "MIDI output")
        .unwrap();
    app.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
    let sub = app.submenu_entries();
    let b = sub.iter().find(|e| e.0 == "Synth B").expect("Synth B");
    assert!(app.mouse_down(b.2.x + 10.0, b.2.y + 10.0));
    let m = &app.studio.tracks[0].lane.midi;
    assert_eq!((m.channel, m.output.as_str()), (5, "out2"));
    assert_eq!(
        app.studio.status_message,
        "\"Keys\": MIDI channel 5, sent to a MIDI output too."
    );
    r.sh.pump(Some(Duration::ZERO));
    let p = r.sh.project().unwrap();
    assert_eq!(
        (p.tracks[0].midi_channel, p.tracks[0].midi_output.as_str()),
        (5, "out2")
    );
    assert!(r.sh.app.undo());
    assert!(r.sh.app.undo());
    assert_eq!(r.sh.app.studio.tracks[0].lane.midi.channel, 1);
    assert_eq!(r.sh.app.studio.tracks[0].lane.midi.output, "");
}
