use yamaar_gfx::{Font, HAlign, Point, Rect, Size, Weight};

use crate::input::{Cursor, Key, MouseButton};
use crate::theme::{TextRole, Theme};
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::focus_ring;

/// A row of tabs (one selected). Emits `TabSelected(index)`.
pub struct TabBar {
    tabs: Vec<String>,
    selected: usize,
    hover: Option<usize>,
}

const PAD: f32 = 14.0;

impl TabBar {
    pub fn new(tabs: &[&str]) -> TabBar {
        TabBar {
            tabs: tabs.iter().map(|s| s.to_string()).collect(),
            selected: 0,
            hover: None,
        }
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn set_selected(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.selected = i;
        }
    }
    pub fn len(&self) -> usize {
        self.tabs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }
    fn tab_rect(&self, r: Rect, i: usize, fs: f32) -> Rect {
        let font = Font::global();
        let mut x = r.x;
        for (k, t) in self.tabs.iter().enumerate() {
            let w = font.measure(t, fs).ceil() + PAD * 2.0;
            if k == i {
                return Rect::new(x, r.y, w, r.h);
            }
            x += w;
        }
        Rect::ZERO
    }
    fn tab_at(&self, r: Rect, p: Point, fs: f32) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tab_rect(r, i, fs).contains(p))
    }
    fn select(&mut self, cx: &mut EventCtx, i: usize) {
        if i < self.tabs.len() && i != self.selected {
            self.selected = i;
            cx.emit(ActionKind::TabSelected(i));
        }
        cx.repaint();
    }
}

impl Widget for TabBar {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let (fs, _) = theme.text_style(TextRole::Body);
        let w: f32 = self
            .tabs
            .iter()
            .map(|t| Font::global().measure(t, fs).ceil() + PAD * 2.0)
            .sum();
        Size::new(w, theme.metrics.tab_height)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::Hand
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let fs = cx.theme().typography.body;
        let r = cx.rect;
        match e {
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.tab_at(r, *pos, fs) {
                    self.select(cx, i);
                }
                true
            }
            WidgetEvent::MouseMove { pos } => {
                let h = self.tab_at(r, *pos, fs);
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
                false
            }
            WidgetEvent::MouseLeave => {
                if self.hover.take().is_some() {
                    cx.repaint();
                }
                false
            }
            WidgetEvent::KeyDown { key: Key::Left, .. } => {
                if self.selected > 0 {
                    let i = self.selected - 1;
                    self.select(cx, i);
                }
                true
            }
            WidgetEvent::KeyDown {
                key: Key::Right, ..
            } => {
                let i = self.selected + 1;
                self.select(cx, i);
                true
            }
            WidgetEvent::FocusGained | WidgetEvent::FocusLost => {
                cx.repaint();
                false
            }
            _ => false,
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let th = cx.theme;
        let (fs, _) = th.text_style(TextRole::Body);
        cx.canvas.fill_rect(r, th.colors.panel);
        cx.canvas
            .hline(r.x, r.right(), r.bottom() - 1.0, th.colors.border);
        for (i, t) in self.tabs.iter().enumerate() {
            let tr = self.tab_rect(r, i, fs);
            let sel = i == self.selected;
            let hot = self.hover == Some(i);
            if sel {
                cx.canvas
                    .fill_rect(Rect::new(tr.x, tr.y, tr.w, tr.h - 1.0), th.colors.raised);
                cx.canvas.fill_rect(
                    Rect::new(tr.x, tr.bottom() - 3.0, tr.w, 3.0),
                    if cx.state.disabled {
                        th.colors.accent_dim
                    } else {
                        th.colors.accent
                    },
                );
            } else if hot {
                cx.canvas.fill_rect(
                    Rect::new(tr.x, tr.y, tr.w, tr.h - 1.0),
                    th.colors.raised.with_alpha(110),
                );
            }
            let col = if cx.state.disabled {
                th.colors.text_disabled
            } else if sel {
                th.colors.text
            } else if hot {
                th.colors.text
            } else {
                th.colors.text_secondary
            };
            cx.canvas.draw_text_in(
                tr,
                t,
                fs,
                if sel { Weight::Bold } else { Weight::Regular },
                col,
                HAlign::Center,
            );
            if sel && cx.state.focused && cx.state.focus_visible {
                focus_ring(cx.canvas, tr.deflate(yamaar_gfx::Insets::all(2.0)), 2.0, th);
            }
        }
    }
    crate::widget_any!();
}
