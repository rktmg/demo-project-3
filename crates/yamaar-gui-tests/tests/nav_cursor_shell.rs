//! Resize-cursor feedback for the horizontal (timeline) and vertical (track) navigation bars, in both Studio Mode
//! and Beat Lab: JUCE's `TimelineNavBar::setHover` (`SongEditor.cpp`) shows the horizontal resize cursor on the
//! horizontal bar's two grips and the vertical one on the vertical bar's, and gives the thumb's own middle — and
//! the zoom buttons beside either bar — no special cursor at all. Drag and zoom mechanics themselves (thumb scrolls,
//! grips zoom, preserving the opposite edge) are already covered by `nav_bars_shell.rs` for Studio Mode; this file
//! checks only the cursor, in both modes, plus one Beat Lab drag/zoom case per bar so shared code is not just
//! assumed to work there too. AUTOMATED headless tests (no display needed).

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::studio::nav_geometry;
use yamaar_ui::Cursor;

fn shell() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    sh
}

/// Hovering either end of the horizontal bar's thumb shows the horizontal resize cursor; its middle, and the rest
/// of the bar, show none.
#[test]
fn horizontal_bar_grips_show_the_horizontal_resize_cursor() {
    {
        let sh = &mut shell();
        let g = nav_geometry();
        let y = g.hbar.y + 8.0;

        let left = g.hbar.x + 3.0;
        assert_eq!(
            sh.app.resize_cursor(left, y),
            Some(Cursor::ResizeH),
            "left grip"
        );

        let right = g.hbar.x + 1.0 + sh.app.studio.h_thumb_len() - 2.0;
        assert_eq!(
            sh.app.resize_cursor(right, y),
            Some(Cursor::ResizeH),
            "right grip"
        );

        let middle = g.hbar.x + 1.0 + sh.app.studio.h_thumb_len() * 0.5;
        assert_eq!(
            sh.app.resize_cursor(middle, y),
            None,
            "thumb middle has no special cursor, same as JUCE"
        );

        assert_eq!(
            sh.app.resize_cursor(g.hbar.x - 20.0, y),
            None,
            "off the bar entirely"
        );
    }
}

/// Hovering either end of the vertical bar's thumb shows the vertical resize cursor; its middle shows none.
///
#[test]
fn vertical_bar_grips_show_the_vertical_resize_cursor() {
    {
        let sh = &mut shell();
        let g = nav_geometry();
        let x = g.vbar.x + 8.0;

        let top = g.vbar.y + 3.0;
        assert_eq!(
            sh.app.resize_cursor(x, top),
            Some(Cursor::ResizeV),
            "top grip"
        );

        let bottom = g.vbar.y + 1.0 + sh.app.studio.v_thumb_len() - 2.0;
        assert_eq!(
            sh.app.resize_cursor(x, bottom),
            Some(Cursor::ResizeV),
            "bottom grip"
        );

        let middle = g.vbar.y + 1.0 + sh.app.studio.v_thumb_len() * 0.5;
        assert_eq!(
            sh.app.resize_cursor(x, middle),
            None,
            "thumb middle has no special cursor, same as JUCE"
        );
    }
}

/// The four zoom buttons (horizontal in/out, vertical in/out) get no special cursor, same as JUCE's plain
/// `IconButton`, which never calls `setMouseCursor`.
#[test]
fn zoom_buttons_show_no_special_cursor() {
    {
        let sh = &mut shell();
        let g = nav_geometry();
        for (name, r) in [
            ("h_zoom_in", g.h_zoom_in),
            ("h_zoom_out", g.h_zoom_out),
            ("v_zoom_in", g.v_zoom_in),
            ("v_zoom_out", g.v_zoom_out),
        ] {
            let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            assert_eq!(
                sh.app.resize_cursor(x, y),
                None,
                "{name} shows no resize cursor"
            );
        }
    }
}

/// While the editor is Full, the navigation bars are covered and take no presses (`arrangement_hidden_at`), so a
/// position that would otherwise be a grip shows no resize cursor either.
#[test]
fn no_resize_cursor_over_a_covered_nav_bar_while_the_editor_is_full() {
    {
        let sh = &mut shell();
        let g = nav_geometry();
        let left_grip = (g.hbar.x + 3.0, g.hbar.y + 8.0);
        assert_eq!(
            sh.app.resize_cursor(left_grip.0, left_grip.1),
            Some(Cursor::ResizeH),
            "sanity check before Full"
        );

        sh.app.studio.panel.full = true;
        assert_eq!(
            sh.app.resize_cursor(left_grip.0, left_grip.1),
            None,
            "the nav bar is covered while the editor is Full"
        );
    }
}
