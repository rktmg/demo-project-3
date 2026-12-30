//! Timeline / track-height navigation bars (original `TimelineNavBar`) and their - / + zoom buttons.
//! STATUS: painters measured on the capture: 16 px bar, 1 px thumb inset, flat blue thumb with two grip lines. The thumb
//! moves with the scroll position, its middle drags it, its ends drag the zoom (`navzoom`), the - / + buttons zoom, and
//! Ctrl / Cmd + wheel zooms the timeline. Both thumbs are proportional to the visible share of their range (min 30 px):
//! the horizontal one from the 1000-bar timeline, the vertical one from the track list including Lead Synth's automation
//! lane (see `Studio::v_thumb_len`). NOT implemented: hover highlighting beyond the grip colour.

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

pub const NAV_BAR_H: f32 = 16.0;
pub const ZOOM_BTN_W: f32 = 20.0;

/// The thumb colour of the capture (Graphite): the accent's hue shifted a little towards cyan, saturation .67, brightness .78.
pub fn thumb_colour(p: &Palette) -> Color {
    p.border
}

/// `bar` is the 16 px strip; `start` / `size` are the thumb's position and length along it (in px).
pub fn draw_nav_bar(
    c: &mut Canvas,
    p: &Palette,
    bar: Rect,
    vertical: bool,
    start: f32,
    size: f32,
    hover_grip: i32,
) {
    c.fill_rect(bar, p.panel);
    let thumb = if vertical {
        Rect::new(bar.x + 1.0, bar.y + start + 1.0, bar.w - 2.0, size)
    } else {
        Rect::new(bar.x + start + 1.0, bar.y + 1.0, size, bar.h - 2.0)
    };
    c.fill_rounded_rect(thumb, radius::for_rect(thumb), thumb_colour(p));
    let len = if vertical { thumb.h } else { thumb.w };
    if len < 16.0 {
        return;
    }
    let inset = ((len / 8.0) as i32).clamp(3, 5) as f32;
    let grip = |c: &mut Canvas, pos: f32, active: bool| {
        let col = if active { p.accent } else { p.text_dim };
        if vertical {
            c.fill_rect_aa(
                Rect::new(thumb.x + 4.0, pos - 0.75, thumb.w - 8.0, 1.5),
                col,
            );
        } else {
            c.fill_rect_aa(
                Rect::new(pos - 0.75, thumb.y + 4.0, 1.5, thumb.h - 8.0),
                col,
            );
        }
    };
    let (t0, t1) = if vertical {
        (thumb.y, thumb.bottom())
    } else {
        (thumb.x, thumb.right())
    };
    grip(c, t0 + inset, hover_grip == -1);
    grip(c, t1 - inset, hover_grip == 1);
}

/// A flat text zoom button ("\u{2212}" or "+"): bold 12.5 label, dimmed when disabled.
pub fn draw_zoom_button(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    enabled: bool,
) {
    let col = if enabled {
        p.text
    } else {
        p.text_dim.with_alpha_f(0.5)
    };
    draw_text(c, &f.bold, label, b, 12.5, Justify::Centre, col);
}
