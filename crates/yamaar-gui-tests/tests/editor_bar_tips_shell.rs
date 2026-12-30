//! The Editor Bar's Full and Detach controls show the original's tips after the usual delay; a hidden editor shows none.
//! AUTOMATED headless tests.

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::editorbar::zone_control_rects;
use yamaar_ui::studio::{tab_y, vw};

fn shell() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(std::time::Duration::ZERO));
    sh
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

/// The tip shown after resting on `at` for longer than the tip delay.
fn tip_at(sh: &mut StudioShell, at: (f32, f32)) -> Option<String> {
    sh.app.mouse_move(at.0, at.1);
    sh.app.tick(0.7);
    sh.app.tooltip_now().map(|t| t.2)
}

fn controls() -> (Rect, Rect, Rect) {
    zone_control_rects(tab_y(), vw())
}

#[test]
fn full_and_detach_show_their_tips() {
    let mut sh = shell();
    let (full, detach, _) = controls();
    assert_eq!(
        tip_at(&mut sh, centre(full)).as_deref(),
        Some("Full: show the editor in the whole arrangement area")
    );
    assert_eq!(
        tip_at(&mut sh, centre(detach)).as_deref(),
        Some("Open the editor panel in its own window")
    );
}

#[test]
fn full_on_changes_its_tip_to_back_to_normal() {
    let mut sh = shell();
    let (full, _, _) = controls();
    let (x, y) = centre(full);
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    sh.pump(Some(std::time::Duration::ZERO));
    let (full, _, _) = controls();
    assert_eq!(
        tip_at(&mut sh, centre(full)).as_deref(),
        Some("Back to the normal editor size")
    );
}

#[test]
fn a_hidden_editor_shows_no_tip_on_its_controls() {
    let mut sh = shell();
    sh.app.studio.panel.hide();
    sh.pump(Some(std::time::Duration::ZERO));
    let (full, detach, _) = controls();
    assert_eq!(tip_at(&mut sh, centre(full)), None);
    assert_eq!(tip_at(&mut sh, centre(detach)), None);
}

// JUCE wording, checked against the original source: `PanelToggleButton::setPanelShown` (UiWidgets.cpp),
// `SongEditor.h` (the clip bar's EDITOR and the toolbar's editor buttons), in `EDITOR_TABS` order.
const HIDE_TIP: &str =
    "Hide the editor panel (the Editor Bar stays; click Show to bring the panel back as it was)";
const SHOW_TIP: &str = "Show the editor panel again, with the same editor, size and state";
const CLIP_BAR_EDITOR_TIP: &str =
    "EDITOR: show or hide the Editor Bar panel (Mixer, MIDI Editor, Plugins, Audio Editor, Beat Station)";
const TOOLBAR_EDITOR_TIPS: [&str; 6] = [
    "Show / hide the Mixer (click again to close the editor panel)",
    "Show / hide the Device workspace: the selected channel's instrument, effects and output (click again to close the editor panel)",
    "Show / hide the MIDI Editor (click again to close the editor panel)",
    "Show / hide the Plugins (click again to close the editor panel)",
    "Show / hide the Audio Editor (click again to close the editor panel)",
    "Show / hide the Beat Station: patterns and step sequencer (click again to close the editor panel)",
];

#[test]
fn hide_says_it_keeps_the_bar_and_show_brings_the_panel_back() {
    let mut sh = shell();
    let (_, _, hide) = controls();
    assert_eq!(
        tip_at(&mut sh, centre(hide)).as_deref(),
        Some(HIDE_TIP),
        "the docked panel's Hide"
    );
    sh.app.studio.panel.hide();
    sh.pump(Some(std::time::Duration::ZERO));
    let (_, _, hide) = controls();
    assert_eq!(
        tip_at(&mut sh, centre(hide)).as_deref(),
        Some(SHOW_TIP),
        "the hidden panel's Show"
    );
}

#[test]
fn the_clip_bar_editor_button_explains_the_panel_in_studio() {
    // the clip bar's EDITOR button, where the 1480 px layout draws it (as the parity tests click it)
    const EDITOR_AT: (f32, f32) = (1175.0, 103.0);
    let mut sh = shell();
    assert_eq!(
        tip_at(&mut sh, EDITOR_AT).as_deref(),
        Some(CLIP_BAR_EDITOR_TIP)
    );
}

#[test]
fn every_toolbar_editor_tab_shows_its_tip_in_studio() {
    {
        let mut sh = shell();
        for (i, want) in TOOLBAR_EDITOR_TIPS.iter().enumerate() {
            let (_, _, tx, tw) = yamaar_ui::editorbar::EDITOR_TABS[i];
            assert_eq!(
                tip_at(&mut sh, (tx + tw * 0.5, 70.0)).as_deref(),
                Some(*want),
                "toolbar tab {i}"
            );
        }
    }
}
