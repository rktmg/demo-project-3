use std::f32::consts::PI;

use yamaar_gfx::{Color, Point, Rect, Size};

use crate::input::{Cursor, Key, MouseButton};
use crate::theme::Theme;
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::focus_ring;

/// Rotary control: drag vertically (Shift = fine), wheel, arrow keys, double-click resets.
pub struct Knob {
    min: f32,
    max: f32,
    value: f32,
    default: f32,
    bipolar: bool,
    size: f32,
    drag_y: f32,
    drag_val: f32,
    dragging: bool,
    fine: bool,
    color: Option<Color>,
}

const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

impl Knob {
    pub fn new(min: f32, max: f32, value: f32) -> Knob {
        let v = value.clamp(min, max);
        Knob {
            min,
            max,
            value: v,
            default: v,
            bipolar: false,
            size: 40.0,
            drag_y: 0.0,
            drag_val: 0.0,
            dragging: false,
            fine: false,
            color: None,
        }
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }
    pub fn default_value(mut self, v: f32) -> Self {
        self.default = v.clamp(self.min, self.max);
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn value(&self) -> f32 {
        self.value
    }
    pub fn set_value(&mut self, v: f32) {
        self.value = v.clamp(self.min, self.max);
    }
    fn norm(&self) -> f32 {
        if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.0
        }
    }
    fn commit(&mut self, cx: &mut EventCtx, v: f32) {
        let q = v.clamp(self.min, self.max);
        if (q - self.value).abs() > f32::EPSILON {
            self.value = q;
            cx.emit(ActionKind::ValueChanged(q));
            cx.repaint();
        }
    }
}

impl Widget for Knob {
    fn preferred_size(&self, _t: &Theme) -> Size {
        Size::new(self.size, self.size)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::Move
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        match e {
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
            } => {
                if *clicks >= 2 {
                    let d = self.default;
                    self.commit(cx, d);
                    return true;
                }
                cx.capture_mouse();
                self.dragging = true;
                self.drag_y = pos.y;
                self.drag_val = self.value;
                self.fine = cx.mods().shift;
                cx.repaint();
                true
            }
            WidgetEvent::MouseMove { pos } if self.dragging => {
                let fine = cx.mods().shift;
                if fine != self.fine {
                    // Re-anchor so toggling Shift mid-drag does not jump.
                    self.fine = fine;
                    self.drag_y = pos.y;
                    self.drag_val = self.value;
                }
                let per_px = (self.max - self.min) / if fine { 1000.0 } else { 150.0 };
                let v = self.drag_val + (self.drag_y - pos.y) * per_px;
                self.commit(cx, v);
                true
            }
            WidgetEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                self.dragging = false;
                cx.release_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::Wheel { dy, .. } => {
                let unit = (self.max - self.min) * if cx.mods().shift { 0.002 } else { 0.02 };
                let v = self.value + dy * unit;
                self.commit(cx, v);
                true
            }
            WidgetEvent::KeyDown { key, mods } => {
                let unit = (self.max - self.min) * if mods.shift { 0.002 } else { 0.01 };
                let v = match key {
                    Key::Left | Key::Down => self.value - unit,
                    Key::Right | Key::Up => self.value + unit,
                    Key::Home => self.min,
                    Key::End => self.max,
                    _ => return false,
                };
                self.commit(cx, v);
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
        let accent = if st.disabled {
            th.colors.accent_dim
        } else {
            self.color.unwrap_or(th.colors.accent)
        };
        let d = r.w.min(r.h);
        let c = Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5);
        let ring_r = d * 0.5 - 3.0;
        let body_r = ring_r - 5.0;
        let t = self.norm();
        // Track and value arc.
        cx.canvas
            .stroke_arc(c, ring_r, START, START + SWEEP, 3.0, th.colors.inset);
        let (a0, a1) = if self.bipolar {
            (START + SWEEP * 0.5, START + SWEEP * t)
        } else {
            (START, START + SWEEP * t)
        };
        if (a1 - a0).abs() > 0.01 {
            cx.canvas
                .stroke_arc(c, ring_r, a0.min(a1), a0.max(a1), 3.0, accent);
        }
        // Body.
        cx.canvas.draw_shadow(
            Rect::new(c.x - body_r, c.y - body_r, body_r * 2.0, body_r * 2.0),
            body_r,
            yamaar_gfx::Shadow {
                dx: 0.0,
                dy: 2.0,
                blur: 5.0,
                spread: 0.0,
                color: th.colors.shadow,
            },
        );
        let base = if st.disabled {
            th.colors.control_disabled
        } else if st.hovered || st.pressed {
            th.colors.control_hover
        } else {
            th.colors.control
        };
        cx.canvas.fill_circle(c, body_r, base.darken(0.3));
        cx.canvas
            .fill_circle(Point::new(c.x, c.y - 0.6), body_r - 1.0, base.lighten(0.08));
        cx.canvas
            .stroke_circle(c, body_r, 1.0, th.border_color(&st));
        // Indicator.
        let a = START + SWEEP * t;
        let p0 = Point::new(c.x + a.cos() * body_r * 0.35, c.y + a.sin() * body_r * 0.35);
        let p1 = Point::new(
            c.x + a.cos() * (body_r - 2.0),
            c.y + a.sin() * (body_r - 2.0),
        );
        cx.canvas.draw_line(
            p0,
            p1,
            2.0,
            if st.disabled {
                th.colors.text_disabled
            } else {
                th.colors.text
            },
        );
        if st.focused && st.focus_visible {
            focus_ring(
                cx.canvas,
                Rect::new(c.x - body_r, c.y - body_r, body_r * 2.0, body_r * 2.0),
                body_r,
                th,
            );
        }
    }
    crate::widget_any!();
}
