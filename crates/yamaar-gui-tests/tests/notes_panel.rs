//! The Project Notes panel through the real shell: header button and View menu, typing, undo, autosave to the project file,
//! the failure banner with Retry, closing (saves first), switching projects, and that clicks on the panel do not reach the
//! arrangement below it.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_ui::notes::SaveState;
use yamaar_window as w;

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
    path: PathBuf,
}

fn project(name: &str, notes: &str) -> Project {
    let mut p = Project::new(name, name);
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.clips.push(Clip::new_audio(10, 1, "", 0.0, 4.0));
    p.notes = notes.into();
    p
}

fn rig(name: &str, notes: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-notes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    let path = dir.join("song.json");
    std::fs::write(
        &path,
        yamaar_project::write_project_string(&project("Song", notes)),
    )
    .unwrap();
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, dir, path }
}

impl Rig {
    fn notes_button(&mut self) {
        let r = yamaar_ui::header::header_right(1480.0)
            .notes
            .expect("the Notes button");
        self.sh.pointer_down(r.x + 5.0, r.y + 5.0);
        self.sh.app.mouse_up_at(None);
        self.sh.pump(Some(Duration::ZERO));
    }
    fn type_text(&mut self, s: &str) {
        for c in s.chars() {
            if c == '\n' {
                self.sh
                    .handle_key_down(&w::Key::Enter, &w::Modifiers::default());
            } else {
                assert!(self.sh.handle_text(c), "{c:?} was not taken by the editor");
            }
        }
        self.sh.pump(Some(Duration::ZERO));
    }
    fn key(&mut self, k: w::Key, shift: bool, ctrl: bool) {
        let m = w::Modifiers {
            shift,
            ctrl,
            ..Default::default()
        };
        self.sh.handle_key_down(&k, &m);
        self.sh.pump(Some(Duration::ZERO));
    }
    fn wait_until(&mut self, ms: u64, mut f: impl FnMut(&mut Rig) -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
            if f(self) {
                return true;
            }
        }
        false
    }
    fn file_notes(&self) -> String {
        yamaar_project::read_project_str(&std::fs::read_to_string(&self.path).unwrap())
            .unwrap()
            .notes
    }
}

#[test]
fn the_header_button_and_the_view_menu_open_and_close_the_panel() {
    let mut r = rig("toggle", "first line");
    assert!(!r.sh.app.studio.notes.open);
    r.notes_button();
    assert!(r.sh.app.studio.notes.open);
    assert!(r.sh.app.notes_focused(), "the editor takes the keyboard");
    assert_eq!(r.sh.app.studio.notes.area.text(), "first line");
    r.sh.app.menu_command(yamaar_ui::appmenu::cmd::VIEW_NOTES); // View > Notes Panel closes it again
    assert!(!r.sh.app.studio.notes.open);
    r.sh.app.menu_command(yamaar_ui::appmenu::cmd::VIEW_NOTES);
    assert!(r.sh.app.menu_state().notes_open);
    r.notes_button(); // nothing unsaved: closes at once
    assert!(!r.sh.app.studio.notes.open);
    assert!(!r.sh.app.menu_state().notes_open);
}

#[test]
fn typing_edits_the_text_with_undo_redo_and_caret_keys() {
    let mut r = rig("typing", "");
    r.notes_button();
    r.type_text("Verse 1\nLa la");
    assert_eq!(r.sh.app.studio.notes.area.text(), "Verse 1\nLa la");
    r.key(w::Key::Up, false, false);
    r.key(w::Key::Home, false, false);
    r.type_text(">");
    assert_eq!(r.sh.app.studio.notes.area.text(), ">Verse 1\nLa la");
    r.key(w::Key::Char('a'), false, true); // select all
    r.key(w::Key::Char('c'), false, true);
    r.key(w::Key::Backspace, false, false);
    assert_eq!(r.sh.app.studio.notes.area.text(), "");
    r.key(w::Key::Char('v'), false, true);
    assert_eq!(r.sh.app.studio.notes.area.text(), ">Verse 1\nLa la");
    r.key(w::Key::Char('z'), false, true);
    assert_eq!(r.sh.app.studio.notes.area.text(), "");
    r.key(w::Key::Char('z'), false, true);
    assert_eq!(r.sh.app.studio.notes.area.text(), ">Verse 1\nLa la");
    r.key(w::Key::Char('y'), false, true);
    assert_eq!(r.sh.app.studio.notes.area.text(), "");
    r.key(w::Key::Tab, false, false);
    assert_eq!(r.sh.app.studio.notes.area.text(), "\t");
    r.key(w::Key::Escape, false, false);
    assert!(!r.sh.app.notes_focused(), "Escape gives the keyboard back");
}

#[test]
fn notes_are_saved_to_the_project_file_after_a_pause_in_typing() {
    let mut r = rig("autosave", "old");
    r.notes_button();
    r.sh.app.studio.notes.area.select_all();
    r.type_text("Chorus: C G Am F");
    assert_eq!(r.sh.app.studio.notes.state, SaveState::Pending);
    assert_eq!(r.file_notes(), "old", "nothing is written while typing");
    assert!(
        r.wait_until(3000, |r| r.sh.app.studio.notes.state == SaveState::Saved),
        "the autosave never finished"
    );
    assert_eq!(r.file_notes(), "Chorus: C G Am F");
    // the rest of the project is intact
    let p = yamaar_project::read_project_str(&std::fs::read_to_string(&r.path).unwrap()).unwrap();
    assert_eq!(p.tracks.len(), 2);
    assert_eq!(p.clips.len(), 1);
}

#[test]
fn a_failed_save_keeps_the_text_shows_the_banner_and_retries() {
    let mut r = rig("fail", "");
    r.notes_button();
    r.type_text("precious lyrics");
    // the project file's folder disappears: the write must fail, the text must survive
    let moved = r.dir.with_file_name(format!(
        "{}-gone",
        r.dir.file_name().unwrap().to_string_lossy()
    ));
    std::fs::rename(&r.dir, &moved).unwrap();
    assert!(r.wait_until(3000, |r| r.sh.app.studio.notes.state == SaveState::Failed));
    assert!(!r.sh.app.studio.notes.error.is_empty());
    assert_eq!(r.sh.app.studio.notes.area.text(), "precious lyrics");
    let g = r.sh.app.notes_geometry();
    assert!(
        g.banner.is_some() && g.retry.is_some(),
        "the failure banner and Retry button are shown"
    );
    // closing is refused while the text cannot be written
    r.notes_button();
    assert!(
        r.sh.app.studio.notes.open,
        "the panel stays open so nothing is lost silently"
    );
    assert!(r.sh.app.studio.status_message.contains("kept open"));
    // the problem is fixed and Retry saves
    std::fs::rename(&moved, &r.dir).unwrap();
    let rt = r.sh.app.notes_geometry().retry.unwrap();
    r.sh.pointer_down(rt.x + 4.0, rt.y + 4.0);
    r.sh.app.mouse_up_at(None);
    assert!(r.wait_until(2000, |r| r.sh.app.studio.notes.state == SaveState::Saved));
    assert_eq!(r.file_notes(), "precious lyrics");
    r.notes_button();
    assert!(!r.sh.app.studio.notes.open);
}

#[test]
fn closing_the_panel_saves_first() {
    let mut r = rig("close", "");
    r.notes_button();
    r.type_text("saved on close");
    assert_eq!(r.sh.app.studio.notes.state, SaveState::Pending);
    r.notes_button();
    assert!(r.wait_until(2000, |r| !r.sh.app.studio.notes.open));
    assert_eq!(r.file_notes(), "saved on close");
}

#[test]
fn opening_another_project_shows_its_notes_and_never_writes_the_old_text_into_it() {
    let mut r = rig("switch", "alpha");
    r.notes_button();
    r.key(w::Key::End, false, true); // the caret starts at the top of the text
    r.type_text(" beta");
    let other = r.dir.join("other.json");
    std::fs::write(
        &other,
        yamaar_project::write_project_string(&project("Other", "gamma")),
    )
    .unwrap();
    r.sh.load_project(other.to_str().unwrap(), false).unwrap();
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.sh.app.studio.notes.open, "the panel stays open");
    assert_eq!(r.sh.app.studio.notes.area.text(), "gamma");
    assert_eq!(r.sh.app.studio.notes.state, SaveState::Saved);
    assert_eq!(r.sh.app.studio.notes.project_name, "Other");
    assert_eq!(
        r.file_notes(),
        "alpha beta",
        "the unsaved text of the first project is written before it is replaced"
    );
    r.wait_until(1800, |_| false);
    let o = yamaar_project::read_project_str(&std::fs::read_to_string(&other).unwrap()).unwrap();
    assert_eq!(o.notes, "gamma");
    assert_eq!(r.sh.project().unwrap().notes, "gamma");
}

#[test]
fn clicks_on_the_panel_do_not_reach_the_arrangement_and_the_splitter_resizes_it() {
    let mut r = rig("click", "");
    r.notes_button();
    let g = r.sh.app.notes_geometry();
    assert_eq!(g.panel.w, 340.0);
    assert_eq!(g.panel.right(), 1480.0);
    let before = r.sh.app.studio.clips.iter().filter(|c| c.selected).count();
    r.sh.pointer_down(g.panel.x + 20.0, g.panel.y + 200.0);
    r.sh.app.mouse_up_at(None);
    assert_eq!(
        r.sh.app.studio.clips.iter().filter(|c| c.selected).count(),
        before
    );
    assert!(r.sh.app.notes_focused());
    // drag the splitter 100 px to the left: 100 px wider
    r.sh.pointer_down(g.splitter.x + 2.0, g.splitter.y + 100.0);
    r.sh.pointer_move(g.splitter.x - 98.0, g.splitter.y + 100.0);
    r.sh.app.mouse_up_at(None);
    assert_eq!(r.sh.app.studio.notes.width, 440.0);
    assert_eq!(r.sh.app.notes_geometry().panel.w, 440.0);
    // a click in the arrangement area outside the panel takes the keyboard away
    r.sh.pointer_down(500.0, 300.0);
    r.sh.app.mouse_up_at(None);
    assert!(!r.sh.app.notes_focused());
}

#[test]
fn a_click_in_the_text_places_the_caret_and_a_drag_selects() {
    let mut r = rig("caret", "hello world\nsecond line");
    r.notes_button();
    let g = r.sh.app.notes_geometry();
    let (ox, oy) = yamaar_ui::notes::NotesState::text_origin(g.editor);
    // far right of the second line: the caret goes to its end
    r.sh.pointer_down(g.editor.right() - 20.0, oy + yamaar_ui::notes::LINE_H * 1.5);
    r.sh.app.mouse_up_at(None);
    assert_eq!(r.sh.app.studio.notes.area.caret(), 23);
    // a drag from the start of the first line to the right selects some of it
    r.sh.pointer_down(ox + 1.0, oy + 5.0);
    r.sh.pointer_move(ox + 40.0, oy + 5.0);
    r.sh.app.mouse_up_at(None);
    let (a, b) = r.sh.app.studio.notes.area.selection();
    assert_eq!(a, 0);
    assert!(b > 0 && b < 11, "a few letters are selected, got {b}");
    // a wheel scroll over a short text leaves it where it is
    let (x, y) = (g.editor.x + 10.0, g.editor.y + 10.0);
    assert!(r
        .sh
        .app
        .notes_wheel(x, y, -1.0, &yamaar_ui::lcd::UiFonts::load().unwrap()));
    assert_eq!(r.sh.app.studio.notes.area.scroll_y, 0.0);
}
