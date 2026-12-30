use yamaar_gfx::{Font, HAlign, Point, Rect, Size};

use crate::icons::Icon;
use crate::input::{Cursor, Key, MouseButton};
use crate::popup::MenuItem;
use crate::theme::{TextRole, Theme};
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::{control_surface, focus_ring};

/// A drop-down list. Emits `Selected(index)`.
pub struct Dropdown {
    items: Vec<String>,
    selected: usize,
    open: bool,
}

impl Dropdown {
    pub fn new(items: &[&str], selected: usize) -> Dropdown {
        Dropdown {
            items: items.iter().map(|s| s.to_string()).collect(),
            selected: selected.min(items.len().saturating_sub(1)),
            open: false,
        }
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn selected_text(&self) -> &str {
        self.items.get(self.selected).map_or("", |s| s.as_str())
    }
    pub fn set_selected(&mut self, i: usize) {
        if i < self.items.len() {
            self.selected = i;
        }
    }
    fn open_menu(&mut self, cx: &mut EventCtx) {
        if self.items.is_empty() {
            return;
        }
        let items: Vec<MenuItem> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, s)| MenuItem::new(i as u32, s))
            .collect();
        let r = cx.rect;
        cx.open_menu(items, r, r.w, Some(self.selected));
        self.open = true;
        cx.repaint();
    }
    fn step(&mut self, cx: &mut EventCtx, d: i32) {
        let n = self.items.len() as i32;
        let i = (self.selected as i32 + d).clamp(0, n - 1) as usize;
        if i != self.selected {
            self.selected = i;
            cx.emit(ActionKind::Selected(i));
            cx.repaint();
        }
    }
}

impl Widget for Dropdown {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let (fs, _) = theme.text_style(TextRole::Body);
        let w = self
            .items
            .iter()
            .map(|s| Font::global().measure(s, fs).ceil())
            .fold(0.0, f32::max);
        Size::new(w + 14.0 + 26.0, theme.metrics.control_height)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::Hand
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        match e {
            WidgetEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                self.open_menu(cx);
                true
            }
            WidgetEvent::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } => {
                self.open_menu(cx);
                true
            }
            WidgetEvent::KeyDown { key: Key::Down, .. } => {
                self.step(cx, 1);
                true
            }
            WidgetEvent::KeyDown { key: Key::Up, .. } => {
                self.step(cx, -1);
                true
            }
            WidgetEvent::MouseEnter
            | WidgetEvent::MouseLeave
            | WidgetEvent::FocusGained
            | WidgetEvent::FocusLost => {
                cx.repaint();
                false
            }
            _ => false,
        }
    }
    fn popup_result(&mut self, cx: &mut EventCtx, choice: Option<usize>) {
        self.open = false;
        if let Some(i) = choice {
            self.selected = i;
        }
        cx.repaint();
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let th = cx.theme;
        let mut st = cx.state;
        st.pressed = self.open;
        let fill = th.control_fill(&st);
        let rad = th.metrics.radius_md;
        control_surface(cx.canvas, r, rad, fill, th.border_color(&st), false, th);
        if st.focused && st.focus_visible {
            focus_ring(cx.canvas, r, rad, th);
        }
        let (fs, _) = th.text_style(TextRole::Body);
        cx.canvas.draw_text_in(
            Rect::new(r.x + 9.0, r.y, r.w - 30.0, r.h),
            self.selected_text(),
            fs,
            yamaar_gfx::Weight::Regular,
            th.text_color(&st),
            HAlign::Left,
        );
        Icon::ChevronDown.draw(
            cx.canvas,
            Rect::new(r.right() - 20.0, r.y + (r.h - 12.0) * 0.5, 12.0, 12.0),
            if st.disabled {
                th.colors.text_disabled
            } else {
                th.colors.text_secondary
            },
        );
    }
    crate::widget_any!();
}
