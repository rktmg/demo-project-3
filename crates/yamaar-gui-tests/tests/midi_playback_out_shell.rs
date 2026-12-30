//! A MIDI track's clips played to its MIDI output through the real shell (checkpoint 08bw): the notes and controllers go to
//! the chosen device on the track's channel while the project plays, and nothing is left sounding when it stops. AUTOMATED
//! tests only; Back-ends = `ManualBackend` pulled in real time + `Scripted` MIDI (TEST DOUBLES): they say NOTHING about real
//! MIDI hardware, drivers or timing.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Clip, ClipKind, ControlEvent, Note, Project, Track, TrackKind};

mod support;
use support::mic::Mic;

const PLAY: (f32, f32) = (404.0 + 17.0, 9.0 + 17.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    midi: Scripted,
    _dir: PathBuf,
}

/// Track "Keys" (channel 3) routed to `output`, a 4-beat clip with a note of `len` beats from beat 1 (pitch 62, velocity 100)
/// and a CC7 = 90 at beat 0.5.
fn rig(name: &str, output: &str, len: f64) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mplay-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_output("out1", "Synth A");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("mplay", "Mplay");
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.midi_output = output.into();
    keys.midi_channel = 3;
    p.tracks = vec![keys, Track::new(2, "Master", TrackKind::Master)];
    let mut c = Clip::new_audio(30, 1, "", 0.0, 4.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![Note {
        id: 1,
        pitch: 62,
        velocity: 100.0,
        start: 1.0,
        length: len,
        raw: Default::default(),
    }]
    .into();
    c.controls = vec![ControlEvent {
        id: 1,
        kind: yamaar_model::control_kind::CC,
        number: 7,
        beat: 0.5,
        value: 90,
        raw: Default::default(),
    }]
    .into();
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    Rig {
        sh,
        manual,
        midi,
        _dir: dir,
    }
}

impl Rig {
    fn click(&mut self, at: (f32, f32)) {
        self.sh.app.mouse_down(at.0, at.1);
        self.sh.app.mouse_up_at(Some(at));
        self.sh.pump(Some(Duration::ZERO));
    }
    fn pull(&self, blocks: usize) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        for _ in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
        }
    }
    /// Runs the shell and the output stream in real time until `done`.
    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(12);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(self) {
            assert!(
                Instant::now() < end,
                "timed out: {what} (playhead {})",
                self.sh.app.studio.view.playhead_beats
            );
            owed += last.elapsed().as_secs_f64() * 48000.0;
            last = Instant::now();
            let blocks = (owed / 256.0) as usize;
            owed -= (blocks * 256) as f64;
            self.pull(blocks);
            self.sh.pump(Some(Duration::ZERO));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

#[test]
fn the_clips_notes_and_controllers_go_to_the_output_on_the_tracks_channel() {
    let mut r = rig("play", "out1", 1.0);
    r.click(PLAY);
    r.run_until("beat 2.3", |r| r.sh.app.studio.view.playhead_beats > 2.3);
    r.click(PLAY);
    let sent = r.midi.sent_to("out1");
    assert!(
        sent.contains(&vec![0xB2, 7, 90]),
        "the controller, channel 3: {sent:?}"
    );
    let on = sent
        .iter()
        .position(|m| m == &vec![0x92, 62, 100])
        .expect("note on");
    let off = sent
        .iter()
        .position(|m| m == &vec![0x82, 62, 0])
        .expect("note off");
    assert!(on < off, "{sent:?}");
}

#[test]
fn stopping_while_a_note_sounds_releases_it() {
    let mut r = rig("stop", "out1", 3.0);
    r.click(PLAY);
    r.run_until("the note is on", |r| {
        r.midi.sent_to("out1").contains(&vec![0x92, 62, 100])
    });
    r.click(PLAY); // pause
    r.run_until("the note is released", |r| {
        r.midi.sent_to("out1").contains(&vec![0x82, 62, 0])
    });
}

#[test]
fn a_track_without_an_output_sends_nothing() {
    let mut r = rig("none", "", 1.0);
    r.click(PLAY);
    r.run_until("beat 2.3", |r| r.sh.app.studio.view.playhead_beats > 2.3);
    r.click(PLAY);
    assert!(r.midi.sent_to("out1").is_empty());
}

#[test]
fn taking_the_output_away_while_a_note_sounds_releases_it_on_the_old_output() {
    let mut r = rig("reroute", "out1", 3.0);
    r.click(PLAY);
    r.run_until("the note is on", |r| {
        r.midi.sent_to("out1").contains(&vec![0x92, 62, 100])
    });
    r.sh.app.studio.tracks[0].lane.midi.output = String::new(); // an edit: the renderer is rebuilt without the route
    r.run_until("the note is released", |r| {
        r.midi.sent_to("out1").contains(&vec![0x82, 62, 0])
    });
}
