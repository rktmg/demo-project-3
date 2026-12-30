//! Platform-independent window-size policy (pure functions, unit-tested on every host).
//!
//! Used by the macOS back-end to open a window that fits the screen instead of a fixed
//! design size, and to describe the aspect lock of a fixed-design interface.

/// Largest client size (logical points/pixels) with the aspect ratio `want_w : want_h`
/// that fits `fraction` of the available area, never larger than the wanted size and never
/// smaller than `min`.
///
/// `avail_w` / `avail_h` is the usable screen area minus window chrome (title bar).
pub fn initial_content_size(
    want: (f64, f64),
    avail: (f64, f64),
    fraction: f64,
    min: (f64, f64),
) -> (f64, f64) {
    let (ww, wh) = (want.0.max(1.0), want.1.max(1.0));
    let k = (avail.0 * fraction / ww)
        .min(avail.1 * fraction / wh)
        .min(1.0);
    let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
    let (mut w, mut h) = ((ww * k).floor(), (wh * k).floor());
    // Respect the minimum while keeping the aspect ratio.
    let up = (min.0 / w).max(min.1 / h).max(1.0);
    if up > 1.0 {
        w = (w * up).ceil();
        h = (h * up).ceil();
    }
    (w, h)
}

/// Adjusts a requested client size so it has the aspect ratio `aw : ah`, shrinking the longer side
/// (never growing past the request).
pub fn enforce_aspect(w: f64, h: f64, aw: f64, ah: f64) -> (f64, f64) {
    if aw <= 0.0 || ah <= 0.0 || w <= 0.0 || h <= 0.0 {
        return (w, h);
    }
    let k = (w / aw).min(h / ah);
    ((aw * k).floor(), (ah * k).floor())
}

use crate::ResizeEdge;

/// The edge or corner of a `w` x `h` client area that the point `(x, y)` (origin top-left, device pixels) lies in, within
/// `border` pixels. `None` in the interior. A corner wins over the sides it touches.
pub fn resize_edge_at(x: f32, y: f32, w: f32, h: f32, border: f32) -> Option<ResizeEdge> {
    let left = x < border;
    let right = x >= w - border;
    let top = y < border;
    let bottom = y >= h - border;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

/// A rectangle in device pixels, origin top-left: `(x, y, width, height)`.
pub type PixelRect = (f32, f32, f32, f32);

/// Is `(x, y)` (device pixels, origin top-left) on the resize border of a `w` x `h` window that has no operating-system
/// frame? All four edges count (the title row is the application's), except inside one of `exclusions`: a press there
/// belongs to the application (for instance a navigation bar that reaches the window edge), never to a resize.
pub fn in_frame_border(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    border: f32,
    exclusions: &[PixelRect],
) -> bool {
    let on_edge = x < border || x >= w - border || y < border || y >= h - border;
    on_edge
        && !exclusions
            .iter()
            .any(|&(ex, ey, ew, eh)| x >= ex && x < ex + ew && y >= ey && y < ey + eh)
}

/// The Win32 hit-test code (`HTLEFT` .. `HTBOTTOMRIGHT`) of a resize edge, as sent with `WM_NCLBUTTONDOWN` to start the
/// system's sizing loop.
pub fn win32_hit_code(edge: ResizeEdge) -> isize {
    match edge {
        ResizeEdge::Left => 10,
        ResizeEdge::Right => 11,
        ResizeEdge::Top => 12,
        ResizeEdge::TopLeft => 13,
        ResizeEdge::TopRight => 14,
        ResizeEdge::Bottom => 15,
        ResizeEdge::BottomLeft => 16,
        ResizeEdge::BottomRight => 17,
    }
}

/// `MAKELPARAM(x, y)` for a screen position: two signed 16-bit halves (negative coordinates occur on a monitor left of or
/// above the primary one).
pub fn pack_point_lparam(x: i32, y: i32) -> isize {
    (((y as i16 as u16) as isize) << 16) | ((x as i16 as u16) as isize)
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn interior_has_no_edge_and_each_side_and_corner_maps_to_its_edge() {
        let (w, h, b) = (1480.0, 900.0, 6.0);
        assert_eq!(resize_edge_at(700.0, 400.0, w, h, b), None);
        assert_eq!(resize_edge_at(2.0, 400.0, w, h, b), Some(ResizeEdge::Left));
        assert_eq!(
            resize_edge_at(1478.0, 400.0, w, h, b),
            Some(ResizeEdge::Right)
        );
        assert_eq!(resize_edge_at(700.0, 2.0, w, h, b), Some(ResizeEdge::Top));
        assert_eq!(
            resize_edge_at(700.0, 898.0, w, h, b),
            Some(ResizeEdge::Bottom)
        );
        assert_eq!(resize_edge_at(2.0, 2.0, w, h, b), Some(ResizeEdge::TopLeft));
        assert_eq!(
            resize_edge_at(1478.0, 2.0, w, h, b),
            Some(ResizeEdge::TopRight)
        );
        assert_eq!(
            resize_edge_at(2.0, 898.0, w, h, b),
            Some(ResizeEdge::BottomLeft)
        );
        assert_eq!(
            resize_edge_at(1478.0, 898.0, w, h, b),
            Some(ResizeEdge::BottomRight)
        );
    }

    #[test]
    fn the_frame_border_covers_all_four_edges_except_inside_an_exclusion() {
        let (w, h, b) = (1480.0, 900.0, 4.0);
        assert!(in_frame_border(2.0, 400.0, w, h, b, &[]));
        assert!(in_frame_border(1478.0, 400.0, w, h, b, &[]));
        assert!(
            in_frame_border(700.0, 2.0, w, h, b, &[]),
            "the top edge resizes too"
        );
        assert!(in_frame_border(700.0, 898.0, w, h, b, &[]));
        assert!(
            !in_frame_border(700.0, 400.0, w, h, b, &[]),
            "the interior is not a border"
        );
        // a navigation bar column along the right edge keeps its presses
        let column = [(1464.0, 172.0, 16.0, 380.0)];
        assert!(!in_frame_border(1478.0, 300.0, w, h, b, &column));
        assert!(
            in_frame_border(1478.0, 100.0, w, h, b, &column),
            "above the column it resizes"
        );
        assert!(
            in_frame_border(1478.0, 600.0, w, h, b, &column),
            "below the column it resizes"
        );
        assert!(
            in_frame_border(2.0, 300.0, w, h, b, &column),
            "the other side is unaffected"
        );
    }

    #[test]
    fn win32_hit_codes_are_the_sizing_codes_in_order() {
        use ResizeEdge::*;
        let codes: Vec<isize> = [
            Left,
            Right,
            Top,
            TopLeft,
            TopRight,
            Bottom,
            BottomLeft,
            BottomRight,
        ]
        .iter()
        .map(|e| win32_hit_code(*e))
        .collect();
        // HTLEFT 10, HTRIGHT 11, HTTOP 12, HTTOPLEFT 13, HTTOPRIGHT 14, HTBOTTOM 15, HTBOTTOMLEFT 16, HTBOTTOMRIGHT 17
        assert_eq!(codes, vec![10, 11, 12, 13, 14, 15, 16, 17]);
    }

    #[test]
    fn a_screen_point_packs_into_two_signed_halves() {
        assert_eq!(pack_point_lparam(100, 50), (50 << 16) | 100);
        // x = -3 is 0xFFFD in the low half; y = 7 in the high half
        assert_eq!(pack_point_lparam(-3, 7), (7 << 16) | 0xFFFD);
        // the low half read back as a signed 16-bit value is the original x
        assert_eq!((pack_point_lparam(-3, 7) & 0xFFFF) as u16 as i16, -3);
        assert_eq!(
            ((pack_point_lparam(5, -9) >> 16) & 0xFFFF) as u16 as i16,
            -9
        );
    }

    #[test]
    fn the_border_is_inclusive_on_the_inside_only() {
        // x = border is the first interior column; x = w - border is already the right border
        assert_eq!(resize_edge_at(6.0, 400.0, 1480.0, 900.0, 6.0), None);
        assert_eq!(
            resize_edge_at(1474.0, 400.0, 1480.0, 900.0, 6.0),
            Some(ResizeEdge::Right)
        );
    }
}

/// Is a click this close to the left / right / bottom edge of the content area? Such clicks belong to the window system (they
/// start an edge / corner resize) and must NOT be swallowed by the application. `y_from_bottom` is the AppKit convention
/// (origin bottom-left); the top edge is the title bar, which the OS handles on its own. Points, not pixels.
pub fn in_resize_border(x: f64, y_from_bottom: f64, w: f64, h: f64, border: f64) -> bool {
    let _ = h;
    x < border || x > w - border || y_from_bottom < border
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: (f64, f64) = (1480.0, 900.0);
    const MIN: (f64, f64) = (960.0, 584.0);

    fn aspect(s: (f64, f64)) -> f64 {
        s.0 / s.1
    }

    #[test]
    fn large_screen_keeps_the_design_size() {
        assert_eq!(
            initial_content_size(D, (3000.0, 1800.0), 0.9, MIN),
            (1480.0, 900.0)
        );
    }

    #[test]
    fn small_laptop_screen_gets_a_window_that_fits_with_the_same_aspect() {
        // 13-inch MacBook, visible area 1440 x 805 minus ~28 pt title bar
        let s = initial_content_size(D, (1440.0, 777.0), 0.92, MIN);
        assert!(s.0 <= 1440.0 * 0.92 && s.1 <= 777.0 * 0.92, "{s:?}");
        assert!((aspect(s) - aspect(D)).abs() < 0.01, "{s:?}");
        assert!(s.0 >= MIN.0 && s.1 >= MIN.1, "{s:?}");
    }

    #[test]
    fn minimum_wins_on_tiny_screens_but_aspect_stays() {
        let s = initial_content_size(D, (800.0, 500.0), 0.9, MIN);
        assert!(s.0 >= MIN.0 - 0.5 && s.1 >= MIN.1 - 0.5, "{s:?}");
        assert!((aspect(s) - aspect(D)).abs() < 0.01, "{s:?}");
    }

    #[test]
    fn degenerate_input_does_not_panic_or_return_zero() {
        for avail in [(0.0, 0.0), (f64::NAN, 10.0), (-5.0, 100.0)] {
            let s = initial_content_size(D, avail, 0.9, MIN);
            assert!(s.0 > 0.0 && s.1 > 0.0, "{avail:?} -> {s:?}");
        }
    }

    #[test]
    fn aspect_enforcement_shrinks_the_long_side_only() {
        let (w, h) = enforce_aspect(2000.0, 900.0, 1480.0, 900.0);
        assert!(w <= 2000.0 && h <= 900.0);
        assert!((w / h - 1480.0 / 900.0).abs() < 0.01);
        assert_eq!(enforce_aspect(10.0, 10.0, 0.0, 1.0), (10.0, 10.0));
    }

    #[test]
    fn resize_border_is_left_right_bottom_only() {
        let (w, h, b) = (1200.0, 800.0, 4.0);
        assert!(super::in_resize_border(1.0, 400.0, w, h, b), "left edge");
        assert!(
            super::in_resize_border(1199.0, 400.0, w, h, b),
            "right edge"
        );
        assert!(super::in_resize_border(600.0, 2.0, w, h, b), "bottom edge");
        assert!(
            super::in_resize_border(-2.0, 400.0, w, h, b),
            "just outside the left edge"
        );
        assert!(
            super::in_resize_border(600.0, -2.0, w, h, b),
            "just outside the bottom edge"
        );
        assert!(
            super::in_resize_border(1198.0, 3.0, w, h, b),
            "bottom-right corner"
        );
        assert!(!super::in_resize_border(600.0, 400.0, w, h, b), "inside");
        assert!(
            !super::in_resize_border(600.0, 798.0, w, h, b),
            "top edge is the title bar"
        );
    }
}
