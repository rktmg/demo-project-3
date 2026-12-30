//! Project Notes panel (JUCE `Components/NotesPanel` + `Models/NotesSession`): a multi-line, word-wrapping text editor with
//! its own typing undo / redo, a header (title, undo, redo, close), the project's name, a save-state status bar with word and
//! character counts, and a failure banner with "Retry save". `NotesState` also holds the autosave timing of
//! `NotesSession` (save 1.2 s after the last keystroke, retry every 5 s after a failure). The host does the writing.
//! The text editor has no IME and uses the program's internal clipboard.

use crate::glyphs::{draw_icon_button, Glyph, IconButtonState};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Point, Rect};

pub const AUTOSAVE_DELAY_MS: f64 = 1200.0;
pub const RETRY_DELAY_MS: f64 = 5000.0;
pub const DEFAULT_WIDTH: f32 = 340.0;
pub const MIN_WIDTH: f32 = 200.0;
pub const MIN_SONG_WIDTH: f32 = 360.0;
pub const SPLITTER_W: f32 = 5.0;
pub const HEADER_H: f32 = 36.0;
pub const INFO_H: f32 = 22.0;
pub const STATUS_H: f32 = 24.0;
pub const FONT: f32 = 14.0;
pub const LINE_H: f32 = 19.0;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;
const HISTORY: usize = 500;

/// One wrapped line: char range `start..end` of the text (the newline that ends a paragraph is not part of it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snap {
    chars: Vec<char>,
    caret: usize,
    anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Type,
    Delete,
    Other,
}

/// Multi-line text with caret, selection and undo history. Layout is computed on demand for a width and a text measure.
#[derive(Clone, Debug)]
pub struct TextArea {
    chars: Vec<char>,
    caret: usize,
    anchor: usize,
    pub scroll_y: f32,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last: Option<Kind>,
    /// x the caret keeps while moving up / down
    want_x: Option<f32>,
}

impl Default for TextArea {
    fn default() -> Self {
        TextArea::new("")
    }
}

impl TextArea {
    pub fn new(text: &str) -> TextArea {
        TextArea {
            chars: text.chars().collect(),
            caret: 0,
            anchor: 0,
            scroll_y: 0.0,
            undo: vec![],
            redo: vec![],
            last: None,
            want_x: None,
        }
    }
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }
    pub fn len(&self) -> usize {
        self.chars.len()
    }
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected_text(&self) -> String {
        let (a, b) = self.selection();
        self.chars[a..b].iter().collect()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Replaces the text without recording history (a project was opened); the caret goes to the start.
    pub fn set_text(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.caret = 0;
        self.anchor = 0;
        self.scroll_y = 0.0;
        self.undo.clear();
        self.redo.clear();
        self.last = None;
        self.want_x = None;
    }
    pub fn words(&self) -> usize {
        let (mut n, mut inside) = (0, false);
        for c in &self.chars {
            let space = c.is_whitespace();
            if !space && !inside {
                n += 1;
            }
            inside = !space;
        }
        n
    }
    pub fn stats(&self) -> String {
        let w = self.words();
        format!(
            "{w} {}   {} chars",
            if w == 1 { "word" } else { "words" },
            self.len()
        )
    }

    // ---- history ----
    fn snap(&self) -> Snap {
        Snap {
            chars: self.chars.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }
    fn begin(&mut self, kind: Kind) {
        // typing and deleting in a row are one undo step; any other edit (or a change of kind) starts a new one
        if self.last != Some(kind) || kind == Kind::Other {
            self.undo.push(self.snap());
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.last = Some(kind);
        self.redo.clear();
        self.want_x = None;
    }
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snap());
        self.restore(s);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snap());
        self.restore(s);
        true
    }
    fn restore(&mut self, s: Snap) {
        self.chars = s.chars;
        self.caret = s.caret.min(self.chars.len());
        self.anchor = s.anchor.min(self.chars.len());
        self.last = None;
        self.want_x = None;
    }

    // ---- editing (each returns true when the text changed) ----
    fn remove_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.chars.drain(a..b);
        self.caret = a;
        self.anchor = a;
        true
    }
    /// Types or pastes `s` (newlines and tabs are kept; other control characters are dropped).
    pub fn insert(&mut self, s: &str) -> bool {
        let add: Vec<char> = s
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();
        if add.is_empty() && self.selection().0 == self.selection().1 {
            return false;
        }
        self.begin(
            if add.len() == 1 && self.selection().0 == self.selection().1 {
                Kind::Type
            } else {
                Kind::Other
            },
        );
        self.remove_selection();
        for (i, c) in add.iter().enumerate() {
            self.chars.insert(self.caret + i, *c);
        }
        self.caret += add.len();
        self.anchor = self.caret;
        true
    }
    pub fn backspace(&mut self) -> bool {
        if self.selection().0 == self.selection().1 && self.caret == 0 {
            return false;
        }
        self.begin(Kind::Delete);
        if !self.remove_selection() {
            self.chars.remove(self.caret - 1);
            self.caret -= 1;
            self.anchor = self.caret;
        }
        true
    }
    pub fn delete(&mut self) -> bool {
        if self.selection().0 == self.selection().1 && self.caret >= self.chars.len() {
            return false;
        }
        self.begin(Kind::Delete);
        if !self.remove_selection() {
            self.chars.remove(self.caret);
        }
        true
    }
    pub fn cut(&mut self) -> Option<String> {
        let s = self.selected_text();
        if s.is_empty() {
            return None;
        }
        self.begin(Kind::Other);
        self.remove_selection();
        Some(s)
    }

    // ---- caret ----
    fn put(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.chars.len());
        if !extend {
            self.anchor = self.caret;
        }
        self.last = None;
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.chars.len();
        self.last = None;
    }
    pub fn left(&mut self, extend: bool, word: bool) {
        self.want_x = None;
        let (a, b) = self.selection();
        let to = if word {
            self.word_left()
        } else if !extend && a != b {
            a
        } else {
            self.caret.saturating_sub(1)
        };
        let _ = b;
        self.put(to, extend);
    }
    pub fn right(&mut self, extend: bool, word: bool) {
        self.want_x = None;
        let (a, b) = self.selection();
        let to = if word {
            self.word_right()
        } else if !extend && a != b {
            b
        } else {
            self.caret + 1
        };
        let _ = a;
        self.put(to, extend);
    }
    fn word_left(&self) -> usize {
        let mut i = self.caret;
        while i > 0 && !self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }
    fn word_right(&self) -> usize {
        let mut i = self.caret;
        while i < self.chars.len() && !self.chars[i].is_alphanumeric() {
            i += 1;
        }
        while i < self.chars.len() && self.chars[i].is_alphanumeric() {
            i += 1;
        }
        i
    }
    pub fn start_of_text(&mut self, extend: bool) {
        self.want_x = None;
        self.put(0, extend);
    }
    pub fn end_of_text(&mut self, extend: bool) {
        self.want_x = None;
        self.put(self.chars.len(), extend);
    }

    // ---- layout ----
    /// Wraps the text to `width` (word boundaries first, a long word is broken). `measure` gives the width of a string.
    pub fn layout(&self, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut p0 = 0;
        loop {
            let p1 = self.chars[p0..]
                .iter()
                .position(|c| *c == '\n')
                .map_or(self.chars.len(), |i| p0 + i);
            self.wrap(p0, p1, width, measure, &mut lines);
            if p1 >= self.chars.len() {
                break;
            }
            p0 = p1 + 1;
            if p0 == self.chars.len() {
                lines.push(Line { start: p0, end: p0 });
                break;
            }
        }
        lines
    }
    fn slice(&self, a: usize, b: usize) -> String {
        self.chars[a..b].iter().collect()
    }
    fn wrap(&self, p0: usize, p1: usize, width: f32, m: &dyn Fn(&str) -> f32, out: &mut Vec<Line>) {
        let mut start = p0;
        if p0 == p1 {
            out.push(Line { start: p0, end: p0 });
            return;
        }
        while start < p1 {
            // the longest run that fits
            let mut end = start;
            let mut last_break = None;
            while end < p1 {
                let probe = end + 1;
                // spaces at the end of a line may hang over the edge
                let mut vis = probe;
                while vis > start && matches!(self.chars[vis - 1], ' ' | '\t') {
                    vis -= 1;
                }
                if m(&self.slice(start, vis)) > width && end > start {
                    break;
                }
                end = probe;
                if self.chars[end - 1] == ' ' || self.chars[end - 1] == '\t' {
                    last_break = Some(end);
                }
            }
            if end < p1 {
                if let Some(b) = last_break {
                    end = b;
                }
            }
            out.push(Line { start, end });
            start = end;
        }
    }
    /// Line holding the caret (the last line of a paragraph owns the position after its last char).
    pub fn line_of(&self, lines: &[Line], idx: usize) -> usize {
        for (i, l) in lines.iter().enumerate() {
            let last_of_paragraph = i + 1 == lines.len() || lines[i + 1].start != l.end;
            if idx < l.end || (idx == l.end && last_of_paragraph) {
                return i;
            }
            if idx == l.end && !last_of_paragraph {
                return i + 1;
            }
        }
        lines.len().saturating_sub(1)
    }
    /// Caret x inside its line (without the padding).
    pub fn caret_x(&self, lines: &[Line], idx: usize, m: &dyn Fn(&str) -> f32) -> f32 {
        let l = lines[self.line_of(lines, idx)];
        m(&self.slice(l.start, idx.clamp(l.start, l.end)))
    }
    /// Char index at `x` on line `li`.
    pub fn index_at_x(&self, lines: &[Line], li: usize, x: f32, m: &dyn Fn(&str) -> f32) -> usize {
        let l = lines[li.min(lines.len() - 1)];
        let mut prev = 0.0;
        for i in l.start..l.end {
            let w = m(&self.slice(l.start, i + 1));
            if x < (prev + w) * 0.5 {
                return i;
            }
            prev = w;
        }
        // a wrapped line ends before the space that wrapped it; keep the caret on this line
        if l.end > l.start
            && li + 1 < lines.len()
            && lines[li + 1].start == l.end
            && self.chars[l.end - 1] == ' '
        {
            l.end - 1
        } else {
            l.end
        }
    }
    pub fn up(&mut self, extend: bool, lines: &[Line], m: &dyn Fn(&str) -> f32) {
        self.vertical(-1, extend, lines, m);
    }
    pub fn down(&mut self, extend: bool, lines: &[Line], m: &dyn Fn(&str) -> f32) {
        self.vertical(1, extend, lines, m);
    }
    fn vertical(&mut self, d: i32, extend: bool, lines: &[Line], m: &dyn Fn(&str) -> f32) {
        let li = self.line_of(lines, self.caret) as i32;
        let x = match self.want_x {
            Some(x) => x,
            None => self.caret_x(lines, self.caret, m),
        };
        let to_line = li + d;
        let keep = Some(x);
        if to_line < 0 {
            self.put(0, extend);
        } else if to_line as usize >= lines.len() {
            self.put(self.chars.len(), extend);
        } else {
            let i = self.index_at_x(lines, to_line as usize, x, m);
            self.put(i, extend);
        }
        self.want_x = keep;
    }
    pub fn home(&mut self, extend: bool, lines: &[Line]) {
        let l = lines[self.line_of(lines, self.caret)];
        self.want_x = None;
        self.put(l.start, extend);
    }
    pub fn end(&mut self, extend: bool, lines: &[Line]) {
        let li = self.line_of(lines, self.caret);
        let l = lines[li];
        let wrapped = li + 1 < lines.len() && lines[li + 1].start == l.end;
        self.want_x = None;
        let to = if wrapped && l.end > l.start && self.chars[l.end - 1] == ' ' {
            l.end - 1
        } else {
            l.end
        };
        self.put(to, extend);
    }
    /// Mouse: puts the caret at a point of the text area (`x`, `y` relative to the text origin, scroll applied).
    pub fn click(&mut self, lines: &[Line], x: f32, y: f32, extend: bool, m: &dyn Fn(&str) -> f32) {
        let li = ((y / LINE_H).floor().max(0.0) as usize).min(lines.len() - 1);
        let i = self.index_at_x(lines, li, x, m);
        self.want_x = None;
        self.put(i, extend);
    }
    pub fn select_word(&mut self) {
        let mut a = self.caret.min(self.chars.len());
        let mut b = a;
        while a > 0 && self.chars[a - 1].is_alphanumeric() {
            a -= 1;
        }
        while b < self.chars.len() && self.chars[b].is_alphanumeric() {
            b += 1;
        }
        self.anchor = a;
        self.caret = b;
        self.last = None;
    }
    /// Scrolls so the caret line is inside a view `h` high.
    pub fn reveal_caret(&mut self, lines: &[Line], h: f32) {
        let li = self.line_of(lines, self.caret) as f32;
        let top = li * LINE_H;
        if top < self.scroll_y {
            self.scroll_y = top;
        }
        if top + LINE_H > self.scroll_y + h {
            self.scroll_y = top + LINE_H - h;
        }
        self.clamp_scroll(lines, h);
    }
    pub fn clamp_scroll(&mut self, lines: &[Line], h: f32) {
        let max = (lines.len() as f32 * LINE_H - h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max);
    }
}

/// What the notes are doing on disk (`NotesSession::State`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Pending,
    Failed,
}

#[derive(Clone, Debug)]
pub struct NotesState {
    pub open: bool,
    pub width: f32,
    pub focused: bool,
    pub area: TextArea,
    pub state: SaveState,
    pub error: String,
    /// Time (ms) of the next automatic save while `Pending` or `Failed`.
    pub due_ms: Option<f64>,
    /// The project the text belongs to (shown under the header).
    pub project_name: String,
    /// The host should write the notes now (`flush`).
    pub flush_requested: bool,
    /// The close button was pressed while the text was not saved: close when the write succeeds.
    pub closing: bool,
    /// Internal clipboard (cut / copy / paste inside the program).
    pub clipboard: String,
    pub dragging_text: bool,
    pub dragging_splitter: Option<(f32, f32)>,
    /// Text of the last project / save the editor is in step with (to see real edits).
    pub shown: String,
}

impl Default for NotesState {
    fn default() -> Self {
        NotesState {
            open: false,
            width: DEFAULT_WIDTH,
            focused: false,
            area: TextArea::default(),
            state: SaveState::Saved,
            error: String::new(),
            due_ms: None,
            project_name: String::new(),
            flush_requested: false,
            closing: false,
            clipboard: String::new(),
            dragging_text: false,
            dragging_splitter: None,
            shown: String::new(),
        }
    }
}

/// Where the panel sits. `region` = the part of the window the panel may use (below the header, right of the browser).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub panel: Rect,
    pub splitter: Rect,
    pub header: Rect,
    pub close: Rect,
    pub redo: Rect,
    pub undo: Rect,
    pub info: Rect,
    pub banner: Option<Rect>,
    pub retry: Option<Rect>,
    pub status: Rect,
    pub editor: Rect,
}

impl NotesState {
    /// Panel width inside `avail` (the arrangement's width): at least 200, leaving 360 for the song.
    pub fn width_in(&self, avail: f32) -> f32 {
        let max = (avail - MIN_SONG_WIDTH - SPLITTER_W).max(MIN_WIDTH);
        self.width.clamp(MIN_WIDTH, max)
    }

    pub fn geometry(&self, region: Rect) -> Geometry {
        let w = self.width_in(region.w);
        let panel = Rect::new(region.right() - w, region.y, w, region.h);
        let splitter = Rect::new(panel.x - SPLITTER_W, region.y, SPLITTER_W, region.h);
        let header = Rect::new(panel.x, panel.y, w, HEADER_H);
        let hb = Rect::new(
            header.x + 6.0,
            header.y + 4.0,
            header.w - 12.0,
            header.h - 8.0,
        );
        let close = Rect::new(hb.right() - 28.0, hb.y, 28.0, hb.h);
        let redo = Rect::new(close.x - 2.0 - 28.0, hb.y, 28.0, hb.h);
        let undo = Rect::new(redo.x - 2.0 - 28.0, hb.y, 28.0, hb.h);
        let info = Rect::new(panel.x, header.bottom(), w, INFO_H);
        let status = Rect::new(panel.x, panel.bottom() - STATUS_H, w, STATUS_H);
        let mut body = Rect::new(
            panel.x,
            info.bottom(),
            w,
            (status.y - info.bottom()).max(0.0),
        );
        let (mut banner, mut retry) = (None, None);
        if self.state == SaveState::Failed {
            let bh = 96.0f32.min((body.h * 0.5).max(0.0));
            if bh > 0.0 {
                let b = Rect::new(body.x, body.bottom() - bh, body.w, bh);
                retry = Some(Rect::new(b.right() - 96.0, b.bottom() - 28.0, 88.0, 22.0));
                banner = Some(b);
                body.h -= bh;
            }
        }
        let editor = Rect::new(
            body.x + 6.0,
            body.y + 5.0,
            (body.w - 12.0).max(0.0),
            (body.h - 10.0).max(0.0),
        );
        Geometry {
            panel,
            splitter,
            header,
            close,
            redo,
            undo,
            info,
            banner,
            retry,
            status,
            editor,
        }
    }

    /// Width available to the text inside the editor frame.
    pub fn text_width(editor: Rect) -> f32 {
        (editor.w - 2.0 * PAD_X - 10.0).max(20.0)
    }
    pub fn text_origin(editor: Rect) -> (f32, f32) {
        (editor.x + PAD_X, editor.y + PAD_Y)
    }
    pub fn view_height(editor: Rect) -> f32 {
        (editor.h - 2.0 * PAD_Y).max(LINE_H)
    }

    /// The editor changed the text: mark it pending and schedule the save (`NotesSession::textEdited`).
    pub fn edited(&mut self, now_ms: f64) {
        let t = self.area.text();
        if t == self.shown {
            return;
        }
        self.shown = t;
        self.state = SaveState::Pending;
        self.due_ms = Some(now_ms + AUTOSAVE_DELAY_MS);
    }

    /// Called every frame: true when a save is due now.
    pub fn tick(&mut self, now_ms: f64) -> bool {
        if self.flush_requested {
            return true;
        }
        matches!(self.due_ms, Some(d) if now_ms >= d) && self.state != SaveState::Saved
    }

    /// The host reports what the write did.
    pub fn saved(&mut self, result: Result<(), String>, now_ms: f64) {
        self.flush_requested = false;
        match result {
            Ok(()) => {
                self.state = SaveState::Saved;
                self.error.clear();
                self.due_ms = None;
            }
            Err(e) => {
                self.state = SaveState::Failed;
                self.error = e;
                self.due_ms = Some(now_ms + RETRY_DELAY_MS);
            }
        }
    }

    /// A project was opened (or the text came from elsewhere): the editor shows `text`, nothing is pending.
    pub fn load(&mut self, text: &str, project_name: &str) {
        self.area.set_text(text);
        self.shown = text.to_string();
        self.project_name = project_name.to_string();
        self.state = SaveState::Saved;
        self.error.clear();
        self.due_ms = None;
        self.flush_requested = false;
    }
}

// ---- drawing ----

fn icon_button(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    glyph: Glyph,
    enabled: bool,
    hover_pos: Option<(f32, f32)>,
) {
    draw_icon_button(
        c,
        p,
        r,
        glyph,
        IconButtonState {
            enabled,
            flat: true,
            hover: crate::glyphs::point_hovers(hover_pos, r, enabled),
            ..Default::default()
        },
    );
}

pub fn draw_notes_panel(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    g: &Geometry,
    n: &NotesState,
    time_ms: f64,
) {
    draw_notes_panel_ex(c, p, f, g, n, time_ms, None);
}

/// `draw_notes_panel` with the pointer's window-space position, for hover feedback on Undo / Redo / Close and the
/// "Retry save" button. This panel's geometry (`Geometry`) is already window-space (no canvas translate), so
/// `hover_pos` is used unconverted.
pub fn draw_notes_panel_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    g: &Geometry,
    n: &NotesState,
    time_ms: f64,
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rect(g.panel, p.panel);
    c.fill_rect(g.splitter, p.panel_sunken);
    c.fill_rect(g.header, p.panel);
    c.hline(
        g.panel.x,
        g.panel.right(),
        g.header.bottom() - 1.0,
        p.line(),
    );
    crate::glyphs::draw(
        c,
        p,
        Glyph::Notes,
        Rect::new(g.header.x + 10.0, g.header.y + 8.0, 20.0, 20.0),
        crate::glyphs::Look {
            hue: Some(p.accent),
            ..Default::default()
        },
    );
    draw_text(
        c,
        &f.bold,
        "Project Notes",
        Rect::new(
            g.header.x + 36.0,
            g.header.y,
            (g.header.w - 36.0 - 96.0).max(0.0),
            g.header.h,
        ),
        13.0,
        Justify::Left,
        p.text,
    );
    icon_button(c, p, g.undo, Glyph::Undo, n.area.can_undo(), hover_pos);
    icon_button(c, p, g.redo, Glyph::Redo, n.area.can_redo(), hover_pos);
    icon_button(c, p, g.close, Glyph::Close, true, hover_pos);
    draw_text(
        c,
        &f.regular,
        &n.project_name,
        Rect::new(
            g.info.x + 10.0,
            g.info.y,
            (g.info.w - 20.0).max(0.0),
            g.info.h,
        ),
        11.5,
        Justify::Left,
        p.text_dim,
    );
    c.hline(g.panel.x, g.panel.right(), g.info.bottom() - 1.0, p.line());

    // editor
    c.fill_rounded_rect(g.editor, radius::for_rect(g.editor), p.panel_sunken);
    c.stroke_rounded_rect(
        g.editor,
        radius::for_rect(g.editor),
        1.0,
        if n.focused { p.accent } else { p.line() },
    );
    let m = |s: &str| f.regular.text_width(s, FONT);
    let w = NotesState::text_width(g.editor);
    let lines = n.area.layout(w, &m);
    let total_h = lines.len() as f32 * LINE_H;
    let scroll = n
        .area
        .scroll_y
        .clamp(0.0, (total_h - NotesState::view_height(g.editor)).max(0.0));
    let (ox, oy) = NotesState::text_origin(g.editor);
    c.save();
    c.clip_rect(Rect::new(
        g.editor.x + 1.0,
        g.editor.y + 1.0,
        g.editor.w - 2.0,
        g.editor.h - 2.0,
    ));
    if n.area.is_empty() {
        draw_text(
            c,
            &f.regular,
            "Lyrics, chord progressions, song structure, recording instructions...",
            Rect::new(ox, oy, g.editor.w - 2.0 * PAD_X, LINE_H),
            FONT,
            Justify::Left,
            p.text_dim,
        );
    }
    let (sa, sb) = n.area.selection();
    for (i, l) in lines.iter().enumerate() {
        let y = oy + i as f32 * LINE_H - scroll;
        if y + LINE_H < g.editor.y || y > g.editor.bottom() {
            continue;
        }
        if n.focused && sa != sb && sb > l.start && sa < l.end.max(l.start + 1) {
            let a = sa.max(l.start);
            let b = sb.min(l.end);
            let x0 = ox + m(&n.area.slice(l.start, a));
            let mut x1 = ox + m(&n.area.slice(l.start, b.max(a)));
            if sb > l.end {
                x1 += 6.0; // the selected line break
            }
            c.fill_rect(
                Rect::new(x0, y, (x1 - x0).max(1.0), LINE_H),
                p.accent.with_alpha_f(0.35),
            );
        }
        let text = n.area.slice(l.start, l.end).replace('\t', "    ");
        draw_text(
            c,
            &f.regular,
            &text,
            Rect::new(ox, y, w + 10.0, LINE_H),
            FONT,
            Justify::Left,
            p.text,
        );
    }
    if n.focused
        && (((time_ms / 530.0) as u64).is_multiple_of(2)
            || n.area.selection().0 != n.area.selection().1)
    {
        let li = n.area.line_of(&lines, n.area.caret());
        let x = ox + n.area.caret_x(&lines, n.area.caret(), &m);
        let y = oy + li as f32 * LINE_H - scroll;
        c.fill_rect(Rect::new(x, y + 1.0, 1.0, LINE_H - 2.0), p.text);
    }
    c.restore();
    // scroll bar
    let total = lines.len() as f32 * LINE_H;
    let view = NotesState::view_height(g.editor);
    if total > view {
        let th = (view / total * g.editor.h).max(20.0);
        let ty = g.editor.y + scroll / (total - view) * (g.editor.h - th);
        c.fill_rounded_rect(
            Rect::new(g.editor.right() - 7.0, ty, 4.0, th),
            2.0,
            p.text_dim.with_alpha_f(0.5),
        );
    }

    if let (Some(b), Some(r)) = (g.banner, g.retry) {
        c.fill_rect(b, p.danger.with_alpha_f(0.16));
        c.fill_rect(Rect::new(b.x, b.y, 3.0, b.h), p.danger);
        draw_text(
            c,
            &f.regular,
            &format!("Not saved: {}", n.error),
            Rect::new(b.x + 12.0, b.y + 6.0, b.w - 24.0, 16.0),
            11.5,
            Justify::Left,
            p.text,
        );
        draw_text(
            c,
            &f.regular,
            "Your text is still here and is retried automatically.",
            Rect::new(b.x + 12.0, b.y + 24.0, b.w - 24.0, 16.0),
            11.5,
            Justify::Left,
            p.text,
        );
        crate::controls::draw_text_button(
            c,
            p,
            f,
            r,
            "Retry save",
            false,
            p.accent,
            crate::glyphs::point_hovers(hover_pos, r, true),
            false,
            true,
        );
    }

    c.fill_rect(g.status, p.panel);
    c.hline(g.panel.x, g.panel.right(), g.status.y, p.line());
    let (label, dot) = match n.state {
        SaveState::Saved => ("Saved", p.ok),
        SaveState::Pending => ("Unsaved changes - autosaving...", p.warn),
        SaveState::Failed => ("Save failed", p.danger),
    };
    c.fill_circle(
        Point::new(g.status.x + 14.0, g.status.y + g.status.h * 0.5),
        4.0,
        dot,
    );
    let show_stats = g.panel.w >= 330.0;
    draw_text(
        c,
        &f.regular,
        label,
        Rect::new(
            g.status.x + 24.0,
            g.status.y,
            (g.status.w - 24.0 - if show_stats { 150.0 } else { 8.0 }).max(0.0),
            g.status.h,
        ),
        11.0,
        Justify::Left,
        p.text_dim,
    );
    if show_stats {
        draw_text(
            c,
            &f.regular,
            &n.area.stats(),
            Rect::new(g.status.x, g.status.y, g.status.w - 10.0, g.status.h),
            11.0,
            Justify::Right,
            p.text_dim,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> f32 {
        s.chars().count() as f32 * 10.0
    }

    #[test]
    fn typing_is_one_undo_step_and_redo_restores_it() {
        let mut t = TextArea::new("");
        for c in "hello".chars() {
            t.insert(&c.to_string());
        }
        assert_eq!(t.text(), "hello");
        assert!(t.undo());
        assert_eq!(t.text(), "");
        assert!(!t.can_undo());
        assert!(t.redo());
        assert_eq!(t.text(), "hello");
    }

    #[test]
    fn deleting_and_typing_are_separate_steps() {
        let mut t = TextArea::new("");
        t.insert("a");
        t.insert("b");
        t.backspace();
        t.insert("c");
        assert_eq!(t.text(), "ac");
        t.undo();
        assert_eq!(t.text(), "a");
        t.undo();
        assert_eq!(t.text(), "ab");
        t.undo();
        assert_eq!(t.text(), "");
    }

    #[test]
    fn words_and_stats_count_like_the_original() {
        let t = TextArea::new("one  two\nthree");
        assert_eq!(t.words(), 3);
        assert_eq!(t.stats(), "3 words   14 chars");
        assert_eq!(TextArea::new("x").stats(), "1 word   1 chars");
        assert_eq!(TextArea::new("").stats(), "0 words   0 chars");
    }

    #[test]
    fn lines_wrap_at_words_and_keep_blank_lines() {
        let t = TextArea::new("aaa bbb ccc\n\nd");
        let l = t.layout(75.0, &m); // 7 chars per line
        let rows: Vec<String> = l.iter().map(|x| t.slice(x.start, x.end)).collect();
        assert_eq!(rows, ["aaa bbb ", "ccc", "", "d"]);
        let long = TextArea::new("abcdefghijkl");
        let l = long.layout(55.0, &m);
        assert_eq!(l.len(), 3);
        assert_eq!((l[0].end, l[1].end, l[2].end), (5, 10, 12));
    }

    #[test]
    fn a_trailing_newline_gives_an_empty_last_line() {
        let t = TextArea::new("ab\n");
        let l = t.layout(100.0, &m);
        assert_eq!(l.len(), 2);
        assert_eq!(l[1], Line { start: 3, end: 3 });
    }

    #[test]
    fn up_and_down_keep_the_column() {
        let mut t = TextArea::new("abcdef\nab\nabcdef");
        let l = t.layout(500.0, &m);
        t.put(5, false);
        t.down(false, &l, &m);
        assert_eq!(t.caret(), 9); // end of "ab"
        t.down(false, &l, &m);
        assert_eq!(t.caret(), 15); // back to column 5
        t.up(false, &l, &m);
        t.up(false, &l, &m);
        assert_eq!(t.caret(), 5);
        t.up(false, &l, &m);
        assert_eq!(t.caret(), 0);
    }

    #[test]
    fn selection_cut_paste_and_replace() {
        let mut t = TextArea::new("hello world");
        t.select_word();
        assert_eq!(t.selected_text(), "hello");
        assert_eq!(t.cut().as_deref(), Some("hello"));
        assert_eq!(t.text(), " world");
        t.insert("a\r\nb\u{7}");
        assert_eq!(t.text(), "a\nb world");
        t.select_all();
        t.insert("x");
        assert_eq!(t.text(), "x");
        t.undo();
        assert_eq!(t.text(), "a\nb world");
    }

    #[test]
    fn home_and_end_use_the_wrapped_line() {
        let mut t = TextArea::new("aaa bbb ccc");
        let l = t.layout(75.0, &m);
        t.put(9, false);
        t.home(false, &l);
        assert_eq!(t.caret(), 8);
        t.end(false, &l);
        assert_eq!(t.caret(), 11);
        t.put(2, false);
        t.end(false, &l);
        assert_eq!(
            t.caret(),
            7,
            "the caret stays before the space that wrapped"
        );
    }

    #[test]
    fn autosave_timing_and_failure_follow_the_session_rules() {
        let mut n = NotesState::default();
        n.load("start", "Song");
        n.area.insert("x");
        n.edited(1000.0);
        assert_eq!(n.state, SaveState::Pending);
        assert!(!n.tick(2199.0));
        assert!(n.tick(2200.0));
        n.saved(Err("disk full".into()), 2200.0);
        assert_eq!(n.state, SaveState::Failed);
        assert!(!n.tick(7199.0));
        assert!(n.tick(7200.0));
        n.saved(Ok(()), 7200.0);
        assert_eq!(n.state, SaveState::Saved);
        assert!(!n.tick(99999.0));
        // an edit that gives the saved text back needs no save
        let mut m2 = NotesState::default();
        m2.load("a", "S");
        m2.area.insert("b");
        m2.area.backspace();
        m2.edited(0.0);
        assert_eq!(m2.state, SaveState::Saved);
    }

    #[test]
    fn the_panel_leaves_room_for_the_song() {
        let n = NotesState::default();
        let g = n.geometry(Rect::new(300.0, 52.0, 1180.0, 700.0));
        assert_eq!(g.panel.w, 340.0);
        assert_eq!(g.panel.right(), 1480.0);
        let narrow = n.geometry(Rect::new(0.0, 52.0, 600.0, 700.0));
        assert_eq!(narrow.panel.w, 235.0, "600 - 360 song - 5 splitter");
        let mut wide = NotesState {
            width: 5000.0,
            ..Default::default()
        };
        assert_eq!(wide.width_in(1000.0), 635.0);
        wide.width = 10.0;
        assert_eq!(wide.width_in(1000.0), MIN_WIDTH);
    }
}
