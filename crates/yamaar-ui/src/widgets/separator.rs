use yamaar_gfx::{Rect, Size};

use crate::theme::Theme;
use crate::widget::{PaintCtx, Widget};

/// A thin divider line.
pub struct Separator {
    vertical: bool,
}
impl Separator {
    pub fn horizontal() -> Separator {
        Separator { vertical: false }
    }
    pub fn vertical() -> Separator {
        Separator { vertical: true }
    }
}
impl Widget for Separator {
    fn preferred_size(&self, _t: &Theme) -> Size {
        if self.vertical {
            Size::new(1.0, 1.0)
        } else {
            Size::new(1.0, 1.0)
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        if self.vertical {
            cx.canvas.vline(
                r.x + (r.w * 0.5).floor(),
                r.y,
                r.bottom(),
                cx.theme.colors.border,
            );
        } else {
            cx.canvas.hline(
                r.x,
                r.right(),
                r.y + (r.h * 0.5).floor(),
                cx.theme.colors.border,
            );
        }
    }
    crate::widget_any!();
}
