use yamaar_gfx::{Color, Font, HAlign, Point, Rect, Size, Weight};

use crate::icons::Icon;
use crate::input::{Cursor, Key, MouseButton};
use crate::theme::{StateKind, TextRole, Theme};
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::{control_surface, focus_ring};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Normal,
    /// Accent-filled call-to-action.
    Primary,
    /// No background until hovered (toolbar buttons).
    Ghost,
    Danger,
}

/// Push button / icon button / toggle button.
pub struct Button {
    label: String,
    icon: Option<Icon>,
    icon_color: Option<Color>,
    style: ButtonStyle,
    toggle: bool,
    on: bool,
    left: bool,
}

impl Button {
    pub fn new(label: &str) -> Button {
        Button {
            label: label.to_string(),
            icon: None,
            icon_color: None,
            style: ButtonStyle::Normal,
            toggle: false,
            on: false,
            left: false,
        }
    }
    pub fn icon(icon: Icon) -> Button {
        Button {
            icon: Some(icon),
            ..Button::new("")
        }
    }
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn icon_color(mut self, c: Color) -> Self {
        self.icon_color = Some(c);
        self
    }
    pub fn style(mut self, s: ButtonStyle) -> Self {
        self.style = s;
        self
    }
    /// Make it a toggle button (latches on/off).
    pub fn toggle(mut self, on: bool) -> Self {
        self.toggle = true;
        self.on = on;
        self
    }
    /// Left-align the content (list rows) instead of centring it.
    pub fn left(mut self) -> Self {
        self.left = true;
        self
    }
    pub fn is_on(&self) -> bool {
        self.on
    }
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }
    pub fn set_label(&mut self, l: &str) {
        if self.label != l {
            self.label = l.to_string();
        }
    }
    fn click(&mut self, cx: &mut EventCtx) {
        if self.toggle {
            self.on = !self.on;
            cx.emit(ActionKind::Toggled(self.on));
        }
        cx.emit(ActionKind::Clicked);
        cx.repaint();
    }
}

impl Widget for Button {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let (fs, _) = theme.text_style(TextRole::Body);
        let h = theme.metrics.control_height;
        let mut w = 0.0;
        if self.icon.is_some() {
            w += 16.0;
        }
        if !self.label.is_empty() {
            if self.icon.is_some() {
                w += 6.0;
            }
            w += Font::global().measure(&self.label, fs).ceil();
        }
        let pad = if self.label.is_empty() { 8.0 } else { 14.0 };
        Size::new(
            (w + pad * 2.0).max(if self.label.is_empty() { h } else { 0.0 }),
            h,
        )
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
                cx.capture_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::MouseUp {
                pos,
                button: MouseButton::Left,
            } => {
                cx.release_mouse();
                if cx.rect.contains(*pos) {
                    self.click(cx);
                }
                cx.repaint();
                true
            }
            WidgetEvent::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } => {
                self.click(cx);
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
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let th = cx.theme;
        let st = cx.state;
        let radius = th.metrics.radius_md;
        let pressed = st.pressed && st.hovered;
        let mut st_eff = st;
        st_eff.pressed = pressed;
        let active = self.style == ButtonStyle::Primary || (self.toggle && self.on);
        let text_color = if active {
            let fill = th.accent_fill(&st_eff);
            control_surface(
                cx.canvas,
                r,
                radius,
                fill,
                th.colors.accent_pressed,
                pressed,
                th,
            );
            if st.disabled {
                th.colors.text_disabled
            } else {
                th.colors.text_on_accent
            }
        } else if self.style == ButtonStyle::Ghost {
            if matches!(st_eff.kind(), StateKind::Hover | StateKind::Pressed) {
                let fill = th.control_fill(&st_eff);
                control_surface(cx.canvas, r, radius, fill, th.colors.border, pressed, th);
            }
            th.text_color(&st)
        } else if self.style == ButtonStyle::Danger {
            let base = th.colors.danger;
            let fill = if pressed {
                (base.darken(0.25), base.darken(0.15))
            } else if st.hovered {
                (base.lighten(0.15), base)
            } else {
                (base, base.darken(0.15))
            };
            control_surface(cx.canvas, r, radius, fill, base.darken(0.3), pressed, th);
            th.colors.text_on_accent
        } else {
            let fill = th.control_fill(&st_eff);
            control_surface(
                cx.canvas,
                r,
                radius,
                fill,
                th.border_color(&st),
                pressed,
                th,
            );
            th.text_color(&st)
        };
        if st.focused && st.focus_visible {
            focus_ring(cx.canvas, r, radius, th);
        }
        let (fs, _) = th.text_style(TextRole::Body);
        let font = Font::global();
        let tw = if self.label.is_empty() {
            0.0
        } else {
            font.measure(&self.label, fs)
        };
        let iw = if self.icon.is_some() { 16.0 } else { 0.0 };
        let gap = if iw > 0.0 && tw > 0.0 { 6.0 } else { 0.0 };
        let total = iw + gap + tw;
        let mut x = if self.left {
            r.x + 10.0
        } else {
            r.x + (r.w - total) * 0.5
        };
        let off = if pressed { 1.0 } else { 0.0 };
        if let Some(icon) = self.icon {
            let ic = self
                .icon_color
                .filter(|_| !st.disabled && !active)
                .unwrap_or(text_color);
            icon.draw(
                cx.canvas,
                Rect::new(x, r.y + (r.h - iw) * 0.5 + off, iw, iw),
                ic,
            );
            x += iw + gap;
        }
        if tw > 0.0 {
            cx.canvas.draw_text_in(
                Rect::new(x, r.y + off, tw + 2.0, r.h),
                &self.label,
                fs,
                Weight::Regular,
                text_color,
                HAlign::Left,
            );
        }
    }
    crate::widget_any!();
}
