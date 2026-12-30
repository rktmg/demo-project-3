use yamaar_gfx::{Canvas, Point, Rect, Size};

use crate::input::Cursor;
use crate::theme::{Theme, WidgetState};
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

type PaintFn = Box<dyn Fn(&mut Canvas, Rect, &Theme, &WidgetState, f64)>;
type EventFn = Box<dyn FnMut(&mut EventCtx, &WidgetEvent) -> bool>;

/// A custom drawing surface: the application supplies a paint closure (and optionally an event closure). Used for the
/// timeline, piano roll, meters, waveform views, … It is clipped to its rectangle.
pub struct DrawingSurface {
    paint_fn: PaintFn,
    event_fn: Option<EventFn>,
    pref: Size,
    focusable: bool,
    cursor: Cursor,
}

impl DrawingSurface {
    /// `paint(canvas, rect, theme, state, time_ms)`.
    pub fn new(
        paint: impl Fn(&mut Canvas, Rect, &Theme, &WidgetState, f64) + 'static,
    ) -> DrawingSurface {
        DrawingSurface {
            paint_fn: Box::new(paint),
            event_fn: None,
            pref: Size::new(0.0, 0.0),
            focusable: false,
            cursor: Cursor::Arrow,
        }
    }
    pub fn on_event(
        mut self,
        f: impl FnMut(&mut EventCtx, &WidgetEvent) -> bool + 'static,
    ) -> Self {
        self.event_fn = Some(Box::new(f));
        self
    }
    pub fn preferred(mut self, w: f32, h: f32) -> Self {
        self.pref = Size::new(w, h);
        self
    }
    pub fn focusable(mut self, f: bool) -> Self {
        self.focusable = f;
        self
    }
    pub fn cursor(mut self, c: Cursor) -> Self {
        self.cursor = c;
        self
    }
}

impl Widget for DrawingSurface {
    fn preferred_size(&self, _t: &Theme) -> Size {
        self.pref
    }
    fn focusable(&self) -> bool {
        self.focusable
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        self.cursor
    }
    fn clips_children(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        match &mut self.event_fn {
            Some(f) => f(cx, e),
            None => false,
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        cx.canvas.save();
        cx.canvas.clip_rect(r);
        (self.paint_fn)(cx.canvas, r, cx.theme, &cx.state, cx.time_ms);
        cx.canvas.restore();
    }
    crate::widget_any!();
}
