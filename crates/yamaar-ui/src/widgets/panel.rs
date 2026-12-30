use yamaar_gfx::{Insets, Rect, Size};

use crate::layout::{Align, Direction, FlexConfig, Justify};
use crate::theme::Surface;
use crate::widget::{Arrange, PaintCtx, Widget};

/// A container: draws an optional surface (fill, border, shadow) and arranges its children (row, column or stack).
pub struct Panel {
    flex: Option<FlexConfig>,
    stack_padding: Insets,
    surface: Surface,
    border: bool,
    radius: f32,
    shadow: bool,
    clip: bool,
}

impl Panel {
    pub fn column() -> Panel {
        Panel {
            flex: Some(FlexConfig {
                dir: Direction::Column,
                ..FlexConfig::default()
            }),
            stack_padding: Insets::ZERO,
            surface: Surface::Transparent,
            border: false,
            radius: 0.0,
            shadow: false,
            clip: false,
        }
    }
    pub fn row() -> Panel {
        Panel {
            flex: Some(FlexConfig {
                dir: Direction::Row,
                ..FlexConfig::default()
            }),
            ..Panel::column()
        }
    }
    /// Children overlap, each placed by its own `stack_align`.
    pub fn stack() -> Panel {
        Panel {
            flex: None,
            ..Panel::column()
        }
    }
    pub fn gap(mut self, g: f32) -> Self {
        if let Some(f) = &mut self.flex {
            f.gap = g;
        }
        self
    }
    pub fn padding(mut self, p: Insets) -> Self {
        if let Some(f) = &mut self.flex {
            f.padding = p;
        }
        self.stack_padding = p;
        self
    }
    pub fn align(mut self, a: Align) -> Self {
        if let Some(f) = &mut self.flex {
            f.align = a;
        }
        self
    }
    pub fn justify(mut self, j: Justify) -> Self {
        if let Some(f) = &mut self.flex {
            f.justify = j;
        }
        self
    }
    pub fn surface(mut self, s: Surface) -> Self {
        self.surface = s;
        self
    }
    pub fn bordered(mut self) -> Self {
        self.border = true;
        self
    }
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn shadowed(mut self) -> Self {
        self.shadow = true;
        self
    }
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }
    pub fn set_surface(&mut self, s: Surface) {
        self.surface = s;
    }
}

impl Widget for Panel {
    fn arrange(&self, _avail: Size) -> Arrange {
        match self.flex {
            Some(f) => Arrange::Flex(f),
            None => Arrange::Stack(self.stack_padding),
        }
    }
    fn clips_children(&self) -> bool {
        self.clip
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let th = cx.theme;
        if self.shadow {
            cx.canvas.draw_shadow(r, self.radius, th.metrics.shadow);
        }
        if self.surface != Surface::Transparent {
            cx.canvas
                .fill_rounded_rect(r, self.radius, th.surface_color(self.surface));
        }
        if self.border {
            cx.canvas
                .stroke_rounded_rect(r, self.radius, th.metrics.border, th.colors.border);
        }
    }
    crate::widget_any!();
}
