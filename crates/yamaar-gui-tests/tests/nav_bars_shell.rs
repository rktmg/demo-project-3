//! Navigation bars: the - / + buttons of both bars change the zoom (track height for the vertical bar, pixels per beat for
//! the horizontal one), stop at the original's limits, and the vertical thumb scrolls the tracks. AUTOMATED headless test.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::studio::{
    arrangement_rows, nav_geometry, PPB_MAX, PPB_MIN, TRACK_ZOOM_MAX, TRACK_ZOOM_MIN,
};

fn centre(r: yamaar_gfx::Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

#[test]
fn the_vertical_zoom_buttons_change_the_track_height_and_stop_at_the_limits() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let stored = sh.app.studio.tracks[0].height;
    let shown = |sh: &StudioShell| arrangement_rows(&sh.app.studio)[0].base_h;
    let before = shown(&sh);
    let g = nav_geometry();
    let (x, y) = centre(g.v_zoom_in);
    assert!(sh.app.mouse_down(x, y));
    sh.app.mouse_up();
    assert!(
        (sh.app.studio.track_zoom - 1.25).abs() < 1e-6,
        "zoom {}",
        sh.app.studio.track_zoom
    );
    assert!(
        (shown(&sh) - before * 1.25).abs() < 0.01,
        "shown {} from {before}",
        shown(&sh)
    );
    // the stored track height is a project value: zoom does not change it
    assert_eq!(sh.app.studio.tracks[0].height, stored);
    let (x, y) = centre(nav_geometry().v_zoom_out);
    assert!(sh.app.mouse_down(x, y));
    sh.app.mouse_up();
    assert!((shown(&sh) - before).abs() < 0.01);
    // many presses in: stops at the maximum, and the + button is then off
    for _ in 0..20 {
        let (x, y) = centre(nav_geometry().v_zoom_in);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    assert_eq!(sh.app.studio.track_zoom, TRACK_ZOOM_MAX);
    assert!(!sh.app.studio.v_zoom_enabled(true));
    // and out to the minimum
    for _ in 0..40 {
        let (x, y) = centre(nav_geometry().v_zoom_out);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    assert_eq!(sh.app.studio.track_zoom, TRACK_ZOOM_MIN);
    assert!(!sh.app.studio.v_zoom_enabled(false));
}

#[test]
fn the_horizontal_zoom_buttons_stop_at_the_original_limits() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    for _ in 0..30 {
        let (x, y) = centre(nav_geometry().h_zoom_out);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    assert!((sh.app.studio.view.ppb - PPB_MIN).abs() < 1e-9);
    assert!(!sh.app.studio.h_zoom_enabled(false));
    for _ in 0..30 {
        let (x, y) = centre(nav_geometry().h_zoom_in);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    assert!((sh.app.studio.view.ppb - PPB_MAX).abs() < 1e-9);
    assert!(!sh.app.studio.h_zoom_enabled(true));
}

#[test]
fn the_vertical_thumb_scrolls_the_tracks_after_a_zoom_in() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    for _ in 0..3 {
        let (x, y) = centre(nav_geometry().v_zoom_in);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    let max = sh.app.studio.max_scroll_y();
    assert!(max > 0.0, "taller tracks scroll");
    // press on the thumb where it is drawn now (the view keeps its centre when zooming, so it is not at the top)
    let g = nav_geometry();
    let track = g.vbar.h - 2.0;
    let thumb_top =
        g.vbar.y + 1.0 + (sh.app.studio.nav.scroll_y / max) * (track - sh.app.studio.v_thumb_len());
    let (x, y) = (g.vbar.x + 8.0, thumb_top + 20.0);
    assert!(sh.app.mouse_down(x, y));
    assert!(sh.app.mouse_drag(x, y + 10_000.0));
    sh.app.mouse_up();
    assert!(
        (sh.app.studio.nav.scroll_y - max).abs() < 1e-3,
        "scroll {} max {max}",
        sh.app.studio.nav.scroll_y
    );
    // the thumb moved: the track list is scrolled to the bottom
    let rows = arrangement_rows(&sh.app.studio);
    assert!(
        rows[0].y < 0.0,
        "first track is above the view: {}",
        rows[0].y
    );
}

#[test]
fn the_left_and_right_ends_of_the_timeline_bar_zoom_and_the_middle_moves() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let g = nav_geometry();
    let (y, ppb0) = (g.hbar.y + 8.0, sh.app.studio.view.ppb);
    // the left end (the thumb starts 1 px into the bar): drag right, the span shrinks, the timeline zooms in
    let x = g.hbar.x + 3.0;
    assert!(sh.app.mouse_down(x, y));
    assert!(sh.app.mouse_drag(x + 4.0, y));
    sh.app.mouse_up();
    let ppb1 = sh.app.studio.view.ppb;
    assert!(ppb1 > ppb0, "left end: {ppb0} -> {ppb1}");
    // the right end: drag left, the span shrinks again
    let g = nav_geometry();
    let x = g.hbar.x + 1.0 + sh.app.studio.h_thumb_len() - 2.0;
    assert!(sh.app.mouse_down(x, y));
    assert!(sh.app.mouse_drag(x - 4.0, y));
    sh.app.mouse_up();
    assert!(
        sh.app.studio.view.ppb > ppb1,
        "right end: {ppb1} -> {}",
        sh.app.studio.view.ppb
    );
    // the middle of the thumb is a plain move, not a zoom
    let before = sh.app.studio.view.ppb;
    let g = nav_geometry();
    let x = g.hbar.x + 1.0 + sh.app.studio.h_thumb_len() * 0.5;
    assert!(sh.app.mouse_down(x, y));
    assert!(sh.app.mouse_drag(x + 30.0, y));
    sh.app.mouse_up();
    assert_eq!(sh.app.studio.view.ppb, before);
    assert!(sh.app.studio.view.scroll_x > 0.0);
}

#[test]
fn the_top_end_of_the_vertical_bar_changes_the_track_height_and_keeps_the_stored_heights() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let stored = sh.app.studio.tracks[0].height;
    let g = nav_geometry();
    let (x, y) = (g.vbar.x + 8.0, g.vbar.y + 4.0);
    assert!(sh.app.mouse_down(x, y));
    assert!(sh.app.mouse_drag(x, y + 40.0));
    sh.app.mouse_up();
    assert!(
        sh.app.studio.track_zoom > 1.0,
        "zoom {}",
        sh.app.studio.track_zoom
    );
    assert_eq!(sh.app.studio.tracks[0].height, stored);
    let max = sh.app.studio.max_scroll_y();
    assert!((0.0..=max).contains(&sh.app.studio.nav.scroll_y));
}

#[test]
fn ctrl_wheel_zooms_the_timeline_by_the_original_step_and_a_plain_wheel_does_not() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let ppb0 = sh.app.studio.view.ppb;
    sh.app.ctrl = true;
    assert!(sh.app.wheel(800.0, 300.0, 0.0, -1.0), "wheel up zooms in");
    assert!(
        (sh.app.studio.view.ppb / ppb0 - 1.12).abs() < 1e-9,
        "ppb {}",
        sh.app.studio.view.ppb
    );
    assert!(sh.app.wheel(800.0, 300.0, 0.0, 1.0), "wheel down zooms out");
    assert!((sh.app.studio.view.ppb - ppb0).abs() < 1e-9);
    sh.app.ctrl = false;
    let scroll0 = sh.app.studio.nav.scroll_y;
    let zoom0 = sh.app.studio.view.ppb;
    sh.app.wheel(800.0, 300.0, 0.0, 1.0);
    assert_eq!(sh.app.studio.view.ppb, zoom0, "no zoom without Ctrl");
    assert_ne!(
        sh.app.studio.nav.scroll_y, scroll0,
        "the plain wheel scrolls the tracks"
    );
}

#[test]
fn the_horizontal_thumb_follows_the_timeline_and_never_drops_below_the_capture_size() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    // at 24 px per beat the 1000-bar timeline is far wider than the view: the thumb is at its minimum (the capture's 30 px)
    assert_eq!(sh.app.studio.h_thumb_len(), 30.0);
    // zoomed out to the minimum (6 px per beat) the view is a larger share of the timeline: the thumb grows past 30 px
    for _ in 0..30 {
        let (x, y) = centre(nav_geometry().h_zoom_out);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    let zoomed_out = sh.app.studio.h_thumb_len();
    assert!(
        zoomed_out > 30.0 && zoomed_out <= nav_geometry().hbar.w - 2.0,
        "thumb {zoomed_out}"
    );
}

/// The original's values for the Studio demo: `scrollViewH` 335 (arrangement 391 - Master 56), `scrollContentHeight` 560
/// (seven 72 px tracks, and Lead Synth's 56 px automation lane, `MockProject::layoutRows`) + 60 (`SongEditor::contentHeight`),
/// and the vertical bar 348 px long less the 2 px inset (346). The reference capture draws the thumb on rows 145..=330.
#[test]
fn the_demo_scroll_range_and_vertical_thumb_match_the_original_and_the_capture() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let g = nav_geometry();
    assert_eq!(sh.app.studio.visible_list_h(), 335.0);
    assert_eq!(sh.app.studio.content_height(), 620.0);
    assert_eq!(sh.app.studio.max_scroll_y(), 285.0);
    assert_eq!(g.vbar.h - 2.0, 346.0);
    let thumb = sh.app.studio.v_thumb_len();
    assert!(
        (thumb - 346.0 * 335.0 / 620.0).abs() < 0.01,
        "proportional thumb {thumb}"
    );
    assert!((thumb - 186.0).abs() < 1.0, "captured 186 px, got {thumb}");
    assert_eq!(g.vbar.y + 1.0, 145.0, "captured thumb top row");
}

#[test]
fn the_vertical_thumb_is_never_shorter_than_the_shared_minimum() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.tracks[0].height = 5000.0;
    assert_eq!(sh.app.studio.v_thumb_len(), 30.0);
}

#[test]
fn the_vertical_thumb_grows_when_the_tracks_are_zoomed_out() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    let before = sh.app.studio.v_thumb_len();
    let (x, y) = centre(nav_geometry().v_zoom_out);
    assert!(sh.app.mouse_down(x, y));
    sh.app.mouse_up();
    // zoom 0.8: seven 57.6 px tracks + 44.8 px lane + 60 px room = 508
    let after = sh.app.studio.v_thumb_len();
    assert!(after > before, "{before} -> {after}");
    assert!(
        (after - 346.0 * 335.0 / 508.0).abs() < 0.05,
        "thumb {after}"
    );
}
