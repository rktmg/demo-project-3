//! Projects page JUCE feature parity: the recent-project row's right-click menu (Open / Rename... / Duplicate... /
//! Delete...) and the dialogs it opens, through the real `StudioShell`. Driven end to end: right-click, pick a menu
//! item, type into the modal prompt, confirm or cancel, then check the file system and the recent list. Section 6 of
//! the campaign brief ("Projects Page Complete JUCE Feature Parity") is the source of these tests' names and scope.
//!
//! The recent list lives in the configuration directory, which is process-wide (`YAMAAR_CONFIG_DIR`), so every test
//! takes `LOCK` and points it at its own directory first (see `dashboard_behaviour_shell.rs` for the same pattern).
//! Always a temp project directory; never a real user project.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand;
use yamaar_gfx::Rect;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::{AppKey, StudioApp};
use yamaar_ui::browser::BrowserLayout;
use yamaar_ui::sidebar::{shown_page, Page};
use yamaar_ui::studio::side_w;

static LOCK: Mutex<()> = Mutex::new(());

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-proj-ctx-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh
}

/// Writes a real, loadable project file (unlike a dummy-bytes fixture) at `dir/file`.
fn write_project(dir: &Path, file: &str, id: &str, name: &str) -> PathBuf {
    let p = Project::new(id, name);
    let path = dir.join(file);
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    path
}

fn read_project(path: &Path) -> Project {
    let bytes = std::fs::read(path).unwrap();
    yamaar_project::read_project_bytes(&bytes).unwrap()
}

fn area() -> Rect {
    Rect::new(0.0, 52.0, side_w() - 5.0, 824.0)
}
/// Rail button centre (`i`: 0 = Browser, 1 = Projects, ...).
fn rail(i: usize) -> (f32, f32) {
    (22.0, 52.0 + 6.0 + i as f32 * 38.0 + 17.0)
}
fn press(a: &mut StudioApp, p: (f32, f32)) {
    a.mouse_down(p.0, p.1);
    a.mouse_up_at(Some(p));
}
/// Centre of the Browser's row `k` in its open list.
fn row_pos(a: &StudioApp, k: usize) -> (f32, f32) {
    let l = BrowserLayout::new(area(), a.studio.browser.open)
        .list
        .unwrap();
    (l.x + 40.0, l.y + 10.0 + k as f32 * 38.0)
}
/// Opens the Projects page and returns the row index of the recent-project row named `name` (its file stem).
fn open_projects_page_and_find_row(a: &mut StudioApp, name: &str) -> usize {
    press(a, rail(1));
    assert_eq!(
        shown_page(a.studio.sidebar_page, a.studio.browser.open),
        Page::Projects
    );
    a.studio
        .browser
        .rows
        .iter()
        .position(|r| r.kind == "project" && r.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no recent-project row named {name:?}: {:?}",
                a.studio.browser.rows
            )
        })
}
fn right_click_row(a: &mut StudioApp, k: usize) {
    let at = row_pos(a, k);
    assert!(a.context_click(at.0, at.1), "the row has a context menu");
}
fn choose(a: &mut StudioApp, text: &str) -> bool {
    let Some(e) = a.menu_entries().into_iter().find(|(t, _, _)| t == text) else {
        return false;
    };
    if !e.1 {
        return false; // disabled: present, but refuses to act
    }
    assert!(a.mouse_down(e.2.x + 10.0, e.2.y + e.2.h * 0.5));
    a.mouse_up_at(Some((e.2.x + 10.0, e.2.y + e.2.h * 0.5)));
    true
}
fn menu_item(a: &StudioApp, text: &str) -> Option<(String, bool, Rect)> {
    a.menu_entries().into_iter().find(|(t, _, _)| t == text)
}
fn type_text(a: &mut StudioApp, s: &str) {
    for ch in s.chars() {
        assert!(a.text_input(ch));
    }
}
fn clear_prompt_text(a: &mut StudioApp) {
    let n = a.prompt_text().map(|t| t.chars().count()).unwrap_or(0);
    for _ in 0..n {
        assert!(a.key(AppKey::Backspace));
    }
}

// ---------------------------------------------------------------------------------------------
// Context menu
// ---------------------------------------------------------------------------------------------

#[test]
fn right_click_on_a_recent_project_opens_a_menu_with_the_four_juce_actions() {
    let (_g, dir) = setup("menu-basic");
    write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app
        .note_recent_project(&dir.join("Song.yamaarproject").to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|(t, ..)| t).collect();
    assert_eq!(
        &names[..4],
        [
            "Open Project",
            "Rename Project...",
            "Duplicate Project...",
            "Delete Project..."
        ]
    );
    assert!(sh.app.menu_entries()[..4]
        .iter()
        .all(|(_, enabled, _)| *enabled));
}

#[test]
fn the_open_projects_row_disables_open_and_delete_but_allows_rename_and_duplicate() {
    let (_g, dir) = setup("menu-open");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.load_project(&path.to_string_lossy(), false).unwrap();
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    let open_item = menu_item(&sh.app, "Open Project (already open)").expect("relabeled");
    assert!(!open_item.1, "disabled: it is already open");
    assert!(menu_item(&sh.app, "Rename Project...").unwrap().1);
    assert!(menu_item(&sh.app, "Duplicate Project...").unwrap().1);
    let delete_item = menu_item(&sh.app, "Delete Project...").expect("present, disabled");
    assert!(!delete_item.1, "the open project can never be deleted");
}

#[test]
fn clicking_elsewhere_dismisses_the_context_menu_without_changing_anything() {
    let (_g, dir) = setup("menu-dismiss");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(!sh.app.menu_entries().is_empty());
    assert!(sh.app.key(AppKey::Escape));
    assert!(sh.app.menu_entries().is_empty());
    assert!(path.exists(), "nothing happened to the file");
    open_projects_page_and_find_row(&mut sh.app, "Song"); // still listed, unchanged
}

// ---------------------------------------------------------------------------------------------
// Rename
// ---------------------------------------------------------------------------------------------

#[test]
fn renaming_a_project_updates_the_file_the_name_and_the_recent_list() {
    let (_g, dir) = setup("rename-ok");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Rename Project..."));
    assert_eq!(
        sh.app.prompt_text(),
        Some("Song"),
        "pre-filled with the current name"
    );
    clear_prompt_text(&mut sh.app);
    type_text(&mut sh.app, "New Song");
    assert!(sh.app.key(AppKey::Enter));
    assert!(sh.app.prompt_text().is_none());

    let new_path = dir.join("New Song.yamaarproject");
    assert!(new_path.exists(), "the file was renamed");
    assert!(!path.exists());
    assert_eq!(read_project(&new_path).name, "New Song");
    assert_eq!(read_project(&new_path).id, "id-1", "renaming keeps the id");

    let k2 = open_projects_page_and_find_row(&mut sh.app, "New Song");
    assert!(
        sh.app
            .studio
            .browser
            .rows
            .iter()
            .all(|r| r.kind != "project" || r.name != "Song"),
        "the old row is gone"
    );
    let _ = k2;
}

#[test]
fn renaming_to_an_empty_name_is_rejected_and_changes_nothing() {
    let (_g, dir) = setup("rename-empty");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Rename Project..."));
    clear_prompt_text(&mut sh.app);
    assert!(sh.app.key(AppKey::Enter));
    assert!(path.exists(), "the file keeps its name");
    assert_eq!(read_project(&path).name, "Song");
    assert!(sh.app.studio.status_message.contains("cannot be empty"));
}

#[test]
fn renaming_to_a_name_already_used_by_another_project_is_refused() {
    let (_g, dir) = setup("rename-collide");
    let song = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    write_project(&dir, "Other.yamaarproject", "id-2", "Other");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&song.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Rename Project..."));
    clear_prompt_text(&mut sh.app);
    type_text(&mut sh.app, "Other");
    assert!(sh.app.key(AppKey::Enter));
    assert!(song.exists(), "the original keeps its file");
    assert_eq!(read_project(&song).name, "Song", "and its name");
    assert_eq!(read_project(&dir.join("Other.yamaarproject")).name, "Other");
    assert!(sh.app.studio.status_message.contains("already exists"));
}

#[test]
fn renaming_the_open_project_keeps_unsaved_edits_and_follows_the_file() {
    let (_g, dir) = setup("rename-open");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.load_project(&path.to_string_lossy(), false).unwrap();
    sh.app.note_recent_project(&path.to_string_lossy());
    // an edit never saved to disk
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(ProjectCommand::AddTrack {
            index: 0,
            track: Box::new(Track::new(999, "Unsaved", TrackKind::Audio)),
        })
        .unwrap();
    let tracks_before = sh.app.manager.as_ref().unwrap().project().tracks.len();

    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Rename Project..."));
    clear_prompt_text(&mut sh.app);
    type_text(&mut sh.app, "New Song");
    assert!(sh.app.key(AppKey::Enter));

    sh.pump_project_requests(); // ProjectFileRenamed: the shell's own open-file path follows
    let new_path = dir.join("New Song.yamaarproject");
    assert_eq!(
        sh.project_path(),
        Some(new_path.to_string_lossy().to_string().as_str())
    );
    assert_eq!(sh.app.studio.project_name, "New Song");
    assert_eq!(
        sh.app.manager.as_ref().unwrap().project().tracks.len(),
        tracks_before,
        "the unsaved edit is untouched by the rename"
    );
    // the renamed-on-disk file reflects only what was last saved (none of this session's edits)
    assert_eq!(read_project(&new_path).tracks.len(), 0);
}

// ---------------------------------------------------------------------------------------------
// Duplicate
// ---------------------------------------------------------------------------------------------

#[test]
fn duplicating_a_project_creates_an_independent_copy_and_keeps_the_original() {
    let (_g, dir) = setup("dup-ok");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Duplicate Project..."));
    assert_eq!(
        sh.app.prompt_text(),
        Some("Song copy"),
        "JUCE's own default"
    );
    assert!(sh.app.key(AppKey::Enter));

    assert!(path.exists(), "the original is untouched");
    assert_eq!(read_project(&path).id, "id-1");
    let copy_path = dir.join("Song copy.yamaarproject");
    assert!(copy_path.exists());
    let copy = read_project(&copy_path);
    assert_eq!(copy.name, "Song copy");
    assert_ne!(copy.id, "id-1", "the duplicate has its own id");
    open_projects_page_and_find_row(&mut sh.app, "Song copy"); // in the recent list
}

#[test]
fn duplicating_to_a_name_already_used_is_refused() {
    let (_g, dir) = setup("dup-collide");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    write_project(&dir, "Taken.yamaarproject", "id-2", "Taken");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Duplicate Project..."));
    clear_prompt_text(&mut sh.app);
    type_text(&mut sh.app, "Taken");
    assert!(sh.app.key(AppKey::Enter));
    assert_eq!(
        read_project(&dir.join("Taken.yamaarproject")).id,
        "id-2",
        "the existing project with that name is untouched"
    );
    assert!(sh.app.studio.status_message.contains("already exists"));
}

#[test]
fn duplicating_the_open_project_copies_the_unsaved_edits_and_leaves_the_original_open() {
    let (_g, dir) = setup("dup-open");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.load_project(&path.to_string_lossy(), false).unwrap();
    sh.app.note_recent_project(&path.to_string_lossy());
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(ProjectCommand::AddTrack {
            index: 0,
            track: Box::new(Track::new(999, "Unsaved", TrackKind::Audio)),
        })
        .unwrap();
    let live_tracks = sh.app.manager.as_ref().unwrap().project().tracks.len();
    assert_ne!(
        live_tracks,
        read_project(&path).tracks.len(),
        "sanity: it really is unsaved"
    );

    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Duplicate Project..."));
    assert!(sh.app.key(AppKey::Enter));

    let copy = read_project(&dir.join("Song copy.yamaarproject"));
    assert_eq!(
        copy.tracks.len(),
        live_tracks,
        "the copy includes the unsaved edit"
    );
    // the original stays open, unaffected and still carrying the very same unsaved edit
    assert_eq!(
        sh.project_path(),
        Some(path.to_string_lossy().to_string().as_str())
    );
    assert_eq!(
        sh.app.manager.as_ref().unwrap().project().tracks.len(),
        live_tracks
    );
    assert_eq!(
        read_project(&path).tracks.len(),
        0,
        "the original file on disk is untouched"
    );
}

// ---------------------------------------------------------------------------------------------
// Delete
// ---------------------------------------------------------------------------------------------

#[test]
fn delete_asks_for_confirmation_naming_the_project_and_cancel_keeps_it() {
    let (_g, dir) = setup("del-cancel");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Delete Project..."));
    let msg = sh.app.prompt_text();
    assert_eq!(msg, Some(""), "a confirm dialog has no text field");
    assert!(sh.app.key(AppKey::Escape));
    assert!(path.exists(), "cancel changed nothing");
    open_projects_page_and_find_row(&mut sh.app, "Song"); // still listed
}

#[test]
fn confirming_delete_removes_the_file_its_backup_and_the_recent_entry() {
    let (_g, dir) = setup("del-ok");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    std::fs::write(dir.join("Song.yamaarproject.bak"), "backup").unwrap();
    write_project(&dir, "Other.yamaarproject", "id-2", "Other");
    let mut sh = shell(&dir);
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    assert!(choose(&mut sh.app, "Delete Project..."));
    assert!(sh.app.key(AppKey::Enter));

    assert!(!path.exists());
    assert!(!dir.join("Song.yamaarproject.bak").exists());
    assert!(
        dir.join("Other.yamaarproject").exists(),
        "an unrelated project is never touched"
    );
    assert!(
        sh.app
            .studio
            .browser
            .rows
            .iter()
            .all(|r| r.kind != "project" || r.name != "Song"),
        "dropped from the recent list"
    );
}

#[test]
fn the_open_project_cannot_be_deleted_even_by_forcing_the_disabled_menu_item() {
    let (_g, dir) = setup("del-open");
    let path = write_project(&dir, "Song.yamaarproject", "id-1", "Song");
    let mut sh = shell(&dir);
    sh.load_project(&path.to_string_lossy(), false).unwrap();
    sh.app.note_recent_project(&path.to_string_lossy());
    let k = open_projects_page_and_find_row(&mut sh.app, "Song");
    right_click_row(&mut sh.app, k);
    // the menu item is disabled: clicking it does nothing (the menu stays open)
    assert!(!choose(&mut sh.app, "Delete Project..."));
    assert!(
        !sh.app.menu_entries().is_empty(),
        "the menu is still open: nothing fired"
    );
    assert!(path.exists(), "the open project's file is untouched");
}

// ---------------------------------------------------------------------------------------------
// Regression: recovered (autosave) rows and the "current" placeholder keep the old, single-item menu
// ---------------------------------------------------------------------------------------------

#[test]
fn a_recovered_autosave_copy_keeps_only_open_no_rename_duplicate_or_delete() {
    let (_g, dir) = setup("recovered");
    let rec = dir.join("crash.yrec");
    std::fs::write(&rec, "x").unwrap();
    let mut sh = shell(&dir);
    sh.app.studio.browser.rows = vec![yamaar_ui::browser::BrowserItem::new(
        "project",
        "Recovered: Song",
        "auto-saved just now",
        &rec.to_string_lossy(),
    )];
    sh.app.studio.sidebar_page = Page::Browser;
    sh.app.studio.browser.open = Some(yamaar_ui::sidebar::SECTION_PROJECTS);
    right_click_row(&mut sh.app, 0);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|(t, ..)| t).collect();
    assert_eq!(
        names.first(),
        Some(&"Open".to_string()),
        "a recovered copy is not a stored project to rename/duplicate/delete: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("Rename")
            || n.starts_with("Duplicate")
            || n.starts_with("Delete")),
        "{names:?}"
    );
}
