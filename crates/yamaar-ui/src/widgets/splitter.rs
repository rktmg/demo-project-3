use yamaar_gfx::{Point, Rect, Size};

use crate::input::{Cursor, MouseButton};
use crate::ui::ActionKind;
use crate::widget::{Arrange, EventCtx, PaintCtx, Widget, WidgetEvent};

/// How the split position is stored (and therefore how it behaves when the window is resized).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitMode {
    /// The first child keeps this many pixels.
    FixedFirst(f32),
    /// The second child keeps this many pixels.
    FixedSecond(f32),
    /// The first child gets this fraction (0..1) of the space.
    Ratio(f32),
}

/// A resizable two-pane container (children: exactly two). Emits `SplitChanged(first_len)` while dragging.
pub struct Splitter {
    row: bool,
    mode: SplitMode,
    initial: SplitMode,
    min_first: f32,
    min_second: f32,
    thickness: f32,
    grab: Option<f32>,
}

impl Splitter {
    /// Panes side by side (a vertical divider).
    pub fn horizontal(mode: SplitMode) -> Splitter {
        Splitter {
            row: true,
            mode,
            initial: mode,
            min_first: 80.0,
            min_second: 80.0,
            thickness: 5.0,
            grab: None,
        }
    }
    /// Panes stacked (a horizontal divider).
    pub fn vertical(mode: SplitMode) -> Splitter {
        Splitter {
            row: false,
            ..Splitter::horizontal(mode)
        }
    }
    pub fn min_sizes(mut self, first: f32, second: f32) -> Self {
        self.min_first = first;
        self.min_second = second;
        self
    }
    pub fn mode(&self) -> SplitMode {
        self.mode
    }
    pub fn set_mode(&mut self, m: SplitMode) {
        self.mode = m;
    }
    /// Length of the first pane for a given total length along the split axis.
    pub fn first_len(&self, total: f32) -> f32 {
        let avail = (total - self.thickness).max(0.0);
        let want = match self.mode {
            SplitMode::FixedFirst(v) => v,
            SplitMode::FixedSecond(v) => avail - v,
            SplitMode::Ratio(f) => avail * f,
        };
        let hi = (avail - self.min_second).max(0.0);
        let lo = self.min_first.min(hi);
        want.clamp(lo, hi)
    }
    fn total(&self, r: Rect) -> f32 {
        if self.row {
            r.w
        } else {
            r.h
        }
    }
    fn divider(&self, r: Rect) -> Rect {
        let f = self.first_len(self.total(r));
        if self.row {
            Rect::new(r.x + f, r.y, self.thickness, r.h)
        } else {
            Rect::new(r.x, r.y + f, r.w, self.thickness)
        }
    }
    fn set_first(&mut self, r: Rect, first: f32) {
        let avail = (self.total(r) - self.thickness).max(1.0);
        self.mode = match self.mode {
            SplitMode::FixedFirst(_) => SplitMode::FixedFirst(first),
            SplitMode::FixedSecond(_) => SplitMode::FixedSecond(avail - first),
            SplitMode::Ratio(_) => SplitMode::Ratio(first / avail),
        };
    }
}

impl Widget for Splitter {
    fn arrange(&self, avail: Size) -> Arrange {
        let total = if self.row { avail.w } else { avail.h };
        Arrange::Split {
            row: self.row,
            first: self.first_len(total),
            thickness: self.thickness,
        }
    }
    fn cursor(&self, pos: Point, r: Rect) -> Cursor {
        if self.grab.is_some() || self.divider(r).inflate(1.0).contains(pos) {
            if self.row {
                Cursor::ResizeH
            } else {
                Cursor::ResizeV
            }
        } else {
            Cursor::Arrow
        }
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let r = cx.rect;
        match e {
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
            } => {
                let d = self.divider(r);
                if !d.inflate(1.0).contains(*pos) {
                    return false;
                }
                if *clicks >= 2 {
                    self.mode = self.initial;
                    cx.relayout();
                    cx.repaint();
                    let f = self.first_len(self.total(r));
                    cx.emit(ActionKind::SplitChanged(f));
                    return true;
                }
                self.grab = Some(if self.row { pos.x - d.x } else { pos.y - d.y });
                cx.capture_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::MouseMove { pos } => {
                if let Some(g) = self.grab {
                    let first = if self.row {
                        pos.x - r.x - g
                    } else {
                        pos.y - r.y - g
                    };
                    let first = {
                        let avail = (self.total(r) - self.thickness).max(0.0);
                        let hi = (avail - self.min_second).max(0.0);
                        first.clamp(self.min_first.min(hi), hi)
                    };
                    self.set_first(r, first);
                    cx.relayout();
                    cx.repaint();
                    cx.emit(ActionKind::SplitChanged(first));
                    return true;
                }
                false
            }
            WidgetEvent::MouseUp { .. } if self.grab.is_some() => {
                self.grab = None;
                cx.release_mouse();
                cx.repaint();
                true
            }
            _ => false,
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let d = self.divider(r);
        let th = cx.theme;
        let hot = self.grab.is_some() || cx.state.hovered;
        cx.canvas.fill_rect(
            d,
            if hot {
                th.colors.accent_dim
            } else {
                th.colors.background
            },
        );
        // Grip dots.
        let c = d.center();
        let col = if hot {
            th.colors.accent
        } else {
            th.colors.border_strong
        };
        for i in -1..=1 {
            let off = i as f32 * 5.0;
            let p = if self.row {
                Point::new(c.x, c.y + off)
            } else {
                Point::new(c.x + off, c.y)
            };
            cx.canvas.fill_circle(p, 1.0, col);
        }
    }
    crate::widget_any!();
}
