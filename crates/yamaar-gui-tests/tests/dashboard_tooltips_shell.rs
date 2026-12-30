//! The Dashboard Interface page's "Show tooltips" switch through the real shell (checkpoint 08co): it turns the tips on
//! and off, is saved in `dashboard-preferences.json` next to the other keys of that file, and is read back at start.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::Screen;

fn dir() -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-dashprefs-{}-{}",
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
    let r = yamaar_ui::dashboard::tooltips_switch();
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

#[test]
fn the_switch_turns_tooltips_off_and_on() {
    let d = dir();
    let mut sh = shell(&d);
    assert!(sh.app.tooltips_on);
    open_interface(&mut sh);
    let (x, y) = switch_point();
    click(&mut sh, x, y);
    assert!(!sh.app.tooltips_on && !sh.app.dashboard.tooltips);
    click(&mut sh, x, y);
    assert!(sh.app.tooltips_on);
}

#[test]
fn the_choice_is_saved_and_read_back_and_other_keys_stay() {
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
    let text = std::fs::read_to_string(d.join("dashboard-preferences.json")).unwrap();
    assert!(
        text.contains("\"showTooltips\": false") || text.contains("\"showTooltips\":false"),
        "{text}"
    );
    assert!(text.contains("recentCount"), "{text}");
    let again = shell(&d);
    assert!(!again.app.tooltips_on, "read back at start");
}

#[test]
fn without_a_file_tips_are_on() {
    let d = dir();
    let sh = shell(&d);
    assert!(sh.app.tooltips_on);
}
