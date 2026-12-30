use yamaar_gfx::{Color, Font, HAlign, Rect, Size, Weight};

use crate::theme::{TextRole, Theme};
use crate::widget::{PaintCtx, Widget};

/// Static text.
pub struct Label {
    text: String,
    role: TextRole,
    color: Option<Color>,
    secondary: bool,
    align: HAlign,
    weight: Option<Weight>,
}

impl Label {
    pub fn new(text: &str) -> Label {
        Label {
            text: text.to_string(),
            role: TextRole::Body,
            color: None,
            secondary: false,
            align: HAlign::Left,
            weight: None,
        }
    }
    pub fn role(mut self, r: TextRole) -> Self {
        self.role = r;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// Use the secondary text colour.
    pub fn dim(mut self) -> Self {
        self.secondary = true;
        self
    }
    pub fn align(mut self, a: HAlign) -> Self {
        self.align = a;
        self
    }
    pub fn weight(mut self, w: Weight) -> Self {
        self.weight = Some(w);
        self
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, t: &str) {
        if self.text != t {
            self.text.clear();
            self.text.push_str(t);
        }
    }
}

impl Widget for Label {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let (size, _) = theme.text_style(self.role);
        Size::new(
            Font::global().measure(&self.text, size).ceil() + 1.0,
            Font::global().line_height(size).ceil(),
        )
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let (size, w) = cx.theme.text_style(self.role);
        let color = if cx.state.disabled {
            cx.theme.colors.text_disabled
        } else {
            self.color.unwrap_or(if self.secondary {
                cx.theme.colors.text_secondary
            } else {
                cx.theme.colors.text
            })
        };
        cx.canvas.draw_text_in(
            r,
            &self.text,
            size,
            self.weight.unwrap_or(w),
            color,
            self.align,
        );
    }
    crate::widget_any!();
}
