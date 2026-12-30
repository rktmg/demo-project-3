//! The custom title bar (a window with no operating-system frame): the menu row carries the window controls at the right,
//! its Close button quits like the Window menu, the menu titles still open their menus, and a window with the native
//! frame keeps its old behaviour. AUTOMATED headless test (the window itself is exercised in `x11_window`).
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::{
    menu_title_rects, title_bar_button_at, WindowButton, TITLE_BAR_H, WINDOW_BUTTON_W,
};

const W: f32 = 1480.0;

/// A headless Studio with its menu row and the window controls drawn (`custom` = no operating-system frame).
fn shell(custom: bool) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.set_menu_bar(true);
    // a window that can minimise and maximise, as the host reports it (full screen is not active)
    sh.app.window_caps = yamaar_ui::app::WindowCaps {
        minimize: true,
        maximize: true,
        maximised: false,
        minimize_available: true,
        custom_titlebar: custom,
    };
    sh
}

#[test]
fn the_three_controls_sit_at_the_right_of_the_title_row() {
    let start = W - 3.0 * WINDOW_BUTTON_W;
    assert_eq!(
        title_bar_button_at(W, start + 1.0),
        Some(WindowButton::Minimise)
    );
    assert_eq!(
        title_bar_button_at(W, start + WINDOW_BUTTON_W + 1.0),
        Some(WindowButton::Maximise)
    );
    assert_eq!(title_bar_button_at(W, W - 1.0), Some(WindowButton::Close));
    assert_eq!(
        title_bar_button_at(W, start - 1.0),
        None,
        "left of the controls is the title row"
    );
    assert_eq!(title_bar_button_at(W, W), None);
    assert_eq!(
        TITLE_BAR_H, 28.0,
        "the title row keeps the menu bar's height"
    );
}

#[test]
fn the_close_control_of_a_frameless_window_quits_as_the_window_menu_does() {
    let mut sh = shell(true);
    assert!(!sh.quit_requested());
    let close_x = W - WINDOW_BUTTON_W * 0.5;
    sh.pointer_down(close_x, TITLE_BAR_H * 0.5);
    assert!(
        !sh.quit_requested(),
        "a press alone only lights the control"
    );
    sh.pointer_up(close_x, TITLE_BAR_H * 0.5);
    assert!(sh.quit_requested(), "Close quits on release");
}

#[test]
fn the_same_press_on_a_window_with_the_native_frame_does_not_quit() {
    let mut sh = shell(false);
    let close_x = W - WINDOW_BUTTON_W * 0.5;
    sh.pointer_down(close_x, TITLE_BAR_H * 0.5);
    sh.pointer_up(close_x, TITLE_BAR_H * 0.5);
    assert!(
        !sh.quit_requested(),
        "the native frame keeps its own controls; the app draws none"
    );
}

#[test]
fn the_menu_titles_still_open_their_menus_in_a_frameless_window() {
    let fonts = UiFonts::load().expect("the UI fonts");
    let mut sh = shell(true);
    let file = menu_title_rects(&fonts)[0];
    sh.pointer_down(file.x + file.w * 0.5, TITLE_BAR_H * 0.5);
    assert_eq!(sh.app.open_menu_index(), Some(0), "File opens");
}

#[test]
fn the_right_border_above_the_vertical_bar_resizes_and_beside_it_is_left_to_the_bar() {
    use yamaar_ui::studio::nav_geometry;
    use yamaar_window::ResizeEdge;
    let mut sh = shell(true);
    sh.render(); // sets the viewport the navigation geometry is read from
    let g = nav_geometry();
    // the title row, above the vertical bar: a plain right border
    assert_eq!(sh.frame_edge_at(W - 2.0, 5.0), Some(ResizeEdge::Right));
    // beside the vertical bar (its track, below the title row): the bar keeps the click
    assert_eq!(
        sh.frame_edge_at(W - 2.0, TITLE_BAR_H + g.vbar.y + 50.0),
        None
    );
    // the footer at the bottom has no navigation bar: the bottom border resizes
    let bottom = sh.layout().logical.1 + TITLE_BAR_H;
    assert_eq!(
        sh.frame_edge_at(700.0, bottom - 2.0),
        Some(ResizeEdge::Bottom)
    );
}

#[test]
fn a_native_frame_has_no_frame_edges() {
    let mut sh = shell(false);
    sh.render();
    assert_eq!(sh.frame_edge_at(W - 2.0, 5.0), None);
}

#[test]
fn a_control_is_lit_under_the_pointer_and_acts_only_when_released_over_itself() {
    let mut sh = shell(true);
    let y = TITLE_BAR_H * 0.5;
    let close_x = W - WINDOW_BUTTON_W * 0.5;
    let min_x = W - 2.5 * WINDOW_BUTTON_W - WINDOW_BUTTON_W * 0.5;
    sh.pointer_move(close_x, y);
    assert_eq!(
        sh.app.window_button_state(),
        (Some(WindowButton::Close), None)
    );
    sh.pointer_move(100.0, y);
    assert_eq!(
        sh.app.window_button_state(),
        (None, None),
        "lit only under the pointer"
    );
    sh.pointer_down(close_x, y);
    assert_eq!(
        sh.app.window_button_state(),
        (Some(WindowButton::Close), Some(WindowButton::Close))
    );
    // dragged off and released elsewhere: nothing happens
    sh.pointer_move(min_x, y);
    sh.pointer_up(min_x, y);
    assert!(
        !sh.quit_requested(),
        "released over another control: no action"
    );
    assert_eq!(
        sh.app.window_button_state(),
        (Some(WindowButton::Minimise), None)
    );
}

#[test]
fn the_control_rectangles_tile_the_right_end_of_the_row_without_gaps() {
    use yamaar_ui::lookandfeel::{title_bar_button_rect, WINDOW_BUTTONS};
    let mut prev_right = W - 3.0 * WINDOW_BUTTON_W;
    for kind in WINDOW_BUTTONS {
        let r = title_bar_button_rect(W, kind);
        assert_eq!(r.x, prev_right, "{kind:?} starts where the previous ends");
        assert_eq!((r.w, r.h), (WINDOW_BUTTON_W, TITLE_BAR_H - 1.0));
        assert_eq!(title_bar_button_at(W, r.x + 0.5), Some(kind));
        prev_right = r.right();
    }
    assert_eq!(prev_right, W);
}

#[test]
fn every_corner_and_edge_of_a_frameless_window_is_a_resize_zone() {
    use yamaar_window::ResizeEdge as E;
    let mut sh = shell(true);
    sh.render();
    let (w, h) = (1479.0, 899.0);
    assert_eq!(sh.frame_edge_at(1.0, 1.0), Some(E::TopLeft));
    assert_eq!(sh.frame_edge_at(w, 1.0), Some(E::TopRight));
    assert_eq!(sh.frame_edge_at(1.0, h), Some(E::BottomLeft));
    assert_eq!(sh.frame_edge_at(w, h), Some(E::BottomRight));
    assert_eq!(sh.frame_edge_at(1.0, 450.0), Some(E::Left));
    assert_eq!(sh.frame_edge_at(740.0, h), Some(E::Bottom));
    assert_eq!(sh.frame_edge_at(740.0, 1.0), Some(E::Top));
    assert_eq!(
        sh.frame_edge_at(740.0, 450.0),
        None,
        "the middle is the application's"
    );
}

#[test]
fn in_full_screen_minimise_is_disabled_and_does_nothing() {
    use yamaar_ui::app::WindowCaps;
    let mut sh = shell(true);
    sh.app.window_caps = WindowCaps {
        minimize: true,
        maximize: true,
        maximised: false,
        minimize_available: false,
        custom_titlebar: true,
    };
    sh.render();
    let y = TITLE_BAR_H * 0.5;
    let min_x = W - 2.5 * WINDOW_BUTTON_W - WINDOW_BUTTON_W * 0.5 + WINDOW_BUTTON_W * 0.5;
    assert!(!sh.app.window_button_enabled(WindowButton::Minimise));
    sh.pointer_move(min_x, y);
    assert_eq!(
        sh.app.window_button_state(),
        (None, None),
        "not lit in full screen"
    );
    sh.pointer_down(min_x, y);
    assert_eq!(
        sh.app.window_button_state(),
        (None, None),
        "a press does not light it"
    );
    sh.pointer_up(min_x, y);
    assert!(
        sh.app.take_menu_requests().is_empty(),
        "no Minimize request"
    );
    assert!(!sh.quit_requested());
}

#[test]
fn outside_full_screen_minimise_is_enabled_and_lights_on_press() {
    use yamaar_ui::app::WindowCaps;
    let mut sh = shell(true);
    sh.app.window_caps = WindowCaps {
        minimize: true,
        maximize: true,
        maximised: false,
        minimize_available: true,
        custom_titlebar: true,
    };
    sh.render();
    let y = TITLE_BAR_H * 0.5;
    let min_x = W - 2.5 * WINDOW_BUTTON_W;
    assert!(sh.app.window_button_enabled(WindowButton::Minimise));
    sh.pointer_down(min_x, y);
    assert_eq!(
        sh.app.window_button_state(),
        (Some(WindowButton::Minimise), Some(WindowButton::Minimise))
    );
    sh.pointer_up(min_x, y);
    // released over the same control: it acted, and the pointer is still over it, so it stays lit
    assert_eq!(
        sh.app.window_button_state(),
        (Some(WindowButton::Minimise), None)
    );
}
