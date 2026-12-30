//! The widget trait and the contexts widgets receive while painting and handling events.

use std::any::Any;

use yamaar_gfx::{Canvas, Insets, Point, Rect, Size};

use crate::input::{Cursor, Key, Modifiers, MouseButton};
use crate::layout::FlexConfig;
use crate::popup::{MenuItem, Popup};
use crate::theme::{Theme, WidgetState};
use crate::ui::{Action, ActionKind, Shared};

/// Handle to a widget in a [`crate::Ui`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId(pub(crate) usize);

/// How a widget arranges its children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrange {
    Leaf,
    Flex(FlexConfig),
    Stack(Insets),
    /// Single scrolled child. `bar` is the scrollbar thickness reserved when content overflows.
    Scroll {
        horizontal: bool,
        vertical: bool,
        offset: Point,
        bar: f32,
    },
    /// Two children separated by a divider. `first` is the first child's length along the split axis.
    Split {
        row: bool,
        first: f32,
        thickness: f32,
    },
}

/// Events delivered to a widget (positions are absolute logical pixels).
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEvent {
    MouseEnter,
    MouseLeave,
    MouseMove {
        pos: Point,
    },
    MouseDown {
        pos: Point,
        button: MouseButton,
        clicks: u8,
    },
    MouseUp {
        pos: Point,
        button: MouseButton,
    },
    Wheel {
        pos: Point,
        dx: f32,
        dy: f32,
    },
    KeyDown {
        key: Key,
        mods: Modifiers,
    },
    Text(char),
    FocusGained,
    FocusLost,
}

pub struct PaintCtx<'a> {
    pub canvas: &'a mut Canvas,
    pub theme: &'a Theme,
    pub state: WidgetState,
    pub time_ms: f64,
    pub id: WidgetId,
}

pub struct EventCtx<'a> {
    pub(crate) shared: &'a mut Shared,
    pub id: WidgetId,
    /// The widget's absolute rectangle.
    pub rect: Rect,
}

impl<'a> EventCtx<'a> {
    pub fn theme(&self) -> &Theme {
        &self.shared.theme
    }
    pub fn mods(&self) -> Modifiers {
        self.shared.mods
    }
    pub fn time_ms(&self) -> f64 {
        self.shared.time_ms
    }
    /// Report something the application should react to.
    pub fn emit(&mut self, kind: ActionKind) {
        self.shared.actions.push(Action {
            widget: self.id,
            kind,
        });
    }
    pub fn repaint(&mut self) {
        let r = self.rect;
        self.shared.invalidate(r);
    }
    pub fn repaint_rect(&mut self, r: Rect) {
        self.shared.invalidate(r);
    }
    /// The widget's preferred size or children changed.
    pub fn relayout(&mut self) {
        self.shared.needs_layout = true;
    }
    /// Receive all mouse events until [`EventCtx::release_mouse`] (or button release).
    pub fn capture_mouse(&mut self) {
        self.shared.capture = Some(self.id);
    }
    pub fn release_mouse(&mut self) {
        if self.shared.capture == Some(self.id) {
            self.shared.capture = None;
        }
    }
    pub fn request_focus(&mut self) {
        self.shared.pending_focus = Some(Some(self.id));
    }
    pub fn is_focused(&self) -> bool {
        self.shared.focus == Some(self.id)
    }
    pub fn clipboard(&self) -> &str {
        &self.shared.clipboard
    }
    pub fn set_clipboard(&mut self, s: &str) {
        self.shared.clipboard.clear();
        self.shared.clipboard.push_str(s);
    }
    /// Open a popup menu owned by this widget; the owner's `popup_result` is called with the chosen index.
    pub fn open_menu(
        &mut self,
        items: Vec<MenuItem>,
        anchor: Rect,
        min_width: f32,
        selected: Option<usize>,
    ) {
        let p = Popup::below(
            &self.shared.theme,
            self.id,
            items,
            anchor,
            min_width,
            selected,
            self.shared.size,
            true,
        );
        self.shared.show_popup(p);
    }
    pub fn set_cursor(&mut self, c: Cursor) {
        self.shared.cursor = c;
    }
}

/// Implemented by every widget. Containers are widgets whose [`Widget::arrange`] is not `Leaf`.
pub trait Widget: Any {
    fn arrange(&self, _avail: Size) -> Arrange {
        Arrange::Leaf
    }
    /// Intrinsic size of the content (excluding the layout margin).
    fn preferred_size(&self, _theme: &Theme) -> Size {
        Size::new(0.0, 0.0)
    }
    /// Draw the widget itself (before its children).
    fn paint(&self, _cx: &mut PaintCtx, _r: Rect) {}
    /// Draw on top of the children (scroll bars, overlays).
    fn paint_over(&self, _cx: &mut PaintCtx, _r: Rect) {}
    /// Handle an event; return `true` if it was consumed (otherwise it bubbles to the parent).
    fn event(&mut self, _cx: &mut EventCtx, _e: &WidgetEvent) -> bool {
        false
    }
    fn focusable(&self) -> bool {
        false
    }
    fn cursor(&self, _pos: Point, _r: Rect) -> Cursor {
        Cursor::Arrow
    }
    fn clips_children(&self) -> bool {
        false
    }
    /// Called after layout for scroll containers.
    fn set_scroll_extents(&mut self, _content: Size, _viewport: Rect) {}
    /// A popup opened by this widget closed (`None` = dismissed).
    fn popup_result(&mut self, _cx: &mut EventCtx, _choice: Option<usize>) {}
    /// Wants periodic repaints while focused (caret blink).
    fn wants_ticks(&self) -> bool {
        false
    }
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Implements `as_any` / `as_any_mut` inside an `impl Widget for T` block.
#[macro_export]
macro_rules! widget_any {
    () => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}
