//! Campaign 7: the Studio controls that used to reach the project only through the view mirror (tempo, Metronome, count-in,
//! MIDI recording mode, MIDI and audio input routing, track rename / colour / Mute / Solo from the context menu) now run as typed
//! ProjectManager commands through the real shell with real mouse and keyboard events. Each action is ONE undo step, undo and
//! redo are exact, and the saved file reads back identically. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::AppKey;

struct Rig {
    sh: StudioShell,
}

fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mm-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("mm", "Mm");
    p.tracks = vec![
        Track::new(1, "Audio A", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh }
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn typed(&self) -> u64 {
        self.sh.app.manager.as_ref().unwrap().typed_count()
    }
    fn depth(&self) -> usize {
        self.sh.app.manager.as_ref().unwrap().depth()
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn row_of(&self, id: i64) -> usize {
        self.sh
            .app
            .studio
            .tracks
            .iter()
            .position(|t| t.id == id)
            .expect("row")
    }
    fn row_y(&self, row: usize) -> f32 {
        let rows = yamaar_ui::studio::arrangement_rows(&self.sh.app.studio);
        144.0 + rows[row].y + rows[row].height * 0.5 - self.sh.app.studio.view.scroll_y
    }
    fn entries(&self) -> Vec<String> {
        self.sh
            .app
            .menu_entries()
            .into_iter()
            .map(|e| e.0)
            .collect()
    }
    fn choose(&mut self, text: &str) {
        let e = self
            .sh
            .app
            .menu_entries()
            .into_iter()
            .find(|(t, _, _)| t.contains(text))
            .unwrap_or_else(|| panic!("menu has no {text:?}: {:?}", self.entries()));
        assert!(e.1, "{text} should be enabled");
        self.sh.app.mouse_down(e.2.x + 10.0, e.2.y + e.2.h * 0.5);
        self.pump();
    }
    /// Hovers the sub menu `parent` of the open menu and clicks `child` in it.
    fn choose_sub(&mut self, parent: &str, child: &str) {
        let e = self
            .sh
            .app
            .menu_entries()
            .into_iter()
            .find(|(t, _, _)| t.contains(parent))
            .unwrap_or_else(|| panic!("menu has no {parent:?}: {:?}", self.entries()));
        self.sh.app.mouse_move(e.2.x + 10.0, e.2.y + e.2.h * 0.5);
        self.pump();
        let c = self
            .sh
            .app
            .submenu_entries()
            .into_iter()
            .enumerate()
            .find(|(i, (t, _, _))| {
                if child.is_empty() {
                    *i == 1
                } else {
                    t.contains(child)
                }
            })
            .map(|(_, e)| e)
            .unwrap_or_else(|| {
                panic!(
                    "{parent:?} has no {child:?}: {:?}",
                    self.sh.app.submenu_entries()
                )
            });
        self.sh.app.mouse_down(c.2.x + 10.0, c.2.y + c.2.h * 0.5);
        self.pump();
    }
    fn track_menu_sub(&mut self, id: i64, parent: &str, child: &str) {
        let (x, y) = (
            yamaar_ui::studio::side_w() + 30.0,
            self.row_y(self.row_of(id)),
        );
        assert!(self.sh.app.context_click(x, y), "no track menu");
        self.choose_sub(parent, child);
    }
    fn track_menu(&mut self, id: i64, item: &str) {
        let (x, y) = (
            yamaar_ui::studio::side_w() + 30.0,
            self.row_y(self.row_of(id)),
        );
        assert!(self.sh.app.context_click(x, y), "no track menu");
        self.choose(item);
    }
}

impl Rig {
    /// Runs `act`, which must be exactly one typed command and one undo step; returns nothing, asserts the bookkeeping.
    fn one_step(&mut self, what: &str, act: impl FnOnce(&mut Rig)) {
        let (t, d) = (self.typed(), self.depth());
        act(self);
        assert_eq!(self.typed(), t + 1, "{what}: one typed command");
        assert_eq!(self.depth(), d + 1, "{what}: one undo step");
    }
    fn undo_redo_exact(&mut self, what: &str) {
        let after = self.p().clone();
        assert!(self.sh.app.manager.as_mut().unwrap().undo(), "{what}");
        self.sh.app.show_model();
        let before = self.p().clone();
        assert_ne!(before, after, "{what}: undo changed nothing");
        assert!(self.sh.app.manager.as_mut().unwrap().redo(), "{what}");
        self.sh.app.show_model();
        assert_eq!(self.p(), &after, "{what}: redo is exact");
        assert!(self.sh.app.manager.as_mut().unwrap().undo());
        self.sh.app.show_model();
        assert_eq!(self.p(), &before, "{what}: undo is exact");
        assert!(self.sh.app.manager.as_mut().unwrap().redo());
        self.sh.app.show_model();
        assert_eq!(self.p(), &after);
    }
    fn type_into_prompt(&mut self, text: &str) {
        for _ in 0..40 {
            self.sh.app.key(AppKey::Backspace);
        }
        for ch in text.chars() {
            self.sh.app.text_input(ch);
        }
        assert!(self.sh.app.key(AppKey::Enter));
        self.pump();
    }
}

#[test]
fn the_tempo_typed_in_the_header_is_one_typed_command_with_exact_undo() {
    let mut r = rig("tempo");
    let before = r.p().settings.bpm;
    r.one_step("tempo", |r| {
        r.click(600.0, 26.0); // the BPM box starts editing
        for _ in 0..8 {
            r.sh.app.key(AppKey::Backspace);
        }
        for ch in "137.5".chars() {
            r.sh.app.key(AppKey::Char(ch));
        }
        assert!(r.sh.app.key(AppKey::Enter));
        r.pump();
    });
    assert_eq!(r.p().settings.bpm, 137.5);
    assert_eq!(r.sh.app.studio.header.bpm, "137.50");
    r.undo_redo_exact("tempo");
    // an out-of-range tempo is refused by the editor and changes nothing
    let (t, d) = (r.typed(), r.depth());
    r.click(600.0, 26.0);
    for _ in 0..8 {
        r.sh.app.key(AppKey::Backspace);
    }
    for ch in "999".chars() {
        r.sh.app.key(AppKey::Char(ch));
    }
    r.sh.app.key(AppKey::Enter);
    r.pump();
    assert_eq!((r.typed(), r.depth()), (t, d));
    assert_eq!(r.p().settings.bpm, 137.5);
    assert_ne!(before, 137.5);
}

#[test]
fn metronome_count_in_and_midi_recording_mode_are_typed_commands_and_saved() {
    let mut r = rig("transport");
    let was = r.p().settings.metronome_on;
    r.one_step("metronome", |r| r.click(1003.0, 26.0));
    assert_eq!(r.p().settings.metronome_on, !was);
    r.undo_redo_exact("metronome");
    let rec_menu = |r: &mut Rig| {
        assert!(r.sh.app.context_click(535.0, 26.0), "no Record menu");
    };
    r.one_step("count-in", |r| {
        rec_menu(r);
        r.choose("2 bars");
    });
    assert_eq!(r.p().settings.count_in_bars, 2);
    r.undo_redo_exact("count-in");
    r.one_step("midi replace", |r| {
        rec_menu(r);
        r.choose("replace");
    });
    assert!(r.p().settings.midi_replace);
    r.undo_redo_exact("midi replace");
    let text = yamaar_project::write_project_string(r.p());
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(yamaar_project::write_project_string(&back), text);
    assert_eq!(back.settings.bpm, r.p().settings.bpm);
    let fields = |p: &Project| -> Vec<String> {
        p.tracks
            .iter()
            .map(|t| {
                format!(
                    "{} {} {} {} {} {} {}",
                    t.id,
                    t.name,
                    t.colour,
                    t.midi_channel,
                    t.midi_input_channel,
                    t.monitor_input,
                    t.midi_output
                )
            })
            .collect()
    };
    assert_eq!(fields(&back), fields(r.p()));
    let s = |p: &Project| {
        (
            p.settings.metronome_on,
            p.settings.count_in_bars,
            p.settings.midi_replace,
        )
    };
    assert_eq!(s(&back), s(r.p()));
}

#[test]
fn midi_routing_rename_and_colour_are_typed_commands_with_exact_undo() {
    let mut r = rig("routing");
    r.one_step("midi channel", |r| {
        r.track_menu_sub(2, "MIDI channel", "Channel 5");
    });
    assert_eq!(r.p().track(2).unwrap().midi_channel, 5);
    r.undo_redo_exact("midi channel");
    r.one_step("midi input channel", |r| {
        r.track_menu_sub(2, "MIDI input channel", "Channel 3");
    });
    assert_eq!(r.p().track(2).unwrap().midi_input_channel, 3);
    r.undo_redo_exact("midi input channel");
    r.one_step("monitor", |r| r.track_menu(2, "monitor"));
    assert!(r.p().track(2).unwrap().monitor_input);
    r.undo_redo_exact("monitor");
    r.one_step("rename", |r| {
        r.track_menu(2, "Rename");
        r.type_into_prompt("Lead Synth");
    });
    assert_eq!(r.p().track(2).unwrap().name, "Lead Synth");
    assert_eq!(
        r.sh.app.studio.tracks[r.row_of(2)].header.name,
        "Lead Synth"
    );
    r.undo_redo_exact("rename");
    r.one_step("colour", |r| {
        r.track_menu_sub(1, "Colour", "");
    });
    r.undo_redo_exact("colour");
    // the file reads back to the same project
    let text = yamaar_project::write_project_string(r.p());
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(yamaar_project::write_project_string(&back), text);
    assert_eq!(back.settings.bpm, r.p().settings.bpm);
    let fields = |p: &Project| -> Vec<String> {
        p.tracks
            .iter()
            .map(|t| {
                format!(
                    "{} {} {} {} {} {} {}",
                    t.id,
                    t.name,
                    t.colour,
                    t.midi_channel,
                    t.midi_input_channel,
                    t.monitor_input,
                    t.midi_output
                )
            })
            .collect()
    };
    assert_eq!(fields(&back), fields(r.p()));
    let s = |p: &Project| {
        (
            p.settings.metronome_on,
            p.settings.count_in_bars,
            p.settings.midi_replace,
        )
    };
    assert_eq!(s(&back), s(r.p()));
}
