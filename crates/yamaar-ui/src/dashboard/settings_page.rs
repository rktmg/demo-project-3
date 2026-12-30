//! Settings: the application's settings panel under the page's bar, as the workspace's sidebar shows it.

use super::kit::{Kit, GAP};
use super::surface::{body_top, column, size};
use yamaar_gfx::Rect;

/// Where the application's settings panel is drawn.
pub fn settings_panel() -> Rect {
    let (x, w) = column();
    Rect::new(x, body_top(), w, size().1 - body_top() - GAP).inflate(-1.0)
}

/// The frame of the panel, which draws the rest itself.
pub(crate) fn draw(k: &mut Kit) {
    k.card(settings_panel().inflate(1.0));
}
