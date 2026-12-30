//! The program-wide keyboard shortcuts as ONE table: command -> keys (`Models/ShortcutMap.h/.cpp`). Defaults are the keys
//! the program always had; only overrides are saved. What cannot be bound: keys that edit text or belong to the editors,
//! plain letters / digits (they type or play the computer keyboard), and a key another command already uses.
//! Pure model: the host reads and writes the file (`to_overrides` / `from_overrides`).

use super::chord::{Chord, KeyCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutCommand {
    PlayPause,
    ReturnToStart,
    Undo,
    Redo,
    Save,
    ScaleUp,
    ScaleDown,
    ScaleAuto,
}

pub const ALL_COMMANDS: [ShortcutCommand; 8] = [
    ShortcutCommand::PlayPause,
    ShortcutCommand::ReturnToStart,
    ShortcutCommand::Undo,
    ShortcutCommand::Redo,
    ShortcutCommand::Save,
    ShortcutCommand::ScaleUp,
    ShortcutCommand::ScaleDown,
    ShortcutCommand::ScaleAuto,
];

impl ShortcutCommand {
    /// The name in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "playPause",
            Self::ReturnToStart => "returnToStart",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Save => "save",
            Self::ScaleUp => "scaleUp",
            Self::ScaleDown => "scaleDown",
            Self::ScaleAuto => "scaleAuto",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Play / pause",
            Self::ReturnToStart => "Return to start",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Save => "Save project",
            Self::ScaleUp => "Interface scale larger",
            Self::ScaleDown => "Interface scale smaller",
            Self::ScaleAuto => "Interface scale automatic",
        }
    }

    pub fn index(self) -> usize {
        ALL_COMMANDS.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn defaults(self) -> Vec<Chord> {
        use KeyCode::*;
        let k = |c: char, ctrl: bool, shift: bool| Chord::new(Char(c), ctrl, shift, false);
        match self {
            Self::PlayPause => vec![Chord::plain(Space)],
            Self::ReturnToStart => vec![Chord::plain(Home)],
            Self::Undo => vec![Chord::ctrl('z')],
            Self::Redo => vec![Chord::ctrl('y'), Chord::ctrl_shift('z')],
            Self::Save => vec![Chord::ctrl('s')],
            Self::ScaleUp => vec![
                k('+', true, false),
                k('=', true, false),
                k('+', true, true),
                k('=', true, true),
                Chord::new(NumAdd, true, false, false),
            ],
            Self::ScaleDown => vec![
                k('-', true, false),
                k('_', true, true),
                k('-', true, true),
                Chord::new(NumSub, true, false, false),
            ],
            Self::ScaleAuto => vec![k('0', true, false), Chord::new(Num0, true, false, false)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckResult {
    Ok,
    Reserved,
    NeedsModifier,
    Conflict(ShortcutCommand),
}

fn special_ok(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::Space
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Insert
            | KeyCode::F(_)
    )
}

fn reserved(c: &Chord) -> bool {
    if matches!(
        c.code,
        KeyCode::Escape
            | KeyCode::Tab
            | KeyCode::Enter
            | KeyCode::Delete
            | KeyCode::Backspace
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
    ) {
        return true;
    }
    if c.ctrl && !c.alt {
        if let KeyCode::Char(ch) = c.code {
            if "cxvadiqw".contains(ch) {
                return true;
            }
        }
    }
    c.alt && !c.ctrl && !c.shift && c.code == KeyCode::F(4)
}

/// Allowed without looking at other commands (what a settings file may contain).
fn bindable(c: &Chord) -> bool {
    !reserved(c) && (c.ctrl || special_ok(c.code))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutMap {
    bindings: Vec<Vec<Chord>>,
}

impl Default for ShortcutMap {
    fn default() -> Self {
        ShortcutMap {
            bindings: ALL_COMMANDS.iter().map(|c| c.defaults()).collect(),
        }
    }
}

impl ShortcutMap {
    pub fn keys(&self, c: ShortcutCommand) -> &[Chord] {
        &self.bindings[c.index()]
    }

    pub fn is_default(&self, c: ShortcutCommand) -> bool {
        self.keys(c) == c.defaults().as_slice()
    }

    pub fn has_overrides(&self) -> bool {
        ALL_COMMANDS.iter().any(|c| !self.is_default(*c))
    }

    /// The command a key press runs.
    pub fn find(&self, k: &Chord) -> Option<ShortcutCommand> {
        ALL_COMMANDS
            .iter()
            .copied()
            .find(|c| self.keys(*c).contains(k))
    }

    pub fn check(&self, c: ShortcutCommand, k: &Chord) -> CheckResult {
        if reserved(k) {
            return CheckResult::Reserved;
        }
        if !k.ctrl && !special_ok(k.code) {
            return CheckResult::NeedsModifier;
        }
        match self.find(k) {
            Some(other) if other != c => CheckResult::Conflict(other),
            _ => CheckResult::Ok,
        }
    }

    /// The sentence the Settings page shows (`ShortcutMap::explain`).
    pub fn explain(result: CheckResult, k: &Chord) -> String {
        let d = k.display();
        match result {
            CheckResult::Ok => format!("{d} is set."),
            CheckResult::Reserved => format!("{d} is used for editing and cannot be a shortcut."),
            CheckResult::NeedsModifier => format!(
                "{d} types a letter or is used in the editors. Hold Ctrl / Cmd, or use a function key, Home, End, Page Up / Down, Insert or Space."
            ),
            CheckResult::Conflict(o) => {
                format!("{d} already runs \"{}\". Change that one first.", o.label())
            }
        }
    }

    /// The command's keys become this one key when `check` says Ok. Returns the check; `changed` tells whether the
    /// table changed (so the host saves it).
    pub fn set_primary(&mut self, c: ShortcutCommand, k: Chord) -> (CheckResult, bool) {
        let r = self.check(c, &k);
        if r != CheckResult::Ok {
            return (r, false);
        }
        let list = &mut self.bindings[c.index()];
        if list.len() == 1 && list[0] == k {
            return (r, false);
        }
        *list = vec![k];
        (r, true)
    }

    /// Back to the default keys. A default key another command took meanwhile is not taken back. Returns
    /// `(all defaults again, table changed)`.
    pub fn reset(&mut self, c: ShortcutCommand) -> (bool, bool) {
        let free: Vec<Chord> = c
            .defaults()
            .into_iter()
            .filter(|k| self.find(k).is_none_or(|o| o == c))
            .collect();
        if free.is_empty() {
            return (false, false);
        }
        let changed = self.bindings[c.index()] != free;
        self.bindings[c.index()] = free;
        (self.is_default(c), changed)
    }

    pub fn reset_all(&mut self) -> bool {
        let was = self.has_overrides();
        *self = ShortcutMap::default();
        was
    }

    /// The overrides only: `(command id, key texts)`.
    pub fn to_overrides(&self) -> Vec<(String, Vec<String>)> {
        ALL_COMMANDS
            .iter()
            .filter(|c| !self.is_default(**c))
            .map(|c| {
                (
                    c.id().to_string(),
                    self.keys(*c).iter().map(|k| k.describe()).collect(),
                )
            })
            .collect()
    }

    /// Loads overrides, ignoring unknown commands and keys that are not allowed, and sending a command back to its
    /// defaults when two commands would share a key (a hand-edited file can never make two commands share a key).
    pub fn from_overrides(items: &[(String, Vec<String>)]) -> ShortcutMap {
        let mut m = ShortcutMap::default();
        let mut overridden = vec![false; ALL_COMMANDS.len()];
        for (i, c) in ALL_COMMANDS.iter().enumerate() {
            let Some((_, texts)) = items.iter().find(|(id, _)| id == c.id()) else {
                continue;
            };
            let mut keys: Vec<Chord> = Vec::new();
            for t in texts {
                if let Some(k) = Chord::parse(t) {
                    if bindable(&k) && !keys.contains(&k) {
                        keys.push(k);
                    }
                }
            }
            if !keys.is_empty() {
                m.bindings[i] = keys;
                overridden[i] = true;
            }
        }
        for _ in 0..2 * ALL_COMMANDS.len() {
            let mut loser = None;
            'find: for a in 0..ALL_COMMANDS.len() {
                for b in a + 1..ALL_COMMANDS.len() {
                    if m.bindings[a].iter().any(|k| m.bindings[b].contains(k)) {
                        loser = if overridden[b] {
                            Some(b)
                        } else if overridden[a] {
                            Some(a)
                        } else {
                            None
                        };
                        break 'find;
                    }
                }
            }
            let Some(l) = loser else { break };
            m.bindings[l] = ALL_COMMANDS[l].defaults();
            overridden[l] = false;
        }
        m
    }

    /// "Always available" block of the shortcut list, from the real table.
    pub fn help_block(&self) -> String {
        let mut out = String::new();
        for c in ALL_COMMANDS {
            let keys: Vec<String> = self.keys(c).iter().take(2).map(|k| k.display()).collect();
            out.push_str(&format!("  {}  -  {}\n", keys.join("  or  "), c.label()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CheckResult as R;
    use ShortcutCommand as C;

    fn no_two_share(m: &ShortcutMap) {
        for a in 0..ALL_COMMANDS.len() {
            for b in a + 1..ALL_COMMANDS.len() {
                for ka in m.keys(ALL_COMMANDS[a]) {
                    assert!(!m.keys(ALL_COMMANDS[b]).contains(ka));
                }
            }
        }
    }

    #[test]
    fn defaults_match_the_original_table() {
        let m = ShortcutMap::default();
        assert!(!m.has_overrides());
        assert_eq!(m.find(&Chord::plain(KeyCode::Space)), Some(C::PlayPause));
        assert_eq!(m.find(&Chord::plain(KeyCode::Home)), Some(C::ReturnToStart));
        assert_eq!(m.find(&Chord::ctrl('z')), Some(C::Undo));
        assert_eq!(m.find(&Chord::ctrl('y')), Some(C::Redo));
        assert_eq!(m.find(&Chord::ctrl_shift('z')), Some(C::Redo));
        assert_eq!(m.find(&Chord::ctrl('s')), Some(C::Save));
        assert_eq!(m.find(&Chord::ctrl('=')), Some(C::ScaleUp));
        assert_eq!(
            m.find(&Chord::new(KeyCode::Char('+'), true, true, false)),
            Some(C::ScaleUp)
        );
        assert_eq!(
            m.find(&Chord::new(KeyCode::NumAdd, true, false, false)),
            Some(C::ScaleUp)
        );
        assert_eq!(m.find(&Chord::ctrl('-')), Some(C::ScaleDown));
        assert_eq!(
            m.find(&Chord::new(KeyCode::Char('_'), true, true, false)),
            Some(C::ScaleDown)
        );
        assert_eq!(m.find(&Chord::ctrl('0')), Some(C::ScaleAuto));
        assert_eq!(
            m.find(&Chord::new(KeyCode::Num0, true, false, false)),
            Some(C::ScaleAuto)
        );
        // keys that were never shortcuts
        for k in [
            Chord::plain(KeyCode::End),
            Chord::plain(KeyCode::Char('s')),
            Chord::new(KeyCode::Char('z'), false, true, false),
            Chord::new(KeyCode::Space, true, false, false),
            Chord::new(KeyCode::Char('z'), false, false, true),
        ] {
            assert_eq!(m.find(&k), None, "{}", k.display());
        }
        let help = m.help_block();
        assert!(help.contains("Space  -  Play / pause"));
        assert!(help.contains("Home  -  Return to start"));
        assert!(help.contains("Save project"));
        assert!(help.contains("Ctrl+Y  or  Ctrl+Shift+Z  -  Redo"));
        no_two_share(&m);
    }

    #[test]
    fn rebinding_follows_the_rules_and_never_takes_a_key_from_another_command() {
        let mut m = ShortcutMap::default();
        let f5 = Chord::plain(KeyCode::F(5));
        assert_eq!(m.set_primary(C::PlayPause, f5), (R::Ok, true));
        assert_eq!(m.find(&f5), Some(C::PlayPause));
        assert_eq!(m.find(&Chord::plain(KeyCode::Space)), None);
        assert!(!m.is_default(C::PlayPause) && m.has_overrides());

        let expect = |m: &mut ShortcutMap, c: C, k: Chord, r: R| {
            let before = m.keys(c).to_vec();
            let (res, changed) = m.set_primary(c, k);
            assert_eq!(res, r, "{}", k.display());
            assert!(!changed && m.keys(c) == before.as_slice());
            assert!(!ShortcutMap::explain(res, &k).is_empty());
        };
        expect(
            &mut m,
            C::Save,
            Chord::plain(KeyCode::Char('s')),
            R::NeedsModifier,
        );
        expect(
            &mut m,
            C::Save,
            Chord::new(KeyCode::Char('1'), false, true, false),
            R::NeedsModifier,
        );
        expect(&mut m, C::Save, Chord::plain(KeyCode::Escape), R::Reserved);
        expect(
            &mut m,
            C::Save,
            Chord::new(KeyCode::Delete, true, false, false),
            R::Reserved,
        );
        expect(
            &mut m,
            C::Save,
            Chord::new(KeyCode::Left, false, false, true),
            R::Reserved,
        );
        expect(&mut m, C::Save, Chord::ctrl('c'), R::Reserved);
        expect(&mut m, C::Save, Chord::ctrl_shift('a'), R::Reserved);
        expect(&mut m, C::Save, Chord::ctrl('z'), R::Conflict(C::Undo));
        expect(&mut m, C::Save, f5, R::Conflict(C::PlayPause));
        let (r, _) = m.set_primary(C::Save, Chord::ctrl('z'));
        assert!(ShortcutMap::explain(r, &Chord::ctrl('z')).contains("Undo"));
        assert_eq!(m.set_primary(C::Save, Chord::ctrl('s')), (R::Ok, false));
        assert_eq!(
            m.set_primary(C::Save, Chord::new(KeyCode::Char('s'), true, false, true))
                .0,
            R::Ok
        );
        assert_eq!(m.find(&Chord::ctrl('s')), None);
        assert_eq!(m.set_primary(C::Undo, Chord::ctrl('s')).0, R::Ok);
        for code in [
            KeyCode::F(12),
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Insert,
            KeyCode::Space,
        ] {
            assert_ne!(
                m.check(C::ReturnToStart, &Chord::plain(code)),
                R::NeedsModifier
            );
        }
        // reset: a key somebody else took meanwhile is not taken back
        assert_eq!(m.reset(C::Save), (false, false));
        assert!(!m.is_default(C::Save));
        assert!(m.reset(C::Undo).0);
        assert!(m.is_default(C::Undo));
        assert!(m.reset(C::Save).0 && m.is_default(C::Save));
        assert!(m.reset_all());
        assert!(!m.has_overrides());
        no_two_share(&m);
    }

    #[test]
    fn the_file_keeps_only_the_changes() {
        let mut m = ShortcutMap::default();
        assert!(m.to_overrides().is_empty());
        m.set_primary(C::PlayPause, Chord::plain(KeyCode::F(5)));
        m.set_primary(C::Save, Chord::ctrl_shift('s'));
        let o = m.to_overrides();
        let ids: Vec<&str> = o.iter().map(|(i, _)| i.as_str()).collect();
        assert_eq!(ids, ["playPause", "save"]);
        let back = ShortcutMap::from_overrides(&o);
        assert_eq!(back, m);
        assert!(back.is_default(C::Undo) && back.is_default(C::Redo));
        // every default key survives a trip through its text
        for c in ALL_COMMANDS {
            for k in c.defaults() {
                assert_eq!(Chord::parse(&k.describe()), Some(k));
            }
        }
    }

    #[test]
    fn a_hand_edited_file_is_ignored_or_repaired() {
        let s = |a: &str, b: &[&str]| (a.to_string(), b.iter().map(|x| x.to_string()).collect());
        let m = ShortcutMap::from_overrides(&[
            s("nonsense", &["F1"]),
            s("undo", &["escape"]),
            s("redo", &["S"]),
            s("playPause", &["F6"]),
            s("returnToStart", &["F6"]),
            s("save", &["ctrl + shift + S", "nonsense key"]),
        ]);
        assert!(m.is_default(C::Undo) && m.is_default(C::Redo));
        assert_eq!(m.keys(C::PlayPause), [Chord::plain(KeyCode::F(6))]);
        assert!(m.is_default(C::ReturnToStart));
        assert_eq!(m.keys(C::Save).len(), 1);
        no_two_share(&m);
        // damaged: nothing usable means the defaults
        for items in [vec![], vec![s("playPause", &[""])]] {
            assert!(!ShortcutMap::from_overrides(&items).has_overrides());
        }
    }
}
