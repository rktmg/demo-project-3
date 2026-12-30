//! MIDI recording (overdub / replace) through the real shell (checkpoint 08bl).
//!
//! AUTOMATED tests only. Back-ends = `ManualBackend` + scripted MIDI input (TEST DOUBLES): they prove the wiring (Record
//! button -> device messages -> notes in the clip -> undo) and say NOTHING about real MIDI keyboards or timing on them.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};

mod support;
use support::mic::Mic;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    midi: Scripted,
    dir: PathBuf,
}

fn old_note(id: i64, pitch: i64, start: f64) -> Note {
    Note {
        id,
        pitch,
        velocity: 100.0,
        start,
        length: 0.5,
        raw: Default::default(),
    }
}

/// An armed MIDI track "Keys" with a clip of 16 beats (beats 0..16) holding notes at beats 8.5 and 12.
fn rig(name: &str, replace: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-midirec-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("mrec", "Mrec");
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.armed = true;
    p.tracks = vec![keys, Track::new(2, "Master", TrackKind::Master)];
    let mut c = Clip::new_audio(30, 1, "", 0.0, 16.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![old_note(1, 50, 8.5), old_note(2, 52, 12.0)].into();
    p.clips.push(c);
    p.settings.midi_replace = replace;
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.pump_devices();
    sh.app.clear_history();
    Rig {
        sh,
        manual,
        midi,
        dir,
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
    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
        let end = Instant::now() + Duration::from_secs(12);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(&mut self.sh) {
            assert!(
                Instant::now() < end,
                "timed out: {what} (playhead {}, {})",
                self.sh.app.studio.view.playhead_beats,
                self.sh.app.studio.status_message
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

    /// Records from beat 8: a device plays `pitch` from about beat 8.3 to 8.8, then the recording is stopped.
    fn record_one_note(&mut self, pitch: u8) {
        self.sh.app.set_playhead(8.0, false);
        self.click(RECORD);
        assert!(
            self.sh.is_recording(),
            "{}",
            self.sh.app.studio.status_message
        );
        self.run_until("beat 8.3", |sh| sh.app.studio.view.playhead_beats > 8.3);
        assert!(self.midi.inject("k", &[0x90, pitch, 90]));
        self.run_until("beat 8.8", |sh| sh.app.studio.view.playhead_beats > 8.8);
        assert!(self.midi.inject("k", &[0x80, pitch, 0]));
        self.run_until("beat 9", |sh| sh.app.studio.view.playhead_beats > 9.0);
        self.click(RECORD);
        self.run_until("the recording is done", |sh| !sh.is_recording());
    }

    /// (pitch, start, length) of the notes of the project's MIDI clips, by pitch.
    fn notes(&self) -> Vec<(i64, f64, f64)> {
        let mut v: Vec<_> = self
            .sh
            .project()
            .unwrap()
            .clips
            .iter()
            .flat_map(|c| {
                c.notes
                    .iter()
                    .map(move |n| (n.pitch, c.start + n.start, n.length))
            })
            .collect();
        v.sort_by_key(|a| a.0);
        v
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn overdub_adds_the_played_note_and_keeps_the_old_ones() {
    let mut r = rig("overdub", false);
    r.record_one_note(60);
    let n = r.notes();
    assert_eq!(n.len(), 3, "{n:?}");
    let new = n.iter().find(|n| n.0 == 60).expect("the new note");
    assert!(
        new.1 > 8.2 && new.1 < 8.6,
        "starts where it was played: {new:?}"
    );
    assert!(
        new.2 > 0.3 && new.2 < 0.8,
        "and lasts about as long: {new:?}"
    );
    assert!(n.iter().any(|n| n.0 == 50) && n.iter().any(|n| n.0 == 52));
    assert_eq!(
        r.sh.app.studio.status_message, "Recorded 1 MIDI note.",
        "{}",
        r.sh.app.studio.status_message
    );
}

/// Two armed tracks, each with a device of its own: a track records what it listens to (before ADR-0031 both recorded both).
#[test]
fn an_armed_track_records_only_what_its_own_input_lets_through() {
    let mut r = rig("filters", false);
    r.midi.add_input("p", "Pads");
    r.sh.pump_devices();
    r.sh.app
        .edit_project(|p| {
            p.clips.clear();
            p.tracks[0].midi_input = "k".into();
            let mut pads = Track::new(3, "Pads", TrackKind::Midi);
            pads.armed = true;
            pads.midi_input = "p".into();
            p.tracks.insert(1, pads);
        })
        .unwrap();
    r.sh.pump_devices();
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording());
    r.run_until("beat 8.3", |sh| sh.app.studio.view.playhead_beats > 8.3);
    assert!(r.midi.inject("k", &[0x90, 60, 90]) && r.midi.inject("p", &[0x90, 72, 90]));
    r.run_until("beat 8.8", |sh| sh.app.studio.view.playhead_beats > 8.8);
    assert!(r.midi.inject("k", &[0x80, 60, 0]) && r.midi.inject("p", &[0x80, 72, 0]));
    r.run_until("beat 9", |sh| sh.app.studio.view.playhead_beats > 9.0);
    r.click(RECORD);
    r.run_until("the recording is done", |sh| !sh.is_recording());
    let of = |track: i64| -> Vec<i64> {
        let clips = &r.sh.project().unwrap().clips;
        let on = clips.iter().filter(|c| c.track_id == track);
        on.flat_map(|c| c.notes.iter().map(|n| n.pitch)).collect()
    };
    assert_eq!((of(1), of(3)), (vec![60], vec![72]));
}

#[test]
fn replace_removes_the_old_notes_inside_the_recorded_range_only() {
    let mut r = rig("replace", true);
    r.record_one_note(60);
    let pitches: Vec<i64> = r.notes().iter().map(|n| n.0).collect();
    // the old note at beat 8.5 started inside the recorded range 8..~9: gone; the one at beat 12 stays
    assert_eq!(pitches, vec![52, 60], "{:?}", r.notes());
}

#[test]
fn the_whole_midi_recording_is_one_undo_step_and_redo_returns_it() {
    let mut r = rig("undo", false);
    assert!(!r.sh.app.studio.header.can_undo);
    r.record_one_note(60);
    assert!(r.sh.app.studio.header.can_undo);
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    let n = r.notes();
    assert_eq!(n.iter().map(|n| n.0).collect::<Vec<_>>(), vec![50, 52]);
    assert!(!r.sh.app.studio.header.can_undo, "one step");
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.notes().iter().any(|n| n.0 == 60));
}

#[test]
fn nothing_played_says_so_and_changes_nothing() {
    let mut r = rig("silent", false);
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording());
    r.run_until("beat 9", |sh| sh.app.studio.view.playhead_beats > 9.0);
    r.click(RECORD);
    r.run_until("done", |sh| !sh.is_recording());
    assert_eq!(r.notes().len(), 2);
    assert_eq!(r.sh.app.studio.status_message, "No MIDI was recorded.");
    assert!(!r.sh.app.studio.header.can_undo);
}

#[test]
fn the_record_menu_chooses_overdub_or_replace_and_it_is_saved_with_the_project() {
    let mut r = rig("menu", false);
    assert!(r.sh.app.context_click(RECORD.0, RECORD.1));
    let e = r.sh.app.popup_entries();
    let find = |t: &str| e.iter().find(|e| e.0.starts_with(t)).cloned().unwrap();
    assert!(find("MIDI recording: overdub").1, "overdub is ticked");
    let rep = find("MIDI recording: replace");
    r.click((rep.3, rep.4));
    assert_eq!(
        r.sh.app.studio.status_message,
        "MIDI recording replaces the notes in the recorded range."
    );
    assert!(r.sh.app.studio.header.midi_replace);
    r.sh.pump(Some(Duration::ZERO));
    assert!(
        r.sh.project().unwrap().settings.midi_replace,
        "a project setting"
    );
}

#[test]
fn an_audio_and_a_midi_track_record_together_and_the_status_says_so() {
    let mut r = rig("both", false);
    // add an armed audio track to the project through the UI state: use a fresh project file
    let mut p = r.sh.project().unwrap().clone();
    let mut vox = Track::new(3, "Vox", TrackKind::Audio);
    vox.armed = true;
    p.tracks.insert(1, vox);
    let path = r.dir.join("both.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    r.sh.app
        .studio
        .settings
        .requests
        .push(yamaar_ui::settings::SettingsRequest::SetInput(Some(0)));
    r.sh.pump_settings();
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    r.sh.pump(Some(Duration::ZERO));
    r.sh.pump_devices();
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Recording MIDI (overdub) ..."
    );
    r.run_until("beat 9", |sh| sh.app.studio.view.playhead_beats > 9.0);
    r.click(RECORD);
    r.run_until("done", |sh| !sh.is_recording());
    assert!(
        r.sh.project()
            .unwrap()
            .clips
            .iter()
            .any(|c| c.kind == ClipKind::Audio),
        "the audio take is a clip too"
    );
}

#[test]
fn controllers_played_while_recording_are_kept_in_the_clip_and_one_undo_removes_them() {
    let mut r = rig("controllers", false);
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    r.run_until("beat 8.3", |sh| sh.app.studio.view.playhead_beats > 8.3);
    assert!(r.midi.inject("k", &[0xB0, 64, 127])); // sustain pedal down
    assert!(r.midi.inject("k", &[0xE0, 0x7F, 0x7F])); // pitch bend to the top
    assert!(r.midi.inject("k", &[0xC0, 5])); // program change: not recorded
    r.run_until("beat 9", |sh| sh.app.studio.view.playhead_beats > 9.0);
    r.click(RECORD);
    r.run_until("the recording is done", |sh| !sh.is_recording());
    let controls: Vec<_> =
        r.sh.project()
            .unwrap()
            .clips
            .iter()
            .flat_map(|c| {
                c.controls
                    .iter()
                    .map(move |e| (e.kind, e.number, e.value, c.start + e.beat))
            })
            .collect();
    assert_eq!(controls.len(), 2, "{controls:?}");
    assert_eq!((controls[0].0, controls[0].1, controls[0].2), (0, 64, 127));
    assert_eq!((controls[1].0, controls[1].2), (1, 8191));
    assert!(
        controls[0].3 > 8.2 && controls[0].3 < 8.7,
        "at the beat it was played: {controls:?}"
    );
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    let left: usize =
        r.sh.project()
            .unwrap()
            .clips
            .iter()
            .map(|c| c.controls.len())
            .sum();
    assert_eq!(left, 0, "undo takes the recorded controllers out again");
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    let again: usize =
        r.sh.project()
            .unwrap()
            .clips
            .iter()
            .map(|c| c.controls.len())
            .sum();
    assert_eq!(again, 2, "redo brings them back");
}
