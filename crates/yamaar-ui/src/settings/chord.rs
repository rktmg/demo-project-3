//! A key plus modifiers in one canonical form (`Models/ShortcutMap.h`, `struct Chord`): letters lower case, only
//! Shift / Ctrl / Alt. "Command" of the original is Ctrl here (on macOS the host folds Cmd into Ctrl; see
//! KNOWN_LIMITATIONS). Pure data: the window layer converts its own key type into a `KeyCode`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// A printable key, lower case ('a'..'z', '0'..'9', '+', '-', '=', ',', '.', ...).
    Char(char),
    Space,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    /// F1 ..= F35.
    F(u8),
    Escape,
    Tab,
    Enter,
    Delete,
    Backspace,
    Left,
    Right,
    Up,
    Down,
    NumAdd,
    NumSub,
    Num0,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub code: KeyCode,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Chord {
    pub fn new(code: KeyCode, ctrl: bool, shift: bool, alt: bool) -> Chord {
        let code = match code {
            KeyCode::Char(c) => KeyCode::Char(c.to_lowercase().next().unwrap_or(c)),
            other => other,
        };
        Chord {
            code,
            shift,
            ctrl,
            alt,
        }
    }

    pub fn plain(code: KeyCode) -> Chord {
        Chord::new(code, false, false, false)
    }

    pub fn ctrl(c: char) -> Chord {
        Chord::new(KeyCode::Char(c), true, false, false)
    }

    pub fn ctrl_shift(c: char) -> Chord {
        Chord::new(KeyCode::Char(c), true, true, false)
    }

    /// "Ctrl+Z", "Space", "Shift+F5": what the Settings page shows.
    pub fn display(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        match self.code {
            KeyCode::Char(c) => s.extend(c.to_uppercase()),
            KeyCode::Space => s.push_str("Space"),
            KeyCode::Home => s.push_str("Home"),
            KeyCode::End => s.push_str("End"),
            KeyCode::PageUp => s.push_str("Page Up"),
            KeyCode::PageDown => s.push_str("Page Down"),
            KeyCode::Insert => s.push_str("Insert"),
            KeyCode::F(n) => s.push_str(&format!("F{n}")),
            KeyCode::Escape => s.push_str("Escape"),
            KeyCode::Tab => s.push_str("Tab"),
            KeyCode::Enter => s.push_str("Return"),
            KeyCode::Delete => s.push_str("Delete"),
            KeyCode::Backspace => s.push_str("Backspace"),
            KeyCode::Left => s.push_str("Left"),
            KeyCode::Right => s.push_str("Right"),
            KeyCode::Up => s.push_str("Up"),
            KeyCode::Down => s.push_str("Down"),
            KeyCode::NumAdd => s.push_str("Numpad +"),
            KeyCode::NumSub => s.push_str("Numpad -"),
            KeyCode::Num0 => s.push_str("Numpad 0"),
        }
        s
    }

    /// The text stored in `shortcuts.json` ("ctrl + shift + Z", "spacebar", "F5"), the form JUCE's own
    /// `KeyPress::getTextDescription` writes.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("ctrl".into());
        }
        if self.shift {
            parts.push("shift".into());
        }
        if self.alt {
            parts.push("alt".into());
        }
        parts.push(match self.code {
            KeyCode::Char(c) => c.to_uppercase().collect(),
            KeyCode::Space => "spacebar".into(),
            KeyCode::Home => "home".into(),
            KeyCode::End => "end".into(),
            KeyCode::PageUp => "page up".into(),
            KeyCode::PageDown => "page down".into(),
            KeyCode::Insert => "insert".into(),
            KeyCode::F(n) => format!("F{n}"),
            KeyCode::Escape => "escape".into(),
            KeyCode::Tab => "tab".into(),
            KeyCode::Enter => "return".into(),
            KeyCode::Delete => "delete".into(),
            KeyCode::Backspace => "backspace".into(),
            KeyCode::Left => "cursor left".into(),
            KeyCode::Right => "cursor right".into(),
            KeyCode::Up => "cursor up".into(),
            KeyCode::Down => "cursor down".into(),
            KeyCode::NumAdd => "numpad +".into(),
            KeyCode::NumSub => "numpad -".into(),
            KeyCode::Num0 => "numpad 0".into(),
        });
        parts.join(" + ")
    }

    /// Inverse of `describe`; `None` when the text is not a key (a damaged or hand-edited file).
    pub fn parse(text: &str) -> Option<Chord> {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        let n = tokens.len();
        if n == 0 {
            return None;
        }
        // the key is the last token, or the last two ("numpad +", "page up", "cursor left")
        let lower = |i: usize| tokens[i].to_lowercase();
        let (code, key_tokens) = if n >= 2
            && matches!(lower(n - 2).as_str(), "numpad" | "page" | "cursor")
        {
            let c = match (lower(n - 2).as_str(), lower(n - 1).as_str()) {
                ("numpad", "+") | ("numpad", "add") => KeyCode::NumAdd,
                ("numpad", "-") | ("numpad", "subtract") => KeyCode::NumSub,
                ("numpad", "0") => KeyCode::Num0,
                ("page", "up") => KeyCode::PageUp,
                ("page", "down") => KeyCode::PageDown,
                ("cursor", "left") => KeyCode::Left,
                ("cursor", "right") => KeyCode::Right,
                ("cursor", "up") => KeyCode::Up,
                ("cursor", "down") => KeyCode::Down,
                _ => return None,
            };
            (c, 2)
        } else {
            let t = tokens[n - 1];
            let c = match t.to_lowercase().as_str() {
                "spacebar" | "space" => KeyCode::Space,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                "insert" => KeyCode::Insert,
                "escape" | "esc" => KeyCode::Escape,
                "tab" => KeyCode::Tab,
                "return" | "enter" => KeyCode::Enter,
                "delete" => KeyCode::Delete,
                "backspace" => KeyCode::Backspace,
                low => {
                    if let Some(num) = low.strip_prefix('f').and_then(|d| d.parse::<u8>().ok()) {
                        if (1..=35).contains(&num) {
                            KeyCode::F(num)
                        } else {
                            return None;
                        }
                    } else if t.chars().count() == 1 {
                        KeyCode::Char(t.chars().next()?)
                    } else {
                        return None;
                    }
                }
            };
            (c, 1)
        };
        for t in &tokens[..n - key_tokens] {
            match t.to_lowercase().as_str() {
                "+" => {}
                "ctrl" | "control" | "command" | "cmd" => ctrl = true,
                "shift" => shift = true,
                "alt" | "option" => alt = true,
                _ => return None,
            }
        }
        Some(Chord::new(code, ctrl, shift, alt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_text_round_trip() {
        for c in [
            Chord::ctrl('z'),
            Chord::ctrl_shift('z'),
            Chord::plain(KeyCode::Space),
            Chord::plain(KeyCode::F(5)),
            Chord::new(KeyCode::Char('+'), true, true, false),
            Chord::new(KeyCode::NumAdd, true, false, false),
            Chord::new(KeyCode::PageDown, false, false, true),
        ] {
            assert_eq!(Chord::parse(&c.describe()), Some(c), "{}", c.describe());
        }
        assert_eq!(Chord::ctrl('z').display(), "Ctrl+Z");
        assert_eq!(Chord::plain(KeyCode::Space).display(), "Space");
        assert_eq!(Chord::plain(KeyCode::F(5)).display(), "F5");
    }

    #[test]
    fn letters_are_canonical_and_junk_is_refused() {
        assert_eq!(
            Chord::new(KeyCode::Char('Z'), true, false, false),
            Chord::ctrl('z')
        );
        for bad in ["", "nonsense key", "F99", "ctrl + banana", "numpad x"] {
            assert_eq!(Chord::parse(bad), None, "{bad}");
        }
    }
}
