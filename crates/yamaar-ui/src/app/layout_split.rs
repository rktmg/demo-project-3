//! The two splitters of the Studio layout, the same as JUCE's `browserSplitter` (the side panel's width) and
//! `lowerSplitter` (the docked editor panel's height). A press on a splitter starts a drag, the drag sets the size, and
//! the release marks the Dashboard preferences changed so the shell saves the sizes.

use super::*;

/// Thickness of the side panel's splitter: its right gutter, the 5 px strip left of the arrangement.
const SIDE_GRAB: f32 = 5.0;
/// The lower splitter is the drawn 5 px strip above the editor panel's tab strip: [tab_y - 5, tab_y).
const LOWER_GRAB: f32 = 5.0;
/// The top of the sidebar's content (below the header) and its bottom (above the footer), as `browser_ui::side_area`.
const SIDE_TOP: f32 = 52.0;
const FOOTER: f32 = 24.0;

/// True when `(x, y)` is on the side panel's splitter: its right gutter, while the panel is open in the docked layout.
fn side_splitter_hit(x: f32, y: f32) -> bool {
    use crate::studio;
    !studio::in_floating_view()
        && !studio::side_collapsed()
        && x >= studio::side_w() - SIDE_GRAB
        && x < studio::side_w()
        && y >= SIDE_TOP
        && y < studio::vh() - FOOTER // the sidebar is full height; the Sends overlay is checked before this splitter
}

/// True when `(x, y)` is on the docked editor panel's splitter: the edge where the panel's tab strip begins. Hidden,
/// Full and floating panels have no such edge.
fn lower_splitter_hit(x: f32, y: f32) -> bool {
    use crate::studio;
    let p = studio::panel_state();
    let docked =
        !studio::in_floating_view() && !p.floating && !p.hidden && !p.full && p.anim.is_none();
    let top = studio::tab_y();
    docked && x >= studio::side_w() && y >= top - LOWER_GRAB && y < top
}

/// The resize cursor to show while hovering one of the two splitters above (JUCE's `Splitter` sets
/// `LeftRightResizeCursor` / `UpDownResizeCursor` once in its constructor; here it is position-dependent instead,
/// since both splitters share one surface with everything else). `None` off either splitter.
pub(super) fn splitter_hover_cursor(x: f32, y: f32) -> Option<crate::input::Cursor> {
    if side_splitter_hit(x, y) {
        Some(crate::input::Cursor::ResizeH)
    } else if lower_splitter_hit(x, y) {
        Some(crate::input::Cursor::ResizeV)
    } else {
        None
    }
}

impl StudioApp {
    /// A press on a splitter: starts its drag and returns true. Open popups keep their clicks.
    pub(super) fn splitter_down(&mut self, x: f32, y: f32) -> bool {
        // the Dashboard covers the panels: their splitters are not there
        if self.popup.is_some() || self.screen != Screen::Studio {
            return false;
        }
        if side_splitter_hit(x, y) {
            self.drag = Some(Drag::SideSplit {
                x0: x,
                w0: crate::studio::side_width(),
            });
            return true;
        }
        if lower_splitter_hit(x, y) {
            self.drag = Some(Drag::LowerSplit {
                y0: y,
                h0: crate::studio::lower_total_h(),
            });
            return true;
        }
        false
    }

    /// Moves a splitter's size with the pointer: the side panel follows the x, the editor panel grows as the pointer
    /// goes up (as JUCE's `lowerSplitter`). Both clamp to the limits in `studio::layout`. The editor panel's size is its
    /// total height, tab strip included, as JUCE's `lowerHeight`.
    pub(super) fn splitter_drag(&mut self, d: Drag, x: f32, y: f32) {
        match d {
            Drag::SideSplit { x0, w0 } => crate::studio::set_side_width(w0 + (x - x0)),
            Drag::LowerSplit { y0, h0 } => crate::studio::set_lower_override(Some(h0 + (y0 - y))),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::studio;

    // The tests run on their own threads, so the layout's thread-local sizes start from the design each time.

    #[test]
    fn side_width_is_clamped_like_juce_browser_splitter() {
        studio::set_side_width(100.0);
        assert_eq!(
            studio::side_width(),
            244.0,
            "smallest sidebar width (JUCE minWidth)"
        );
        studio::set_side_width(900.0);
        assert_eq!(
            studio::side_width(),
            640.0,
            "largest sidebar width (JUCE maxWidth)"
        );
        studio::set_side_width(300.0);
        assert_eq!(
            studio::side_w(),
            300.0,
            "the layout's side width follows the splitter"
        );
        studio::set_side_collapsed(true);
        assert_eq!(
            studio::side_w(),
            studio::SIDE_COLLAPSED_W,
            "collapsed keeps the rail width"
        );
        assert_eq!(
            studio::side_width(),
            300.0,
            "the saved width is kept while collapsed"
        );
    }

    #[test]
    fn editor_height_is_a_total_clamped_like_juce_lower_splitter() {
        // JUCE clamps the panel's total height, tab strip included: 140 .. window height - 240 (at 900 px: 660).
        studio::set_lower_override(Some(50.0));
        assert_eq!(
            studio::lower_override(),
            Some(140.0),
            "smallest total (JUCE 140)"
        );
        assert_eq!(
            studio::docked_normal_h(),
            110.0,
            "its body is the total less the 30 px tab strip"
        );
        studio::set_lower_override(Some(5000.0));
        assert_eq!(studio::lower_override(), Some(studio::lower_total_max()));
        assert_eq!(
            studio::lower_total_max(),
            660.0,
            "window height (900) minus 240"
        );
        studio::set_lower_override(Some(400.0));
        assert_eq!(studio::docked_normal_h(), 370.0);
        assert_eq!(studio::lower_h(), 370.0);
        studio::set_lower_override(None);
        assert_eq!(
            studio::docked_normal_h(),
            290.0,
            "the default total 320 is a body of 290"
        );
    }

    #[test]
    fn a_non_finite_editor_height_is_ignored() {
        studio::set_lower_override(Some(400.0));
        studio::set_lower_override(Some(f32::NAN));
        assert_eq!(studio::lower_override(), Some(400.0));
        studio::set_lower_override(Some(f32::INFINITY));
        assert_eq!(studio::lower_override(), Some(400.0));
        studio::set_lower_override(None);
    }

    #[test]
    fn side_splitter_is_only_the_gutter_of_an_open_docked_sidebar() {
        studio::set_side_width(325.0);
        let sx = studio::side_w();
        assert!(super::side_splitter_hit(sx - 2.0, 300.0));
        assert!(
            !super::side_splitter_hit(sx, 300.0),
            "the arrangement's first pixel is not the splitter"
        );
        assert!(
            !super::side_splitter_hit(sx - 2.0, 10.0),
            "the header is not the sidebar"
        );
        studio::set_side_collapsed(true);
        assert!(
            !super::side_splitter_hit(studio::side_w() - 2.0, 300.0),
            "a collapsed sidebar has no splitter"
        );
        studio::set_side_collapsed(false);
    }

    #[test]
    fn lower_splitter_sits_on_the_docked_panel_top_edge() {
        let top = studio::tab_y();
        assert!(super::lower_splitter_hit(
            studio::side_w() + 10.0,
            top - 1.0
        ));
        assert!(
            !super::lower_splitter_hit(studio::side_w() + 10.0, top + 10.0),
            "inside the tab strip"
        );
        let mut p = studio::panel_state();
        p.hidden = true;
        studio::set_panel_state(p);
        assert!(
            !super::lower_splitter_hit(studio::side_w() + 10.0, top - 1.0),
            "a hidden panel has no splitter"
        );
    }
}
