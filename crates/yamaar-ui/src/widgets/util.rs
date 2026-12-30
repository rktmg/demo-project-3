use yamaar_gfx::{Canvas, Color, Rect};

use crate::theme::Theme;

/// Keyboard-focus ring just outside `r`.
pub fn focus_ring(c: &mut Canvas, r: Rect, radius: f32, theme: &Theme) {
    c.stroke_rounded_rect(
        r.inflate(theme.metrics.focus_ring * 0.5 + 0.5),
        radius + 1.0,
        theme.metrics.focus_ring,
        theme.colors.border_focus,
    );
}

/// A raised (or pressed) control surface: gradient fill, border, inner highlight.
pub fn control_surface(
    c: &mut Canvas,
    r: Rect,
    radius: f32,
    fill: (Color, Color),
    border: Color,
    pressed: bool,
    theme: &Theme,
) {
    c.fill_rounded_rect_gradient(r, radius, fill.0, fill.1);
    c.stroke_rounded_rect(r, radius, theme.metrics.border, border);
    let edge = if pressed {
        theme.colors.bevel_dark
    } else {
        theme.colors.bevel_light
    };
    c.hline(
        r.x + radius + 1.0,
        r.right() - radius - 1.0,
        r.y + 1.0,
        edge,
    );
}

/// Index of the `idx`-th char boundary in `s` (clamped).
pub fn byte_index(s: &str, idx: usize) -> usize {
    s.char_indices().nth(idx).map_or(s.len(), |(b, _)| b)
}
