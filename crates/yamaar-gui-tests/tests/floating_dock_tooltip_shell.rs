//! The floating editor window's Dock tooltip, through the real tooltip timing. The floating window's pointer events run
//! inside its `FloatingView` layout, but the frame tick does not: a tip shown for a floating control must keep resolving
//! against the floating layout while it shows, or the tick looks the control up under the docked layout and drops it.
//! AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::editorbar::zone_control_rects;
use yamaar_ui::studio::{self, FloatingView};

const FLOAT_W: f32 = 1000.0;
const FLOAT_H: f32 = 500.0;
/// JUCE `LowerZone::resized` (LowerZone.cpp): the Detach button while the editor is in its own window.
const DOCK_TIP: &str = "Dock the editor panel back into the main window";

fn shell() -> StudioShell {
    studio::set_side_width(325.0);
    let dir = std::env::temp_dir().join(format!("yamaar-docktip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(None);
    sh.pump(Some(Duration::ZERO));
    sh.app.set_show_tooltips(true);
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// The centre of the floating window's Detach / Dock button, laid out as the floating window draws it.
fn floating_dock_centre() -> (f32, f32) {
    let _view = FloatingView::enter(FLOAT_W, FLOAT_H);
    let (_, detach, _): (Rect, Rect, Rect) = zone_control_rects(studio::tab_y(), studio::vw());
    (detach.x + detach.w * 0.5, detach.y + detach.h * 0.5)
}

#[test]
fn floating_window_dock_tooltip_survives_the_frame_tick() {
    let mut sh = shell();
    sh.app.studio.panel.floating = true;
    let at = floating_dock_centre();
    {
        // the floating window's pointer move: the shell enters the floating layout for it
        let _view = FloatingView::enter(FLOAT_W, FLOAT_H);
        sh.app.floating_mouse_move(at.0, at.1);
    }
    // the frame tick runs outside any floating layout, as in the shell
    sh.app.tick(0.7);
    assert_eq!(
        sh.app.tooltip_now().map(|t| t.2).as_deref(),
        Some(DOCK_TIP),
        "the floating Dock button keeps its tip while the frame ticks"
    );
}

#[test]
fn floating_window_dock_tooltip_is_not_shown_for_the_docked_layout_position() {
    // The docked window has no control at the floating Dock button's position: nothing shows there, so the main
    // window must not show the floating Dock tip either.
    let mut sh = shell();
    sh.app.studio.panel.floating = false;
    sh.app
        .mouse_move(floating_dock_centre().0, floating_dock_centre().1);
    sh.app.tick(0.7);
    assert_ne!(
        sh.app.tooltip_now().map(|t| t.2).as_deref(),
        Some(DOCK_TIP),
        "a docked panel does not show the floating window's Dock tip"
    );
}
