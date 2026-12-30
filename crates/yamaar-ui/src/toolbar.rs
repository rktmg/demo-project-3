//! Studio editing toolbar, first row (original `SongEditor` toolbar): add-track buttons, minimise / expand, the tool
//! group (Pointer, Lasso, Range, Stretch, Knife), Delete, Reverse, Automation and the editor-bar buttons.
//! STATUS: PAINTER at the 1480 px layout; input is handled in `app/` (PAT is a Beat Station control, `app/pat_song.rs`). The editor-bar tabs follow JUCE's room rules (`editor_slots`): a tab that does not fit is hidden.

use crate::editorbar::{draw_editor_tabs, EDITOR_TABS};
use crate::glyphs::{draw_icon_button, point_hovers, Glyph, IconButtonState};
use crate::lcd::UiFonts;
use crate::palette::{Palette, ThemeState};
use yamaar_gfx::{Canvas, Rect};

/// A toolbar button's x for its design x (the 1480 px layout at the default side width). The toolbar belongs to the
/// track area, which starts at `side_w()`, so every button moves with that start, as the tab strip does through
/// `tab_strip_offset_x`. Without this the tool buttons run over the Sidebar once it is wider than the design width.
pub fn button_x(design_x: f32) -> f32 {
    design_x + crate::studio::side_w() - crate::studio::SIDE_W
}

pub const ADD_BUTTONS: [(Glyph, f32); 5] = [
    (Glyph::AddAudio, 331.0),
    (Glyph::AddMidi, 363.0),
    (Glyph::AddFolder, 395.0),
    (Glyph::Minimize, 427.0),
    (Glyph::Expand, 459.0),
];
pub const TOOL_BUTTONS: [(Glyph, f32); 5] = [
    (Glyph::Pointer, 557.0),
    (Glyph::Lasso, 589.0),
    (Glyph::Range, 621.0),
    (Glyph::Stretch, 653.0),
    (Glyph::Knife, 685.0),
];
pub const ACTION_BUTTONS: [(Glyph, f32); 3] = [
    (Glyph::Trash, 725.0),
    (Glyph::Reverse, 757.0),
    (Glyph::Automation, 789.0),
];

/// Draws Delete / Reverse / Automation (`dx` shifts the group; `app/studio_click.rs::action_button_rect` hit-tests with the
/// same offset). `action_press` is `StudioState::action_press` (which of the three is held down); a button only shows
/// its pressed surface while held AND still hovered, so dragging off before release clears the look without
/// cancelling the press itself (release still has to land back inside to fire — see `mouse_up_at`). `automation_on`
/// is the selected track's real `lane.show_automation`, so the Automation button's toggle look always matches
/// whether the lane is actually visible, never a separate tracked "pressed" state.
fn draw_action_buttons(
    c: &mut Canvas,
    p: &Palette,
    by: f32,
    dx: f32,
    hover_pos: Option<(f32, f32)>,
    action_press: Option<usize>,
    automation_on: bool,
    flat: &IconButtonState,
) {
    for (i, (g, x)) in ACTION_BUTTONS.iter().enumerate() {
        let r = Rect::new(button_x(*x) + dx, by, 30.0, 28.0);
        let hover = point_hovers(hover_pos, r, flat.enabled);
        let down = action_press == Some(i) && hover;
        let st = action_button_state(*g, hover, down, automation_on, flat);
        draw_icon_button(c, p, r, *g, st);
    }
}

/// The per-button state of one Delete / Reverse / Automation button. These three keep a permanent boxed plate (never
/// `flat`), so idle reads as the same raised box as the Pointer tool, and hover / press use the shared toolbar
/// surface. Only Automation can be `on`, and only while the selected lane is actually shown; Delete and Reverse are
/// never `on`, so they never stay active after release.
pub fn action_button_state(
    glyph: Glyph,
    hover: bool,
    down: bool,
    automation_on: bool,
    base: &IconButtonState,
) -> IconButtonState {
    IconButtonState {
        on: glyph == Glyph::Automation && automation_on,
        hover,
        down,
        flat: false,
        ..*base
    }
}

/// The state of one Add / Minimize / Expand / tool button. Each keeps its box when idle; `press_at` is
/// `StudioState::toolbar_press`, so the pressed look shows only while the button that took the press is still hovered.
fn button_state(
    r: Rect,
    on: bool,
    hover_pos: Option<(f32, f32)>,
    press_at: Option<(f32, f32)>,
) -> IconButtonState {
    let hover = point_hovers(hover_pos, r, true);
    IconButtonState {
        on,
        enabled: true,
        hover,
        down: hover && point_hovers(press_at, r, true),
        flat: false,
        on_hue: None,
    }
}

/// Row `y` (52 in the original), `x0`..`x0 + width`; `selected_tool` indexes `TOOL_BUTTONS`; `editor_tab` indexes the editor bar.
#[allow(clippy::too_many_arguments)]
pub fn draw_toolbar_row(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    y: f32,
    x0: f32,
    width: f32,
    selected_tool: Option<usize>,
    editor_tab: Option<usize>,
    hover_pos: Option<(f32, f32)>,
    action_press: Option<usize>,
    automation_on: bool,
    press_at: Option<(f32, f32)>,
) {
    // the row is the track area's: nothing is drawn over the Sidebar or past the window
    c.save();
    c.clip_rect(Rect::new(x0, y, width, 36.0));
    c.fill_rect(Rect::new(x0, y, width, 36.0), p.panel);
    c.fill_rect(Rect::new(x0, y + 35.0, width, 1.0), p.line());
    // the track-list column's right edge continues through the toolbar
    c.fill_rect(Rect::new(x0 + 223.0, y, 1.0, 36.0), p.line());
    let by = y + 4.0;
    let boxed = IconButtonState {
        enabled: true,
        ..Default::default()
    };
    for (g, x) in ADD_BUTTONS.iter() {
        let r = Rect::new(button_x(*x), by, 30.0, 28.0);
        draw_icon_button(c, p, r, *g, button_state(r, false, hover_pos, press_at));
    }
    draw_action_buttons(
        c,
        p,
        by,
        0.0,
        hover_pos,
        action_press,
        automation_on,
        &boxed,
    );
    for (i, (g, x)) in TOOL_BUTTONS.iter().enumerate() {
        let r = Rect::new(button_x(*x), by, 30.0, 28.0);
        let on = selected_tool == Some(i);
        draw_icon_button(c, p, r, *g, button_state(r, on, hover_pos, press_at));
    }
    draw_editor_tabs(
        c,
        p,
        t,
        f,
        by,
        editor_tab,
        &editor_slots(x0, width),
        hover_pos,
    );
    c.restore();
}

/// JUCE `SongEditor::quickWidth`: the four quick editor buttons (Mixer, MIDI Editor, Plugins, Audio Editor) with their gaps.
pub const EDITOR_QUICK_W: f32 = 52.0 + 2.0 + 80.0 + 2.0 + 60.0 + 2.0 + 88.0;
/// JUCE `SongEditor::deviceBtnWidth`: the Device button, shown only when it fits after Mixer.
pub const EDITOR_DEVICE_W: f32 = 56.0;
/// JUCE `SongEditor::rackBtnWidth`: the Beat Station button, shown when there is room after Audio Editor.
pub const EDITOR_RACK_W: f32 = 92.0;
/// Where the editor tabs begin, relative to the track area: after Automation and its 12 px gap (JUCE `resized()`).
const EDITOR_START_REL: f32 = 506.0;

/// The editor-bar tabs (`EDITOR_TABS` order: Mixer, Device, MIDI Editor, Plugins, Audio Editor, Beat Station) as the
/// original `SongEditor::resized()` places them: after the tools and actions, each `2 px` apart, hidden when the toolbar
/// has no room. `x0` is the track-area start and `width` the editor width (the window minus the sidebar). Returns, per
/// tab, its absolute x and width, or `None` when that tab is hidden.
pub fn editor_slots(x0: f32, width: f32) -> [Option<(f32, f32)>; 6] {
    let w = |i: usize| EDITOR_TABS[i].3;
    let mut out = [None; 6];
    let mut x = EDITOR_START_REL;
    // the toolbar width left after the 224 px track-list block and the 8 px margins, from this point on
    let mut room = width - 8.0 - x;
    if room < EDITOR_QUICK_W {
        return out; // roomEditors: none of the editor tabs (Device and Beat Station follow it)
    }
    out[0] = Some((x0 + x, w(0)));
    room -= w(0) + 2.0;
    x += w(0) + 2.0;
    if room >= EDITOR_DEVICE_W + 2.0 + (EDITOR_QUICK_W - w(0) - 2.0) {
        out[1] = Some((x0 + x, w(1)));
        room -= w(1) + 2.0;
        x += w(1) + 2.0;
    }
    out[2] = Some((x0 + x, w(2)));
    room -= w(2) + 2.0;
    x += w(2) + 2.0;
    out[3] = Some((x0 + x, w(3)));
    room -= w(3) + 2.0;
    x += w(3) + 2.0;
    out[4] = Some((x0 + x, w(4)));
    room -= w(4);
    x += w(4);
    if room >= 2.0 + EDITOR_RACK_W {
        out[5] = Some((x0 + x + 2.0, w(5)));
    }
    out
}

#[cfg(test)]
mod action_button_state_tests {
    use super::*;

    fn base() -> IconButtonState {
        IconButtonState {
            enabled: true,
            flat: true,
            ..Default::default()
        }
    }

    #[test]
    fn delete_and_reverse_are_never_flat_or_on() {
        for g in [Glyph::Trash, Glyph::Reverse] {
            for automation_on in [false, true] {
                let idle = action_button_state(g, false, false, automation_on, &base());
                assert!(!idle.flat, "{g:?} must keep its permanent box");
                assert!(!idle.on, "{g:?} must never stay active");
                assert!(!idle.hover && !idle.down);
            }
        }
    }

    #[test]
    fn hover_and_press_flags_pass_through_for_action_buttons() {
        let hover = action_button_state(Glyph::Reverse, true, false, false, &base());
        assert!(hover.hover && !hover.down && !hover.on);
        let pressed = action_button_state(Glyph::Trash, true, true, false, &base());
        assert!(pressed.hover && pressed.down && !pressed.on);
    }

    #[test]
    fn automation_on_follows_the_lane_and_is_always_boxed() {
        let off = action_button_state(Glyph::Automation, false, false, false, &base());
        assert!(!off.on && !off.flat, "OFF: normal idle box");
        let on = action_button_state(Glyph::Automation, false, false, true, &base());
        assert!(on.on && !on.flat, "ON: blue selected box");
        let back_off = action_button_state(Glyph::Automation, false, false, false, &base());
        assert!(!back_off.on, "switching OFF returns to the idle box");
    }

    #[test]
    fn automation_on_does_not_affect_other_buttons() {
        for g in [Glyph::Trash, Glyph::Reverse] {
            assert!(!action_button_state(g, false, false, true, &base()).on);
        }
    }

    #[test]
    fn disabled_state_is_preserved_from_the_base() {
        let base = IconButtonState {
            enabled: false,
            flat: true,
            ..Default::default()
        };
        let st = action_button_state(Glyph::Trash, false, false, false, &base);
        assert!(!st.enabled, "enabled comes from the caller's base state");
    }
}
