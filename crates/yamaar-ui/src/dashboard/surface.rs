//! The size the Dashboard is laid out for. The Studio's viewport is never less than 1480 wide, because its header needs
//! that; in a smaller window the whole interface is drawn smaller. The Dashboard has no such header. It takes the size
//! the window really has, keeps its text at the normal size, and lays itself out again: fewer columns, and a rail of
//! icons in place of the navigation. Only below `MIN` it is drawn smaller too.

use super::kit::{Kit, GAP};
use crate::palette::{dim, space};
use crate::studio::{shrink, vh, vw};
use yamaar_gfx::Rect;

/// The smallest size it is laid out for.
pub const MIN: (f32, f32) = (980.0, 600.0);
/// Below this width the navigation shows icons only.
pub const RAIL_BELOW: f32 = 1180.0;
const NAV_W: f32 = 232.0;
const RAIL_W: f32 = dim::RAIL_W as f32;
/// The bar at the top of a page, as high as the workspace's header.
pub const BAR_H: f32 = dim::HEADER_H as f32;
/// Pages do not get wider than this on a very wide window; they are centred.
const PAGE_MAX: f32 = 1640.0;

/// The scale that turns Dashboard coordinates into those of the interface's viewport (1 in a window of the usual size,
/// more in a small one, where the viewport itself is shrunk).
pub fn scale() -> f32 {
    (1.0 / shrink())
        .min(vw() / MIN.0)
        .min(vh() / MIN.1)
        .max(1.0)
}

pub fn size() -> (f32, f32) {
    let s = scale();
    (vw() / s, vh() / s)
}

pub fn rail() -> bool {
    size().0 < RAIL_BELOW
}

pub fn nav_w() -> f32 {
    if rail() {
        RAIL_W
    } else {
        NAV_W
    }
}

/// Everything right of the navigation.
pub fn content() -> Rect {
    let (w, h) = size();
    Rect::new(nav_w(), 0.0, w - nav_w(), h)
}

/// The column the pages use: its left edge and its width.
pub fn column() -> (f32, f32) {
    let c = content();
    let w = (c.w - 2.0 * space::L).min(PAGE_MAX);
    (c.x + (c.w - w) * 0.5, w)
}

/// The bar at the top of a page and the y its content starts at.
pub fn header() -> Rect {
    let c = content();
    Rect::new(c.x, 0.0, c.w, BAR_H)
}
pub fn body_top() -> f32 {
    BAR_H + GAP
}

/// `n` columns of equal width with gaps, as rectangles of height `h` at `y`; item `i` of a grid.
pub fn cell(area: (f32, f32), n: usize, gap: f32, y: f32, h: f32, i: usize) -> Rect {
    let w = (area.1 - gap * (n as f32 - 1.0)) / n as f32;
    Rect::new(
        area.0 + (i % n) as f32 * (w + gap),
        y + (i / n) as f32 * (h + gap),
        w,
        h,
    )
}

/// The ground between the panels.
pub(super) fn draw_ground(k: &mut Kit) {
    let (w, h) = size();
    k.c.fill_rect(Rect::new(0.0, 0.0, w, h), k.p.bg);
}
