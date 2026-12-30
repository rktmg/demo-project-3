use yamaar_gfx::{Point, Rect, Size};

use crate::input::{Cursor, MouseButton};
use crate::theme::Theme;
use crate::ui::ActionKind;
use crate::widget::{Arrange, EventCtx, PaintCtx, Widget, WidgetEvent};

const MIN_THUMB: f32 = 24.0;
/// Pixels scrolled per wheel notch.
const WHEEL_PX: f32 = 48.0;

/// Thumb rectangle inside `track` for the given content/viewport/offset.
fn thumb_rect(track: Rect, vertical: bool, offset: f32, content: f32, viewport: f32) -> Rect {
    let len = if vertical { track.h } else { track.w };
    let max_off = (content - viewport).max(0.0);
    let thumb = if content > 0.0 {
        (len * viewport / content).clamp(MIN_THUMB.min(len), len)
    } else {
        len
    };
    let t = if max_off > 0.0 {
        (offset / max_off).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pos = (len - thumb) * t;
    if vertical {
        Rect::new(track.x, track.y + pos, track.w, thumb)
    } else {
        Rect::new(track.x + pos, track.y, thumb, track.h)
    }
}

fn paint_bar(cx: &mut PaintCtx, track: Rect, thumb: Rect, hot: bool, vertical: bool) {
    let th = cx.theme;
    cx.canvas.fill_rect(track, th.colors.inset.with_alpha(160));
    let inset = if vertical {
        Rect::new(
            thumb.x + 2.0,
            thumb.y + 1.0,
            (thumb.w - 4.0).max(2.0),
            (thumb.h - 2.0).max(2.0),
        )
    } else {
        Rect::new(
            thumb.x + 1.0,
            thumb.y + 2.0,
            (thumb.w - 2.0).max(2.0),
            (thumb.h - 4.0).max(2.0),
        )
    };
    let c = if hot {
        th.colors.control_hover.lighten(0.2)
    } else {
        th.colors.control.lighten(0.12)
    };
    cx.canvas.fill_rounded_rect(inset, 3.0, c);
}

/// Standalone scrollbar. `value` is the scroll offset in content units.
pub struct Scrollbar {
    vertical: bool,
    content: f32,
    viewport: f32,
    offset: f32,
    grab: Option<f32>,
}

impl Scrollbar {
    pub fn vertical(content: f32, viewport: f32) -> Scrollbar {
        Scrollbar {
            vertical: true,
            content,
            viewport,
            offset: 0.0,
            grab: None,
        }
    }
    pub fn horizontal(content: f32, viewport: f32) -> Scrollbar {
        Scrollbar {
            vertical: false,
            ..Scrollbar::vertical(content, viewport)
        }
    }
    pub fn offset(&self) -> f32 {
        self.offset
    }
    pub fn set_offset(&mut self, o: f32) {
        self.offset = o.clamp(0.0, (self.content - self.viewport).max(0.0));
    }
    pub fn set_extents(&mut self, content: f32, viewport: f32) {
        self.content = content;
        self.viewport = viewport;
        self.set_offset(self.offset);
    }
    fn set_and_emit(&mut self, cx: &mut EventCtx, o: f32) {
        let before = self.offset;
        self.set_offset(o);
        if (self.offset - before).abs() > f32::EPSILON {
            cx.emit(ActionKind::ValueChanged(self.offset));
            cx.repaint();
        }
    }
}

impl Widget for Scrollbar {
    fn preferred_size(&self, theme: &Theme) -> Size {
        if self.vertical {
            Size::new(theme.metrics.scrollbar, 40.0)
        } else {
            Size::new(40.0, theme.metrics.scrollbar)
        }
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let r = cx.rect;
        let len = if self.vertical { r.h } else { r.w };
        match e {
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let th = thumb_rect(r, self.vertical, self.offset, self.content, self.viewport);
                if th.contains(*pos) {
                    self.grab = Some(if self.vertical {
                        pos.y - th.y
                    } else {
                        pos.x - th.x
                    });
                    cx.capture_mouse();
                } else {
                    let before = if self.vertical {
                        pos.y < th.y
                    } else {
                        pos.x < th.x
                    };
                    let page = self.viewport * 0.9;
                    let o = if before {
                        self.offset - page
                    } else {
                        self.offset + page
                    };
                    self.set_and_emit(cx, o);
                }
                true
            }
            WidgetEvent::MouseMove { pos } if self.grab.is_some() => {
                let th = thumb_rect(r, self.vertical, self.offset, self.content, self.viewport);
                let thumb_len = if self.vertical { th.h } else { th.w };
                let grab = self.grab.unwrap_or(0.0);
                let p = if self.vertical {
                    pos.y - r.y - grab
                } else {
                    pos.x - r.x - grab
                };
                let t = if len > thumb_len {
                    (p / (len - thumb_len)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let o = t * (self.content - self.viewport).max(0.0);
                self.set_and_emit(cx, o);
                true
            }
            WidgetEvent::MouseUp { .. } => {
                self.grab = None;
                cx.release_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::Wheel { dx, dy, .. } => {
                let d = if self.vertical {
                    *dy
                } else if *dx != 0.0 {
                    *dx
                } else {
                    *dy
                };
                let o = self.offset + d * WHEEL_PX;
                self.set_and_emit(cx, o);
                true
            }
            WidgetEvent::MouseEnter | WidgetEvent::MouseLeave => {
                cx.repaint();
                false
            }
            _ => false,
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        if self.content <= self.viewport {
            cx.canvas
                .fill_rect(r, cx.theme.colors.inset.with_alpha(100));
            return;
        }
        let th = thumb_rect(r, self.vertical, self.offset, self.content, self.viewport);
        paint_bar(
            cx,
            r,
            th,
            cx.state.hovered || cx.state.pressed,
            self.vertical,
        );
    }
    crate::widget_any!();
}

/// A container with one child that can be scrolled with wheel/trackpad or its scroll bars.
pub struct ScrollView {
    horizontal: bool,
    vertical: bool,
    offset: Point,
    content: Size,
    viewport: Rect,
    bar: f32,
    grab: Option<(bool, f32)>, // (vertical bar?, grab offset inside thumb)
    hot_bar: Option<bool>,
}

impl ScrollView {
    pub fn vertical() -> ScrollView {
        ScrollView {
            horizontal: false,
            vertical: true,
            offset: Point::default(),
            content: Size::default(),
            viewport: Rect::ZERO,
            bar: 10.0,
            grab: None,
            hot_bar: None,
        }
    }
    pub fn horizontal() -> ScrollView {
        ScrollView {
            horizontal: true,
            vertical: false,
            ..ScrollView::vertical()
        }
    }
    pub fn both() -> ScrollView {
        ScrollView {
            horizontal: true,
            vertical: true,
            ..ScrollView::vertical()
        }
    }
    pub fn offset(&self) -> Point {
        self.offset
    }
    pub fn set_offset(&mut self, x: f32, y: f32) {
        self.offset = Point::new(x, y);
        self.clamp();
    }
    pub fn content_size(&self) -> Size {
        self.content
    }
    pub fn viewport(&self) -> Rect {
        self.viewport
    }
    fn clamp(&mut self) {
        let mx = (self.content.w - self.viewport.w).max(0.0);
        let my = (self.content.h - self.viewport.h).max(0.0);
        self.offset.x = self.offset.x.clamp(0.0, mx);
        self.offset.y = self.offset.y.clamp(0.0, my);
    }
    fn vbar(&self, r: Rect) -> Option<Rect> {
        (self.vertical && self.content.h > self.viewport.h + 0.5).then(|| {
            Rect::new(
                self.viewport.right(),
                r.y,
                (r.right() - self.viewport.right()).max(0.0),
                self.viewport.h,
            )
        })
    }
    fn hbar(&self, r: Rect) -> Option<Rect> {
        (self.horizontal && self.content.w > self.viewport.w + 0.5).then(|| {
            Rect::new(
                r.x,
                self.viewport.bottom(),
                self.viewport.w,
                (r.bottom() - self.viewport.bottom()).max(0.0),
            )
        })
    }
}

impl Widget for ScrollView {
    fn arrange(&self, _avail: Size) -> Arrange {
        Arrange::Scroll {
            horizontal: self.horizontal,
            vertical: self.vertical,
            offset: self.offset,
            bar: self.bar,
        }
    }
    fn clips_children(&self) -> bool {
        true
    }
    fn set_scroll_extents(&mut self, content: Size, viewport: Rect) {
        self.content = content;
        self.viewport = viewport;
        self.clamp();
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::Arrow
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let r = cx.rect;
        match e {
            WidgetEvent::Wheel { dx, dy, .. } => {
                let before = self.offset;
                let shift = cx.mods().shift;
                if self.vertical && !(shift && self.horizontal) {
                    self.offset.y += dy * WHEEL_PX;
                }
                if self.horizontal {
                    let h = if shift && !self.vertical {
                        *dy
                    } else if shift {
                        *dy
                    } else {
                        *dx
                    };
                    self.offset.x += h * WHEEL_PX;
                }
                self.clamp();
                if self.offset != before {
                    cx.relayout();
                    cx.repaint();
                    return true;
                }
                false
            }
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(vb) = self.vbar(r) {
                    if vb.contains(*pos) {
                        let th =
                            thumb_rect(vb, true, self.offset.y, self.content.h, self.viewport.h);
                        if th.contains(*pos) {
                            self.grab = Some((true, pos.y - th.y));
                            cx.capture_mouse();
                        } else {
                            let page = self.viewport.h * 0.9;
                            self.offset.y += if pos.y < th.y { -page } else { page };
                            self.clamp();
                            cx.relayout();
                        }
                        cx.repaint();
                        return true;
                    }
                }
                if let Some(hb) = self.hbar(r) {
                    if hb.contains(*pos) {
                        let th =
                            thumb_rect(hb, false, self.offset.x, self.content.w, self.viewport.w);
                        if th.contains(*pos) {
                            self.grab = Some((false, pos.x - th.x));
                            cx.capture_mouse();
                        } else {
                            let page = self.viewport.w * 0.9;
                            self.offset.x += if pos.x < th.x { -page } else { page };
                            self.clamp();
                            cx.relayout();
                        }
                        cx.repaint();
                        return true;
                    }
                }
                false
            }
            WidgetEvent::MouseMove { pos } => {
                if let Some((vertical, grab)) = self.grab {
                    if vertical {
                        if let Some(vb) = self.vbar(r) {
                            let th = thumb_rect(
                                vb,
                                true,
                                self.offset.y,
                                self.content.h,
                                self.viewport.h,
                            );
                            let span = (vb.h - th.h).max(1.0);
                            let t = ((pos.y - vb.y - grab) / span).clamp(0.0, 1.0);
                            self.offset.y = t * (self.content.h - self.viewport.h).max(0.0);
                        }
                    } else if let Some(hb) = self.hbar(r) {
                        let th =
                            thumb_rect(hb, false, self.offset.x, self.content.w, self.viewport.w);
                        let span = (hb.w - th.w).max(1.0);
                        let t = ((pos.x - hb.x - grab) / span).clamp(0.0, 1.0);
                        self.offset.x = t * (self.content.w - self.viewport.w).max(0.0);
                    }
                    self.clamp();
                    cx.relayout();
                    cx.repaint();
                    return true;
                }
                let hot = if self.vbar(r).is_some_and(|b| b.contains(*pos)) {
                    Some(true)
                } else if self.hbar(r).is_some_and(|b| b.contains(*pos)) {
                    Some(false)
                } else {
                    None
                };
                if hot != self.hot_bar {
                    self.hot_bar = hot;
                    cx.repaint();
                }
                false
            }
            WidgetEvent::MouseUp { .. } if self.grab.is_some() => {
                self.grab = None;
                cx.release_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::MouseLeave => {
                if self.hot_bar.take().is_some() {
                    cx.repaint();
                }
                false
            }
            _ => false,
        }
    }
    fn paint_over(&self, cx: &mut PaintCtx, r: Rect) {
        if let Some(vb) = self.vbar(r) {
            let th = thumb_rect(vb, true, self.offset.y, self.content.h, self.viewport.h);
            paint_bar(
                cx,
                vb,
                th,
                self.hot_bar == Some(true) || matches!(self.grab, Some((true, _))),
                true,
            );
        }
        if let Some(hb) = self.hbar(r) {
            let th = thumb_rect(hb, false, self.offset.x, self.content.w, self.viewport.w);
            paint_bar(
                cx,
                hb,
                th,
                self.hot_bar == Some(false) || matches!(self.grab, Some((false, _))),
                false,
            );
        }
    }
    crate::widget_any!();
}
