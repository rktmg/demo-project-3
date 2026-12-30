//! The Project Notes panel inside the Studio (JUCE `MainComponent::setNotesOpen`, `NotesPanel`): open / close, mouse, keys,
//! scrolling. The panel docks to the right of the arrangement area (below the header, above the lower zone); the lower zone keeps
//! its full width. Writing the notes to the project file is done by the host (`notes_flush_due` / `notes_saved`).
use super::*;
use crate::lcd::UiFonts;
use crate::notes::{Geometry, NotesState, SaveState, FONT};
use crate::tips;
use crate::tooltip::TipTarget;

/// Keys the notes editor understands (the host maps its key events to these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Enter,
    Tab,
    Escape,
    /// With the command key: a, c, x, v, z, y
    Char(char),
}

impl StudioApp {
    /// The part of the window the panel may use.
    pub fn notes_region(&self) -> Rect {
        let x = crate::studio::side_w();
        let y = 52.0;
        Rect::new(
            x,
            y,
            (crate::studio::vw() - x).max(0.0),
            (crate::studio::tab_y() - y).max(0.0),
        )
    }

    pub fn notes_geometry(&self) -> Geometry {
        self.studio.notes.geometry(self.notes_region())
    }

    /// Options > Plugin Manager: the Dashboard's Plugin Manager page.
    pub fn show_plugin_manager(&mut self) {
        self.show_dashboard();
        self.dashboard.page = crate::pluginmgr::PAGE;
    }

    /// Window > Reset Layout (JUCE `MainComponent::resetLayout`): the sidebar goes back to its default width, the docked
    /// editor panel to its default total height (320, at every window height), and the Notes panel to its default width.
    /// The side panel is also expanded, as before. The Dashboard preferences are marked changed, so the shell saves the
    /// defaults and a restart does not bring back the old sizes. The editor panel's own Hide / Full / floating state is
    /// not changed (JUCE does not change it either).
    pub fn reset_layout(&mut self) {
        self.set_side_collapsed(false);
        crate::studio::set_side_width(crate::studio::SIDE_W);
        crate::studio::set_lower_override(None);
        self.studio.notes.width = crate::notes::DEFAULT_WIDTH;
        self.prefs_changed = true;
        self.studio.status_message =
            "Layout reset: sidebar, lower zone and notes panel are back to their default sizes."
                .into();
    }

    /// True while the keyboard goes to the notes editor.
    pub fn notes_focused(&self) -> bool {
        self.screen == Screen::Studio && self.studio.notes.open && self.studio.notes.focused
    }

    /// Header Notes button / View menu: open the panel (focus in the editor) or close it. Closing saves first; if the notes
    /// cannot be written the panel stays open.
    pub fn toggle_notes(&mut self) {
        let n = &mut self.studio.notes;
        if !n.open {
            n.open = true;
            n.focused = true;
            return;
        }
        self.request_notes_close();
    }

    pub fn request_notes_close(&mut self) {
        let n = &mut self.studio.notes;
        if n.state == SaveState::Saved {
            n.open = false;
            n.focused = false;
            n.dragging_text = false;
            n.dragging_splitter = None;
        } else {
            n.closing = true;
            n.flush_requested = true;
        }
    }

    /// The host reports what writing the notes did (`NotesSession::flush`).
    pub fn notes_saved(&mut self, result: Result<(), String>) {
        let now = self.clock * 1000.0;
        let n = &mut self.studio.notes;
        let failed = result.as_ref().err().cloned();
        n.saved(result, now);
        if n.closing {
            n.closing = false;
            match failed {
                None => {
                    n.open = false;
                    n.focused = false;
                }
                Some(_) => {
                    self.studio.status_message = "Notes panel kept open: the notes could not be saved yet. Fix the problem or press Retry save.".into();
                }
            }
        } else if let Some(e) = failed {
            self.studio.status_message = format!("Notes could NOT be saved: {e}");
        }
    }

    /// True when the host should write the notes now.
    pub fn notes_flush_due(&mut self) -> bool {
        let now = self.clock * 1000.0;
        self.studio.notes.tick(now)
    }

    fn notes_metrics(f: &UiFonts) -> impl Fn(&str) -> f32 + '_ {
        move |s: &str| f.regular.text_width(s, FONT)
    }

    /// The editor changed the text.
    fn notes_edited(&mut self, f: &UiFonts) {
        let now = self.clock * 1000.0;
        let g = self.notes_geometry();
        let m = Self::notes_metrics(f);
        let lines = self
            .studio
            .notes
            .area
            .layout(NotesState::text_width(g.editor), &m);
        self.studio
            .notes
            .area
            .reveal_caret(&lines, NotesState::view_height(g.editor));
        self.studio.notes.edited(now);
    }

    /// A press anywhere in the window. Returns true when the panel took it.
    pub fn notes_down(&mut self, x: f32, y: f32, shift: bool, clicks: u32, f: &UiFonts) -> bool {
        if !self.studio.notes.open {
            return false;
        }
        let g = self.notes_geometry();
        if hit(g.splitter, x, y) {
            self.studio.notes.dragging_splitter = Some((x, self.studio.notes.width));
            return true;
        }
        if !hit(g.panel, x, y) {
            self.studio.notes.focused = false; // a click elsewhere takes the keyboard away
            return false;
        }
        if hit(g.close, x, y) {
            self.request_notes_close();
            return true;
        }
        if hit(g.undo, x, y) {
            self.studio.notes.area.undo();
            self.notes_edited(f);
            self.studio.notes.focused = true;
            return true;
        }
        if hit(g.redo, x, y) {
            self.studio.notes.area.redo();
            self.notes_edited(f);
            self.studio.notes.focused = true;
            return true;
        }
        if g.retry.is_some_and(|r| hit(r, x, y)) {
            self.studio.notes.flush_requested = true;
            return true;
        }
        if hit(g.editor, x, y) {
            let m = Self::notes_metrics(f);
            let n = &mut self.studio.notes;
            n.focused = true;
            let lines = n.area.layout(NotesState::text_width(g.editor), &m);
            let (ox, oy) = NotesState::text_origin(g.editor);
            n.area
                .click(&lines, x - ox, y - oy + n.area.scroll_y, shift, &m);
            if clicks >= 3 {
                n.area.select_all();
            } else if clicks == 2 {
                n.area.select_word();
            }
            n.dragging_text = true;
            return true;
        }
        true
    }

    /// The pointer moved with the button down.
    pub fn notes_drag(&mut self, x: f32, y: f32, f: &UiFonts) -> bool {
        if let Some((x0, w0)) = self.studio.notes.dragging_splitter {
            self.studio.notes.width = w0 - (x - x0);
            return true;
        }
        if !self.studio.notes.dragging_text {
            return false;
        }
        let g = self.notes_geometry();
        let m = Self::notes_metrics(f);
        let n = &mut self.studio.notes;
        let lines = n.area.layout(NotesState::text_width(g.editor), &m);
        let (ox, oy) = NotesState::text_origin(g.editor);
        n.area
            .click(&lines, x - ox, y - oy + n.area.scroll_y, true, &m);
        n.area
            .reveal_caret(&lines, NotesState::view_height(g.editor));
        true
    }

    pub(super) fn notes_release(&mut self) {
        self.studio.notes.dragging_text = false;
        self.studio.notes.dragging_splitter = None;
    }

    /// Mouse wheel over the editor.
    pub fn notes_wheel(&mut self, x: f32, y: f32, dy: f32, f: &UiFonts) -> bool {
        if !self.studio.notes.open {
            return false;
        }
        let g = self.notes_geometry();
        if !hit(g.panel, x, y) {
            return false;
        }
        let m = Self::notes_metrics(f);
        let n = &mut self.studio.notes;
        let lines = n.area.layout(NotesState::text_width(g.editor), &m);
        n.area.scroll_y -= dy * 3.0 * crate::notes::LINE_H;
        n.area
            .clamp_scroll(&lines, NotesState::view_height(g.editor));
        true
    }

    /// Typed text.
    pub fn notes_text(&mut self, ch: char, f: &UiFonts) -> bool {
        if !self.notes_focused() {
            return false;
        }
        if self.studio.notes.area.insert(&ch.to_string()) {
            self.notes_edited(f);
        }
        true
    }

    /// A key press while the editor has the keyboard.
    pub fn notes_key(&mut self, k: NotesKey, shift: bool, cmd: bool, f: &UiFonts) -> bool {
        if !self.notes_focused() {
            return false;
        }
        let g = self.notes_geometry();
        let m = Self::notes_metrics(f);
        let lines = self
            .studio
            .notes
            .area
            .layout(NotesState::text_width(g.editor), &m);
        let page = ((NotesState::view_height(g.editor) / crate::notes::LINE_H) as usize).max(1);
        let mut changed = false;
        {
            let a = &mut self.studio.notes.area;
            match k {
                NotesKey::Left => a.left(shift, cmd),
                NotesKey::Right => a.right(shift, cmd),
                NotesKey::Up => a.up(shift, &lines, &m),
                NotesKey::Down => a.down(shift, &lines, &m),
                NotesKey::PageUp => (0..page).for_each(|_| a.up(shift, &lines, &m)),
                NotesKey::PageDown => (0..page).for_each(|_| a.down(shift, &lines, &m)),
                NotesKey::Home if cmd => a.start_of_text(shift),
                NotesKey::End if cmd => a.end_of_text(shift),
                NotesKey::Home => a.home(shift, &lines),
                NotesKey::End => a.end(shift, &lines),
                NotesKey::Backspace => changed = a.backspace(),
                NotesKey::Delete => changed = a.delete(),
                NotesKey::Enter => changed = a.insert("\n"),
                NotesKey::Tab => changed = a.insert("\t"),
                NotesKey::Escape => self.studio.notes.focused = false,
                NotesKey::Char('a') if cmd => a.select_all(),
                NotesKey::Char('c') if cmd => {
                    let s = a.selected_text();
                    if !s.is_empty() {
                        self.studio.notes.clipboard = s;
                    }
                }
                NotesKey::Char('x') if cmd => {
                    if let Some(s) = a.cut() {
                        self.studio.notes.clipboard = s;
                        changed = true;
                    }
                }
                NotesKey::Char('v') if cmd => {
                    let clip = self.studio.notes.clipboard.clone();
                    changed = self.studio.notes.area.insert(&clip);
                }
                NotesKey::Char('z') if cmd => {
                    changed = if shift { a.redo() } else { a.undo() };
                }
                NotesKey::Char('y') if cmd => changed = a.redo(),
                NotesKey::Char(_) => return true, // typed characters arrive as text
            }
        }
        if changed {
            self.notes_edited(f);
        } else {
            let lines = self
                .studio
                .notes
                .area
                .layout(NotesState::text_width(g.editor), &m);
            self.studio
                .notes
                .area
                .reveal_caret(&lines, NotesState::view_height(g.editor));
        }
        true
    }

    /// The Project Notes panel: close, undo, redo, Retry save and the editor itself (the rectangles of `notes_down`).
    pub(super) fn notes_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        if !self.studio.notes.open {
            return None;
        }
        let g = self.notes_geometry();
        use tips::notes as t;
        if hit(g.splitter, x, y) {
            return Some(TipTarget::new("notes.splitter", g.splitter, t::SPLITTER));
        }
        if !hit(g.panel, x, y) {
            return None;
        }
        if hit(g.close, x, y) {
            return Some(TipTarget::new("notes.close", g.close, t::CLOSE));
        }
        if hit(g.undo, x, y) {
            return Some(TipTarget::new("notes.undo", g.undo, t::UNDO));
        }
        if hit(g.redo, x, y) {
            return Some(TipTarget::new("notes.redo", g.redo, t::REDO));
        }
        if let Some(r) = g.retry {
            if hit(r, x, y) {
                return Some(TipTarget::new("notes.retry", r, t::RETRY));
            }
        }
        if hit(g.editor, x, y) {
            return Some(TipTarget::new("notes.editor", g.editor, t::EDITOR));
        }
        None
    }

    /// The panel, over the arrangement area.
    pub(super) fn draw_notes(&self, c: &mut Canvas, f: &UiFonts) {
        if !self.studio.notes.open {
            return;
        }
        let g = self.notes_geometry();
        crate::notes::draw_notes_panel_ex(
            c,
            self.theme.palette(),
            f,
            &g,
            &self.studio.notes,
            self.clock * 1000.0,
            self.studio.hover_pos,
        );
    }
}
