//! The DAW-wide tooltip system through the real shell: header, rail, tool bar, mixer and Dashboard tips; JUCE
//! `TooltipWindow` timing (instant switch between controls, wheel and leave dismiss, no stale tip after a page change);
//! placement inside the window and off the control; descriptions available with tips switched off.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-tipcov-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.set_show_tooltips(true);
    sh.app.clear_history();
    sh
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn tip_at(sh: &mut StudioShell, at: (f32, f32)) -> Option<String> {
    sh.app.mouse_move(at.0, at.1);
    sh.app.tick(0.7);
    sh.app.tooltip_now().map(|t| t.2)
}

const PLAY: (f32, f32) = (404.0 + 17.0, 26.0);
const STOP: (f32, f32) = (480.0 + 17.0, 26.0);

#[test]
fn header_buttons_explain_what_they_do() {
    let mut sh = shell();
    let starts = [
        ((220.0 + 15.0, 26.0), "Open a project"),
        ((254.0 + 15.0, 26.0), "Save project"),
        ((288.0 + 15.0, 26.0), "Undo"),
        ((322.0 + 15.0, 26.0), "Redo"),
        ((366.0 + 17.0, 26.0), "Return to start"),
        (PLAY, "Play"),
        ((442.0 + 17.0, 26.0), "Pause:"),
        (STOP, "Stop:"),
        ((566.0 + 38.0, 26.0), "Tempo (BPM)"),
        ((954.0 + 15.0, 26.0), "Loop:"),
    ];
    for (at, start) in starts {
        let t = tip_at(&mut sh, at).unwrap_or_default();
        assert!(t.starts_with(start), "at {at:?}: {t:?}");
    }
}

#[test]
fn another_control_replaces_the_tip_at_once() {
    let mut sh = shell();
    assert!(tip_at(&mut sh, PLAY).is_some());
    sh.app.mouse_move(STOP.0, STOP.1);
    let t = sh.app.tooltip_now().expect("no new 600 ms wait").2;
    assert!(t.starts_with("Stop:"), "{t}");
}

#[test]
fn wheel_and_leaving_the_window_take_the_tip_away() {
    let mut sh = shell();
    assert!(tip_at(&mut sh, PLAY).is_some());
    sh.app.wheel(PLAY.0, PLAY.1, 0.0, 1.0);
    assert!(sh.app.tooltip_now().is_none(), "the wheel dismisses it");
    assert!(tip_at(&mut sh, STOP).is_some());
    sh.app.tip_leave();
    assert!(
        sh.app.tooltip_now().is_none(),
        "the pointer left the window"
    );
}

#[test]
fn a_page_change_under_a_resting_pointer_never_shows_a_stale_tip() {
    let mut sh = shell();
    sh.app.studio.open_page = 5;
    let z = yamaar_ui::studio::lower_zone_rect();
    let at = (
        z.x + yamaar_ui::beatstation::volume_knob(0).x + 4.0,
        z.y + yamaar_ui::beatstation::volume_knob(0).y + 4.0,
    );
    assert_eq!(
        tip_at(&mut sh, at).as_deref(),
        Some("Channel volume (double-click to reset)")
    );
    sh.app.studio.open_page = 0;
    assert_ne!(
        sh.app.tooltip_now().map(|t| t.2).as_deref(),
        Some("Channel volume (double-click to reset)"),
        "the Beat Station's tip is gone with the Beat Station"
    );
}

#[test]
fn rail_and_tool_bar_tips() {
    let mut sh = shell();
    let t = tip_at(&mut sh, (5.0 + 17.0, 52.0 + 6.0 + 17.0)).unwrap_or_default();
    // Sidebar JUCE parity: the rail tooltip is the button's own name, nothing else (see sidebar_rail_tips.rs).
    assert_eq!(t, "Browser", "{t}");
    let t = tip_at(&mut sh, (5.0 + 17.0, 52.0 + 6.0 + 7.0 * 38.0 + 17.0)).unwrap_or_default();
    assert_eq!(t, "Dashboard", "{t}");
    let t = tip_at(&mut sh, (557.0 + 15.0, 70.0)).unwrap_or_default();
    // JUCE wording for the Pointer tool (parity change, see toolbar_parity_shell.rs)
    assert_eq!(t, "Pointer tool: select, move and resize clips", "{t}");
    // JUCE SongEditor.h wording for the editor-bar Mixer tab (parity change, see editor_button_parity_shell.rs)
    let t = tip_at(&mut sh, (831.0 + 26.0, 70.0)).unwrap_or_default();
    assert_eq!(
        t, "Show / hide the Mixer (click again to close the editor panel)",
        "{t}"
    );
}

#[test]
fn mixer_fader_and_mute_have_tips() {
    let mut sh = shell();
    sh.app.studio.open_page = 0;
    let area_y = yamaar_ui::studio::mixer_y();
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    assert!(!strips.is_empty());
    let h = yamaar_ui::studio::vh() - 24.0 - area_y;
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, h, &strips[0]);
    let x0 = yamaar_ui::studio::side_w();
    let (fx, fy) = centre(g.fader);
    let t = tip_at(&mut sh, (x0 + fx, area_y + fy)).unwrap_or_default();
    assert!(t.starts_with("Volume:"), "{t}");
    let (mx, my) = centre(g.mute);
    let t = tip_at(&mut sh, (x0 + mx, area_y + my)).unwrap_or_default();
    assert!(t.starts_with("Mute"), "{t}");
}

#[test]
fn the_tip_box_stays_in_the_window_and_off_its_control() {
    let mut sh = shell();
    assert!(tip_at(&mut sh, PLAY).is_some());
    let shown = sh.app.tooltip_shown().expect("shown");
    let fonts = yamaar_ui::lcd::UiFonts::load().expect("a system font");
    let win = Rect::new(0.0, 0.0, 1480.0, 900.0);
    let r = yamaar_ui::tooltip::tip_rect(&fonts, &shown, win);
    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= 1480.0 && r.bottom() <= 900.0);
    assert!(
        !r.intersects(&shown.target.area),
        "{r:?} covers {:?}",
        shown.target.area
    );
}

#[test]
fn descriptions_exist_with_tips_switched_off() {
    let mut sh = shell();
    sh.app.set_show_tooltips(false);
    assert!(tip_at(&mut sh, PLAY).is_none());
    let d = sh.app.describe_at(PLAY.0, PLAY.1).expect("a description");
    assert!(d.starts_with("Play") || d.starts_with("Pause"), "{d}");
    assert!(sh.app.describe_at(1300.0, 700.0).is_none());
}

#[test]
fn dashboard_navigation_has_tips() {
    let mut sh = shell();
    sh.app.screen = yamaar_ui::app::Screen::Dashboard;
    let r = yamaar_ui::dashboard::nav_slot_rect(0);
    let (sc, ox, oy) = yamaar_ui::app::dashboard_surface();
    let at = ((r.x + r.w * 0.5 + ox) * sc, (r.y + r.h * 0.5 + oy) * sc);
    let t = tip_at(&mut sh, at).unwrap_or_default();
    assert!(t.starts_with("Show the "), "{t}");
}
