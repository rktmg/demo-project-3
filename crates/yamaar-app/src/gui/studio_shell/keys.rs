//! Keyboard input: text entry, shortcuts and key dispatch.

use super::*;

impl StudioShell {
    /// Typed text (a printable character): the Notes editor when it has the keyboard, else the focused field.
    pub fn handle_text(&mut self, ch: char) -> bool {
        if self.app.render_modal() {
            return self.app.text_input(ch);
        }
        self.app.notes_text(ch, &self.fonts) || self.app.text_input(ch)
    }

    /// One key press: a shortcut row waiting for its key, the computer keyboard, the shortcut table, then the
    /// editors' own fixed keys. Returns true when something changed.
    pub fn handle_key_down(&mut self, key: &w::Key, mods: &w::Modifiers) -> bool {
        let changed = self.dispatch_key(key, mods);
        self.drive_settings();
        changed
    }

    pub(super) fn dispatch_key(&mut self, key: &w::Key, mods: &w::Modifiers) -> bool {
        use yamaar_ui::settings::ShortcutCommand as C;
        let chord = chord_of(key, mods);
        let command = mods.ctrl || mods.meta;
        if self.app.settings_capturing() {
            self.app.settings_capture(chord);
            return true;
        }
        // The Render window is modal: only its own keys reach the app. Typing comes through `handle_text`, and
        // Space and printable keys are left to it here, so no Studio shortcut, menu key or computer keyboard runs.
        if self.app.render_modal() {
            let k = match key {
                w::Key::Escape => Some(AppKey::Escape),
                w::Key::Enter => Some(AppKey::Enter),
                w::Key::Backspace => Some(AppKey::Backspace),
                w::Key::Delete => Some(AppKey::Delete),
                w::Key::Left => Some(AppKey::Left),
                w::Key::Right => Some(AppKey::Right),
                w::Key::Home => Some(AppKey::Home),
                w::Key::End => Some(AppKey::End),
                _ => None,
            };
            return k.is_some_and(|k| self.app.key(k));
        }
        // Alt+letter / F10 open the menu bar (macOS has its own native menu keys)
        if !cfg!(target_os = "macos") {
            if matches!(key, w::Key::F(10)) {
                return self.app.menu_mnemonic(None, &self.fonts);
            }
            if let (w::Key::Char(c), true, false) = (key, mods.alt, command) {
                if self.app.menu_mnemonic(Some(*c), &self.fonts) {
                    return true;
                }
            }
        }
        if self.app.notes_focused() && !(command && matches!(key, w::Key::Char('s'))) {
            use yamaar_ui::app::NotesKey as N;
            let k = match key {
                w::Key::Left => Some(N::Left),
                w::Key::Right => Some(N::Right),
                w::Key::Up => Some(N::Up),
                w::Key::Down => Some(N::Down),
                w::Key::Home => Some(N::Home),
                w::Key::End => Some(N::End),
                w::Key::PageUp => Some(N::PageUp),
                w::Key::PageDown => Some(N::PageDown),
                w::Key::Backspace => Some(N::Backspace),
                w::Key::Delete => Some(N::Delete),
                w::Key::Enter => Some(N::Enter),
                w::Key::Tab => Some(N::Tab),
                w::Key::Escape => Some(N::Escape),
                w::Key::Char(c) => Some(N::Char(*c)),
                _ => None,
            };
            if let Some(k) = k {
                return self.app.notes_key(k, mods.shift, command, &self.fonts);
            }
        }
        if self.app.piano_focused() {
            use yamaar_ui::app::PianoKey as P;
            let k = match key {
                w::Key::Delete | w::Key::Backspace => Some(P::Delete),
                w::Key::Left => Some(P::Left),
                w::Key::Right => Some(P::Right),
                w::Key::Up => Some(P::Up),
                w::Key::Down => Some(P::Down),
                w::Key::Char(c) => Some(P::Char(c.to_ascii_lowercase())),
                _ => None,
            };
            if let Some(k) = k {
                if self.app.piano_key(k, mods.shift, command, mods.alt) {
                    return true;
                }
            }
        }
        if self.app.audio_focused() {
            use yamaar_ui::app::EditorKey as E;
            let k = match key {
                w::Key::Delete | w::Key::Backspace => Some(E::Delete),
                w::Key::Char(c) => Some(E::Char(c.to_ascii_lowercase())),
                _ => None,
            };
            if let Some(k) = k {
                if self.app.audio_key(k, mods.shift, command) {
                    return true;
                }
            }
        }
        let text = self.app.text_focus();
        if let w::Key::Char(c) = key {
            // the computer keyboard plays notes in the workspace only
            if self.app.screen == Screen::Studio
                && self.app.computer_key(*c, true, command, mods.alt)
            {
                return true;
            }
        }
        if !text {
            if let Some(k) = chord {
                if let Some(cmd) = self.app.studio.settings.shortcuts.find(&k) {
                    return match cmd {
                        C::PlayPause => self.app.key(AppKey::Space),
                        C::ReturnToStart => self.app.key(AppKey::Home),
                        C::Undo => self.app.key(AppKey::Undo),
                        C::Redo => self.app.key(AppKey::Redo),
                        C::Save => self.app.key(AppKey::Save),
                        C::ScaleUp => {
                            self.zoom_step(1);
                            true
                        }
                        C::ScaleDown => {
                            self.zoom_step(-1);
                            true
                        }
                        C::ScaleAuto => {
                            self.zoom_automatic();
                            true
                        }
                    };
                }
                // a default key that was given to another key does nothing any more
                if yamaar_ui::settings::ShortcutMap::default()
                    .find(&k)
                    .is_some()
                {
                    return false;
                }
            }
        }
        let k = match key {
            // inside a text field the old fixed keys stay (undo, save, space ...)
            w::Key::Char('z') if text && command => Some(if mods.shift {
                AppKey::Redo
            } else {
                AppKey::Undo
            }),
            w::Key::Char('y') if text && command => Some(AppKey::Redo),
            w::Key::Char('s') if text && command => Some(AppKey::Save),
            w::Key::Char('d') if command => Some(AppKey::Duplicate),
            w::Key::Char('c') if command && !text => Some(AppKey::Copy),
            w::Key::Char('x') if command && !text => Some(AppKey::Cut),
            w::Key::Char('v') if command && !text => Some(AppKey::Paste),
            w::Key::Char(_) if command => None,
            w::Key::Char('s') => Some(AppKey::Split),
            w::Key::Char(c) => Some(AppKey::Char(*c)),
            w::Key::Delete => Some(AppKey::Delete),
            w::Key::Backspace => Some(AppKey::Backspace),
            w::Key::Enter => Some(AppKey::Enter),
            w::Key::Escape => Some(AppKey::Escape),
            w::Key::Space => Some(AppKey::Space),
            w::Key::Home => Some(AppKey::Home),
            w::Key::End => Some(AppKey::End),
            w::Key::Left => Some(AppKey::Left),
            w::Key::Right => Some(AppKey::Right),
            _ => None,
        };
        k.is_some_and(|k| self.app.key(k))
    }
}
