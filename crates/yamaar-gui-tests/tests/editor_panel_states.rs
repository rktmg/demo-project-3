//! The bottom editor panel through the real Studio shell (headless, no window): Full, Hide / Show with its 180 ms slide,
//! Detach / Dock state, the Editor Bar (Open / Switch / Close) for each of the six editors, the floating editor's layout,
//! input and picture, and Studio <-> Beat Lab preservation. Clicks go through `StudioShell::pointer_down`; the layout is
//! read back with the same helpers the drawing uses. AUTOMATED headless tests (no display needed).

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Canvas;
use yamaar_ui::editorbar::{zone_control_rects, EDITOR_TABS, LOWER_TABS};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::studio::{
    editor_window_title_for_test, lower_h, mixer_y, side_w, tab_strip_offset_x, tab_y, vh, vw,
    FloatingView, PanelState,
};

const FOOTER_H: f32 = 24.0;
const TAB_H: f32 = 30.0;
// The header's bottom (JUCE `theme::dim::headerH`): Full docks the editor from here down, taking over the whole
// arrangement (toolbar, clip bar, ruler and track list included — `MainComponent::resized()` hides all of
// `songEditor` on `dockedFull`, not just the track list), not merely the area below the track list's own top.
const ARRANGEMENT_TOP: f32 = 52.0;
const SLIDE_SECS: f64 = 0.18;

fn shell() -> StudioShell {
    StudioShell::headless(1480, 900).expect("a system font")
}

fn fonts() -> UiFonts {
    UiFonts::load().expect("a system font")
}

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    sh.render();
}

fn panel(sh: &StudioShell) -> PanelState {
    sh.app.studio.panel
}

/// Finishes any running Hide / Show slide (the app's tick, as the frame loop runs it).
fn settle(sh: &mut StudioShell) {
    sh.app.tick(1.0);
    sh.render();
}

fn center(r: yamaar_gfx::Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click_zone(
    sh: &mut StudioShell,
    pick: fn((yamaar_gfx::Rect, yamaar_gfx::Rect, yamaar_gfx::Rect)) -> yamaar_gfx::Rect,
) {
    let r = pick(zone_control_rects(tab_y(), vw()));
    let (x, y) = center(r);
    click(sh, x, y);
}

/// The size the floating editor is laid out for in these tests (its window, logically).
const FLOAT_W: f32 = 1000.0;
const FLOAT_H: f32 = 500.0;

/// Presses one of the lower zone's controls where it is drawn: in the main window while the editor is docked, in the
/// floating window while it floats (a floating editor's controls live in its own window).
fn press_control(
    sh: &mut StudioShell,
    pick: fn((yamaar_gfx::Rect, yamaar_gfx::Rect, yamaar_gfx::Rect)) -> yamaar_gfx::Rect,
) {
    if panel(sh).floating {
        let f = fonts();
        let (x, y) = {
            let _view = FloatingView::enter(FLOAT_W, FLOAT_H);
            center(pick(zone_control_rects(tab_y(), vw())))
        };
        let _view = FloatingView::enter(FLOAT_W, FLOAT_H);
        sh.app.floating_mouse_down(x, y, &f);
    } else {
        click_zone(sh, pick);
    }
}

fn full_button(sh: &mut StudioShell) {
    press_control(sh, |(full, _, _)| full);
}
fn hide_button(sh: &mut StudioShell) {
    press_control(sh, |(_, _, hide)| hide);
}
fn detach_button(sh: &mut StudioShell) {
    press_control(sh, |(_, detach, _)| detach);
}

fn editor_button(i: usize) -> (f32, f32) {
    let (_, _, tx, tw) = EDITOR_TABS[i];
    (tx + tw / 2.0, 56.0 + 14.0)
}

fn lower_tab(i: usize) -> (f32, f32) {
    let (_, _, tx, tw) = LOWER_TABS[i];
    (tx + tw / 2.0, tab_y() + 15.0)
}

fn docked_body() -> f32 {
    lower_h()
}

#[test]
fn hide_slides_the_body_away_then_show_restores_the_docked_size() {
    let mut sh = shell();
    let docked = docked_body();
    hide_button(&mut sh);
    assert!(panel(&sh).hidden);
    assert!(
        panel(&sh).anim.is_some(),
        "hiding a docked editor slides it"
    );
    settle(&mut sh);
    assert!(panel(&sh).anim.is_none());
    assert_eq!(lower_h(), 0.0, "hidden: the body has no height");
    assert_eq!(
        tab_y(),
        vh() - FOOTER_H - TAB_H,
        "hidden: only the tab strip stays above the footer"
    );

    hide_button(&mut sh);
    settle(&mut sh);
    assert!(!panel(&sh).hidden);
    assert_eq!(docked_body(), docked, "showing returns the docked height");
}

#[test]
fn the_slide_is_partly_done_at_mid_time_and_completes_in_180_ms() {
    let mut sh = shell();
    let docked = docked_body();
    hide_button(&mut sh);
    sh.app.tick(SLIDE_SECS / 2.0);
    let mid = lower_h();
    assert!(
        mid > 0.0 && mid < docked,
        "mid-slide body {mid} lies between 0 and {docked}"
    );
    sh.app.tick(SLIDE_SECS / 2.0 + 0.001);
    assert!(panel(&sh).anim.is_none());
    assert_eq!(lower_h(), 0.0);
}

#[test]
fn a_show_during_a_hide_slide_reverses_from_the_current_height() {
    let mut sh = shell();
    let docked = docked_body();
    hide_button(&mut sh);
    sh.app.tick(SLIDE_SECS / 3.0);
    let turned = lower_h();
    assert!(turned > 0.0);
    hide_button(&mut sh); // show again, mid-slide
    let a = panel(&sh).anim.expect("the reverse slide runs");
    assert!(
        (a.from - turned).abs() < 1e-3,
        "it starts where the body is now"
    );
    assert!(
        (a.to - docked).abs() < 1e-3,
        "and goes to the docked height"
    );
    settle(&mut sh);
    assert_eq!(docked_body(), docked);
    assert!(panel(&sh).is_consistent());
}

#[test]
fn full_docks_the_editor_over_the_arrangement_and_back() {
    let mut sh = shell();
    let docked = tab_y();
    full_button(&mut sh);
    assert!(panel(&sh).full && !panel(&sh).hidden);
    assert!(panel(&sh).anim.is_none(), "Full changes at once");
    assert_eq!(
        tab_y(),
        ARRANGEMENT_TOP,
        "Full: the tab strip moves to the top of the whole arrangement area (right under the header), not just \
         the track list's own top"
    );
    full_button(&mut sh);
    assert!(!panel(&sh).full);
    assert_eq!(tab_y(), docked);
}

#[test]
fn hiding_a_full_panel_exits_full_then_show_comes_back_docked() {
    let mut sh = shell();
    let docked = tab_y();
    full_button(&mut sh);
    hide_button(&mut sh);
    settle(&mut sh);
    assert_eq!(
        panel(&sh),
        PanelState {
            hidden: true,
            full: false,
            floating: false,
            anim: None
        }
    );
    hide_button(&mut sh);
    settle(&mut sh);
    assert_eq!(
        panel(&sh),
        PanelState {
            hidden: false,
            full: false,
            floating: false,
            anim: None
        }
    );
    assert_eq!(tab_y(), docked);
}

#[test]
fn full_on_a_hidden_panel_shows_it_first() {
    let mut sh = shell();
    hide_button(&mut sh);
    settle(&mut sh);
    full_button(&mut sh);
    assert_eq!(
        panel(&sh),
        PanelState {
            hidden: false,
            full: true,
            floating: false,
            anim: None
        }
    );
}

#[test]
fn each_editor_bar_button_opens_switches_and_closes_its_editor() {
    {
        let mut sh = shell();
        for i in 0..EDITOR_TABS.len() {
            let (x, y) = editor_button(i);
            // start closed: the editor this button shows is then not the one on screen
            if !panel(&sh).hidden {
                hide_button(&mut sh);
                settle(&mut sh);
            }
            // closed: the button shows this editor
            click(&mut sh, x, y);
            settle(&mut sh);
            assert_eq!(sh.app.studio.open_page, i, "button {i}");
            assert!(!panel(&sh).hidden);
            sh.render(); // the editor is drawn

            // the same editor again: the panel hides, the editor stays the selected one
            click(&mut sh, x, y);
            settle(&mut sh);
            assert!(panel(&sh).hidden);
            assert_eq!(sh.app.studio.open_page, i);
            sh.render();

            // hidden: the button reopens it
            click(&mut sh, x, y);
            settle(&mut sh);
            assert!(!panel(&sh).hidden);
            assert_eq!(sh.app.studio.open_page, i);
        }
    }
}

#[test]
fn each_lower_tab_shows_its_editor_and_reveals_a_hidden_panel() {
    let mut sh = shell();
    for i in 0..LOWER_TABS.len() {
        hide_button(&mut sh);
        settle(&mut sh);
        assert!(panel(&sh).hidden);
        let (x, y) = lower_tab(i);
        click(&mut sh, x, y);
        settle(&mut sh);
        assert_eq!(sh.app.studio.open_page, i);
        assert!(!panel(&sh).hidden, "tab {i} shows the panel");
        assert!(!panel(&sh).full);
        sh.render();
    }
}

#[test]
fn repeated_full_hide_dock_and_reopen_operations_keep_the_state_consistent() {
    let mut sh = shell();
    let docked = tab_y();
    let sequence = [0u8, 1, 0, 2, 1, 2, 0, 0, 1, 2, 2, 1];
    for op in sequence.iter().cycle().take(60) {
        // a hidden floating editor has no controls: the Editor Bar shows it again
        if panel(&sh).floating && panel(&sh).hidden {
            let (x, y) = editor_button(sh.app.studio.open_page);
            click(&mut sh, x, y);
        }
        match op {
            0 => full_button(&mut sh),
            1 => hide_button(&mut sh),
            _ => detach_button(&mut sh),
        }
        settle(&mut sh);
        assert!(panel(&sh).is_consistent(), "{:?}", panel(&sh));
        sh.render();
    }
    // back to a known state: docked, shown, not floating, not Full (bounded: each step makes progress)
    for _ in 0..6 {
        if !(panel(&sh).full || panel(&sh).hidden || panel(&sh).floating) {
            break;
        }
        if panel(&sh).floating && panel(&sh).hidden {
            let (x, y) = editor_button(sh.app.studio.open_page);
            click(&mut sh, x, y);
        } else if panel(&sh).floating {
            detach_button(&mut sh);
        } else if panel(&sh).full {
            full_button(&mut sh);
        } else {
            hide_button(&mut sh);
        }
        settle(&mut sh);
    }
    assert_eq!(
        panel(&sh),
        PanelState {
            hidden: false,
            full: false,
            floating: false,
            anim: None
        }
    );
    assert_eq!(tab_y(), docked);
}

#[test]
fn full_gives_the_whole_former_arrangement_band_to_the_editor_with_no_dead_zone() {
    // Full takes over the toolbar, clip bar, ruler and track list alike (none of them is a separate top-level
    // component in JUCE: `MainComponent::resized()` hides all of `songEditor` on `dockedFull` and gives `lowerZone`
    // the whole remaining rect, right under the header) — so none of that old band is a dead zone any more; it is
    // all live editor (tab strip above `tab_y()`, body below it).
    let mut sh = shell();
    let (ax, ay) = (side_w() + 200.0, 300.0);
    assert!(
        !sh.app.arrangement_hidden_at(ax, ay),
        "docked: the arrangement takes input"
    );
    full_button(&mut sh);
    for y in [60.0, 100.0, 120.0, ay] {
        assert!(
            !sh.app.arrangement_hidden_at(ax, y),
            "Full: y={y} in the old toolbar/clip-bar/ruler/track-list band is now live editor, not dead space"
        );
    }
    assert!(
        !sh.app.arrangement_hidden_at(side_w() - 10.0, 120.0),
        "the side browser still takes its own input"
    );
    assert!(
        !sh.app.arrangement_hidden_at(ax, tab_y() + 10.0),
        "the editor below the tab strip does"
    );
    assert!(!sh.app.arrangement_hidden_at(ax, 40.0), "the header does");
}

#[test]
fn detach_and_dock_change_the_state_and_keep_the_editor() {
    let mut sh = shell();
    sh.app.studio.open_page = 4;
    detach_button(&mut sh);
    assert!(panel(&sh).floating && !panel(&sh).hidden);
    assert!(
        panel(&sh).anim.is_none(),
        "a floating editor does not slide"
    );
    assert_eq!(sh.app.studio.open_page, 4, "the same editor");
    assert!(!sh.floating_window_open(), "headless: no native window");
    detach_button(&mut sh);
    assert!(!panel(&sh).floating && !panel(&sh).hidden);
    assert_eq!(sh.app.studio.open_page, 4);
}

#[test]
fn the_floating_layout_lays_the_editor_out_for_its_own_window() {
    let _ = shell();
    let _view = FloatingView::enter(1000.0, 500.0);
    assert_eq!(side_w(), 0.0);
    assert_eq!(tab_y(), 0.0, "the tab strip is the window's top");
    assert_eq!(mixer_y(), TAB_H);
    assert_eq!(lower_h(), 500.0 - FOOTER_H - TAB_H);
    assert_eq!(tab_strip_offset_x(), 325.0);
    let (_, _, hide) = zone_control_rects(tab_y(), vw());
    assert!(
        hide.x + hide.w <= 1000.0 && hide.x > 500.0,
        "the controls sit at the window's right edge"
    );
}

#[test]
fn the_floating_window_dock_button_docks_the_editor_through_its_own_layout() {
    let mut sh = shell();
    let f = fonts();
    detach_button(&mut sh);
    assert!(panel(&sh).floating);
    let dock = {
        let _view = FloatingView::enter(1000.0, 500.0);
        zone_control_rects(tab_y(), vw()).1
    };
    let (x, y) = center(dock);
    {
        let _view = FloatingView::enter(1000.0, 500.0);
        sh.app.floating_mouse_down(x, y, &f);
    }
    assert!(
        !panel(&sh).floating,
        "the Dock button in the floating window docks the editor"
    );
    assert!(!panel(&sh).hidden);
}

#[test]
fn the_floating_window_hide_button_hides_it_and_keeps_it_floating() {
    let mut sh = shell();
    let f = fonts();
    detach_button(&mut sh);
    let hide = {
        let _view = FloatingView::enter(1000.0, 500.0);
        zone_control_rects(tab_y(), vw()).2
    };
    let (x, y) = center(hide);
    {
        let _view = FloatingView::enter(1000.0, 500.0);
        sh.app.floating_mouse_down(x, y, &f);
    }
    assert!(panel(&sh).hidden && panel(&sh).floating);
    assert!(!panel(&sh).window_open());
}

#[test]
fn floating_window_titles_follow_jucés_editor_names() {
    let names: Vec<&str> = (0..6).map(editor_window_title_for_test).collect();
    assert_eq!(
        names,
        [
            "Mixer",
            "Device",
            "MIDI Editor",
            "Plugins",
            "Audio Editor",
            "Beat Station"
        ]
    );
}

#[test]
fn each_editor_is_painted_in_the_floating_window() {
    let mut sh = shell();
    let f = fonts();
    detach_button(&mut sh);
    for i in 0..LOWER_TABS.len() {
        sh.app.studio.open_page = i;
        let mut c = Canvas::new(1000, 500, 1.0);
        c.begin_frame(None);
        sh.app.draw_floating(&mut c, &f, 1000.0, 500.0);
        let px = c.pixels();
        let bg = px[0];
        let painted = px.iter().filter(|p| **p != bg).count();
        assert!(
            painted > 1000,
            "editor {i} paints into the floating window ({painted} px)"
        );
    }
}

#[test]
fn full_and_hidden_layouts_draw() {
    let mut sh = shell();
    {
        full_button(&mut sh);
        sh.render();
        hide_button(&mut sh);
        settle(&mut sh);
        sh.render();
        hide_button(&mut sh);
        settle(&mut sh);
        full_button(&mut sh);
        sh.render();
        full_button(&mut sh);
        settle(&mut sh);
        assert_eq!(vh(), 900.0);
    }
}
