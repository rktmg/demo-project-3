//! Recording, freeze, bounce and project replacement through the real shell after earlier clip edits, in Studio Mode and
//! Beat Lab Mode: each is one undo step that restores the exact project, none converts the history to whole-project
//! deltas, and opening another project drops the old history without converting it first.
//!
//! AUTOMATED headless tests. Audio and MIDI back-ends are TEST DOUBLES (`ManualBackend`, scripted capture and MIDI input):
//! they prove the wiring and the history, and say nothing about real devices.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Asset, Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::app::TrackRenderRequest;
use yamaar_ui::browser::ProjectRequest;
use yamaar_ui::settings::SettingsRequest;
use yamaar_ui::studio;

mod support;
use support::mic::Mic;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);
const TONE: i64 = 3;

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    midi: Scripted,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// An armed audio track, an armed MIDI track with a clip, and an unarmed audio track with real audio (for freeze / bounce).
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-hostedit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = AudioBuffer::new(48000, 2, 48000);
    for i in 0..48000 {
        let v = 0.4 * (i as f32 * 0.0292).sin();
        b.channels[0][i] = v;
        b.channels[1][i] = v;
    }
    let wavp = dir.join("tone.wav");
    std::fs::write(&wavp, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();

    let mut p = Project::new("he", "HostEdits");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    p.assets.push(Asset {
        id: "a".into(),
        storage: "absolute".into(),
        path: wavp.display().to_string(),
        relative_path: String::new(),
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        channels: 2,
        raw: Default::default(),
    });
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    let mut keys = Track::new(2, "Keys", TrackKind::Midi);
    keys.armed = true;
    p.tracks = vec![
        vox,
        keys,
        Track::new(TONE, "Tone", TrackKind::Audio),
        Track::new(9, "Master", TrackKind::Master),
    ];
    let mut midi_clip = Clip::new_audio(30, 2, "", 0.0, 16.0);
    midi_clip.kind = ClipKind::Midi;
    midi_clip.notes = vec![Note {
        id: 1,
        pitch: 50,
        velocity: 100.0,
        start: 12.0,
        length: 0.5,
        raw: Default::default(),
    }]
    .into();
    p.clips.push(midi_clip);
    for i in 0..3 {
        p.clips
            .push(Clip::new_audio(40 + i, TONE, "a", i as f64 * 2.0, 2.0));
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();

    studio::set_side_width(325.0);
    let manual = ManualBackend::default();
    let midi = Scripted::new();
    midi.add_input("k", "Keystation");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(midi.clone()),
        Some(dir.join("cfg")),
    ));
    sh.app
        .studio
        .settings
        .requests
        .push(SettingsRequest::SetInput(Some(0)));
    sh.pump_settings();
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
    fn text(&self) -> String {
        yamaar_project::write_project_string(self.sh.project().unwrap())
    }

    /// (whole-project delta steps in the history, history conversions so far).
    fn form(&self) -> (usize, u64) {
        self.sh.app.manager.as_ref().unwrap().history_form()
    }

    fn depth(&self) -> usize {
        self.sh.app.manager.as_ref().unwrap().depth()
    }

    /// An ordinary clip edit: the MIDI clip moves (one recorded step).
    fn edit_clip(&mut self) {
        let depth = self.depth();
        self.sh.app.remember_for_undo();
        let c = self.sh.app.studio.clips.iter_mut().find(|c| c.id == 30);
        c.expect("the MIDI clip").start += 0.25;
        self.sh.pump(Some(Duration::ZERO));
        assert_eq!(self.depth(), depth + 1, "the move is one step");
    }

    /// Drags the MIDI clip over four movements with a frame after each: its body (a move) or its right edge (a resize).
    fn drag_clip(&mut self, resize: bool) {
        self.sh.app.studio.view.ppb = 40.0;
        // the grabbed end is brought into view: the clip has moved right over the session
        let clips = &self.sh.app.studio.clips;
        let c = clips.iter().find(|c| c.id == 30).expect("the MIDI clip");
        let end = if resize { c.start + c.length } else { c.start };
        self.sh.app.studio.view.scroll_x = (end * 40.0 - 400.0).max(0.0);
        self.sh.pump(Some(Duration::ZERO));
        let st = &self.sh.app.studio;
        let rows = studio::arrangement_rows(st);
        let c = st.clips.iter().find(|c| c.id == 30).expect("the MIDI clip");
        let rect = yamaar_ui::arrangement::clip_rect(&st.view, &rows[c.row], c);
        let left = studio::nav_geometry().hbar.x + rect.x;
        let y = 144.0 + rect.y + rect.h / 2.0;
        let x = if resize {
            left + rect.w - 3.0
        } else {
            left + 30.0
        };
        self.sh.app.mouse_down(x, y);
        self.sh.pump(Some(Duration::ZERO));
        for k in 1..=4 {
            self.sh.app.mouse_drag(x + 20.0 * k as f32, y);
            self.sh.pump(Some(Duration::ZERO));
            assert_eq!(self.form(), (0, 0), "movement {k}");
            // editing shortcuts are refused while the clip is held
            let (depth, text) = (self.depth(), self.text());
            for key in [
                AppKey::Undo,
                AppKey::Redo,
                AppKey::Delete,
                AppKey::Cut,
                AppKey::Paste,
                AppKey::Duplicate,
                AppKey::Split,
            ] {
                assert!(!self.sh.app.key(key), "{key:?} while dragging");
            }
            self.sh.pump(Some(Duration::ZERO));
            assert_eq!((self.depth(), self.text()), (depth, text), "movement {k}");
        }
        self.sh.app.mouse_up_at(Some((x + 80.0, y)));
        self.sh.pump(Some(Duration::ZERO));
    }

    fn pull(&self, blocks: usize) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        for _ in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
        }
    }

    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(&mut self.sh) {
            assert!(
                Instant::now() < end,
                "timed out: {what} ({})",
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

    fn click_record(&mut self) {
        self.sh.app.mouse_down(RECORD.0, RECORD.1);
        self.sh.app.mouse_up_at(Some(RECORD));
        self.sh.pump(Some(Duration::ZERO));
    }

    /// Records audio and MIDI together from beat 8; one note is played.
    fn record(&mut self, pitch: u8) {
        self.run_until("the transport has stopped", |sh| {
            !sh.app.studio.header.playing
        });
        self.sh.app.set_playhead(8.0, false);
        self.click_record();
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
        self.click_record();
        self.run_until("the files are written", |sh| !sh.is_recording());
        // a few ordinary frames: the view must not write unrecorded clip changes afterwards
        for _ in 0..3 {
            self.sh.pump(Some(Duration::ZERO));
        }
    }

    fn render(&mut self, r: TrackRenderRequest) {
        self.sh.app.track_render_requests.push(r);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.sh.pump_track_render();
            self.sh.pump(Some(Duration::ZERO));
            if !self.sh.app.studio.status_message.starts_with("Rendering")
                && self.sh.app.track_render_requests.is_empty()
            {
                break;
            }
            assert!(Instant::now() < end, "the render never finished");
            std::thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..3 {
            self.sh.pump(Some(Duration::ZERO));
        }
    }

    /// Runs `op`, which adds `steps` undo steps; then takes them back and forth, exactly.
    fn checked(&mut self, what: &str, steps: usize, op: impl FnOnce(&mut Rig)) {
        let (before, depth) = (self.text(), self.depth());
        op(self);
        let after = self.text();
        assert!(after != before, "{what}: nothing changed");
        assert_eq!(self.depth(), depth + steps, "{what}: steps");
        assert_eq!(self.form(), (0, 0), "{what}: the history was converted");
        for _ in 0..steps {
            assert!(self.sh.app.undo(), "{what}");
            self.sh.pump(Some(Duration::ZERO));
        }
        assert!(self.text() == before, "{what}: undo");
        for _ in 0..steps {
            assert!(self.sh.app.redo(), "{what}");
            self.sh.pump(Some(Duration::ZERO));
        }
        assert!(self.text() == after, "{what}: redo");
        assert_eq!(self.form(), (0, 0), "{what}: after undo / redo");
    }
}

fn long_session() {
    let mut r = rig("cycles");
    let start = r.text();
    for _ in 0..10 {
        r.edit_clip();
    }
    for cycle in 0..3u8 {
        r.edit_clip();
        // the MIDI take and the audio take are one step each
        r.checked("record", 2, |r| r.record(60 + cycle));
        r.checked("move a clip after recording", 1, |r| r.drag_clip(false));
        r.edit_clip();
        r.checked("freeze", 1, |r| r.render(TrackRenderRequest::Freeze(TONE)));
        r.checked("resize a clip while frozen", 1, |r| r.drag_clip(true));
        r.checked("unfreeze", 1, |r| {
            r.render(TrackRenderRequest::Unfreeze(TONE))
        });
        r.checked("bounce to a new track", 1, |r| {
            r.render(TrackRenderRequest::Bounce {
                track: TONE,
                replace: false,
            })
        });
        // the bounce muted the source: undo it so that the next cycle renders sound again
        assert!(r.sh.app.undo());
        r.sh.pump(Some(Duration::ZERO));
        r.checked("bounce in place", 1, |r| {
            r.render(TrackRenderRequest::Bounce {
                track: TONE,
                replace: true,
            })
        });
        r.checked("move a clip after bouncing", 1, |r| r.drag_clip(false));
        r.checked("resize a clip after bouncing", 1, |r| r.drag_clip(true));
        r.edit_clip();
        assert_eq!(r.form(), (0, 0), "cycle {cycle}");
    }
    let end = r.text();
    let depth = r.depth();
    while r.sh.app.undo() {
        r.sh.pump(Some(Duration::ZERO));
    }
    assert!(r.text() == start, "everything undone");
    for _ in 0..depth {
        assert!(r.sh.app.redo());
        r.sh.pump(Some(Duration::ZERO));
    }
    assert!(r.text() == end, "everything redone");
    assert_eq!(r.form(), (0, 0));
}

#[test]
fn studio_record_freeze_and_bounce_cycles_keep_the_history_sparse() {
    long_session();
}

fn replacing() {
    let mut r = rig("replace");
    let original = r.dir.join("song.json").display().to_string();
    let other = r.dir.join("other.json");
    std::fs::write(&other, r.text()).unwrap();
    let request = |r: &mut Rig, q: ProjectRequest| {
        r.sh.app.project_requests.push(q);
        r.sh.pump_project_requests();
        r.sh.pump(Some(Duration::ZERO));
    };
    let session = |r: &mut Rig| {
        for _ in 0..25 {
            r.edit_clip();
        }
        assert_eq!(r.form(), (0, 0));
    };
    // nothing was converted on the way, nothing of the old project can be undone, and editing works as before
    let fresh = |r: &mut Rig, what: &str| {
        assert_eq!(r.form(), (0, 0), "{what}: obsolete history was converted");
        assert_eq!(r.depth(), 0, "{what}");
        let opened = r.text();
        assert!(!r.sh.app.undo() && !r.sh.app.redo(), "{what}");
        assert!(r.text() == opened, "{what}");
    };

    session(&mut r);
    let edited = r.text();
    request(
        &mut r,
        ProjectRequest::OpenFile(other.display().to_string()),
    );
    fresh(&mut r, "open");

    // opening kept the unsaved session as a recovery copy
    let copy = find(&r.dir.join("cfg"), yamaar_app::autosave::EXT).expect("a recovery copy");
    session(&mut r);
    request(&mut r, ProjectRequest::OpenFile(copy.display().to_string()));
    fresh(&mut r, "recovery");
    let back = r.sh.project().unwrap().clips.clone();
    let want = yamaar_project::read_project_str(&edited).unwrap().clips;
    assert!(back == want, "the recovered project holds the session");

    session(&mut r);
    request(
        &mut r,
        ProjectRequest::NewFromTemplate("Beat Making".into()),
    );
    fresh(&mut r, "new from template");

    request(&mut r, ProjectRequest::OpenFile(original));
    fresh(&mut r, "open again");
    r.checked("an edit after all that", 1, |r| r.edit_clip());
}

fn find(dir: &std::path::Path, ext: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find(&p, ext) {
                return Some(f);
            }
        } else if p.extension().is_some_and(|x| x == ext) {
            return Some(p);
        }
    }
    None
}

#[test]
fn studio_open_recovery_and_template_drop_the_old_history_without_converting_it() {
    replacing();
}
