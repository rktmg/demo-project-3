//! Navigation bar zoom rules: a port of the original's `Components/TimelineZoom.h` (horizontal) and
//! `Components/ArrangeLogic.h` (track height). Pure functions, unit-tested here.
//!
//! Positions of the bars are handled in "content" units: beats for the timeline, zoom-1 pixels for the tracks. Zooming
//! never moves a clip, only how many pixels a beat takes and where the view starts.

use crate::studio::{PPB_MAX, PPB_MIN, TRACK_ZOOM_MAX, TRACK_ZOOM_MIN};

/// The horizontal view: pixels per beat and the scroll offset in pixels at that zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HView {
    pub ppb: f64,
    pub scroll: f64,
}

/// The vertical view: the track height zoom and the scroll offset in pixels at that zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VView {
    pub zoom: f64,
    pub scroll: f64,
}

/// What a press on the thumb reports: `-1` = its left / top end, `1` = its right / bottom end, `0` = the middle.
/// `thumb_start` and `thumb_len` are along the bar, `along` is the press position along the bar.
pub fn handle_at(thumb_start: f32, thumb_len: f32, along: f32) -> i32 {
    let t0 = thumb_start;
    let t1 = thumb_start + thumb_len;
    let grip = (thumb_len / 4.0).floor().clamp(3.0, 7.0);
    if along >= t0 - 2.0 && along < t0 + grip {
        -1
    } else if along > t1 - grip && along <= t1 + 2.0 {
        1
    } else {
        0
    }
}

/// A range handle of the timeline bar was dragged to `new_edge` (beats). The visible range was `[start, end]` beats and
/// the other edge stays where it was. The span is limited by the zoom limits and never starts before beat 0.
pub fn zoom_from_handle(left: bool, start: f64, end: f64, new_edge: f64, view_w: f64) -> HView {
    if !(view_w > 0.0) || !(end > start) || !start.is_finite() || !end.is_finite() {
        return HView {
            ppb: 24.0,
            scroll: 0.0,
        };
    }
    let new_edge = if new_edge.is_finite() {
        new_edge
    } else if left {
        start
    } else {
        end
    };
    let (mut s, mut e) = (start, end);
    if left {
        s = new_edge;
    } else {
        e = new_edge;
    }
    let min_span = view_w / PPB_MAX;
    let max_span = view_w / PPB_MIN;
    let span = (e - s).clamp(min_span, max_span);
    s = if left { e - span } else { s };
    e = if left { e } else { s + span };
    let _ = e;
    if s < 0.0 {
        s = 0.0;
    }
    let ppb = (view_w / span).clamp(PPB_MIN, PPB_MAX);
    HView {
        ppb,
        scroll: s * ppb,
    }
}

/// `+` / `-` and Ctrl/Cmd + wheel: zoom to `new_ppb` around the middle of the view.
pub fn zoom_around_centre(ppb: f64, scroll: f64, view_w: f64, new_ppb: f64) -> HView {
    let ppb_new = if new_ppb.is_finite() {
        new_ppb.clamp(PPB_MIN, PPB_MAX)
    } else {
        24.0
    };
    let old = ppb.clamp(PPB_MIN, PPB_MAX);
    let centre = (scroll + view_w * 0.5) / old;
    HView {
        ppb: ppb_new,
        scroll: (centre * ppb_new - view_w * 0.5).max(0.0),
    }
}

/// The track height zoom's handle was dragged (zoom-1 pixels), the same rule as `zoom_from_handle` for the tracks.
pub fn track_zoom_from_handle(
    top: bool,
    start: f64,
    end: f64,
    new_edge: f64,
    view_h: f64,
) -> VView {
    if !(view_h > 0.0) || !(end > start) || !start.is_finite() || !end.is_finite() {
        return VView {
            zoom: 1.0,
            scroll: 0.0,
        };
    }
    let new_edge = if new_edge.is_finite() {
        new_edge
    } else if top {
        start
    } else {
        end
    };
    let (mut s, mut e) = (start, end);
    if top {
        s = new_edge;
    } else {
        e = new_edge;
    }
    let span = (e - s).clamp(
        view_h / TRACK_ZOOM_MAX as f64,
        view_h / TRACK_ZOOM_MIN as f64,
    );
    s = if top { e - span } else { s };
    if s < 0.0 {
        s = 0.0;
    }
    let zoom = (view_h / span).clamp(TRACK_ZOOM_MIN as f64, TRACK_ZOOM_MAX as f64);
    VView {
        zoom,
        scroll: s * zoom,
    }
}

/// `-` / `+` of the track height: zoom to `new_zoom` around the middle of the visible tracks.
pub fn track_zoom_around_centre(zoom: f64, scroll: f64, view_h: f64, new_zoom: f64) -> VView {
    let z = if new_zoom.is_finite() {
        new_zoom.clamp(TRACK_ZOOM_MIN as f64, TRACK_ZOOM_MAX as f64)
    } else {
        1.0
    };
    let old = zoom.clamp(TRACK_ZOOM_MIN as f64, TRACK_ZOOM_MAX as f64);
    let centre = (scroll + view_h * 0.5) / old;
    VView {
        zoom: z,
        scroll: (centre * z - view_h * 0.5).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_at_either_end_of_the_thumb_is_a_handle_and_the_middle_is_not() {
        // a thumb 100 px long at 50: grip = 25 clamped to 7
        assert_eq!(handle_at(50.0, 100.0, 50.0), -1);
        assert_eq!(handle_at(50.0, 100.0, 56.0), -1);
        assert_eq!(handle_at(50.0, 100.0, 57.5), 0);
        assert_eq!(handle_at(50.0, 100.0, 100.0), 0);
        assert_eq!(
            handle_at(50.0, 100.0, 143.0),
            0,
            "just inside the grip is the middle"
        );
        assert_eq!(handle_at(50.0, 100.0, 146.0), 1);
        assert_eq!(handle_at(50.0, 100.0, 40.0), 0, "outside the thumb");
        // a short thumb: grip = 3 px
        assert_eq!(handle_at(10.0, 12.0, 12.0), -1);
        assert_eq!(handle_at(10.0, 12.0, 13.0), 0);
        assert_eq!(handle_at(10.0, 12.0, 19.0), 0);
        assert_eq!(handle_at(10.0, 12.0, 20.0), 1);
    }

    #[test]
    fn dragging_the_left_end_keeps_the_right_end_and_shortens_the_span() {
        // visible beats 0..40 in an 800 px view (20 px per beat); drag the left edge to beat 10
        let v = zoom_from_handle(true, 0.0, 40.0, 10.0, 800.0);
        assert!((v.ppb - 800.0 / 30.0).abs() < 1e-9, "ppb {}", v.ppb);
        assert!(
            (v.scroll - 10.0 * v.ppb).abs() < 1e-9,
            "scroll {}",
            v.scroll
        );
        // the right edge at 40 beats stays put
        assert!(((v.scroll + 800.0) / v.ppb - 40.0).abs() < 1e-9);
    }

    #[test]
    fn the_span_is_limited_by_the_zoom_limits_and_never_starts_before_beat_zero() {
        // too short: limited to the maximum zoom (PPB_MAX)
        let v = zoom_from_handle(false, 0.0, 40.0, 0.5, 800.0);
        assert!((v.ppb - PPB_MAX).abs() < 1e-9);
        // too long: limited to the minimum zoom (PPB_MIN)
        let v = zoom_from_handle(false, 0.0, 40.0, 100_000.0, 800.0);
        assert!((v.ppb - PPB_MIN).abs() < 1e-9);
        // left edge dragged past the start: the view starts at beat 0
        let v = zoom_from_handle(true, 5.0, 40.0, -20.0, 800.0);
        assert!(v.scroll.abs() < 1e-9);
        // a broken view keeps a sensible default
        assert_eq!(
            zoom_from_handle(true, 3.0, 3.0, 1.0, 800.0),
            HView {
                ppb: 24.0,
                scroll: 0.0
            }
        );
    }

    #[test]
    fn the_buttons_zoom_around_the_middle_of_the_view() {
        // view 800 px, 24 px per beat, scrolled to 240 px: the middle is at x 400, i.e. beat (240 + 400) / 24
        let v = zoom_around_centre(24.0, 240.0, 800.0, 24.0 * 1.25);
        assert!((v.ppb - 30.0).abs() < 1e-9);
        // that beat stays in the middle: (640 / 24) * 30 - 400 = 400
        assert!((v.scroll - 400.0).abs() < 1e-9, "scroll {}", v.scroll);
        // limits
        assert!((zoom_around_centre(24.0, 0.0, 800.0, 1000.0).ppb - PPB_MAX).abs() < 1e-9);
        assert!((zoom_around_centre(24.0, 0.0, 800.0, 0.01).ppb - PPB_MIN).abs() < 1e-9);
        assert!(zoom_around_centre(24.0, 0.0, 800.0, 6.0).scroll >= 0.0);
    }

    #[test]
    fn the_track_zoom_limits_and_centre_match_the_original() {
        let v = track_zoom_around_centre(1.0, 0.0, 300.0, 1.25);
        assert!((v.zoom - 1.25).abs() < 1e-12);
        // middle of 300 px at zoom 1 is 150; at 1.25 that is 187.5, so the scroll is 37.5
        assert!((v.scroll - 37.5).abs() < 1e-9, "scroll {}", v.scroll);
        assert!(
            (track_zoom_around_centre(1.0, 0.0, 300.0, 99.0).zoom - TRACK_ZOOM_MAX as f64).abs()
                < 1e-12
        );
        assert!(
            (track_zoom_around_centre(1.0, 0.0, 300.0, 0.01).zoom - TRACK_ZOOM_MIN as f64).abs()
                < 1e-12
        );
        // the top end dragged to 50 px: the span 250 px gives zoom 300 / 250 = 1.2
        let t = track_zoom_from_handle(true, 0.0, 300.0, 50.0, 300.0);
        assert!((t.zoom - 1.2).abs() < 1e-9, "zoom {}", t.zoom);
        // dragged to within 20 px: limited to the maximum zoom (span 100 px)
        let t = track_zoom_from_handle(true, 0.0, 300.0, 280.0, 300.0);
        assert!(
            (t.zoom - TRACK_ZOOM_MAX as f64).abs() < 1e-9,
            "zoom {}",
            t.zoom
        );
        assert!(t.scroll >= 0.0);
        // the bottom end dragged far down: limited to the minimum zoom (span 600 px)
        let b = track_zoom_from_handle(false, 0.0, 300.0, 9000.0, 300.0);
        assert!(
            (b.zoom - TRACK_ZOOM_MIN as f64).abs() < 1e-9,
            "zoom {}",
            b.zoom
        );
    }
}
