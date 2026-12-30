use yamaar_gfx::{Font, Point, Rect, Size, Weight};

use crate::input::{Cursor, Key, MouseButton};
use crate::theme::{TextRole, Theme};
use crate::ui::ActionKind;
use crate::widget::{EventCtx, PaintCtx, Widget, WidgetEvent};

use super::util::{byte_index, focus_ring};

const PAD: f32 = 8.0;

/// Single-line text editor: caret, selection (mouse/Shift+arrows), clipboard (Ctrl/Cmd+C/X/V, internal clipboard),
/// Home/End, Backspace/Delete, Enter = submit. No IME, no undo.
pub struct TextInput {
    text: String,
    placeholder: String,
    caret: usize,  // char index
    anchor: usize, // selection anchor (char index)
    scroll: f32,
    max_len: usize,
    filter: Option<fn(char) -> bool>,
    last_input_ms: f64,
    dragging: bool,
    width: f32,
}

impl TextInput {
    pub fn new(text: &str) -> TextInput {
        let n = text.chars().count();
        TextInput {
            text: text.to_string(),
            placeholder: String::new(),
            caret: n,
            anchor: n,
            scroll: 0.0,
            max_len: 256,
            filter: None,
            last_input_ms: 0.0,
            dragging: false,
            width: 140.0,
        }
    }
    pub fn placeholder(mut self, p: &str) -> Self {
        self.placeholder = p.to_string();
        self
    }
    pub fn max_len(mut self, n: usize) -> Self {
        self.max_len = n;
        self
    }
    /// Only characters accepted by `f` can be typed or pasted.
    pub fn filter(mut self, f: fn(char) -> bool) -> Self {
        self.filter = Some(f);
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, t: &str) {
        if self.text != t {
            self.text = t.to_string();
            let n = self.text.chars().count();
            self.caret = n;
            self.anchor = n;
            self.scroll = 0.0;
        }
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    fn selected_text(&self) -> &str {
        let (a, b) = self.selection();
        &self.text[byte_index(&self.text, a)..byte_index(&self.text, b)]
    }
    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        let (ba, bb) = (byte_index(&self.text, a), byte_index(&self.text, b));
        self.text.replace_range(ba..bb, "");
        self.caret = a;
        self.anchor = a;
        true
    }
    fn insert(&mut self, s: &str) -> bool {
        let mut changed = self.delete_selection();
        for c in s.chars() {
            if c.is_control() || self.filter.is_some_and(|f| !f(c)) || self.len() >= self.max_len {
                continue;
            }
            let b = byte_index(&self.text, self.caret);
            self.text.insert(b, c);
            self.caret += 1;
            changed = true;
        }
        self.anchor = self.caret;
        changed
    }
    fn move_caret(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.len());
        if !extend {
            self.anchor = self.caret;
        }
    }
    fn word_left(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        while i > 0 && !chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }
    fn word_right(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        while i < chars.len() && !chars[i].is_alphanumeric() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_alphanumeric() {
            i += 1;
        }
        i
    }
    fn index_at(&self, x: f32, r: Rect, fs: f32) -> usize {
        let font = Font::global();
        let rel = x - (r.x + PAD) + self.scroll;
        let mut best = 0;
        let mut prev = 0.0;
        for (i, c) in self.text.chars().enumerate() {
            let w = font.glyph(c).advance * fs / yamaar_gfx::font::UNITS_PER_EM;
            if rel < prev + w * 0.5 {
                return best;
            }
            prev += w;
            best = i + 1;
        }
        best
    }
    fn ensure_visible(&mut self, r: Rect, fs: f32) {
        let font = Font::global();
        let cx = font.prefix_width(&self.text, self.caret, fs);
        let inner = (r.w - 2.0 * PAD).max(1.0);
        if cx - self.scroll > inner - 2.0 {
            self.scroll = cx - inner + 2.0;
        }
        if cx - self.scroll < 0.0 {
            self.scroll = cx;
        }
        if self.scroll < 0.0 {
            self.scroll = 0.0;
        }
    }
    fn changed(&mut self, cx: &mut EventCtx, fs: f32) {
        self.last_input_ms = cx.time_ms();
        let r = cx.rect;
        self.ensure_visible(r, fs);
        cx.emit(ActionKind::TextChanged);
        cx.repaint();
    }
}

impl Widget for TextInput {
    fn preferred_size(&self, theme: &Theme) -> Size {
        Size::new(self.width, theme.metrics.control_height)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn wants_ticks(&self) -> bool {
        true
    }
    fn cursor(&self, _p: Point, _r: Rect) -> Cursor {
        Cursor::IBeam
    }
    fn event(&mut self, cx: &mut EventCtx, e: &WidgetEvent) -> bool {
        let fs = cx.theme().typography.body;
        let r = cx.rect;
        match e {
            WidgetEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
            } => {
                let i = self.index_at(pos.x, r, fs);
                if *clicks >= 3 {
                    self.anchor = 0;
                    self.caret = self.len();
                } else if *clicks == 2 {
                    self.caret = i;
                    self.anchor = i;
                    let (l, rr) = (self.word_left(), self.word_right());
                    self.anchor = l;
                    self.caret = rr;
                } else {
                    let shift = cx.mods().shift;
                    self.move_caret(i, shift);
                }
                self.dragging = true;
                self.last_input_ms = cx.time_ms();
                cx.capture_mouse();
                cx.repaint();
                true
            }
            WidgetEvent::MouseMove { pos } if self.dragging => {
                let i = self.index_at(pos.x, r, fs);
                self.caret = i;
                self.ensure_visible(r, fs);
                cx.repaint();
                true
            }
            WidgetEvent::MouseUp { .. } => {
                self.dragging = false;
                cx.release_mouse();
                true
            }
            WidgetEvent::Text(c) => {
                let mut b = [0u8; 4];
                if self.insert(c.encode_utf8(&mut b)) {
                    self.changed(cx, fs);
                }
                true
            }
            WidgetEvent::KeyDown { key, mods } => {
                let cmd = mods.command();
                let shift = mods.shift;
                match key {
                    Key::Left => {
                        let to = if cmd || mods.alt {
                            self.word_left()
                        } else if !shift && self.selection().0 != self.selection().1 {
                            self.selection().0
                        } else {
                            self.caret.saturating_sub(1)
                        };
                        self.move_caret(to, shift);
                    }
                    Key::Right => {
                        let to = if cmd || mods.alt {
                            self.word_right()
                        } else if !shift && self.selection().0 != self.selection().1 {
                            self.selection().1
                        } else {
                            self.caret + 1
                        };
                        self.move_caret(to, shift);
                    }
                    Key::Home => self.move_caret(0, shift),
                    Key::End => {
                        let n = self.len();
                        self.move_caret(n, shift)
                    }
                    Key::Backspace => {
                        if !self.delete_selection() && self.caret > 0 {
                            let b1 = byte_index(&self.text, self.caret);
                            let b0 = byte_index(&self.text, self.caret - 1);
                            self.text.replace_range(b0..b1, "");
                            self.caret -= 1;
                            self.anchor = self.caret;
                        }
                        self.changed(cx, fs);
                        return true;
                    }
                    Key::Delete => {
                        if !self.delete_selection() && self.caret < self.len() {
                            let b0 = byte_index(&self.text, self.caret);
                            let b1 = byte_index(&self.text, self.caret + 1);
                            self.text.replace_range(b0..b1, "");
                        }
                        self.changed(cx, fs);
                        return true;
                    }
                    Key::Enter => {
                        cx.emit(ActionKind::TextSubmitted);
                        return true;
                    }
                    Key::Char('a') if cmd => {
                        self.anchor = 0;
                        self.caret = self.len();
                    }
                    Key::Char('c') if cmd => {
                        let s = self.selected_text().to_string();
                        if !s.is_empty() {
                            cx.set_clipboard(&s);
                        }
                        return true;
                    }
                    Key::Char('x') if cmd => {
                        let s = self.selected_text().to_string();
                        if !s.is_empty() {
                            cx.set_clipboard(&s);
                            self.delete_selection();
                            self.changed(cx, fs);
                        }
                        return true;
                    }
                    Key::Char('v') if cmd => {
                        let clip = cx.clipboard().to_string();
                        if self.insert(&clip) {
                            self.changed(cx, fs);
                        }
                        return true;
                    }
                    // Printable characters arrive as Text events; swallow them here so shortcuts do not leak.
                    Key::Char(_) | Key::Space if !cmd => return false,
                    _ => return false,
                }
                self.last_input_ms = cx.time_ms();
                self.ensure_visible(r, fs);
                cx.repaint();
                true
            }
            WidgetEvent::FocusGained | WidgetEvent::FocusLost => {
                self.dragging = false;
                self.last_input_ms = cx.time_ms();
                cx.repaint();
                false
            }
            WidgetEvent::MouseEnter | WidgetEvent::MouseLeave => {
                cx.repaint();
                false
            }
            _ => false,
        }
    }
    fn paint(&self, cx: &mut PaintCtx, r: Rect) {
        let th = cx.theme;
        let st = cx.state;
        let rad = th.metrics.radius_md;
        cx.canvas.fill_rounded_rect(
            r,
            rad,
            if st.disabled {
                th.colors.control_disabled
            } else {
                th.colors.inset
            },
        );
        let focused = st.focused;
        cx.canvas.stroke_rounded_rect(
            r,
            rad,
            1.0,
            if focused {
                th.colors.border_focus
            } else {
                th.border_color(&st)
            },
        );
        if focused && st.focus_visible {
            focus_ring(cx.canvas, r, rad, th);
        }
        let (fs, _) = th.text_style(TextRole::Body);
        let font = Font::global();
        let inner = Rect::new(r.x + PAD, r.y + 1.0, r.w - 2.0 * PAD, r.h - 2.0);
        cx.canvas.save();
        cx.canvas.clip_rect(inner);
        let ty = r.y + (r.h - font.line_height(fs)) * 0.5;
        if self.text.is_empty() && !self.placeholder.is_empty() {
            cx.canvas.draw_text(
                &self.placeholder,
                inner.x,
                ty,
                fs,
                Weight::Regular,
                th.colors.text_disabled,
            );
        }
        let (a, b) = self.selection();
        if a != b && focused {
            let x0 = inner.x - self.scroll + font.prefix_width(&self.text, a, fs);
            let x1 = inner.x - self.scroll + font.prefix_width(&self.text, b, fs);
            cx.canvas.fill_rect(
                Rect::new(x0, r.y + 4.0, (x1 - x0).max(1.0), r.h - 8.0),
                th.colors.selection,
            );
        }
        cx.canvas.draw_text(
            &self.text,
            inner.x - self.scroll,
            ty,
            fs,
            Weight::Regular,
            th.text_color(&st),
        );
        if focused {
            let phase_on = ((cx.time_ms / 530.0) as u64).is_multiple_of(2)
                || cx.time_ms - self.last_input_ms < 530.0;
            if phase_on {
                let x = inner.x - self.scroll + font.prefix_width(&self.text, self.caret, fs);
                cx.canvas
                    .fill_rect(Rect::new(x, r.y + 5.0, 1.0, r.h - 10.0), th.colors.text);
            }
        }
        cx.canvas.restore();
    }
    crate::widget_any!();
}
