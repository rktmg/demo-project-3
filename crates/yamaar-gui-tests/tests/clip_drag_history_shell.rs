//! Drags that change clips over several mouse movements (move, resize, Piano Roll notes), through the real shell after
//! earlier clip edits: each drag is one undo step with exact undo and redo, and its later frames never make the history
//! fall back to whole-project deltas. Studio Mode and Beat Lab Mode, and a 5,000-clip project. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::pianoroll::{editor_geometry, KEY_H};
use yamaar_ui::studio;

/// Clips 1 and 2 are MIDI (two notes and one), clip 3 is audio; `more` clips are added after them on later tracks.
fn project(more: i64) -> Project {
    let mut p = Project::new("cd", "ClipDrag");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Keys A", TrackKind::Midi),
        Track::new(2, "Keys B", TrackKind::Midi),
        Track::new(3, "Audio", TrackKind::Audio),
        Track::new(4, "Bulk", TrackKind::Audio),
        Track::new(9, "Master", TrackKind::Master),
    ];
    let note = |id, pitch, start| Note {
        id,
        pitch,
        velocity: 90.0,
        start,
        length: 1.0,
        raw: yamaar_core::Obj::new(),
    };
    for (id, track, start) in [(1, 1, 2.0), (2, 2, 10.0), (3, 3, 2.0)] {
        let mut c = Clip::new_audio(id, track, "", start, 4.0);
        if id < 3 {
            c.kind = ClipKind::Midi;
            c.notes = vec![note(1, 70, 0.5)].into();
            if id == 1 {
                c.notes.push(note(2, 70, 2.5));
            }
        }
        p.clips.push(c);
    }
    for i in 0..more {
        p.clips
            .push(Clip::new_audio(100 + i, 4, "", 20.0 + (i / 2) as f64, 1.0));
    }
    p
}

struct Rig {
    sh: StudioShell,
}

fn rig(tag: &str, more: i64) -> Rig {
    studio::set_side_width(325.0);
    let dir = std::env::temp_dir().join(format!("yamaar-clipdrag-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&project(more))).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    Rig { sh }
}

type At = (f32, f32);

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn text(&mut self) -> String {
        self.pump();
        yamaar_project::write_project_string(self.sh.project().unwrap())
            .lines()
            .filter(|l| {
                let l = l.trim_start();
                !l.starts_with("\"version\"") && !l.starts_with("\"lane\"")
            })
            .map(|l| l.trim_end_matches(','))
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn form(&self) -> (usize, u64) {
        self.sh.app.manager.as_ref().unwrap().history_form()
    }
    fn depth(&self) -> usize {
        self.sh.app.manager.as_ref().unwrap().depth()
    }
    /// Earlier work in the history: clip edits of another clip, each its own step.
    fn earlier_edits(&mut self, n: usize) {
        for _ in 0..n {
            self.sh.app.remember_for_undo();
            let c = self.sh.app.studio.clips.iter_mut().find(|c| c.id == 2);
            c.expect("clip 2").start += 0.25;
            self.pump();
        }
        assert_eq!(self.form(), (0, 0), "earlier edits");
    }
    fn clip(&self, id: i64) -> Rect {
        let st = &self.sh.app.studio;
        let rows = studio::arrangement_rows(st);
        let c = st.clips.iter().find(|c| c.id == id).expect("clip");
        let r = yamaar_ui::arrangement::clip_rect(&st.view, &rows[c.row], c);
        Rect::new(studio::nav_geometry().hbar.x + r.x, 144.0 + r.y, r.w, r.h)
    }
    fn middle(&self, id: i64) -> At {
        let r = self.clip(id);
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }
    /// Press at `from`, move through `path`, release at its end. `pump`: a frame after every movement, as in the window;
    /// without it all the movements and the release arrive before the next frame.
    fn drag(&mut self, from: At, path: &[At], pump: bool) {
        self.sh.app.mouse_down(from.0, from.1);
        if pump {
            self.pump();
        }
        for (k, p) in path.iter().enumerate() {
            self.sh.app.mouse_drag(p.0, p.1);
            if pump {
                self.pump();
                assert_eq!(self.form(), (0, 0), "movement {}", k + 1);
            }
        }
        self.sh.app.mouse_up_at(path.last().copied());
    }
    /// `gesture` is ONE step with exact undo and redo, and leaves the history sparse.
    fn one_step(&mut self, what: &str, gesture: impl FnOnce(&mut Rig)) {
        let (before, n) = (self.text(), self.depth());
        gesture(self);
        let after = self.text();
        assert!(after != before, "{what}: nothing changed");
        assert_eq!(self.depth(), n + 1, "{what}: one step");
        assert_eq!(self.form(), (0, 0), "{what}");
        assert!(self.sh.app.undo(), "{what}");
        assert!(self.text() == before, "{what}: undo");
        assert!(self.sh.app.redo(), "{what}");
        assert!(self.text() == after, "{what}: redo");
        assert_eq!(self.form(), (0, 0), "{what}: after undo / redo");
    }
}

/// Four movements going right from `from` (`dx` in total).
fn path(from: At, dx: f32) -> [At; 4] {
    [0.25, 0.5, 0.75, 1.0].map(|t| (from.0 + dx * t, from.1))
}

fn move_and_resize(pump: bool) {
    let mut r = rig("arr", 0);
    r.earlier_edits(3);
    r.one_step("move", |r| {
        let c = r.middle(1);
        r.drag(c, &path(c, 160.0), pump);
    });
    r.one_step("resize right", |r| {
        let c = r.clip(1);
        let from = (c.right() - 3.0, c.y + c.h / 2.0);
        r.drag(from, &path(from, 120.0), pump);
    });
    r.one_step("resize left", |r| {
        let c = r.clip(1);
        let from = (c.x + 3.0, c.y + c.h / 2.0);
        r.drag(from, &path(from, 80.0), pump);
    });
    r.one_step("move two clips", |r| {
        for c in r.sh.app.studio.clips.iter_mut() {
            c.selected = c.id == 1 || c.id == 3;
        }
        let c = r.middle(3);
        r.drag(c, &path(c, 120.0), pump);
    });
}

#[test]
fn studio_clip_move_and_resize_over_many_frames() {
    move_and_resize(true);
}

#[test]
fn studio_clip_movements_that_arrive_between_two_frames() {
    move_and_resize(false);
}

/// Selects MIDI clip 1, opens the MIDI Editor and gives the point of (beat, pitch) in it.
fn open_piano(r: &mut Rig) -> impl Fn(f64, i32) -> At {
    let c = r.middle(1);
    r.sh.app.mouse_down(c.0, c.1);
    r.sh.app.mouse_up_at(Some(c));
    r.sh.app.studio.open_page = 2;
    r.sh.app.studio.piano.scroll_y = (127 - 72) as f32 * KEY_H + 1.0;
    r.pump();
    let g = editor_geometry(studio::lower_zone_rect()).grid;
    let pe = &r.sh.app.studio.piano;
    let (ppb, top, off) = (pe.ppb, pe.top_pitch(), pe.scroll_off());
    move |beat, pitch| {
        (
            g.x + (beat * ppb) as f32,
            g.y + (top - pitch) as f32 * KEY_H + 2.0 - off + KEY_H * 0.5,
        )
    }
}

#[test]
fn studio_piano_roll_note_drags_over_many_frames() {
    let mut r = rig("piano", 0);
    r.earlier_edits(3);
    let at = open_piano(&mut r);
    let ppb = r.sh.app.studio.piano.ppb as f32;
    r.one_step("move a note", |r| {
        let a = at(1.0, 70);
        let p = [at(1.3, 71), at(1.6, 71), at(1.9, 72), at(2.2, 71)];
        r.drag(a, &p, true);
    });
    r.one_step("resize a note", |r| {
        let n =
            r.sh.app
                .studio
                .clips
                .iter()
                .find(|c| c.id == 1)
                .map(|c| c.notes[1].clone())
                .unwrap();
        let end = at(n.start + n.length, n.pitch);
        let from = (end.0 - 3.0, end.1);
        r.drag(from, &path(from, ppb * 0.8), true);
    });
    r.sh.app.studio.selected_tool = 0;
    r.one_step("draw and size a note", |r| {
        let a = at(0.1, 68);
        r.drag(a, &path(a, ppb * 1.5), true);
    });
    // a note dragged onto its neighbour: the release shortens the earlier one, in the same step
    r.one_step("move onto a note", |r| {
        let notes =
            r.sh.app
                .studio
                .clips
                .iter()
                .find(|c| c.id == 1)
                .unwrap()
                .notes
                .clone();
        let (a, b) = (&notes[0], &notes[1]);
        let from = at(a.start + a.length / 2.0, a.pitch);
        let to = at(b.start - a.length / 4.0, b.pitch);
        let mid = at(a.start + a.length, b.pitch);
        r.drag(from, &[mid, to], true);
    });
}

#[test]
fn consecutive_different_drags_without_a_frame_between_stay_separate_steps() {
    {
        let mut r = rig("rapid", 0);
        r.earlier_edits(3);
        let mut states = vec![r.text()];
        let n = r.depth();
        let c = r.middle(1);
        r.drag(c, &path(c, 120.0), false);
        let c = r.clip(1);
        let from = (c.right() - 3.0, c.y + c.h / 2.0);
        r.drag(from, &path(from, 80.0), false);
        let c = r.middle(3);
        r.drag(c, &path(c, 160.0), false);
        assert_eq!(r.depth(), n + 3, "a step per drag");
        assert_eq!(r.form(), (0, 0));
        states.push(r.text());
        for _ in 0..3 {
            assert!(r.sh.app.undo());
        }
        assert!(r.text() == states[0], "all three undone");
        for _ in 0..3 {
            assert!(r.sh.app.redo());
        }
        assert!(r.text() == states[1], "all three redone");
        assert_eq!(r.form(), (0, 0));
    }
}

#[test]
fn cancelled_and_interrupted_drags() {
    {
        let mut r = rig("cancel", 0);
        r.earlier_edits(3);
        // taken back to where it started: the clip is where it was, undo and redo keep it there
        let (start, n) = (r.text(), r.depth());
        let c = r.middle(1);
        r.drag(
            c,
            &[(c.0 + 80.0, c.1), (c.0 + 160.0, c.1), (c.0 + 80.0, c.1), c],
            true,
        );
        assert!(r.text() == start, "back where it was");
        assert!(r.depth() <= n + 1);
        assert_eq!(r.form(), (0, 0));
        // the release is lost (no position, or none at all): the next drag is its own exact step
        let c = r.middle(3);
        r.sh.app.mouse_down(c.0, c.1);
        r.sh.app.mouse_drag(c.0 + 40.0, c.1);
        r.pump();
        r.sh.app.mouse_drag(c.0 + 80.0, c.1);
        r.pump();
        r.sh.app.mouse_up_at(None);
        r.pump();
        r.one_step("drag after a release without a position", |r| {
            let c = r.middle(1);
            r.drag(c, &path(c, 120.0), true);
        });
        let c = r.middle(3);
        r.sh.app.mouse_down(c.0, c.1);
        r.sh.app.mouse_drag(c.0 + 40.0, c.1);
        r.pump();
        r.sh.app.mouse_drag(c.0 + 80.0, c.1);
        r.pump();
        r.one_step("drag after a release that never came", |r| {
            let c = r.middle(1);
            r.drag(c, &path(c, -80.0), true);
        });
        // undo while the button is still held is refused; after the release it takes the whole drag back exactly
        let before = r.text();
        let c = r.middle(3);
        r.sh.app.mouse_down(c.0, c.1);
        for p in path(c, 120.0) {
            r.sh.app.mouse_drag(p.0, p.1);
            r.pump();
        }
        let held = r.text();
        assert!(held != before);
        assert!(!r.sh.app.undo(), "refused mid-drag");
        assert!(r.text() == held);
        r.sh.app.mouse_up_at(None);
        assert!(r.text() == held);
        assert!(r.sh.app.undo());
        assert!(r.text() == before, "undo after the drag");
        assert_eq!(r.form(), (0, 0));
    }
}

/// A change nothing records, while no drag is going on, still falls back to whole-project deltas.
#[test]
fn a_view_change_outside_a_drag_still_converts_the_history() {
    let mut r = rig("foreign", 0);
    r.earlier_edits(3);
    let c = r.middle(1);
    r.drag(c, &path(c, 120.0), true);
    r.pump();
    r.sh.app.studio.clips[0].start += 1.0;
    r.pump();
    assert_eq!(r.form().1, 1);
}

#[test]
fn five_thousand_clips_with_history_drag_without_conversion() {
    let mut r = rig("large", 4997);
    r.earlier_edits(25);
    r.one_step("move in a large project", |r| {
        let c = r.middle(1);
        r.drag(c, &path(c, 160.0), true);
    });
    r.one_step("resize in a large project", |r| {
        let c = r.clip(1);
        let from = (c.right() - 3.0, c.y + c.h / 2.0);
        r.drag(from, &path(from, 120.0), true);
    });
}
