//! Saved-state tracking through Undo, Redo, Save and new edits (headless). The header, the footer and the unsaved-changes guard
//! must all say "saved" exactly when the project equals the state last written to (or loaded from) its file.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::studio;

fn reset_thread_layout() {
    studio::set_viewport(1480.0, 900.0);
    studio::set_side_width(325.0);
    studio::set_lower_override(None);
    studio::set_side_collapsed(false);
    studio::set_panel_state(studio::PanelState {
        hidden: false,
        full: false,
        floating: false,
        anim: None,
    });
}

/// A headless Studio with a project file in its own folder, loaded and history cleared (as the shell does on open).
fn shell_with_project() -> (StudioShell, PathBuf) {
    reset_thread_layout();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-saved-state-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("saved", "Saved");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(None);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    (sh, dir)
}

/// One edit: mute the first strip (an undoable change).
fn edit(sh: &mut StudioShell) {
    let (strips, _) = studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 290.0, &strips[0]);
    assert!(sh
        .app
        .mouse_down(325.0 + g.mute.x + 3.0, 586.0 + g.mute.y + 3.0));
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
}

fn assert_saved(sh: &StudioShell, why: &str) {
    assert!(!sh.app.studio.header.unsaved, "{why}: header says saved");
    assert!(
        !sh.app.has_unsaved_changes(),
        "{why}: the guard sees no changes"
    );
}

fn assert_modified(sh: &StudioShell, why: &str) {
    assert!(sh.app.studio.header.unsaved, "{why}: header says modified");
    assert!(
        sh.app.has_unsaved_changes(),
        "{why}: the guard sees changes"
    );
}

#[test]
fn undoing_back_to_the_loaded_state_is_saved_again() {
    let (mut sh, _dir) = shell_with_project();
    assert_saved(&sh, "loaded");
    edit(&mut sh);
    assert_modified(&sh, "after an edit");
    assert!(sh.app.key(AppKey::Undo));
    assert_saved(&sh, "undo to the loaded state");
}

#[test]
fn redo_after_undo_to_saved_is_modified_again() {
    let (mut sh, _dir) = shell_with_project();
    edit(&mut sh);
    assert!(sh.app.key(AppKey::Undo));
    assert_saved(&sh, "undo to the loaded state");
    assert!(sh.app.key(AppKey::Redo));
    assert_modified(&sh, "redo leaves the saved state");
    assert!(sh.app.key(AppKey::Undo));
    assert_saved(&sh, "undo back again");
}

#[test]
fn a_new_edit_after_undoing_past_the_saved_state_stays_modified() {
    let (mut sh, _dir) = shell_with_project();
    edit(&mut sh);
    assert!(sh.app.key(AppKey::Undo));
    assert_saved(&sh, "undo to the loaded state");
    // a different change: the loaded state can no longer be reached by undo or redo
    edit(&mut sh);
    assert_modified(&sh, "a new edit after undo");
    assert!(sh.app.key(AppKey::Undo));
    assert_saved(&sh, "undo of the new edit reaches the loaded state again");
    assert!(sh.app.key(AppKey::Redo));
    assert_modified(&sh, "redo of the new edit");
}

#[test]
fn a_save_makes_the_current_state_the_saved_one() {
    let (mut sh, _dir) = shell_with_project();
    edit(&mut sh);
    // the fixture is an older-version project: the first Save only explains (ADR-0006), a second Save writes it
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert_saved(&sh, "after a successful save");
    // undo leaves the saved state; redo returns to it
    assert!(sh.app.key(AppKey::Undo));
    assert_modified(&sh, "undo from the saved state");
    assert!(sh.app.key(AppKey::Redo));
    assert_saved(&sh, "redo back to the saved state");
}

#[test]
fn undo_past_a_save_and_back_is_tracked_per_saved_state() {
    let (mut sh, _dir) = shell_with_project();
    edit(&mut sh);
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert_saved(&sh, "saved after one edit");
    // a second edit, saved too: the saved state is now the newer one
    edit(&mut sh);
    assert_modified(&sh, "second edit");
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert_saved(&sh, "saved after the second edit");
    // undo once: the first saved state is not the current saved state any more
    assert!(sh.app.key(AppKey::Undo));
    assert_modified(&sh, "undo past the second save");
    assert!(sh.app.key(AppKey::Undo));
    assert_modified(
        &sh,
        "undo past the first save: the first save is not the saved state",
    );
    assert!(sh.app.key(AppKey::Redo));
    assert_modified(&sh, "redo to the first saved state is not the saved state");
    assert!(sh.app.key(AppKey::Redo));
    assert_saved(&sh, "redo to the second saved state");
}
