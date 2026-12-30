//! The Dashboard Interface page's "Open the editor panel at start" switch (`editorOpenOnStart`, JUCE's default on): it
//! toggles, is saved in `dashboard-preferences.json` with the other keys, and when off the editor panel starts hidden.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::Screen;

fn dir() -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-openstart-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn shell(dir: &std::path::Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh.app.screen = Screen::Dashboard;
    sh
}

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
}

fn open_interface(sh: &mut StudioShell) {
    click(sh, 100.0, yamaar_ui::dashboard::nav_slot_rect(8).y + 14.0);
    assert_eq!(sh.app.dashboard.page, yamaar_ui::dashboard::INTERFACE_PAGE);
}

fn switch_point() -> (f32, f32) {
    let r = yamaar_ui::dashboard::editor_start_switch();
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

#[test]
fn without_a_file_the_editor_opens_at_start() {
    let d = dir();
    let sh = shell(&d);
    assert!(sh.app.dashboard.editor_on_start);
    assert!(
        !sh.app.studio.panel.hidden,
        "the editor panel is shown at start by default"
    );
}

#[test]
fn the_switch_toggles_and_is_saved_with_the_other_keys() {
    let d = dir();
    std::fs::write(
        d.join("dashboard-preferences.json"),
        r#"{"format":"YamAarStudioDashboardPreferences","version":1,"recentCount":7,"showTooltips":true}"#,
    )
    .unwrap();
    let mut sh = shell(&d);
    open_interface(&mut sh);
    let (x, y) = switch_point();
    click(&mut sh, x, y);
    assert!(!sh.app.dashboard.editor_on_start, "the switch is off");
    let text = std::fs::read_to_string(d.join("dashboard-preferences.json")).unwrap();
    assert!(
        text.contains("\"editorOpenOnStart\": false")
            || text.contains("\"editorOpenOnStart\":false"),
        "{text}"
    );
    assert!(
        text.contains("recentCount") && text.contains("showTooltips"),
        "other keys stay: {text}"
    );
    click(&mut sh, x, y);
    assert!(sh.app.dashboard.editor_on_start, "the switch is on again");
}

#[test]
fn when_off_the_editor_starts_hidden_and_when_on_it_starts_shown() {
    let d = dir();
    std::fs::write(
        d.join("dashboard-preferences.json"),
        r#"{"format":"YamAarStudioDashboardPreferences","version":1,"editorOpenOnStart":false}"#,
    )
    .unwrap();
    let sh = shell(&d);
    assert!(!sh.app.dashboard.editor_on_start);
    assert!(
        sh.app.studio.panel.hidden,
        "read back at start: the editor starts hidden"
    );

    std::fs::write(
        d.join("dashboard-preferences.json"),
        r#"{"format":"YamAarStudioDashboardPreferences","version":1,"editorOpenOnStart":true}"#,
    )
    .unwrap();
    let sh = shell(&d);
    assert!(sh.app.dashboard.editor_on_start);
    assert!(!sh.app.studio.panel.hidden);
}

#[test]
fn a_saved_choice_is_read_back_by_the_next_start() {
    let d = dir();
    let mut sh = shell(&d);
    open_interface(&mut sh);
    let (x, y) = switch_point();
    click(&mut sh, x, y); // off
    drop(sh);
    let again = shell(&d);
    assert!(
        !again.app.dashboard.editor_on_start,
        "the next start reads the saved switch"
    );
    assert!(again.app.studio.panel.hidden);
}
