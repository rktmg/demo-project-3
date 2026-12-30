//! Interface language.
//!
//! Every piece of text the interface draws goes through `lcd::draw_text`, which asks `tr` for its translation first. The
//! text itself is the key (English is the source language, so a missing entry simply shows the English), which means
//! nothing in the interface code changes when a language is added.
//!
//! A language is a plain UTF-8 file `<settings folder>/languages/<code>.lang`:
//!
//! ```text
//! # comment
//! @code<TAB>xx
//! @name<TAB>Name of the language in itself
//! English text<TAB>Translated text
//! ```
//!
//! `\n`, `\t` and `\\` are escapes in both columns. Text that is built from numbers or names ("Channel 5", a file name) is
//! translated only when the pack lists that exact text. No translation ships with the program: English is the only
//! language until someone adds a pack (see docs/LANGUAGES.md).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub const ENGLISH: &str = "en";
pub const EXT: &str = "lang";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub code: String,
    pub name: String,
    entries: HashMap<String, String>,
}

impl Pack {
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn get(&self, english: &str) -> Option<&str> {
        self.entries.get(english).map(String::as_str)
    }
}

/// A language the selector offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageInfo {
    pub code: String,
    pub name: String,
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Reads a language file. Errors name the line.
pub fn parse_pack(text: &str) -> Result<Pack, String> {
    let (mut code, mut name) = (String::new(), String::new());
    let mut entries = HashMap::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('\t') else {
            return Err(format!(
                "line {}: expected \"English<TAB>translation\"",
                n + 1
            ));
        };
        match k {
            "@code" => code = v.trim().to_string(),
            "@name" => name = v.trim().to_string(),
            _ => {
                let (k, v) = (unescape(k), unescape(v));
                if !k.is_empty() && !v.is_empty() {
                    entries.insert(k, v);
                }
            }
        }
    }
    let valid = !code.is_empty()
        && code.len() <= 16
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err("the file needs a line \"@code<TAB>xx\" (letters, digits, - or _)".into());
    }
    if code == ENGLISH {
        return Err("\"en\" is built in and cannot be replaced".into());
    }
    if name.is_empty() {
        return Err("the file needs a line \"@name<TAB>Language name\"".into());
    }
    Ok(Pack {
        code,
        name,
        entries,
    })
}

/// The language files of `<config>/languages`, as (info, file), sorted by name. Files that cannot be read are skipped here
/// and reported by `load`.
pub fn discover(config: &Path) -> Vec<(LanguageInfo, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(config.join("languages")) else {
        return Vec::new();
    };
    let mut v: Vec<(LanguageInfo, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXT))
        .filter_map(|p| {
            let pack = parse_pack(&std::fs::read_to_string(&p).ok()?).ok()?;
            let same = p.file_stem()?.to_string_lossy() == pack.code;
            same.then_some((
                LanguageInfo {
                    code: pack.code,
                    name: pack.name,
                },
                p,
            ))
        })
        .collect();
    v.sort_by_key(|(i, _)| i.name.to_lowercase());
    v
}

pub fn load(config: &Path, code: &str) -> Result<Pack, String> {
    let path = config.join("languages").join(format!("{code}.{EXT}"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_pack(&text).map_err(|e| format!("{}: {e}", path.display()))
}

static ACTIVE: RwLock<Option<Arc<Pack>>> = RwLock::new(None);

/// Switches the language (`None` = English). Takes effect on the next frame; no restart is needed.
pub fn set_active(p: Option<Pack>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = p.map(Arc::new);
}

pub fn active_code() -> String {
    ACTIVE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or_else(|| ENGLISH.to_string(), |p| p.code.clone())
}

/// The translation of `s` in the active language, or `s` itself.
pub fn tr(s: &str) -> Cow<'_, str> {
    let g = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    match g.as_ref().and_then(|p| p.get(s)) {
        Some(t) => Cow::Owned(t.to_string()),
        None => Cow::Borrowed(s),
    }
}

/// True when a language other than English is active (drawing then fits longer text into its box).
pub fn translating() -> bool {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "# test fixture, not a shipped language\n@code\tzz\n@name\tZed\nPlay\tPLAY\nLine one\\nLine two\tUno\\nDos\nA\\tB\tx\n";

    #[test]
    fn a_pack_parses_with_escapes_and_a_missing_entry_falls_back_to_english() {
        let p = parse_pack(GOOD).unwrap();
        assert_eq!(
            (p.code.as_str(), p.name.as_str(), p.len()),
            ("zz", "Zed", 3)
        );
        assert_eq!(p.get("Play"), Some("PLAY"));
        assert_eq!(p.get("Line one\nLine two"), Some("Uno\nDos"));
        assert_eq!(p.get("A\tB"), Some("x"));
        assert_eq!(p.get("Stop"), None);
    }

    #[test]
    fn bad_packs_say_why() {
        assert!(parse_pack("Play\tPLAY").unwrap_err().contains("@code"));
        assert!(parse_pack("@code\tzz\nPlay\tPLAY")
            .unwrap_err()
            .contains("@name"));
        assert!(parse_pack("@code\tzz\n@name\tZ\nno tab here")
            .unwrap_err()
            .contains("line 3"));
        assert!(parse_pack("@code\ten\n@name\tEnglish\n")
            .unwrap_err()
            .contains("built in"));
        assert!(parse_pack("@code\tbad code!\n@name\tZ").is_err());
    }
}
