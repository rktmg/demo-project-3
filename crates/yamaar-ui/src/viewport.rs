//! Logical viewport: one coordinate system for the whole GUI on every platform.
//!
//! * Layout and hit-testing use **logical** coordinates (1 unit = 1 point at 100 % display scale).
//! * Rendering uses **physical** pixels; `scale` physical pixels make one logical unit.
//! * `scale` is the display scale reported by the window system (100 %, 125 %, ... 200 %, any fractional value),
//!   reduced only as a last resort when the window is smaller than the smallest layout (`MIN`), so text keeps its
//!   size until the window is genuinely too small.
//! * The logical size is an integer (`floor(physical / scale)`); the few leftover physical pixels (< 1 logical unit)
//!   are painted with the background, so nothing is stretched and there is no fractional layout origin (crisp text).
//!
//! Pure functions, identical on Windows, macOS and Linux — the only platform-specific input is the display scale.

/// The layout for one window state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiLayout {
    /// Physical pixels per logical unit actually used for drawing.
    pub scale: f32,
    /// Logical viewport (integers stored as f32).
    pub logical: (f32, f32),
    /// Physical size of the window client area.
    pub physical: (u32, u32),
    /// True when `scale` had to be reduced below the display scale because the window is smaller than `min`.
    pub shrunk: bool,
}

/// Display scales the layout is tested at (100 % ... 200 %).
pub const TESTED_SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

impl UiLayout {
    /// Computes the layout for a window of `physical` pixels at display scale `dpi_scale`, given the smallest logical
    /// viewport `min` the layout supports.
    pub fn compute(physical: (u32, u32), dpi_scale: f32, min: (f32, f32)) -> UiLayout {
        let (pw, ph) = (physical.0.max(1), physical.1.max(1));
        let mut scale = if dpi_scale.is_finite() && dpi_scale > 0.05 {
            dpi_scale.clamp(0.25, 8.0)
        } else {
            1.0
        };
        let mut shrunk = false;
        let fit = (pw as f32 / min.0).min(ph as f32 / min.1);
        if fit < scale {
            scale = fit.max(0.1);
            shrunk = true;
        }
        let lw = (pw as f32 / scale).floor().max(1.0);
        let lh = (ph as f32 / scale).floor().max(1.0);
        UiLayout {
            scale,
            logical: (lw, lh),
            physical: (pw, ph),
            shrunk,
        }
    }

    /// Physical pixel of a logical point.
    pub fn to_physical(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale, y * self.scale)
    }

    /// Logical point of a physical pixel position (pointer events).
    pub fn to_logical(&self, x: f32, y: f32) -> (f32, f32) {
        (x / self.scale, y / self.scale)
    }

    /// Physical rectangle covered by the logical viewport (never larger than the window).
    pub fn viewport_pixels(&self) -> (u32, u32) {
        let w = (self.logical.0 * self.scale)
            .round()
            .min(self.physical.0 as f32);
        let h = (self.logical.1 * self.scale)
            .round()
            .min(self.physical.1 as f32);
        (w as u32, h as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIN: (f32, f32) = (1180.0, 700.0);

    #[test]
    fn at_every_tested_scale_logical_times_scale_covers_the_window_without_gaps() {
        for s in TESTED_SCALES {
            for (w, h) in [
                (1280u32, 800u32),
                (1920, 1080),
                (2560, 1440),
                (3840, 2160),
                (1366, 768),
            ] {
                let (pw, ph) = ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32);
                let l = UiLayout::compute((pw, ph), s, MIN);
                let (vw, vh) = l.viewport_pixels();
                assert!(vw <= pw && vh <= ph);
                assert!(pw - vw <= l.scale.ceil() as u32, "{w}x{h}@{s}: {pw}-{vw}");
                assert!(ph - vh <= l.scale.ceil() as u32, "{w}x{h}@{s}: {ph}-{vh}");
                assert_eq!(l.logical.0.fract(), 0.0);
                assert_eq!(l.logical.1.fract(), 0.0);
            }
        }
    }

    #[test]
    fn text_keeps_its_size_until_the_window_is_smaller_than_the_minimum_layout() {
        let l = UiLayout::compute((1500, 900), 1.0, MIN);
        assert!(!l.shrunk && l.scale == 1.0);
        let l = UiLayout::compute((1000, 600), 1.0, MIN);
        assert!(l.shrunk && l.scale < 1.0);
        assert!(l.logical.0 >= MIN.0 && l.logical.1 >= MIN.1, "{l:?}");
        // never shrinks more than needed: one axis exactly fits the minimum
        assert!((l.logical.0 - MIN.0).abs() <= 1.5 || (l.logical.1 - MIN.1).abs() <= 1.5);
    }

    #[test]
    fn pointer_mapping_round_trips_at_all_scales() {
        for s in TESTED_SCALES {
            let l = UiLayout::compute(((1600.0 * s) as u32, (1000.0 * s) as u32), s, MIN);
            for (x, y) in [(0.0, 0.0), (10.5, 20.25), (799.0, 500.0), (1599.0, 999.0)] {
                let (px, py) = l.to_physical(x, y);
                let (bx, by) = l.to_logical(px, py);
                assert!((bx - x).abs() < 1e-3 && (by - y).abs() < 1e-3, "{s}");
            }
        }
    }

    #[test]
    fn dpi_change_keeps_the_window_and_changes_the_logical_size() {
        // same physical window moved from a 100 % monitor to a 200 % one
        let a = UiLayout::compute((2400, 1500), 1.0, MIN);
        let b = UiLayout::compute((2400, 1500), 2.0, MIN);
        assert_eq!(a.logical, (2400.0, 1500.0));
        assert_eq!(b.logical, (1200.0, 750.0));
        assert_eq!(a.physical, b.physical);
    }

    #[test]
    fn degenerate_inputs_are_safe() {
        for (p, d) in [
            ((0, 0), 1.0),
            ((1, 1), 0.0),
            ((100, 100), f32::NAN),
            ((50, 50), -3.0),
        ] {
            let l = UiLayout::compute(p, d, MIN);
            assert!(
                l.scale > 0.0 && l.logical.0 >= 1.0 && l.logical.1 >= 1.0,
                "{l:?}"
            );
        }
    }
}
