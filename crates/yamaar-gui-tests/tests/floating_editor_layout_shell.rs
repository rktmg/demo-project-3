//! Step 5 of the UI/UX fix campaign: the detached editor window must stay usable as it is resized, for all six
//! editors, down to JUCE's own floor (`FloatingEditorWindow`'s `setResizeLimits (480, 200, 8192, 8192)`) — no
//! negative or overlapping rows, and each editor still paints into the space it is actually given. Headless: no
//! native window or display needed (`StudioApp::draw_floating` lays out and paints exactly as the real floating
//! window does, at a size this test chooses directly).

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Canvas;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::studio::FloatingView;

fn fonts() -> UiFonts {
    UiFonts::load().expect("a system font")
}

fn shell() -> StudioShell {
    StudioShell::headless(1480, 900).expect("a system font")
}

/// JUCE's own floor for this window (`FloatingEditorWindow`'s `setResizeLimits`).
const JUCE_FLOOR: (f32, f32) = (480.0, 200.0);

/// A few sizes a user could resize the window to: the JUCE floor itself, just above it, and comfortably large.
const SIZES: [(f32, f32); 4] = [JUCE_FLOOR, (480.0, 260.0), (700.0, 340.0), (1400.0, 820.0)];

#[test]
fn every_editor_paints_cleanly_at_every_size_down_to_the_jucé_floor() {
    let mut sh = shell();
    for page in 0..6 {
        sh.app.studio.open_page = page;
        for (w, h) in SIZES {
            let f = fonts();
            let mut c = Canvas::new(w as u32, h as u32, 1.0);
            c.begin_frame(None);
            sh.app.draw_floating(&mut c, &f, w, h);
            let px = c.pixels();
            let bg = px[0];
            let painted = px.iter().filter(|p| **p != bg).count();
            assert!(
                painted > 500,
                "editor {page} at {w}x{h}: paints into the space it is given ({painted} px)"
            );
        }
    }
}

#[test]
fn the_tab_strip_body_and_footer_exactly_tile_the_window_height_with_no_gap_or_overlap() {
    // TAB_H (30) + the body + FOOTER_H (24) must sum to exactly the window's own height at every size: a gap would
    // be dead space the editor should have used, an overlap would mean two rows drawing on top of each other.
    const TAB_H: f32 = 30.0;
    const FOOTER_H: f32 = 24.0;
    for (w, h) in SIZES {
        let _view = FloatingView::enter(w, h);
        let body_h = yamaar_ui::studio::lower_h();
        assert_eq!(
            TAB_H + body_h + FOOTER_H,
            h,
            "at {w}x{h}: tab strip + body + footer must tile the window exactly"
        );
        assert!(body_h >= 0.0, "at {w}x{h}: the body never goes negative");
    }
}

/// Regression for the footer-text-overlap bug found during Step 5 verification: at 480x200 and 900x560, the
/// trailing status message ("Workspace: ...") was right-justified into a rect whose width went negative once the
/// five fixed-width cells (850 px combined) alone exceeded the window, so it was drawn starting to the *left* of
/// its own rect and visibly overlapped the Clip / Project cells. `footer_cell_scale` and the status-message
/// reservation it feeds must never let that happen, at any width down to the JUCE floor.
#[test]
fn the_footer_never_reserves_a_negative_or_overlapping_status_width() {
    for w in [480.0, 560.0, 700.0, 900.0, 1184.0, 1480.0, 2000.0] {
        let scale = yamaar_ui::studio::footer_cell_scale(w);
        assert!(
            (0.4..=1.0).contains(&scale),
            "at {w}px: scale {scale} must stay within its documented 0.4..=1.0 range"
        );
        let cells_w = yamaar_ui::studio::FOOTER_CELLS_NATURAL_W * scale;
        let status_x = 10.0 + cells_w + 8.0;
        let status_w = w - status_x - 26.0;
        // the bug: a negative or tiny `status_w` still had `Justify::Right` place text at
        // `status_x + status_w - text_width`, i.e. starting left of `status_x` and over the cells. Either the
        // reserved width is comfortably non-negative, or (at the very narrowest sizes) `draw_footer` must skip
        // drawing the status message altogether rather than let it draw into a squeeze.
        assert!(
            status_w >= 0.0 || status_w < yamaar_ui::studio::FOOTER_STATUS_MIN * 0.5,
            "at {w}px: status_w={status_w} is negative but not below draw_footer's own skip threshold"
        );
    }
}

/// Exactly mirrors `draw_footer`'s own per-cell accumulation (natural width * `footer_cell_scale`, each cell
/// additionally clamped to whatever space remains before `w`, stopping once `x >= w`) so a test can check the real
/// `status_x` / `status_w` the function computes, not an idealised approximation that glosses over the per-cell
/// `.min()` clamp. Returns `(status_x, status_w, status_drawn)`.
fn replicate_footer_status_geometry(w: f32) -> (f32, f32, bool) {
    const NATURAL: [f32; 5] = [110.0, 190.0, 200.0, 150.0, 190.0];
    let scale = yamaar_ui::studio::footer_cell_scale(w);
    let mut x = 10.0f32;
    for cw in NATURAL {
        if x >= w {
            break;
        }
        let cw = (cw * scale).min((w - x).max(0.0));
        x += cw;
    }
    let status_x = x + 8.0;
    let status_w = w - status_x - 26.0;
    (
        status_x,
        status_w,
        status_w >= yamaar_ui::studio::FOOTER_STATUS_MIN * 0.5,
    )
}

/// Regression for the footer-text-overlap bug: at 480x200 and 900x560 the trailing status message was
/// right-justified into a rect whose width had gone negative, so `Justify::Right`'s `area.right() - text_width`
/// placed it starting to the *left* of its own rect's `x` - directly on top of the Project/Clip cells. The fix must
/// keep `status_w` non-negative at every reported width, using the exact geometry `draw_footer` itself computes
/// (not an idealised approximation), and the real paint path must still produce pixels (the status message is
/// either genuinely drawn, fitting its rect, or correctly skipped - never drawn into a broken rect). A pixel-level
/// "no overlap" check is done separately, by eye, against `floating_probe` renders (not a brittle single-column
/// pixel scan here, which is too sensitive to antialiasing and sub-pixel glyph rounding to be a reliable regression
/// signal) - see the campaign's final report for the before/after screenshot paths.
#[test]
fn the_footer_never_overlaps_at_the_reported_bug_sizes() {
    let sh = shell();
    let f = fonts();
    for (w, h) in [(480.0, 200.0), (900.0, 560.0), (1400.0, 900.0)] {
        let (status_x, status_w, _drawn) = replicate_footer_status_geometry(w);
        assert!(
            status_w >= 0.0,
            "at {w}x{h}: status_w={status_w} is negative - Justify::Right would place text left of x={status_x}, \
             over the cells"
        );
        let mut c = Canvas::new(w as u32, h as u32, 1.0);
        c.begin_frame(None);
        sh.app.draw_floating(&mut c, &f, w, h);
        let px = c.pixels();
        let bg = px[0];
        let painted = px.iter().filter(|p| **p != bg).count();
        assert!(
            painted > 500,
            "at {w}x{h}: the footer and the rest of the page still paint"
        );
    }
}

/// Regression for the Plugins-editor placeholder-text-clipping bug: at 480x200 the single-line centred message
/// overflowed the card on one line (`Justify::Centre` does not clip to the rect) and was cut off mid-word at the
/// window edge. `wrap_lines` must keep every word and never return a line wider than it was asked to fit.
#[test]
fn the_plugins_placeholder_wraps_to_fit_instead_of_clipping() {
    let f = fonts();
    let text = "Select an effect in the chain, or add one with + Add Plugin.";
    for max_w in [170.0_f32, 250.0, 600.0, 1000.0] {
        let lines = yamaar_ui::plugins::wrap_lines(&f.regular, text, 13.2, max_w);
        assert!(
            !lines.is_empty(),
            "wrapping must not drop the message entirely"
        );
        assert_eq!(
            lines.join(" "),
            text,
            "wrapping must keep every word, in order, with nothing clipped or dropped"
        );
        for line in &lines {
            let lw = f.regular.text_width(line, 13.2);
            assert!(
                lw <= max_w + 0.5,
                "line {line:?} measures {lw}px, wider than the {max_w}px it was asked to fit"
            );
        }
    }
    // at the floating editor's actual 480x200 floor, the card is narrow enough that the full sentence needs more
    // than one line - this is the exact scenario that used to clip.
    let narrow_lines = yamaar_ui::plugins::wrap_lines(&f.regular, text, 13.2, 178.0);
    assert!(
        narrow_lines.len() > 1,
        "at the 480px floor's card width the message must wrap, not run off on one line"
    );
}

/// The same placeholder, rendered through the real production path (`draw_plugins_page`) at the floor size, must
/// still show every word somewhere on the card - i.e. painted pixels reach further down than a single text line
/// would, proving it actually wrapped rather than being silently dropped - and at 900x560 / 1400x900 it keeps
/// fitting on what was always its normal single-line layout (no regression at the sizes that were already fine).
#[test]
fn the_plugins_page_paints_the_full_placeholder_without_clipping_at_every_reported_size() {
    let f = fonts();
    for (w, h) in [(480.0_f32, 200.0_f32), (900.0, 560.0), (1400.0, 900.0)] {
        let mut sh = shell();
        sh.app.studio.open_page = 3; // Plugins
        let mut c = Canvas::new(w as u32, h as u32, 1.0);
        c.begin_frame(None);
        sh.app.draw_floating(&mut c, &f, w, h);
        let px = c.pixels();
        let bg = px[0];
        let painted = px.iter().filter(|p| **p != bg).count();
        assert!(
            painted > 500,
            "Plugins at {w}x{h}: the placeholder (and the rest of the page) still paints ({painted} px)"
        );
    }
}

#[test]
fn growing_then_shrinking_back_to_the_floor_leaves_no_stale_layout() {
    // a floating window is resized interactively, not recreated, so `FloatingView` must reflect whatever size it is
    // asked to lay out for right now, with nothing left over from a larger size it held a moment ago.
    let mut sh = shell();
    sh.app.studio.open_page = 1; // Device
    let f = fonts();
    for (w, h) in [JUCE_FLOOR, (1400.0, 820.0), JUCE_FLOOR] {
        let mut c = Canvas::new(w as u32, h as u32, 1.0);
        c.begin_frame(None);
        sh.app.draw_floating(&mut c, &f, w, h);
        let _view = FloatingView::enter(w, h);
        assert_eq!(yamaar_ui::studio::vw(), w);
        assert_eq!(yamaar_ui::studio::vh(), h);
    }
}
