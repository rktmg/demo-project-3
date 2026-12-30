//! Campaign 8 / ADR-0012 through the real shell with real mouse and keyboard events: the gestures that used to reach the project
//! only through the view mirror (clip move / resize / delete / duplicate, Piano Roll notes, track duplicate / reorder, Beat Lab
//! placement) are now typed, validated ProjectManager commands. Each gesture is ONE undo step named by typed commands (never an
//! untyped `Edit`), undo and redo are exact (the saved text), and a refused change never reaches the project.
//! AUTOMATED headless tests; nothing is placed by writing into the state.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;

struct Rig {
    sh: StudioShell,
}

fn rig(tag: &str) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-gc-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("gc", "Gc");
    p.tracks = vec![
        Track::new(1, "Keys A", TrackKind::Midi),
        Track::new(2, "Keys B", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    for (id, track, start) in [(1, 1, 0.0), (2, 2, 4.0)] {
        let mut c = Clip::new_audio(id, track, "", start, 4.0);
        c.kind = ClipKind::Midi;
        c.notes = vec![Note {
            id: 1,
            pitch: 64,
            velocity: 90.0,
            start: 0.0,
            length: 1.0,
            raw: yamaar_core::Obj::new(),
        }]
        .into();
        p.clips.push(c);
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    Rig { sh }
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn m(&self) -> &yamaar_edit::manager::ProjectManager {
        self.sh.app.manager.as_ref().unwrap()
    }
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn text(&mut self) -> String {
        self.pump();
        yamaar_project::write_project_string(self.sh.project().unwrap())
    }
    fn clip_rect(&self, id: i64) -> Rect {
        let st = &self.sh.app.studio;
        let rows = yamaar_ui::studio::arrangement_rows(st);
        let c = st.clips.iter().find(|c| c.id == id).expect("clip");
        let r = yamaar_ui::arrangement::clip_rect(&st.view, &rows[c.row], c);
        let g = yamaar_ui::studio::nav_geometry();
        Rect::new(g.hbar.x + r.x, 144.0 + r.y, r.w, r.h)
    }
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.sh.app.mouse_down(from.0, from.1);
        self.sh
            .app
            .mouse_drag((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        self.sh.app.mouse_drag(to.0, to.1);
        self.sh.app.mouse_up_at(Some(to));
        self.pump();
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn centre(&self, id: i64) -> (f32, f32) {
        let r = self.clip_rect(id);
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    /// One gesture = one undo step named by typed commands; undo and redo are exact. Returns the step's command.
    fn one_typed_step(&mut self, what: &str, gesture: impl FnOnce(&mut Rig)) -> C {
        let before = self.text();
        self.sh.app.clear_history();
        gesture(self);
        let after = self.text();
        assert_ne!(before, after, "{what}: the gesture changed nothing");
        assert_eq!(self.m().depth(), 1, "{what}: exactly one undo step");
        assert_eq!(
            self.m().unnamed_steps(),
            0,
            "{what}: not an untyped host edit"
        );
        let cmd = self.m().last_command().cloned().expect("a step");
        assert!(!matches!(cmd, C::Edit), "{what}: {cmd:?}");
        assert!(self.sh.app.undo(), "{what}: undo");
        assert_eq!(self.text(), before, "{what}: undo is exact");
        assert!(self.sh.app.redo(), "{what}: redo");
        assert_eq!(self.text(), after, "{what}: redo is exact");
        cmd
    }
}

fn names(c: &C) -> String {
    format!("{c:?}").chars().take(60).collect()
}

#[test]
fn moving_a_clip_is_one_typed_step() {
    let mut r = rig("move");
    let c = r.centre(1);
    let cmd = r.one_typed_step("move clip", |r| r.drag(c, (c.0 + 160.0, c.1)));
    assert!(
        matches!(&cmd, C::SetClips { clips } if clips.len() == 1 && clips[0].id == 1),
        "{}",
        names(&cmd)
    );
    assert!(r.p().clips.iter().find(|c| c.id == 1).unwrap().start > 0.0);
}

#[test]
fn resizing_a_clip_by_its_edge_is_one_typed_step() {
    let mut r = rig("resize");
    let rc = r.clip_rect(2);
    let edge = (rc.x + rc.w - 2.0, rc.y + rc.h * 0.5);
    let cmd = r.one_typed_step("resize clip", |r| r.drag(edge, (edge.0 - 80.0, edge.1)));
    assert!(matches!(&cmd, C::SetClips { .. }), "{}", names(&cmd));
    assert!(r.p().clips.iter().find(|c| c.id == 2).unwrap().length < 4.0);
}

#[test]
fn deleting_and_duplicating_clips_are_one_typed_step_each() {
    let mut r = rig("deldup");
    let c = r.centre(1);
    r.click(c.0, c.1);
    let cmd = r.one_typed_step("duplicate clip", |r| {
        assert!(r.sh.app.key(AppKey::Duplicate));
        r.pump();
    });
    assert!(format!("{cmd:?}").contains("AddClips"), "{}", names(&cmd));
    assert_eq!(r.p().clips.len(), 3);
    let c = r.centre(2);
    r.click(c.0, c.1);
    let cmd = r.one_typed_step("delete clip", |r| {
        assert!(r.sh.app.key(AppKey::Delete));
        r.pump();
    });
    assert!(
        format!("{cmd:?}").contains("RemoveClips") || format!("{cmd:?}").contains("DeleteClip"),
        "{}",
        names(&cmd)
    );
    assert_eq!(r.p().clips.len(), 2);
}

#[test]
fn splitting_a_clip_names_its_commands() {
    let mut r = rig("split");
    let c = r.centre(2);
    r.click(c.0, c.1);
    let cmd = r.one_typed_step("split clip", |r| {
        assert!(r.sh.app.split_selected_at(6.0));
        r.pump();
    });
    let s = format!("{cmd:?}");
    assert!(
        s.contains("AddClips") && s.contains("SetClips"),
        "{}",
        names(&cmd)
    );
}

#[test]
fn a_piano_roll_note_gesture_is_one_set_clip_midi_step() {
    use yamaar_ui::pianoroll::{editor_geometry, KEY_H};
    use yamaar_ui::studio::lower_zone_rect;
    let mut r = rig("piano");
    let c = r.centre(1);
    r.click(c.0, c.1); // select the clip: the MIDI Editor shows it
    r.sh.app.studio.open_page = 2;
    r.sh.app.studio.piano.scroll_y = (127 - 72) as f32 * KEY_H + 1.0;
    r.pump();
    let g = editor_geometry(lower_zone_rect()).grid;
    let (ppb, top, off) = {
        let pe = &r.sh.app.studio.piano;
        (pe.ppb, pe.top_pitch(), pe.scroll_off())
    };
    let at = |beat: f64, pitch: i32| {
        (
            g.x + (beat * ppb) as f32,
            g.y + (top - pitch) as f32 * KEY_H + 2.0 - off + KEY_H * 0.5,
        )
    };
    r.sh.app.studio.selected_tool = 1; // the Draw tool (see piano_roll_edit.rs)
    let (a, b) = (at(1.01, 70), at(2.0, 70));
    let cmd = r.one_typed_step("draw note", |r| r.drag(a, b));
    assert!(
        matches!(&cmd, C::SetClipMidi { clip: 1, notes, .. } if notes.len() == 2),
        "{}",
        names(&cmd)
    );
}

#[test]
fn duplicating_and_moving_a_track_are_typed_and_keep_their_clips() {
    let mut r = rig("tracks");
    let hdr = |row: usize| {
        (
            yamaar_ui::studio::side_w() + 30.0,
            150.0 + row as f32 * 72.0,
        )
    };
    let pick = |r: &mut Rig, item: &str| {
        let e =
            r.sh.app
                .menu_entries()
                .into_iter()
                .find(|e| e.0 == item)
                .unwrap_or_else(|| panic!("no menu entry {item}"));
        assert!(e.1, "{item} is disabled");
        r.click(e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0);
    };
    let cmd = r.one_typed_step("duplicate track", |r| {
        r.click(hdr(0).0, hdr(0).1);
        r.sh.app.context_click(hdr(0).0, hdr(0).1);
        pick(r, "Duplicate track");
    });
    assert!(format!("{cmd:?}").contains("AddTrack"), "{}", names(&cmd));
    assert_eq!(r.p().tracks.len(), 4);
    assert_eq!(r.p().clips.len(), 3, "the duplicate keeps its clip");
    let cmd = r.one_typed_step("move track", |r| {
        r.sh.app.context_click(hdr(1).0, hdr(1).1);
        pick(r, "Move down");
    });
    assert!(matches!(&cmd, C::SetTrackOrder { .. }), "{}", names(&cmd));
}

#[test]
fn a_refused_view_change_never_reaches_the_project() {
    let mut r = rig("refused");
    let before = r.text();
    // the view is made to hold a clip the model cannot accept (a clip of length 0): it is refused, the project is untouched
    // and the Studio is redrawn from the manager
    r.sh.app.studio.clips[0].length = 0.0;
    let revision = r.m().revision();
    r.pump();
    r.sh.app.sync_to_model();
    assert_eq!(r.text(), before, "the project is untouched");
    assert!(r.m().revision() >= revision);
    assert!(
        r.sh.app.studio.clips[0].length > 0.0,
        "the view shows the project again"
    );
    assert!(
        r.sh.app.studio.status_message.contains("refused"),
        "{}",
        r.sh.app.studio.status_message
    );
}
