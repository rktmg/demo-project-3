//! The widget tree: ownership, layout, painting, event routing, focus, popups and tooltips.
//!
//! The tree is an arena (`Vec<Node>`) addressed by [`WidgetId`]. The UI is *retained*: widgets keep their own state and
//! report user actions through [`Action`]s that the application drains with [`Ui::take_actions`]. All coordinates are
//! logical pixels; the display scale only matters to the renderer and to the dirty-region conversion.

use yamaar_gfx::{Canvas, DirtyRegion, Font, HAlign, IRect, Point, Rect, Size, Weight};

use crate::input::{Cursor, Event, Key, Modifiers, MouseButton};
use crate::layout::{flex_preferred, solve_flex, solve_stack, Item, LayoutSpec};
use crate::popup::{MenuItem, Popup};
use crate::theme::{Theme, WidgetState};
use crate::widget::{Arrange, EventCtx, PaintCtx, Widget, WidgetEvent, WidgetId};

/// Tooltip delay of this toolkit, the DAW-wide one (`crate::tooltip::DELAY_SECS`), in its millisecond clock.
const TIP_DELAY_MS: f64 = crate::tooltip::DELAY_SECS * 1000.0;

/// Something a widget wants the application to know.
#[derive(Clone, Debug, PartialEq)]
pub enum ActionKind {
    Clicked,
    Toggled(bool),
    ValueChanged(f32),
    TextChanged,
    TextSubmitted,
    TabSelected(usize),
    /// A dropdown item was chosen (index).
    Selected(usize),
    /// A context-menu item was chosen (the item's `id`).
    MenuItem(u32),
    SplitChanged(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub widget: WidgetId,
    pub kind: ActionKind,
}

#[derive(Debug, Default)]
pub(crate) struct Tooltip {
    pub target: Option<WidgetId>,
    pub since: f64,
    pub visible: bool,
    pub rect: Rect,
}

/// Everything except the node arena (so a widget can be borrowed while its context mutates this).
pub struct Shared {
    pub(crate) theme: Theme,
    pub(crate) scale: f32,
    pub(crate) size: Size,
    pub(crate) focus: Option<WidgetId>,
    pub(crate) hover: Option<WidgetId>,
    pub(crate) capture: Option<WidgetId>,
    pub(crate) pending_focus: Option<Option<WidgetId>>,
    pub(crate) focus_visible: bool,
    pub(crate) mouse: Point,
    pub(crate) mods: Modifiers,
    pub(crate) time_ms: f64,
    pub(crate) actions: Vec<Action>,
    pub(crate) dirty: DirtyRegion,
    pub(crate) needs_layout: bool,
    pub(crate) popup: Option<Popup>,
    pub(crate) tooltip: Tooltip,
    pub(crate) clipboard: String,
    pub(crate) cursor: Cursor,
    pub(crate) blink_phase: u64,
    pub(crate) window_focused: bool,
}

impl Shared {
    pub(crate) fn invalidate(&mut self, r: Rect) {
        let s = self.scale;
        self.dirty.add(IRect::new(
            (r.x * s).floor() as i32 - 3,
            (r.y * s).floor() as i32 - 3,
            (r.right() * s).ceil() as i32 + 3,
            (r.bottom() * s).ceil() as i32 + 3,
        ));
    }
    pub(crate) fn invalidate_all(&mut self) {
        let r = Rect::new(0.0, 0.0, self.size.w, self.size.h);
        self.invalidate(r);
    }
    pub(crate) fn show_popup(&mut self, p: Popup) {
        if let Some(old) = &self.popup {
            let r = old.rect.inflate(24.0);
            self.invalidate(r);
        }
        let r = p.rect.inflate(24.0);
        self.invalidate(r);
        self.tooltip.visible = false;
        self.popup = Some(p);
    }
}

struct Node {
    alive: bool,
    parent: Option<WidgetId>,
    children: Vec<WidgetId>,
    spec: LayoutSpec,
    rect: Rect,
    widget: Box<dyn Widget>,
    visible: bool,
    enabled: bool,
    tooltip: Option<String>,
    context_menu: Option<Vec<MenuItem>>,
}

/// The widget tree and its interaction state.
pub struct Ui {
    nodes: Vec<Node>,
    root: WidgetId,
    shared: Shared,
    last_click: (f64, Point, MouseButton, u8),
    scratch_items: Vec<Item>,
    scratch_rects: Vec<Rect>,
}

struct RootPanel;
impl Widget for RootPanel {
    fn arrange(&self, _a: Size) -> Arrange {
        Arrange::Stack(yamaar_gfx::Insets::ZERO)
    }
    crate::widget_any!();
}

impl Ui {
    pub fn new(theme: Theme) -> Ui {
        let root = Node {
            alive: true,
            parent: None,
            children: Vec::new(),
            spec: LayoutSpec::fill(),
            rect: Rect::ZERO,
            widget: Box::new(RootPanel),
            visible: true,
            enabled: true,
            tooltip: None,
            context_menu: None,
        };
        Ui {
            nodes: vec![root],
            root: WidgetId(0),
            shared: Shared {
                theme,
                scale: 1.0,
                size: Size::new(0.0, 0.0),
                focus: None,
                hover: None,
                capture: None,
                pending_focus: None,
                focus_visible: false,
                mouse: Point::new(-1.0, -1.0),
                mods: Modifiers::NONE,
                time_ms: 0.0,
                actions: Vec::new(),
                dirty: DirtyRegion::new(),
                needs_layout: true,
                popup: None,
                tooltip: Tooltip::default(),
                clipboard: String::new(),
                cursor: Cursor::Arrow,
                blink_phase: 0,
                window_focused: true,
            },
            last_click: (-1e9, Point::default(), MouseButton::Left, 0),
            scratch_items: Vec::new(),
            scratch_rects: Vec::new(),
        }
    }

    // ---- tree --------------------------------------------------------------------------------------------------

    pub fn root(&self) -> WidgetId {
        self.root
    }
    pub fn theme(&self) -> &Theme {
        &self.shared.theme
    }
    /// Swap the theme; everything repaints.
    pub fn set_theme(&mut self, t: Theme) {
        self.shared.theme = t;
        self.shared.needs_layout = true;
        self.shared.invalidate_all();
    }
    pub fn size(&self) -> Size {
        self.shared.size
    }
    pub fn scale(&self) -> f32 {
        self.shared.scale
    }

    pub fn add<W: Widget + 'static>(
        &mut self,
        parent: WidgetId,
        widget: W,
        spec: LayoutSpec,
    ) -> WidgetId {
        let id = WidgetId(self.nodes.len());
        self.nodes.push(Node {
            alive: true,
            parent: Some(parent),
            children: Vec::new(),
            spec,
            rect: Rect::ZERO,
            widget: Box::new(widget),
            visible: true,
            enabled: true,
            tooltip: None,
            context_menu: None,
        });
        self.nodes[parent.0].children.push(id);
        self.shared.needs_layout = true;
        id
    }

    /// Remove a widget and its subtree.
    pub fn remove(&mut self, id: WidgetId) {
        if id == self.root || !self.nodes[id.0].alive {
            return;
        }
        let mut stack = vec![id];
        let mut all = Vec::new();
        while let Some(n) = stack.pop() {
            all.push(n);
            stack.extend(self.nodes[n.0].children.iter().copied());
        }
        let r = self.nodes[id.0].rect;
        self.shared.invalidate(r.inflate(24.0));
        if let Some(p) = self.nodes[id.0].parent {
            self.nodes[p.0].children.retain(|&c| c != id);
        }
        for n in all {
            self.nodes[n.0].alive = false;
            self.nodes[n.0].children.clear();
            if self.shared.focus == Some(n) {
                self.shared.focus = None;
            }
            if self.shared.hover == Some(n) {
                self.shared.hover = None;
            }
            if self.shared.capture == Some(n) {
                self.shared.capture = None;
            }
        }
        self.shared.needs_layout = true;
    }

    pub fn get<T: Widget + 'static>(&self, id: WidgetId) -> Option<&T> {
        self.nodes
            .get(id.0)
            .filter(|n| n.alive)
            .and_then(|n| n.widget.as_any().downcast_ref::<T>())
    }
    /// Mutable access; the widget is repainted and the layout re-evaluated afterwards.
    pub fn get_mut<T: Widget + 'static>(&mut self, id: WidgetId) -> Option<&mut T> {
        let n = self.nodes.get_mut(id.0).filter(|n| n.alive)?;
        let r = n.rect;
        self.shared.dirty_note(r);
        self.shared.needs_layout = true;
        n.widget.as_any_mut().downcast_mut::<T>()
    }
    /// Mark one widget's area for repaint (use when custom-drawn content changed).
    pub fn request_repaint(&mut self, id: WidgetId) {
        let r = self.nodes[id.0].rect;
        self.shared.invalidate(r);
    }
    /// Set a [`crate::Label`]'s text, repainting only when it changed.
    pub fn set_label_text(&mut self, id: WidgetId, text: &str) {
        let same = self
            .get::<crate::widgets::Label>(id)
            .is_none_or(|l| l.text() == text);
        if !same {
            if let Some(l) = self.get_mut::<crate::widgets::Label>(id) {
                l.set_text(text);
            }
        }
    }
    pub fn rect(&self, id: WidgetId) -> Rect {
        self.nodes[id.0].rect
    }
    pub fn children(&self, id: WidgetId) -> &[WidgetId] {
        &self.nodes[id.0].children
    }
    pub fn parent(&self, id: WidgetId) -> Option<WidgetId> {
        self.nodes[id.0].parent
    }
    pub fn set_spec(&mut self, id: WidgetId, spec: LayoutSpec) {
        self.nodes[id.0].spec = spec;
        self.shared.needs_layout = true;
    }
    pub fn set_visible(&mut self, id: WidgetId, v: bool) {
        if self.nodes[id.0].visible != v {
            self.nodes[id.0].visible = v;
            let r = self.nodes[id.0].rect;
            self.shared.invalidate(r.inflate(24.0));
            self.shared.needs_layout = true;
        }
    }
    pub fn is_visible(&self, id: WidgetId) -> bool {
        self.nodes[id.0].visible
    }
    pub fn set_enabled(&mut self, id: WidgetId, v: bool) {
        if self.nodes[id.0].enabled != v {
            self.nodes[id.0].enabled = v;
            let r = self.nodes[id.0].rect;
            self.shared.invalidate(r.inflate(24.0));
        }
    }
    pub fn is_enabled(&self, id: WidgetId) -> bool {
        self.effective_enabled(id)
    }
    pub fn set_tooltip(&mut self, id: WidgetId, text: &str) {
        self.nodes[id.0].tooltip = Some(text.to_string());
    }
    pub fn set_context_menu(&mut self, id: WidgetId, items: Vec<MenuItem>) {
        self.nodes[id.0].context_menu = Some(items);
    }

    fn effective_enabled(&self, id: WidgetId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if !self.nodes[c.0].enabled {
                return false;
            }
            cur = self.nodes[c.0].parent;
        }
        true
    }

    // ---- viewport ----------------------------------------------------------------------------------------------

    /// Window size in logical pixels and the display scale factor.
    pub fn set_viewport(&mut self, size: Size, scale: f32) {
        self.shared.size = size;
        self.shared.scale = scale.max(0.25);
        self.shared.needs_layout = true;
        self.shared.invalidate_all();
        self.shared.popup = None;
    }

    // ---- layout ------------------------------------------------------------------------------------------------

    fn measure(&self, id: WidgetId) -> Size {
        let n = &self.nodes[id.0];
        match n.widget.arrange(Size::new(0.0, 0.0)) {
            Arrange::Leaf => n.widget.preferred_size(&self.shared.theme),
            Arrange::Flex(cfg) => {
                let items: Vec<Item> = n
                    .children
                    .iter()
                    .filter(|c| self.nodes[c.0].visible)
                    .map(|&c| Item {
                        spec: self.nodes[c.0].spec,
                        pref: self.measure(c),
                    })
                    .collect();
                flex_preferred(&cfg, &items)
            }
            Arrange::Stack(pad) => {
                let (mut w, mut h) = (0.0f32, 0.0f32);
                for &c in n.children.iter().filter(|c| self.nodes[c.0].visible) {
                    let p = self.measure(c);
                    let sp = &self.nodes[c.0].spec;
                    let cw = if let crate::layout::Dim::Px(v) = sp.width {
                        v
                    } else {
                        p.w
                    };
                    let ch = if let crate::layout::Dim::Px(v) = sp.height {
                        v
                    } else {
                        p.h
                    };
                    w = w.max(cw + sp.margin.horizontal());
                    h = h.max(ch + sp.margin.vertical());
                }
                Size::new(w + pad.horizontal(), h + pad.vertical())
            }
            Arrange::Scroll { .. } | Arrange::Split { .. } => {
                n.widget.preferred_size(&self.shared.theme)
            }
        }
    }

    fn layout_node(&mut self, id: WidgetId, rect: Rect) {
        let old = self.nodes[id.0].rect;
        if old != rect {
            self.shared.invalidate(old.inflate(24.0));
            self.shared.invalidate(rect.inflate(24.0));
        }
        self.nodes[id.0].rect = rect;
        let arrange = self.nodes[id.0].widget.arrange(rect.size());
        let kids: Vec<WidgetId> = self.nodes[id.0]
            .children
            .iter()
            .copied()
            .filter(|c| self.nodes[c.0].visible)
            .collect();
        match arrange {
            Arrange::Leaf => {}
            Arrange::Flex(cfg) => {
                let mut items = std::mem::take(&mut self.scratch_items);
                let mut rects = std::mem::take(&mut self.scratch_rects);
                items.clear();
                for &c in &kids {
                    items.push(Item {
                        spec: self.nodes[c.0].spec,
                        pref: self.measure(c),
                    });
                }
                solve_flex(&cfg, rect, &items, &mut rects);
                let out: Vec<Rect> = rects.clone();
                self.scratch_items = items;
                self.scratch_rects = rects;
                for (c, r) in kids.iter().zip(out) {
                    self.layout_node(*c, r);
                }
            }
            Arrange::Stack(pad) => {
                let mut items = std::mem::take(&mut self.scratch_items);
                let mut rects = std::mem::take(&mut self.scratch_rects);
                items.clear();
                for &c in &kids {
                    items.push(Item {
                        spec: self.nodes[c.0].spec,
                        pref: self.measure(c),
                    });
                }
                solve_stack(pad, rect, &items, &mut rects);
                let out: Vec<Rect> = rects.clone();
                self.scratch_items = items;
                self.scratch_rects = rects;
                for (c, r) in kids.iter().zip(out) {
                    self.layout_node(*c, r);
                }
            }
            Arrange::Scroll {
                horizontal,
                vertical,
                offset,
                bar,
            } => {
                if let Some(&child) = kids.first() {
                    let pref = self.measure(child);
                    let mut vw = rect.w;
                    let mut vh = rect.h;
                    // Reserve bar space when content overflows.
                    if vertical && pref.h > vh {
                        vw = (vw - bar).max(0.0);
                    }
                    if horizontal && pref.w > vw {
                        vh = (vh - bar).max(0.0);
                        if vertical && pref.h > vh {
                            vw = (rect.w - bar).max(0.0);
                        }
                    }
                    let cw = if horizontal { pref.w.max(vw) } else { vw };
                    let ch = if vertical { pref.h.max(vh) } else { vh };
                    let viewport = Rect::new(rect.x, rect.y, vw, vh);
                    // Let the widget clamp its offset to the new extents, then place the content.
                    self.nodes[id.0]
                        .widget
                        .set_scroll_extents(Size::new(cw, ch), viewport);
                    let off = match self.nodes[id.0].widget.arrange(rect.size()) {
                        Arrange::Scroll { offset, .. } => offset,
                        _ => offset,
                    };
                    self.layout_node(child, Rect::new(rect.x - off.x, rect.y - off.y, cw, ch));
                }
            }
            Arrange::Split {
                row,
                first,
                thickness,
            } => {
                if kids.len() >= 2 {
                    let (a, b) = if row {
                        (
                            Rect::new(rect.x, rect.y, first, rect.h),
                            Rect::new(
                                rect.x + first + thickness,
                                rect.y,
                                (rect.w - first - thickness).max(0.0),
                                rect.h,
                            ),
                        )
                    } else {
                        (
                            Rect::new(rect.x, rect.y, rect.w, first),
                            Rect::new(
                                rect.x,
                                rect.y + first + thickness,
                                rect.w,
                                (rect.h - first - thickness).max(0.0),
                            ),
                        )
                    };
                    self.layout_node(kids[0], a);
                    self.layout_node(kids[1], b);
                }
            }
        }
    }

    /// Re-run layout if anything requested it. Returns `true` if it ran.
    pub fn layout(&mut self) -> bool {
        if !self.shared.needs_layout {
            return false;
        }
        self.shared.needs_layout = false;
        let r = Rect::new(0.0, 0.0, self.shared.size.w, self.shared.size.h);
        let root = self.root;
        self.layout_node(root, r);
        true
    }

    // ---- painting ----------------------------------------------------------------------------------------------

    fn state_of(&self, id: WidgetId) -> WidgetState {
        let s = &self.shared;
        WidgetState {
            hovered: s.hover == Some(id) && (s.capture.is_none() || s.capture == Some(id)),
            pressed: s.capture == Some(id),
            focused: s.focus == Some(id) && s.window_focused,
            focus_visible: s.focus_visible,
            disabled: !self.effective_enabled(id),
        }
    }

    fn paint_node(&self, canvas: &mut Canvas, id: WidgetId) {
        let n = &self.nodes[id.0];
        if !n.alive || !n.visible {
            return;
        }
        let r = n.rect;
        if !canvas.is_visible(r.inflate(24.0)) {
            return;
        }
        let state = self.state_of(id);
        {
            let mut cx = PaintCtx {
                canvas,
                theme: &self.shared.theme,
                state,
                time_ms: self.shared.time_ms,
                id,
            };
            n.widget.paint(&mut cx, r);
        }
        let clips = n.widget.clips_children();
        if clips {
            canvas.save();
            canvas.clip_rect(r);
        }
        for &c in &n.children {
            self.paint_node(canvas, c);
        }
        if clips {
            canvas.restore();
        }
        let mut cx = PaintCtx {
            canvas,
            theme: &self.shared.theme,
            state,
            time_ms: self.shared.time_ms,
            id,
        };
        n.widget.paint_over(&mut cx, r);
    }

    /// Paint the tree (only what intersects the canvas clip), then popups and tooltips.
    pub fn paint(&self, canvas: &mut Canvas) {
        self.paint_node(canvas, self.root);
        if let Some(p) = &self.shared.popup {
            p.paint(canvas, &self.shared.theme);
        }
        self.paint_tooltip(canvas);
    }

    fn paint_tooltip(&self, c: &mut Canvas) {
        let t = &self.shared.tooltip;
        if !t.visible {
            return;
        }
        let Some(id) = t.target else { return };
        let Some(text) = self.nodes[id.0].tooltip.as_deref() else {
            return;
        };
        let th = &self.shared.theme;
        c.draw_shadow(t.rect, th.metrics.radius_sm, th.metrics.shadow);
        c.fill_rounded_rect(t.rect, th.metrics.radius_sm, th.colors.raised.lighten(0.05));
        c.stroke_rounded_rect(t.rect, th.metrics.radius_sm, 1.0, th.colors.border_strong);
        c.draw_text_in(
            t.rect.deflate(yamaar_gfx::Insets::xy(7.0, 0.0)),
            text,
            th.typography.label,
            Weight::Regular,
            th.colors.text,
            HAlign::Left,
        );
    }

    // ---- dirty regions -----------------------------------------------------------------------------------------

    pub fn has_dirty(&self) -> bool {
        !self.shared.dirty.is_empty() || self.shared.needs_layout
    }
    /// Take the accumulated dirty region (device pixels). Call [`Ui::layout`] first.
    pub fn take_dirty(&mut self) -> DirtyRegion {
        std::mem::take(&mut self.shared.dirty)
    }
    /// Force a full repaint.
    pub fn invalidate_all(&mut self) {
        self.shared.invalidate_all();
    }

    // ---- actions -----------------------------------------------------------------------------------------------

    /// Move the pending actions into `out` (clears nothing else; reuse `out` to avoid allocation).
    pub fn take_actions(&mut self, out: &mut Vec<Action>) {
        out.append(&mut self.shared.actions);
    }

    pub fn current_cursor(&self) -> Cursor {
        self.shared.cursor
    }
    pub fn focused(&self) -> Option<WidgetId> {
        self.shared.focus
    }
    pub fn hovered(&self) -> Option<WidgetId> {
        self.shared.hover
    }
    pub fn popup_open(&self) -> bool {
        self.shared.popup.is_some()
    }
    pub fn tooltip_visible(&self) -> bool {
        self.shared.tooltip.visible
    }
    pub fn clipboard(&self) -> &str {
        &self.shared.clipboard
    }

    // ---- time --------------------------------------------------------------------------------------------------

    /// Advance the UI clock (milliseconds, monotonic). Returns `true` if something needs repainting.
    pub fn tick(&mut self, now_ms: f64) -> bool {
        self.shared.time_ms = now_ms;
        // Tooltip timer.
        if !self.shared.tooltip.visible
            && self.shared.popup.is_none()
            && self.shared.capture.is_none()
        {
            if let Some(t) = self.shared.tooltip.target {
                if now_ms - self.shared.tooltip.since >= TIP_DELAY_MS
                    && self.nodes[t.0].tooltip.is_some()
                {
                    self.show_tooltip(t);
                }
            }
        }
        // Caret blink.
        if let Some(f) = self.shared.focus {
            if self.nodes[f.0].widget.wants_ticks() {
                let phase = (now_ms / 530.0) as u64;
                if phase != self.shared.blink_phase {
                    self.shared.blink_phase = phase;
                    let r = self.nodes[f.0].rect;
                    self.shared.invalidate(r);
                }
            }
        }
        !self.shared.dirty.is_empty()
    }

    /// When the UI next needs a `tick` even without input (tooltip delay, caret blink), in the `tick` clock.
    pub fn next_wake(&self) -> Option<f64> {
        let mut w: Option<f64> = None;
        let mut upd = |t: f64| w = Some(w.map_or(t, |c: f64| c.min(t)));
        let s = &self.shared;
        if !s.tooltip.visible && s.popup.is_none() && s.capture.is_none() {
            if let Some(t) = s.tooltip.target {
                if self.nodes[t.0].tooltip.is_some() {
                    upd(s.tooltip.since + TIP_DELAY_MS);
                }
            }
        }
        if let Some(f) = s.focus {
            if self.nodes[f.0].widget.wants_ticks() {
                upd(((s.time_ms / 530.0).floor() + 1.0) * 530.0);
            }
        }
        w
    }

    fn show_tooltip(&mut self, id: WidgetId) {
        let Some(text) = self.nodes[id.0].tooltip.clone() else {
            return;
        };
        let th = &self.shared.theme;
        let w = Font::global().measure(&text, th.typography.label) + 14.0;
        let h = th.typography.label * 1.25 + 8.0;
        let m = self.shared.mouse;
        // the DAW-wide placement: near the pointer, inside the window, off the control it explains
        let bounds = Rect::new(0.0, 0.0, self.shared.size.w, self.shared.size.h);
        let control = self.nodes[id.0].rect;
        self.shared.tooltip.rect = crate::tooltip::place((m.x, m.y), control, w, h, bounds);
        self.shared.tooltip.visible = true;
        let r = self.shared.tooltip.rect.inflate(16.0);
        self.shared.invalidate(r);
    }

    fn hide_tooltip(&mut self) {
        if self.shared.tooltip.visible {
            let r = self.shared.tooltip.rect.inflate(16.0);
            self.shared.invalidate(r);
        }
        self.shared.tooltip.visible = false;
    }

    // ---- hit testing & focus -----------------------------------------------------------------------------------

    pub fn hit_test(&self, p: Point) -> Option<WidgetId> {
        self.hit_node(self.root, p)
    }

    fn hit_node(&self, id: WidgetId, p: Point) -> Option<WidgetId> {
        let n = &self.nodes[id.0];
        if !n.alive || !n.visible {
            return None;
        }
        if n.widget.clips_children() && !n.rect.contains(p) {
            return None;
        }
        for &c in n.children.iter().rev() {
            if let Some(h) = self.hit_node(c, p) {
                return Some(h);
            }
        }
        if n.rect.contains(p) {
            Some(id)
        } else {
            None
        }
    }

    fn focus_order(&self, id: WidgetId, out: &mut Vec<WidgetId>) {
        let n = &self.nodes[id.0];
        if !n.alive || !n.visible || !n.enabled {
            return;
        }
        if n.widget.focusable() {
            out.push(id);
        }
        for &c in &n.children {
            self.focus_order(c, out);
        }
    }

    fn set_focus(&mut self, new: Option<WidgetId>) {
        let old = self.shared.focus;
        if old == new {
            return;
        }
        if let Some(o) = old {
            let r = self.nodes[o.0].rect;
            self.shared.invalidate(r);
            self.send(o, &WidgetEvent::FocusLost);
        }
        self.shared.focus = new;
        if let Some(n) = new {
            let r = self.nodes[n.0].rect;
            self.shared.invalidate(r);
            self.shared.blink_phase = (self.shared.time_ms / 530.0) as u64;
            self.send(n, &WidgetEvent::FocusGained);
        }
    }

    /// Programmatic focus.
    pub fn focus(&mut self, id: Option<WidgetId>) {
        self.set_focus(id);
    }

    fn focus_step(&mut self, dir: i32) {
        let mut order = Vec::new();
        self.focus_order(self.root, &mut order);
        if order.is_empty() {
            return;
        }
        let cur = self
            .shared
            .focus
            .and_then(|f| order.iter().position(|&o| o == f));
        let next = match cur {
            None => {
                if dir > 0 {
                    0
                } else {
                    order.len() - 1
                }
            }
            Some(i) => (i as i32 + dir).rem_euclid(order.len() as i32) as usize,
        };
        self.shared.focus_visible = true;
        self.set_focus(Some(order[next]));
    }

    // ---- event routing -----------------------------------------------------------------------------------------

    fn send(&mut self, id: WidgetId, ev: &WidgetEvent) -> bool {
        if !self.nodes[id.0].alive {
            return false;
        }
        if !self.effective_enabled(id) {
            // Disabled widgets swallow pointer input but ignore focus bookkeeping.
            return matches!(
                ev,
                WidgetEvent::MouseDown { .. }
                    | WidgetEvent::MouseUp { .. }
                    | WidgetEvent::Wheel { .. }
            );
        }
        let rect = self.nodes[id.0].rect;
        let handled = {
            let node = &mut self.nodes[id.0];
            let mut cx = EventCtx {
                shared: &mut self.shared,
                id,
                rect,
            };
            node.widget.event(&mut cx, ev)
        };
        if let Some(f) = self.shared.pending_focus.take() {
            self.set_focus(f);
        }
        handled
    }

    fn bubble(&mut self, start: Option<WidgetId>, ev: &WidgetEvent) -> Option<WidgetId> {
        let mut cur = start;
        while let Some(id) = cur {
            if self.send(id, ev) {
                return Some(id);
            }
            cur = self.nodes[id.0].parent;
        }
        None
    }

    fn set_hover(&mut self, new: Option<WidgetId>) {
        let old = self.shared.hover;
        if old == new {
            return;
        }
        if let Some(o) = old {
            let r = self.nodes[o.0].rect;
            self.shared.invalidate(r);
            self.send(o, &WidgetEvent::MouseLeave);
        }
        self.shared.hover = new;
        if let Some(n) = new {
            let r = self.nodes[n.0].rect;
            self.shared.invalidate(r);
            self.send(n, &WidgetEvent::MouseEnter);
        }
        // Tooltip bookkeeping.
        self.hide_tooltip();
        self.shared.tooltip.target =
            new.filter(|n| self.nodes[n.0].tooltip.is_some())
                .or_else(|| {
                    // Tooltips of ancestors apply to children without their own.
                    let mut c = new;
                    while let Some(id) = c {
                        if self.nodes[id.0].tooltip.is_some() {
                            return Some(id);
                        }
                        c = self.nodes[id.0].parent;
                    }
                    None
                });
        self.shared.tooltip.since = self.shared.time_ms;
    }

    fn open_context_menu(&mut self, from: WidgetId, pos: Point) -> bool {
        let mut cur = Some(from);
        while let Some(id) = cur {
            if let Some(items) = self.nodes[id.0].context_menu.clone() {
                let p = Popup::at(&self.shared.theme, id, items, pos, self.shared.size);
                self.shared.show_popup(p);
                return true;
            }
            cur = self.nodes[id.0].parent;
        }
        false
    }

    fn close_popup(&mut self, choice: Option<usize>) {
        let Some(p) = self.shared.popup.take() else {
            return;
        };
        let r = p.rect.inflate(24.0);
        self.shared.invalidate(r);
        let owner = p.owner;
        if let Some(i) = choice {
            if p.is_dropdown {
                self.shared.actions.push(Action {
                    widget: owner,
                    kind: ActionKind::Selected(i),
                });
            } else {
                self.shared.actions.push(Action {
                    widget: owner,
                    kind: ActionKind::MenuItem(p.items[i].id),
                });
            }
        }
        if self.nodes[owner.0].alive {
            let rect = self.nodes[owner.0].rect;
            let node = &mut self.nodes[owner.0];
            let mut cx = EventCtx {
                shared: &mut self.shared,
                id: owner,
                rect,
            };
            node.widget.popup_result(&mut cx, choice);
        }
    }

    fn popup_event(&mut self, ev: &Event) {
        let Some(p) = self.shared.popup.as_mut() else {
            return;
        };
        match ev {
            Event::MouseMove { pos } => {
                let h = p.item_at(*pos);
                if h != p.hover && (h.is_some() || p.rect.contains(*pos)) {
                    p.hover = h;
                    let r = p.rect;
                    self.shared.invalidate(r);
                }
            }
            Event::MouseDown { pos, .. } => {
                if p.rect.contains(*pos) {
                    // Selection happens on release (or immediately for a press on an item).
                } else {
                    self.close_popup(None);
                }
            }
            Event::MouseUp { pos, .. } => {
                if let Some(i) = p.item_at(*pos) {
                    self.close_popup(Some(i));
                }
            }
            Event::KeyDown { key, .. } => match key {
                Key::Escape => self.close_popup(None),
                Key::Down => {
                    p.step(1);
                    let r = p.rect;
                    self.shared.invalidate(r);
                }
                Key::Up => {
                    p.step(-1);
                    let r = p.rect;
                    self.shared.invalidate(r);
                }
                Key::Enter | Key::Space => {
                    let h = p.hover;
                    if let Some(i) = h {
                        self.close_popup(Some(i));
                    }
                }
                _ => {}
            },
            Event::MouseLeave => {}
            _ => {}
        }
    }

    /// Feed one input event. Returns `true` if the UI consumed it (a widget handled it or a popup is open).
    pub fn handle_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::MouseMove { pos } => {
                self.shared.mouse = *pos;
                if self.shared.popup.is_some() {
                    self.popup_event(ev);
                    self.shared.cursor = Cursor::Arrow;
                    return true;
                }
                if let Some(c) = self.shared.capture {
                    let h = self.send(c, &WidgetEvent::MouseMove { pos: *pos });
                    let cur = self.nodes[c.0].widget.cursor(*pos, self.nodes[c.0].rect);
                    self.shared.cursor = cur;
                    return h;
                }
                let hit = self.hit_test(*pos);
                self.set_hover(hit);
                // Cursor: first widget up the chain that asks for a non-default cursor.
                let mut cur = Cursor::Arrow;
                let mut c = hit;
                while let Some(id) = c {
                    let k = self.nodes[id.0].widget.cursor(*pos, self.nodes[id.0].rect);
                    if k != Cursor::Arrow {
                        cur = k;
                        break;
                    }
                    c = self.nodes[id.0].parent;
                }
                self.shared.cursor = cur;
                self.bubble(hit, &WidgetEvent::MouseMove { pos: *pos })
                    .is_some()
            }
            Event::MouseDown { pos, button } => {
                self.shared.mouse = *pos;
                self.hide_tooltip();
                self.shared.tooltip.target = None;
                if self.shared.popup.is_some() {
                    self.popup_event(ev);
                    return true;
                }
                let hit = self.hit_test(*pos);
                self.set_hover(hit);
                // Click counting for double-click.
                let t = self.shared.time_ms;
                let clicks = if t - self.last_click.0 < 450.0
                    && self.last_click.2 == *button
                    && (self.last_click.1.x - pos.x).abs() < 5.0
                    && (self.last_click.1.y - pos.y).abs() < 5.0
                {
                    self.last_click.3.saturating_add(1)
                } else {
                    1
                };
                self.last_click = (t, *pos, *button, clicks);
                // Focus: the nearest focusable ancestor-or-self.
                self.shared.focus_visible = false;
                let mut f = hit;
                let mut new_focus = None;
                while let Some(id) = f {
                    if self.nodes[id.0].widget.focusable() && self.effective_enabled(id) {
                        new_focus = Some(id);
                        break;
                    }
                    f = self.nodes[id.0].parent;
                }
                self.set_focus(new_focus);
                let ev = WidgetEvent::MouseDown {
                    pos: *pos,
                    button: *button,
                    clicks,
                };
                let handled = self.bubble(hit, &ev);
                if handled.is_some()
                    && self.shared.capture.is_none()
                    && *button == MouseButton::Left
                {
                    // Widgets decide about capture; nothing to do.
                }
                if handled.is_none() && *button == MouseButton::Right {
                    if let Some(h) = hit {
                        return self.open_context_menu(h, *pos);
                    }
                }
                handled.is_some()
            }
            Event::MouseUp { pos, button } => {
                self.shared.mouse = *pos;
                if self.shared.popup.is_some() {
                    self.popup_event(ev);
                    return true;
                }
                let target = self.shared.capture.take().or_else(|| self.hit_test(*pos));
                let handled = if let Some(t) = target {
                    self.send(
                        t,
                        &WidgetEvent::MouseUp {
                            pos: *pos,
                            button: *button,
                        },
                    )
                } else {
                    false
                };
                // Re-evaluate hover after a capture ends.
                let hit = self.hit_test(*pos);
                self.set_hover(hit);
                if let Some(t) = target {
                    let r = self.nodes[t.0].rect;
                    self.shared.invalidate(r);
                }
                handled
            }
            Event::Wheel { pos, dx, dy } => {
                if self.shared.popup.is_some() {
                    return true;
                }
                let hit = self.hit_test(*pos);
                self.bubble(
                    hit,
                    &WidgetEvent::Wheel {
                        pos: *pos,
                        dx: *dx,
                        dy: *dy,
                    },
                )
                .is_some()
            }
            Event::KeyDown { key, mods } => {
                self.shared.mods = *mods;
                self.hide_tooltip();
                if self.shared.popup.is_some() {
                    self.popup_event(ev);
                    return true;
                }
                let mut handled = false;
                if let Some(f) = self.shared.focus {
                    handled = self.send(
                        f,
                        &WidgetEvent::KeyDown {
                            key: *key,
                            mods: *mods,
                        },
                    );
                }
                if !handled && *key == Key::Tab {
                    self.focus_step(if mods.shift { -1 } else { 1 });
                    handled = true;
                }
                if !handled && *key == Key::Escape && self.shared.focus.is_some() {
                    self.set_focus(None);
                    handled = true;
                }
                handled
            }
            Event::KeyUp { mods, .. } => {
                self.shared.mods = *mods;
                false
            }
            Event::Text(c) => {
                if self.shared.popup.is_some() {
                    return true;
                }
                if let Some(f) = self.shared.focus {
                    return self.send(f, &WidgetEvent::Text(*c));
                }
                false
            }
            Event::MouseLeave => {
                if self.shared.capture.is_none() {
                    self.set_hover(None);
                }
                self.shared.cursor = Cursor::Arrow;
                false
            }
            Event::WindowFocus(f) => {
                self.shared.window_focused = *f;
                if let Some(id) = self.shared.focus {
                    let r = self.nodes[id.0].rect;
                    self.shared.invalidate(r);
                }
                false
            }
        }
    }
}

impl Shared {
    /// Used by `Ui::get_mut`: mark a rectangle dirty without needing `&mut self.scale` borrow juggling.
    pub(crate) fn dirty_note(&mut self, r: Rect) {
        self.invalidate(r);
    }
}
