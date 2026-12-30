//! JUCE layout parity: the default dimensions, the total-height lower panel at three window heights, Reset Layout (now and
//! after a restart), the one saved / unsaved state (the header, the footer and the unsaved-changes guard), and the hint line.
//! Headless, no display needed. Expected values are literals taken from the JUCE reference (`MainComponent`, `SongEditor`,
//! `LowerZone`, `HintBar`, `FooterBar`, `theme::dim`), not from the helpers under test.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::studio::{
    self, lower_h, lower_override, set_lower_override, set_side_width, side_w, tab_y,
};

/// Sets the layout's thread-local sizes back to the design, so each test starts from the default layout.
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

/// A headless Studio with a saved project file in its own folder. Returns the shell and that folder.
fn shell_with_project(config: Option<PathBuf>) -> (StudioShell, PathBuf) {
    reset_thread_layout();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-layout-parity-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("parity", "Parity");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(config);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    (sh, dir)
}

// ---------------------------------------------------------------------------------------------------------------------
// Default dimensions (JUCE theme::dim, MainComponent defaults, SongEditor, LowerZone, FooterBar, NotesPanel)

#[test]
fn default_dimensions_match_the_juce_reference() {
    reset_thread_layout();
    assert_eq!(side_w(), 325.0, "sidebar: 320 content + 5 splitter");
    assert_eq!(
        studio::SIDE_W_MIN,
        244.0,
        "sidebar minimum (JUCE sanitiseWidth)"
    );
    assert_eq!(
        studio::SIDE_W_MAX,
        640.0,
        "sidebar maximum (JUCE sanitiseWidth)"
    );
    assert_eq!(yamaar_ui::palette::dim::HEADER_H, 52, "header");
    assert_eq!(yamaar_ui::palette::dim::RAIL_W, 44, "sidebar rail");
    assert_eq!(yamaar_ui::palette::dim::SPLITTER, 5, "splitter");
    assert_eq!(yamaar_ui::palette::dim::TRACK_LIST_W, 224, "track list");
    assert_eq!(yamaar_ui::navbar::NAV_BAR_H, 16.0, "navigation bar");
    assert_eq!(
        yamaar_ui::notes::DEFAULT_WIDTH,
        340.0,
        "notes panel default"
    );
    assert_eq!(
        studio::LOWER_TOTAL_DEFAULT,
        320.0,
        "lower zone default total (JUCE defaultLowerHeight)"
    );
    assert_eq!(
        lower_h(),
        290.0,
        "its body is the total less the 30 px tab strip"
    );
    assert_eq!(
        tab_y(),
        900.0 - 24.0 - 290.0 - 30.0,
        "the tab strip sits on top of the body"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// The lower panel's total height: default fixed at every window height; clamps 140 .. window height - 240

#[test]
fn the_default_lower_zone_is_320_total_at_every_window_height() {
    for h in [720.0_f32, 900.0, 1080.0] {
        reset_thread_layout();
        studio::set_viewport(1480.0, h);
        assert_eq!(lower_h(), 290.0, "window {h}: default body 290 (total 320)");
        assert_eq!(
            studio::docked_normal_h(),
            290.0,
            "window {h}: default body is not scaled by height"
        );
    }
}

#[test]
fn the_lower_zone_total_clamps_at_720_900_and_1080() {
    for (h, max_total) in [(720.0_f32, 480.0_f32), (900.0, 660.0), (1080.0, 840.0)] {
        reset_thread_layout();
        studio::set_viewport(1480.0, h);
        set_lower_override(Some(10.0));
        assert_eq!(
            lower_override(),
            Some(140.0),
            "window {h}: smallest total is 140"
        );
        assert_eq!(lower_h(), 110.0, "window {h}: its body is 110");
        set_lower_override(Some(100_000.0));
        assert_eq!(
            lower_override(),
            Some(max_total),
            "window {h}: largest total is window height - 240"
        );
        assert_eq!(
            lower_h(),
            max_total - 30.0,
            "window {h}: its body is that less 30"
        );
        set_lower_override(Some(400.0));
        assert_eq!(
            lower_override(),
            Some(400.0),
            "window {h}: a size in range is kept"
        );
        assert_eq!(lower_h(), 370.0, "window {h}: body = total - 30");
    }
    reset_thread_layout();
}

#[test]
fn the_sidebar_clamps_total_width_between_244_and_640() {
    reset_thread_layout();
    set_side_width(10.0);
    assert_eq!(studio::side_width(), 244.0);
    set_side_width(5000.0);
    assert_eq!(studio::side_width(), 640.0);
    set_side_width(f32::NAN);
    assert_eq!(studio::side_width(), 640.0, "a non-finite width is ignored");
    reset_thread_layout();
}

// ---------------------------------------------------------------------------------------------------------------------
// Reset Layout: runtime values, then the saved values after a restart

#[test]
fn reset_layout_restores_the_defaults_at_runtime() {
    let (mut sh, _dir) = shell_with_project(None);
    drag_side(&mut sh, 75.0);
    set_lower_override(Some(500.0));
    sh.app.studio.notes.width = 500.0;
    sh.app.reset_layout();
    assert_eq!(side_w(), 325.0, "sidebar back to 325 total");
    assert_eq!(
        lower_override(),
        None,
        "lower zone back to the default 320 total"
    );
    assert_eq!(lower_h(), 290.0);
    assert_eq!(sh.app.studio.notes.width, 340.0, "notes panel back to 340");
    assert!(
        sh.app.take_prefs_changed(),
        "the defaults are marked for saving"
    );
}

#[test]
fn reset_layout_is_not_undone_by_a_restart() {
    let cfg = std::env::temp_dir().join(format!("yamaar-reset-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    {
        let cfg = cfg.clone();
        std::thread::spawn(move || {
            let (mut sh, _d) = shell_with_project(Some(cfg));
            drag_side(&mut sh, 75.0);
            set_lower_override(Some(500.0));
            sh.pump(Some(Duration::ZERO));
            sh.app.reset_layout();
            sh.pump(Some(Duration::ZERO));
        })
        .join()
        .unwrap();
    }
    let text = std::fs::read_to_string(cfg.join("dashboard-preferences.json")).unwrap_or_default();
    assert!(
        !text.contains("editorTotalHeight"),
        "the custom lower size is removed: {text}"
    );
    assert!(
        !text.contains("editorHeight"),
        "the legacy size is removed: {text}"
    );
    let restarted = std::thread::spawn(move || {
        let (_sh, _d) = shell_with_project(Some(cfg));
        (side_w(), lower_override(), lower_h())
    })
    .join()
    .unwrap();
    assert_eq!(
        restarted,
        (325.0, None, 290.0),
        "after a restart the defaults are still the defaults"
    );
}

fn drag_side(sh: &mut StudioShell, by: f32) {
    let (gx, gy) = (side_w() - 2.0, 300.0);
    let (dx, dy) = sh.to_device(gx, gy);
    sh.pointer_down(dx as f32, dy as f32);
    let (ex, ey) = sh.to_device(gx + by, gy);
    sh.pointer_move(ex as f32, ey as f32);
    sh.pointer_up(ex as f32, ey as f32);
    sh.pump(Some(Duration::ZERO));
}

// ---------------------------------------------------------------------------------------------------------------------
// The one saved / unsaved state

fn mute_first_strip(sh: &mut StudioShell) {
    let (strips, _) = studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 290.0, &strips[0]);
    assert!(sh
        .app
        .mouse_down(325.0 + g.mute.x + 3.0, 586.0 + g.mute.y + 3.0));
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn a_loaded_project_starts_saved_and_stays_saved_while_idle() {
    let (mut sh, _dir) = shell_with_project(None);
    assert!(!sh.app.studio.header.unsaved, "loaded: saved");
    for _ in 0..30 {
        sh.app.tick(0.1);
        sh.pump(Some(Duration::ZERO));
    }
    assert!(
        !sh.app.studio.header.unsaved,
        "idle frames do not make it unsaved"
    );
}

#[test]
fn an_edit_is_unsaved_and_the_footer_and_header_say_so() {
    let (mut sh, _dir) = shell_with_project(None);
    mute_first_strip(&mut sh);
    assert!(sh.app.studio.header.unsaved, "a mute is an edit");
    assert!(
        sh.app.has_unsaved_changes(),
        "the unsaved-changes guard sees it"
    );
    assert_eq!(
        yamaar_ui::studio::project_cell_text("Parity", true),
        "Parity (modified)"
    );
    assert_eq!(yamaar_ui::header::saved_text(true), "Unsaved changes");
}

#[test]
fn undo_and_redo_keep_the_unsaved_state_consistent() {
    let (mut sh, _dir) = shell_with_project(None);
    mute_first_strip(&mut sh);
    // the project was loaded saved: undoing the edit gives back the saved state, redo leaves it again
    assert!(sh.app.key(AppKey::Undo));
    assert!(
        !sh.app.studio.header.unsaved,
        "undo back to the saved state is saved"
    );
    assert!(sh.app.key(AppKey::Redo));
    assert!(sh.app.studio.header.unsaved, "redo leaves the saved state");
}

#[test]
fn a_successful_save_makes_it_saved_and_the_hint_shows_the_message_briefly() {
    let (mut sh, _dir) = shell_with_project(None);
    mute_first_strip(&mut sh);
    // the fixture is an older-version project: the first Save only explains (ADR-0006) and writes nothing
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert!(
        sh.app.studio.header.unsaved,
        "the first Save of an older project does not write it yet"
    );
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert!(!sh.app.studio.header.unsaved, "saved");
    assert!(!sh.app.has_unsaved_changes());
    sh.app.tick(0.1);
    assert!(
        sh.app.studio.header.transient_hint.starts_with("Saved"),
        "the save message shows in the hint line: {:?}",
        sh.app.studio.header.transient_hint
    );
    sh.app.tick(5.0);
    assert_eq!(
        sh.app.studio.header.transient_hint, "",
        "after four seconds the saved text returns"
    );
}

#[test]
fn a_failed_save_stays_unsaved() {
    let (mut sh, dir) = shell_with_project(None);
    mute_first_strip(&mut sh);
    // the older-version project's first Save only explains; the second one is the write that must fail
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    // the project's folder disappears, so the write cannot succeed
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(sh.app.key(AppKey::Save));
    sh.pump(None);
    assert!(
        sh.notice
            .as_deref()
            .is_some_and(|n| n.starts_with("save failed")),
        "the write really failed: {:?}",
        sh.notice
    );
    assert!(
        sh.app.studio.header.unsaved,
        "a failed save does not mark the project saved"
    );
}

#[test]
fn opening_another_project_starts_saved() {
    let (mut sh, dir) = shell_with_project(None);
    mute_first_strip(&mut sh);
    assert!(sh.app.studio.header.unsaved);
    let other = dir.join("other.json");
    std::fs::write(
        &other,
        yamaar_project::write_project_string(&Project::new("other", "Other")),
    )
    .unwrap();
    sh.load_project(other.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    assert!(
        !sh.app.studio.header.unsaved,
        "the project that was opened is saved"
    );
}
