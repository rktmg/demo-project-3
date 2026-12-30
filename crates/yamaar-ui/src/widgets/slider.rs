use yamaar_gfx::{Color, Point, Rect, Size};

use crate::input::{Cursor, Key, MouseButton};
use crate::theme::Theme;
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::focus_ring;

/// Horizontal or vertical slider with optional step, bipolar fill and double-click-to-reset.
pub struct Slider {
    min: f32,
    max: f32,
    value: f32,
    default: f32,
    step: Option<f32>,
    vertical: bool,
    bipolar: bool,
    // drag anchor (fine mode when Shift is held)
    anchor_pos: f32,
    anchor_val: f32,
    anchor_fine: bool,
    dragging: bool,
    color: Option<Color>,
}

const THUMB: f32 = 7.0; // thumb radius

impl Slider {
    pub fn horizontal(min: f32, max: f32, value: f32) -> Slider {
        Slider {
            min,
            max,
            value: value.clamp(min, max),
            default: value.clamp(min, max),
            step: None,
            vertical: false,
            bipolar: false,
            anchor_pos: 0.0,
            anchor_val: 0.0,
            anchor_fine: false,
            dragging: false,
            color: None,
        }
    }
    pub fn vertical(min: f32, max: f32, value: f32) -> Slider {
        Slider {
            vertical: true,
            ..Slider::horizontal(min, max, value)
        }
    }
    pub fn step(mut self, s: f32) -> Self {
        self.step = Some(s);
        self
    }
    pub fn default_value(mut self, v: f32) -> Self {
        self.default = v.clamp(self.min, self.max);
        self
    }
    /// Fill from the centre (for pan-like values).
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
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
        self.value = self.quantize(v);
    }
    pub fn range(&self) -> (f32, f32) {
        (self.min, self.max)
    }
    fn quantize(&self, v: f32) -> f32 {
        let v = v.clamp(self.min, self.max);
        match self.step {
            Some(s) if s > 0.0 => {
                (self.min + ((v - self.min) / s).round() * s).clamp(self.min, self.max)
            }
            _ => v,
        }
    }
    fn norm(&self) -> f32 {
        if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.0
        }
    }
    /// Main-axis coordinate range of the thumb centre.
    fn span(&self, r: Rect) -> (f32, f32) {
        if self.vertical {
            (r.bottom() - THUMB - 1.0, r.y + THUMB + 1.0) // bottom → top
        } else {
            (r.x + THUMB + 1.0, r.right() - THUMB - 1.0)
        }
    }
    fn pos_to_value(&self, r: Rect, p: Point) -> f32 {
        let (a, b) = self.span(r);
        let c = if self.vertical { p.y } else { p.x };
        let t = if (b - a).abs() > 1e-3 {
            ((c - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.min + t * (self.max - self.min)
    }
    fn thumb_center(&self, r: Rect) -> Point {
        let (a, b) = self.span(r);
        let c = a + (b - a) * self.norm();
        if self.vertical {
            Point::new(r.x + r.w * 0.5, c)
        } else {
            Point::new(c, r.y + r.h * 0.5)
        }
    }
    fn commit(&mut self, cx: &mut EventCtx, v: f32) {
        let q = self.quantize(v);
        if (q - self.value).abs() > f32::EPSILON {
            self.value = q;
            cx.emit(ActionKind::ValueChanged(q));
            cx.repaint();
        }
    }
}

impl Widget for Slider {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let t = theme.metrics.control_height_sm;
        if self.vertical {
            Size::new(t + 4.0, 100.0)
        } else {
            Size::new(100.0, t + 4.0)
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::Hand
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let r = cx.rect;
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
                let tc = self.thumb_center(r);
                let on_thumb =
                    (pos.x - tc.x).powi(2) + (pos.y - tc.y).powi(2) <= (THUMB + 3.0).powi(2);
                self.anchor_fine = cx.mods().shift;
                self.anchor_pos = if self.vertical { pos.y } else { pos.x };
                if on_thumb {
                    self.anchor_val = self.value;
                } else {
                    let v = self.pos_to_value(r, *pos);
                    self.commit(cx, v);
                    self.anchor_val = self.value;
                }
                cx.repaint();
                true
            }
            WidgetEvent::MouseMove { pos } if self.dragging => {
                let shift = cx.mods().shift;
                let c = if self.vertical { pos.y } else { pos.x };
                if shift != self.anchor_fine {
                    // Re-anchor so toggling Shift mid-drag does not jump.
                    self.anchor_fine = shift;
                    self.anchor_pos = c;
                    self.anchor_val = self.value;
                }
                let v = if shift {
                    let (a, b) = self.span(r);
                    let per_px = (self.max - self.min) / (b - a).abs().max(1.0);
                    let dir = if self.vertical { -1.0 } else { 1.0 };
                    self.anchor_val + (c - self.anchor_pos) * per_px * 0.1 * dir
                } else {
                    // absolute mapping, offset so grabbing the thumb off-centre does not jump
                    self.pos_to_value(r, *pos)
                };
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
                let range = self.max - self.min;
                let unit = self
                    .step
                    .unwrap_or(range * if cx.mods().shift { 0.002 } else { 0.02 });
                let v = self.value + dy * unit;
                self.commit(cx, v);
                true
            }
            WidgetEvent::KeyDown { key, mods } => {
                let range = self.max - self.min;
                let unit = self
                    .step
                    .unwrap_or(range * if mods.shift { 0.002 } else { 0.01 });
                let v = match key {
                    Key::Left | Key::Down => self.value - unit,
                    Key::Right | Key::Up => self.value + unit,
                    Key::PageDown => self.value - range * 0.1,
                    Key::PageUp => self.value + range * 0.1,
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
        let groove = 4.0;
        let tc = self.thumb_center(r);
        let (a, b) = self.span(r);
        let (track, fill) = if self.vertical {
            let x = r.x + (r.w - groove) * 0.5;
            let track = Rect::new(x, a.min(b) - THUMB, groove, (a - b).abs() + 2.0 * THUMB);
            let origin = if self.bipolar { (a + b) * 0.5 } else { a };
            let (y0, y1) = if tc.y < origin {
                (tc.y, origin)
            } else {
                (origin, tc.y)
            };
            (track, Rect::new(x, y0, groove, y1 - y0))
        } else {
            let y = r.y + (r.h - groove) * 0.5;
            let track = Rect::new(a - THUMB, y, (b - a) + 2.0 * THUMB, groove);
            let origin = if self.bipolar { (a + b) * 0.5 } else { a };
            let (x0, x1) = if tc.x < origin {
                (tc.x, origin)
            } else {
                (origin, tc.x)
            };
            (track, Rect::new(x0, y, x1 - x0, groove))
        };
        cx.canvas
            .fill_rounded_rect(track, groove * 0.5, th.colors.inset);
        cx.canvas
            .stroke_rounded_rect(track, groove * 0.5, 1.0, th.colors.border);
        if fill.w > 0.0 && fill.h > 0.0 {
            cx.canvas.fill_rounded_rect(fill, groove * 0.5, accent);
        }
        if self.bipolar {
            let m = (a + b) * 0.5;
            if self.vertical {
                cx.canvas.hline(
                    track.x - 3.0,
                    track.right() + 3.0,
                    m,
                    th.colors.border_strong,
                );
            } else {
                cx.canvas.vline(
                    m,
                    track.y - 3.0,
                    track.bottom() + 3.0,
                    th.colors.border_strong,
                );
            }
        }
        // Thumb with depth.
        let hot = st.pressed || st.hovered;
        cx.canvas.draw_shadow(
            Rect::new(tc.x - THUMB, tc.y - THUMB, THUMB * 2.0, THUMB * 2.0),
            THUMB,
            yamaar_gfx::Shadow {
                dx: 0.0,
                dy: 1.5,
                blur: 4.0,
                spread: 0.0,
                color: th.colors.shadow,
            },
        );
        let base = if st.disabled {
            th.colors.control_disabled
        } else if hot {
            th.colors.control_hover.lighten(0.1)
        } else {
            th.colors.control.lighten(0.15)
        };
        cx.canvas.fill_circle(tc, THUMB, base.darken(0.25));
        cx.canvas
            .fill_circle(Point::new(tc.x, tc.y - 0.5), THUMB - 1.0, base);
        cx.canvas
            .stroke_circle(tc, THUMB, 1.0, th.border_color(&st).lighten(0.15));
        if st.focused && st.focus_visible {
            focus_ring(
                cx.canvas,
                Rect::new(tc.x - THUMB, tc.y - THUMB, THUMB * 2.0, THUMB * 2.0),
                THUMB,
                th,
            );
        }
    }
    crate::widget_any!();
}
