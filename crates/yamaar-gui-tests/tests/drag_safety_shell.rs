//! Held drags against editing shortcuts and lost releases, through the real shell: clip and note drags refuse Undo, Redo,
//! Delete, Cut, Paste, Duplicate and Split; Channel Rack gestures stay one step with a sparse history; an abandoned tempo
//! or time-signature drag does not take in the next edit, and an edit command given while one is held ends it. Studio
//! Mode and Beat Lab Mode. AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::app::{AppKey, PianoKey};
use yamaar_ui::beatstation as bs;
use yamaar_ui::pianoroll::{editor_geometry, KEY_H};
use yamaar_ui::studio;
use yamaar_window as w;

const KEYS: [AppKey; 7] = [
    AppKey::Undo,
    AppKey::Redo,
    AppKey::Delete,
    AppKey::Cut,
    AppKey::Paste,
    AppKey::Duplicate,
    AppKey::Split,
];
const BPM: (f32, f32) = (600.0, 26.0);
const SIG: (f32, f32) = (680.0, 26.0);

type At = (f32, f32);

/// Clips 1 (MIDI, two notes) and 2 (MIDI) and 3 (audio, the last of the list).
fn clips_project() -> Project {
    let mut p = Project::new("ds", "DragSafety");
    p.tracks = vec![
        Track::new(1, "Keys A", TrackKind::Midi),
        Track::new(2, "Keys B", TrackKind::Midi),
        Track::new(3, "Audio", TrackKind::Audio),
        Track::new(9, "Master", TrackKind::Master),
    ];
    let note = |id, start| Note {
        id,
        pitch: 70,
        velocity: 90.0,
        start,
        length: 1.0,
        raw: yamaar_core::Obj::new(),
    };
    for (id, track, start) in [(1, 1, 2.0), (2, 2, 10.0), (3, 3, 2.0)] {
        let mut c = Clip::new_audio(id, track, "", start, 4.0);
        if id < 3 {
            c.kind = ClipKind::Midi;
            c.notes = vec![note(1, 0.5)].into();
            if id == 1 {
                c.notes.push(note(2, 2.5));
            }
        }
        p.clips.push(c);
    }
    p
}

struct Rig {
    sh: StudioShell,
}

fn open(mut p: Project) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    studio::set_side_width(325.0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-dragsafe-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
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

fn clips() -> Rig {
    open(clips_project())
}

/// The "Beat Making" template with the Channel Rack open.
fn rack() -> Rig {
    let mut r = open(yamaar_app::templates::build("Beat Making", 120.0, 4));
    r.sh.app.studio.open_page = 5;
    r.pump();
    r
}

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
    fn down(&mut self, at: At) {
        self.sh.app.mouse_down(at.0, at.1);
        self.pump();
    }
    fn to(&mut self, at: At) {
        self.sh.app.mouse_drag(at.0, at.1);
        self.pump();
    }
    fn up(&mut self, at: At) {
        self.sh.app.mouse_up_at(Some(at));
        self.pump();
    }
    fn click(&mut self, at: At) {
        self.down(at);
        self.up(at);
    }
    fn drag(&mut self, from: At, path: &[At]) {
        self.down(from);
        for p in path {
            self.to(*p);
        }
        self.up(*path.last().unwrap());
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo(), "undo");
        self.pump();
    }
    fn redo(&mut self) {
        assert!(self.sh.app.redo(), "redo");
        self.pump();
    }
    /// An ordinary recorded edit of clip 2.
    fn nudge(&mut self) {
        self.sh.app.remember_for_undo();
        let c = self.sh.app.studio.clips.iter_mut().find(|c| c.id == 2);
        c.expect("clip 2").start += 0.25;
        self.pump();
    }
    /// `gesture` is one step, sparse history, exact undo and redo.
    fn one_step(&mut self, what: &str, gesture: impl FnOnce(&mut Rig)) {
        let (before, n) = (self.text(), self.depth());
        gesture(self);
        let after = self.text();
        assert!(after != before, "{what}: nothing changed");
        assert_eq!(self.depth(), n + 1, "{what}: one step");
        assert_eq!(self.form(), (0, 0), "{what}");
        self.undo();
        assert!(self.text() == before, "{what}: undo");
        self.redo();
        assert!(self.text() == after, "{what}: redo");
        assert_eq!(self.form(), (0, 0), "{what}: after undo / redo");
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
    fn right_edge(&self, id: i64) -> At {
        let r = self.clip(id);
        (r.right() - 3.0, r.y + r.h / 2.0)
    }
    /// Opens the MIDI Editor on clip 1; gives the point of (beat, pitch).
    fn piano(&mut self) -> impl Fn(f64, i32) -> At {
        let c = self.middle(1);
        self.click(c);
        self.sh.app.studio.open_page = 2;
        self.sh.app.studio.piano.scroll_y = (127 - 72) as f32 * KEY_H + 1.0;
        self.pump();
        let g = editor_geometry(studio::lower_zone_rect()).grid;
        let pe = &self.sh.app.studio.piano;
        let (ppb, top, off) = (pe.ppb, pe.top_pitch(), pe.scroll_off());
        move |beat, pitch| {
            (
                g.x + (beat * ppb) as f32,
                g.y + (top - pitch) as f32 * KEY_H + 2.0 - off + KEY_H * 0.5,
            )
        }
    }
    // --- Channel Rack ---
    fn step(&self, row: usize, k: usize) -> At {
        let z = studio::lower_zone_rect();
        (
            z.x + bs::CONTROLS_W + (k as f32 + 0.5) * bs::CELL_W,
            z.y + bs::row_y(row) + bs::ROW_H / 2.0,
        )
    }
    fn knob(&self, row: usize) -> At {
        let z = studio::lower_zone_rect();
        let k = bs::volume_knob(row);
        (z.x + k.x + k.w / 2.0, z.y + k.y + k.h / 2.0)
    }
    fn lane(&self, k: usize, up: f32) -> At {
        let z = studio::lower_zone_rect();
        let a = bs::lane_area(z.w, z.h);
        (
            z.x + bs::CONTROLS_W + (k as f32 + 0.5) * bs::CELL_W,
            z.y + a.y + a.h * (1.0 - up),
        )
    }
    /// A held rack gesture over several movements; the history stays sparse after each.
    fn rack_gesture(&mut self, from: At, path: &[At], mut at_each: impl FnMut(&mut Rig)) {
        self.down(from);
        for (k, p) in path.iter().enumerate() {
            self.to(*p);
            assert_eq!(self.form(), (0, 0), "movement {}", k + 1);
            at_each(self);
        }
        self.up(*path.last().unwrap());
    }
}

/// Every shortcut, and the same edits through the menu and `undo`/`redo`, is refused and changes nothing.
fn refused(r: &mut Rig, when: &str) {
    use yamaar_ui::appmenu::cmd;
    let (text, depth, n) = (r.text(), r.depth(), r.sh.app.studio.clips.len());
    for k in KEYS.into_iter().chain([AppKey::Backspace]) {
        r.sh.app.key(k);
        r.pump();
        assert!(r.text() == text, "{when}: {k:?} changed the project");
    }
    for id in [
        cmd::EDIT_UNDO,
        cmd::EDIT_REDO,
        cmd::EDIT_DELETE,
        cmd::EDIT_DUPLICATE,
        cmd::EDIT_SPLIT,
    ] {
        r.sh.app.menu_command(id);
    }
    assert!(!r.sh.app.undo() && !r.sh.app.redo(), "{when}");
    assert!(r.text() == text, "{when}: a menu edit changed the project");
    assert_eq!(
        (r.depth(), r.sh.app.studio.clips.len()),
        (depth, n),
        "{when}"
    );
}

fn steps_of(from: At, dx: f32, dy: f32) -> [At; 4] {
    [0.25, 0.5, 0.75, 1.0].map(|t| (from.0 + dx * t, from.1 + dy * t))
}

/// Runs the drag `what` with the shortcuts pressed at movement `at` (0 = before the first) and without; both must give
/// the same project, as one step with exact undo and redo.
fn drag_with_keys(what: &str, start: impl Fn(&mut Rig) -> (At, [At; 4])) {
    let run = |keys_at: Option<usize>| {
        let mut r = clips();
        r.nudge();
        r.nudge();
        // something to paste, a split point inside the clips
        r.sh.app.key(AppKey::Copy);
        r.sh.app.studio.view.playhead_beats = 4.0;
        let (from, path) = start(&mut r);
        r.sh.app.key(AppKey::Copy);
        let (before, depth) = (r.text(), r.depth());
        r.down(from);
        for (k, p) in path.iter().enumerate() {
            if keys_at == Some(k) {
                refused(&mut r, &format!("{what}, movement {k}"));
            }
            r.to(*p);
        }
        if keys_at == Some(4) {
            refused(&mut r, &format!("{what}, after the last movement"));
        }
        r.up(path[3]);
        let after = r.text();
        assert!(after != before, "{what}: nothing moved");
        assert_eq!(r.depth(), depth + 1, "{what}: one step");
        assert_eq!(r.form(), (0, 0), "{what}");
        assert!(r.sh.app.has_unsaved_changes(), "{what}");
        r.undo();
        assert!(r.text() == before, "{what}: undo");
        r.redo();
        assert!(r.text() == after, "{what}: redo");
        after
    };
    let control = run(None);
    for at in [0, 2, 4] {
        assert!(
            run(Some(at)) == control,
            "{what}: keys at {at} changed the result"
        );
    }
}

fn shortcuts_during_clip_drags() {
    // clip 3 is the last of the list
    drag_with_keys("move the last clip", |r| {
        let c = r.middle(3);
        r.click(c);
        (c, steps_of(c, 160.0, 0.0))
    });
    drag_with_keys("resize the last clip", |r| {
        let c = r.right_edge(3);
        r.click(r.middle(3));
        (c, steps_of(c, 120.0, 0.0))
    });
    drag_with_keys("move the first clip", |r| {
        let c = r.middle(1);
        r.click(c);
        (c, steps_of(c, 120.0, 0.0))
    });
}

#[test]
fn studio_shortcuts_during_clip_drags_do_nothing() {
    shortcuts_during_clip_drags();
}

#[test]
fn shortcuts_during_note_drags_do_nothing() {
    drag_with_keys("move a note", |r| {
        let at = r.piano();
        (
            at(1.0, 70),
            [at(1.3, 71), at(1.6, 71), at(1.9, 72), at(2.2, 71)],
        )
    });
    drag_with_keys("resize the last note", |r| {
        let at = r.piano();
        let end = at(3.5, 70);
        (
            (end.0 - 3.0, end.1),
            steps_of((end.0 - 3.0, end.1), 40.0, 0.0),
        )
    });
}

#[test]
fn piano_roll_keys_during_a_note_drag_do_nothing() {
    let mut r = clips();
    let at = r.piano();
    r.sh.app.studio.piano.focused = true;
    r.one_step("move a note", |r| {
        r.down(at(1.0, 70));
        r.to(at(1.5, 71));
        let text = r.text();
        assert!(r.sh.app.piano_focused());
        for (k, cmd) in [
            (PianoKey::Delete, false),
            (PianoKey::Up, false),
            (PianoKey::Down, false),
            (PianoKey::Left, false),
            (PianoKey::Right, false),
            (PianoKey::Char('x'), true),
            (PianoKey::Char('v'), true),
            (PianoKey::Char('d'), true),
            (PianoKey::Char('q'), false),
            (PianoKey::Char('l'), false),
        ] {
            assert!(r.sh.app.piano_key(k, false, cmd, false), "swallowed");
            assert!(r.text() == text, "{k:?}");
        }
        r.to(at(2.0, 71));
        r.up(at(2.0, 71));
    });
    // and they work again once the button is up
    let before = r.text();
    r.sh.app.piano_key(PianoKey::Delete, false, false, false);
    assert!(r.text() != before, "Delete works after the release");
}

#[test]
fn every_shortcut_works_again_after_the_release() {
    let mut r = clips();
    let c = r.middle(3);
    r.drag(c, &steps_of(c, 160.0, 0.0));
    r.sh.app.studio.view.playhead_beats =
        r.sh.app
            .studio
            .clips
            .iter()
            .find(|c| c.id == 3)
            .map(|c| c.start + 1.0)
            .unwrap();
    for k in [
        AppKey::Split,
        AppKey::Duplicate,
        AppKey::Delete,
        AppKey::Paste,
        AppKey::Cut,
        AppKey::Undo,
        AppKey::Redo,
    ] {
        if matches!(k, AppKey::Cut | AppKey::Delete | AppKey::Split) {
            for c in r.sh.app.studio.clips.iter_mut() {
                c.selected = c.id == if k == AppKey::Cut { 2 } else { 3 };
            }
        }
        if k == AppKey::Paste {
            for c in r.sh.app.studio.clips.iter_mut() {
                c.selected = c.id == 1;
            }
            r.sh.app.key(AppKey::Copy);
        }
        let before = r.text();
        r.sh.app.key(k);
        assert!(r.text() != before, "{k:?} works");
    }
}

#[test]
fn a_clip_list_replaced_under_a_drag_ends_it_without_a_crash() {
    for edge in [false, true] {
        let mut r = clips();
        let from = if edge { r.right_edge(3) } else { r.middle(3) };
        r.down(from);
        r.to((from.0 + 40.0, from.1));
        r.sh.app.studio.clips.truncate(2);
        r.to((from.0 + 80.0, from.1));
        r.up((from.0 + 80.0, from.1));
        assert_eq!(r.sh.app.studio.clips.len(), 2);
    }
}

#[test]
fn channel_rack_gestures_are_one_sparse_step_each() {
    let mut r = rack();
    r.one_step("paint steps", |r| {
        let from = r.step(1, 1);
        let path = [2, 3, 5, 6].map(|k| r.step(1, k));
        r.rack_gesture(from, &path, |_| {});
    });
    r.one_step("velocity lane", |r| {
        let from = r.lane(1, 0.3);
        let path = [(2, 0.5), (3, 0.7), (5, 0.2), (6, 0.9)].map(|(k, v)| r.lane(k, v));
        r.rack_gesture(from, &path, |_| {});
    });
    r.one_step("volume knob", |r| {
        let from = r.knob(0);
        let path = steps_of(from, 0.0, 40.0);
        r.rack_gesture(from, &path, |_| {});
    });
    r.one_step("the same knob again", |r| {
        let from = r.knob(0);
        let path = steps_of(from, 0.0, -20.0);
        r.rack_gesture(from, &path, |_| {});
    });
}

#[test]
fn shortcuts_during_rack_gestures_do_nothing() {
    let mut r = rack();
    r.one_step("paint", |r| {
        let from = r.step(1, 1);
        let path = [2, 3, 5, 6].map(|k| r.step(1, k));
        r.rack_gesture(from, &path, |r| refused(r, "paint"));
    });
    r.one_step("knob", |r| {
        let from = r.knob(0);
        r.rack_gesture(from, &steps_of(from, 0.0, 40.0), |r| refused(r, "knob"));
    });
}

#[test]
fn a_rack_gesture_whose_release_is_lost_stays_its_own_step() {
    let mut r = rack();
    let start = r.text();
    let k = r.knob(0);
    r.down(k);
    r.to((k.0, k.1 + 10.0));
    r.to((k.0, k.1 + 20.0));
    let first = r.text();
    // no release: the next press is a new gesture
    let from = r.step(1, 1);
    let path = [2, 3].map(|s| r.step(1, s));
    r.drag(from, &path);
    let second = r.text();
    assert!(start != first && first != second);
    assert_eq!((r.depth(), r.form()), (2, (0, 0)));
    r.undo();
    assert!(r.text() == first, "only the painting is undone");
    r.undo();
    assert!(r.text() == start);
    r.redo();
    r.redo();
    assert!(r.text() == second);
}

#[test]
fn saving_during_or_after_a_rack_gesture_keeps_the_unsaved_state_right() {
    let mut r = rack();
    let start = r.text();
    let k = r.knob(0);
    // saved before the gesture: undoing it is the saved state again
    r.sh.app.mark_saved();
    r.drag(k, &steps_of(k, 0.0, 30.0));
    assert!(r.sh.app.has_unsaved_changes());
    r.undo();
    assert!(r.text() == start);
    assert!(!r.sh.app.has_unsaved_changes(), "back at the saved state");
    // saved while it goes on: what follows is not saved
    r.down(k);
    r.to((k.0, k.1 + 10.0));
    r.sh.app.mark_saved();
    assert!(!r.sh.app.has_unsaved_changes());
    r.to((k.0, k.1 + 25.0));
    r.up((k.0, k.1 + 25.0));
    assert!(r.sh.app.has_unsaved_changes(), "changed after the save");
    r.undo();
    assert!(r.sh.app.has_unsaved_changes(), "not the saved state");
    r.redo();
    assert!(r.sh.app.has_unsaved_changes());
}

/// Random rack gestures: every step undone and redone to exactly what was there.
#[test]
fn random_rack_gestures_undo_and_redo_exactly() {
    let mut r = rack();
    let mut seed = 0x9e37_79b9_u64;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut states = vec![r.text()];
    for round in 0..40 {
        let depth = r.depth();
        let (from, path) = match rnd(3) {
            0 => {
                let row = rnd(3) as usize;
                let from = r.step(row, rnd(16) as usize);
                (from, [0; 4].map(|_| r.step(row, rnd(16) as usize)))
            }
            1 => {
                let from = r.lane(rnd(16) as usize, rnd(100) as f32 / 100.0);
                (
                    from,
                    [0; 4].map(|_| r.lane(rnd(16) as usize, rnd(100) as f32 / 100.0)),
                )
            }
            _ => {
                let from = r.knob(rnd(3) as usize);
                (
                    from,
                    [0; 4].map(|_| (from.0, from.1 + rnd(120) as f32 - 60.0)),
                )
            }
        };
        r.rack_gesture(from, &path, |_| {});
        let now = r.text();
        let added = r.depth() - depth;
        assert!(added <= 1, "round {round}: {added} steps");
        if added == 1 {
            states.push(now);
        } else {
            assert!(
                now == states[states.len() - 1],
                "round {round}: unrecorded change"
            );
        }
    }
    assert!(states.len() > 10, "{}", states.len());
    for s in states.iter().rev().skip(1) {
        r.undo();
        assert!(r.text() == *s, "undo");
    }
    for s in states.iter().skip(1) {
        r.redo();
        assert!(r.text() == *s, "redo");
    }
    assert_eq!(r.form(), (0, 0));
}

// --- tempo and time signature ---

/// A header drag upwards in 1 px movements (as a mouse sends them), without the release.
fn header(r: &mut Rig, at: At, up: i32) {
    r.down(at);
    for k in 1..=up {
        r.sh.app.mouse_drag(at.0, at.1 - k as f32);
    }
    r.pump();
}

fn tempo(r: &mut Rig) -> (f64, i64, i64) {
    r.pump();
    let s = &r.sh.project().unwrap().settings;
    (s.bpm, s.sig_num, s.sig_den)
}

#[test]
fn a_released_header_drag_is_one_step_and_the_next_one_another() {
    {
        let mut r = clips();
        for at in [BPM, SIG] {
            r.one_step("header drag", |r| {
                header(r, at, 20);
                r.up((at.0, at.1 - 20.0));
            });
        }
        r.one_step("a second tempo drag", |r| {
            header(r, BPM, 30);
            r.up((BPM.0, BPM.1 - 30.0));
        });
    }
}

#[test]
fn an_abandoned_header_drag_takes_in_no_later_edit() {
    {
        for at in [BPM, SIG] {
            let mut r = clips();
            let start = r.text();
            let was = tempo(&mut r);
            header(&mut r, at, 20);
            assert!(tempo(&mut r) != was, "the drag changed it");
            let changed = r.text();
            // no release: a clip is dragged next
            let c = r.middle(1);
            r.drag(c, &steps_of(c, 120.0, 0.0));
            let moved = r.text();
            assert_eq!(r.depth(), 2, "two steps");
            r.undo();
            assert!(r.text() == changed, "only the clip goes back");
            r.undo();
            assert!(r.text() == start);
            r.redo();
            r.redo();
            assert!(r.text() == moved);
            assert_eq!(r.form(), (0, 0));
        }
    }
}

#[test]
fn a_shortcut_after_a_lost_header_release_is_its_own_step() {
    let mut r = clips();
    r.click(r.middle(3));
    let start = r.text();
    header(&mut r, BPM, 20);
    let changed = r.text();
    r.sh.app.key(AppKey::Delete);
    assert!(r.text() != changed, "deleted");
    assert_eq!(r.depth(), 2);
    r.undo();
    assert!(r.text() == changed, "only the delete goes back");
    r.undo();
    assert!(r.text() == start);
}

#[test]
fn an_abandoned_press_that_never_moved_leaves_nothing() {
    let mut r = clips();
    let start = r.text();
    for at in [BPM, SIG] {
        r.down(at);
        r.click((900.0, 500.0));
        assert!(r.text() == start);
        assert_eq!(r.depth(), 0);
    }
    assert!(!r.sh.app.has_unsaved_changes());
}

/// Saved while the tempo is held, moved on, then the release is lost: what differs from the file is shown as unsaved.
#[test]
fn saving_during_an_abandoned_tempo_drag_never_hides_a_change() {
    let mut r = clips();
    header(&mut r, BPM, 20);
    r.sh.app.mark_saved();
    let saved = r.text();
    for k in 21..=40 {
        r.sh.app.mouse_drag(BPM.0, BPM.1 - k as f32);
    }
    r.click((900.0, 500.0));
    assert!(r.text() != saved);
    assert!(r.sh.app.has_unsaved_changes(), "changed after the save");
    r.undo();
    assert!(r.sh.app.has_unsaved_changes());
    r.redo();
    assert!(r.sh.app.has_unsaved_changes());
}

#[test]
fn rack_movements_that_arrive_between_two_frames_are_one_step() {
    let mut r = rack();
    for (what, from, path) in [
        ("paint", r.step(1, 1), [2, 3, 5, 6].map(|k| r.step(1, k))),
        ("knob", r.knob(0), steps_of(r.knob(0), 0.0, 40.0)),
    ] {
        r.one_step(what, |r| {
            r.sh.app.mouse_down(from.0, from.1);
            for p in path {
                r.sh.app.mouse_drag(p.0, p.1);
            }
            r.sh.app.mouse_up_at(Some(path[3]));
            r.pump();
        });
    }
}

// --- an edit command while the header drag is still held ---

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Undo,
    Redo,
    Delete,
}

#[derive(Clone, Copy, Debug)]
enum Via {
    Keyboard,
    Menu,
}

/// The command as the user gives it: a key press through the shell, or a menu item.
fn give(r: &mut Rig, edit: Edit, via: Via) {
    use yamaar_ui::appmenu::cmd;
    match via {
        Via::Keyboard => {
            let (key, ctrl) = match edit {
                Edit::Undo => (w::Key::Char('z'), true),
                Edit::Redo => (w::Key::Char('y'), true),
                Edit::Delete => (w::Key::Delete, false),
            };
            let mods = w::Modifiers {
                ctrl,
                ..Default::default()
            };
            r.sh.handle_key_down(&key, &mods);
        }
        Via::Menu => r.sh.app.menu_command(match edit {
            Edit::Undo => cmd::EDIT_UNDO,
            Edit::Redo => cmd::EDIT_REDO,
            Edit::Delete => cmd::EDIT_DELETE,
        }),
    }
    r.pump();
}

/// A saved project, an unrelated edit (Mute: the track's, in Beat Lab the lane's), then a tempo or time-signature drag with `edit` given while the button is
/// still down, followed by more movement and the release. Every state on the way back and forward is checked here.
fn edit_under_a_header_drag(at: At, edit: Edit, via: Via) {
    let what = format!("{edit:?} by {via:?}, header at {}", at.0);
    let mut r = clips();
    // (selects the clip Delete removes)
    r.click(r.middle(3));
    r.sh.app.mark_saved();
    let start = r.text();
    let was = tempo(&mut r);
    r.sh.app.remember_for_undo();
    r.sh.app.studio.tracks[0].header.mute = true;
    r.pump();
    assert!(r.text() != start, "{what}: muted");
    let mute_only = r.text();
    assert_eq!(r.depth(), 1, "{what}");

    header(&mut r, at, 20);
    let dragged = tempo(&mut r);
    assert!(dragged != was, "{what}: the drag changed it");
    let after_drag = r.text();
    give(&mut r, edit, via);
    let (after_key, depth) = (r.text(), r.depth());

    // the button is still down: the pointer moves on and is let go
    for k in 21..=60 {
        r.sh.app.mouse_drag(at.0, at.1 - k as f32);
        r.pump();
        assert!(r.text() == after_key, "{what}: movement {k} changed it");
    }
    r.up((at.0, at.1 - 60.0));
    assert!(r.text() == after_key, "{what}: release");
    assert_eq!(r.depth(), depth, "{what}: no step after the command");
    assert_eq!(r.form(), (0, 0), "{what}");

    match edit {
        // the drag is taken back, and only the drag
        Edit::Undo => {
            assert!(after_key == mute_only, "{what}: only the drag goes back");
            assert_eq!(depth, 1, "{what}");
            assert!(tempo(&mut r) == was, "{what}");
            r.redo();
            assert!(r.text() == after_drag, "{what}: redo of the drag");
            assert!(!r.sh.app.redo(), "{what}: nothing else to redo");
        }
        // nothing to redo: the drag stays as it was when the command came
        Edit::Redo => {
            assert!(after_key == after_drag, "{what}");
            assert_eq!(depth, 2, "{what}");
        }
        // a step of its own on top of the drag
        Edit::Delete => {
            assert!(after_key != after_drag, "{what}: deleted");
            assert_eq!(depth, 3, "{what}");
            r.undo();
            assert!(r.text() == after_drag, "{what}: only the delete goes back");
        }
    }
    assert!(r.sh.app.has_unsaved_changes(), "{what}");

    let end = if edit == Edit::Delete {
        r.redo();
        after_key
    } else {
        after_drag.clone()
    };
    assert!(r.text() == end, "{what}: newest state");
    if edit == Edit::Delete {
        r.undo();
    }
    r.undo();
    assert!(r.text() == mute_only, "{what}: the mute is its own step");
    assert!(r.sh.app.has_unsaved_changes(), "{what}: still muted");
    r.undo();
    assert!(r.text() == start, "{what}: back to the saved project");
    assert!(!r.sh.app.has_unsaved_changes(), "{what}: reads as saved");
    r.redo();
    assert!(r.text() == mute_only, "{what}: redo the mute");
    r.redo();
    assert!(r.text() == after_drag, "{what}: redo the drag");
    if edit == Edit::Delete {
        r.redo();
    }
    assert!(r.text() == end, "{what}: redo to the end");
    assert_eq!(r.form(), (0, 0), "{what}");

    // the next drag starts afresh and is one step
    r.one_step("a new tempo drag", |r| {
        header(r, BPM, 30);
        r.up((BPM.0, BPM.1 - 30.0));
    });
}

fn edits_under_header_drags(edit: Edit) {
    {
        for at in [BPM, SIG] {
            for via in [Via::Keyboard, Via::Menu] {
                edit_under_a_header_drag(at, edit, via);
            }
        }
    }
}

#[test]
fn undo_under_a_held_header_drag_takes_it_back_and_ends_it() {
    edits_under_header_drags(Edit::Undo);
}

#[test]
fn redo_under_a_held_header_drag_ends_it_and_keeps_the_history() {
    edits_under_header_drags(Edit::Redo);
}

#[test]
fn delete_under_a_held_header_drag_is_a_step_after_the_drag() {
    edits_under_header_drags(Edit::Delete);
}
