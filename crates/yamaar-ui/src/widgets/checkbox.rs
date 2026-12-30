use yamaar_gfx::{Font, HAlign, Point, Rect, Size, Weight};

use crate::icons::Icon;
use crate::input::{Cursor, Key, MouseButton};
use crate::theme::{TextRole, Theme};
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::focus_ring;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckboxStyle {
    Box,
    /// A sliding on/off switch.
    Switch,
}

pub struct Checkbox {
    label: String,
    checked: bool,
    style: CheckboxStyle,
}

impl Checkbox {
    pub fn new(label: &str, checked: bool) -> Checkbox {
        Checkbox {
            label: label.to_string(),
            checked,
            style: CheckboxStyle::Box,
        }
    }
    pub fn switch(label: &str, checked: bool) -> Checkbox {
        Checkbox {
            label: label.to_string(),
            checked,
            style: CheckboxStyle::Switch,
        }
    }
    pub fn is_checked(&self) -> bool {
        self.checked
    }
    pub fn set_checked(&mut self, c: bool) {
        self.checked = c;
    }
    fn indicator_size(&self) -> Size {
        match self.style {
            CheckboxStyle::Box => Size::new(16.0, 16.0),
            CheckboxStyle::Switch => Size::new(30.0, 16.0),
        }
    }
    fn toggle(&mut self, cx: &mut EventCtx) {
        self.checked = !self.checked;
        cx.emit(ActionKind::Toggled(self.checked));
        cx.repaint();
    }
}

impl Widget for Checkbox {
    fn preferred_size(&self, theme: &Theme) -> Size {
        let (fs, _) = theme.text_style(TextRole::Body);
        let ind = self.indicator_size();
        let tw = if self.label.is_empty() {
            0.0
        } else {
            Font::global().measure(&self.label, fs).ceil() + 8.0
        };
        Size::new(ind.w + tw, theme.metrics.control_height_sm.max(ind.h))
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
                true
            }
            WidgetEvent::MouseUp {
                pos,
                button: MouseButton::Left,
            } => {
                cx.release_mouse();
                if cx.rect.contains(*pos) {
                    self.toggle(cx);
                }
                true
            }
            WidgetEvent::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } => {
                self.toggle(cx);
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
        let ind = self.indicator_size();
        let b = Rect::new(r.x, r.y + (r.h - ind.h) * 0.5, ind.w, ind.h);
        match self.style {
            CheckboxStyle::Box => {
                let rad = th.metrics.radius_sm;
                if self.checked {
                    let fill = th.accent_fill(&st);
                    cx.canvas.fill_rounded_rect_gradient(b, rad, fill.0, fill.1);
                    Icon::Check.draw(
                        cx.canvas,
                        b.deflate(yamaar_gfx::Insets::all(2.0)),
                        if st.disabled {
                            th.colors.text_disabled
                        } else {
                            th.colors.text_on_accent
                        },
                    );
                } else {
                    cx.canvas.fill_rounded_rect(
                        b,
                        rad,
                        if st.disabled {
                            th.colors.control_disabled
                        } else {
                            th.colors.inset
                        },
                    );
                    cx.canvas.stroke_rounded_rect(
                        b,
                        rad,
                        1.0,
                        th.border_color(&st)
                            .lighten(if st.hovered { 0.1 } else { 0.0 }),
                    );
                }
                if st.focused && st.focus_visible {
                    focus_ring(cx.canvas, b, rad, th);
                }
            }
            CheckboxStyle::Switch => {
                let rad = b.h * 0.5;
                let track = if self.checked {
                    if st.disabled {
                        th.colors.accent_dim
                    } else {
                        th.colors.accent
                    }
                } else {
                    th.colors.inset
                };
                cx.canvas.fill_rounded_rect(b, rad, track);
                cx.canvas.stroke_rounded_rect(
                    b,
                    rad,
                    1.0,
                    if self.checked {
                        th.colors.accent_pressed
                    } else {
                        th.border_color(&st)
                    },
                );
                let kx = if self.checked {
                    b.right() - rad
                } else {
                    b.x + rad
                };
                cx.canvas.fill_circle(
                    Point::new(kx, b.y + rad),
                    rad - 2.5,
                    if st.disabled {
                        th.colors.text_disabled
                    } else if self.checked {
                        th.colors.text_on_accent
                    } else {
                        th.colors.text
                    },
                );
                if st.focused && st.focus_visible {
                    focus_ring(cx.canvas, b, rad, th);
                }
            }
        }
        if !self.label.is_empty() {
            let (fs, _) = th.text_style(TextRole::Body);
            cx.canvas.draw_text_in(
                Rect::new(b.right() + 8.0, r.y, r.w - ind.w - 8.0, r.h),
                &self.label,
                fs,
                Weight::Regular,
                th.text_color(&st),
                HAlign::Left,
            );
        }
    }
    crate::widget_any!();
}
