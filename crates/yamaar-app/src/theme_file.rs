//! The `.yamtheme` theme files: the JSON format of the original application (`format` = "YamAarStudioTheme",
//! `version` = 1, `name`, `preset`, `background` and `accent` as eight hex digits or an empty string, `highContrast`), with
//! five more colours that a file may have (`panel`, `surface`, `secondaryAccent`, `text`, `border`); the checks on a file that is read, and the folder of saved themes. A file is data: it is parsed and checked, never run.

use std::path::{Path, PathBuf};

use yamaar_core::{Obj, Value};
use yamaar_project::json;
use yamaar_ui::palette::{colour_text, parse_colour_text, ThemeColours, PRESET_COUNT};
use yamaar_ui::theme_files::{ThemeFile, ThemeStore};

/// The `format` value every theme file carries.
pub const THEME_FORMAT: &str = "YamAarStudioTheme";
/// The extension of theme files, without the dot.
pub const THEME_EXT: &str = "yamtheme";
/// The name a theme gets when the user leaves the name empty (the original's default).
const DEFAULT_NAME: &str = "Theme";
/// Longest name kept, in characters (a file name stays well inside the limits of every system).
const NAME_MAX: usize = 60;

/// Reads a theme file. The file must be a JSON object with the theme format; a missing or other format gives the
/// original's message and nothing is read further. A colour that is neither empty nor eight hex digits is refused,
/// with the name of the key, so a bad file never changes the theme halfway. The preset is clamped to the presets that
/// exist, as the original does. `highContrast` defaults to off.
pub fn parse_theme(text: &str, file_name: &str) -> Result<ThemeFile, String> {
    let not_a_theme = || format!("\"{file_name}\" is not a YamAarStudio theme file.");
    let Ok(Value::Obj(o)) = json::parse(text, json::DEFAULT_MAX_DEPTH) else {
        return Err(not_a_theme());
    };
    match o.get("format") {
        Some(Value::Str(f)) if f == THEME_FORMAT => {}
        _ => return Err(not_a_theme()),
    }
    let preset = match o.get("preset") {
        Some(Value::Num(n)) => (n.max(0.0) as usize).min(PRESET_COUNT - 1),
        _ => 0,
    };
    let colour = |key: &str| -> Result<Option<yamaar_gfx::Color>, String> {
        let bad = || {
            format!(
                "\"{file_name}\" has a {key} colour that is not eight hex digits, so nothing was changed."
            )
        };
        match o.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Str(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::Str(s)) => parse_colour_text(s).map(Some).ok_or_else(bad),
            Some(_) => Err(bad()),
        }
    };
    let background = colour("background")?;
    let accent = colour("accent")?;
    let colours = ThemeColours {
        panel: colour("panel")?,
        surface: colour("surface")?,
        secondary_accent: colour("secondaryAccent")?,
        text: colour("text")?,
        border: colour("border")?,
    };
    let high_contrast = matches!(o.get("highContrast"), Some(Value::Bool(true)));
    Ok(ThemeFile {
        name: String::new(),
        preset,
        background,
        accent,
        colours,
        high_contrast,
    })
}

/// The text of a theme file for `theme`, in the original's format (version 1). A further colour is written only when the theme
/// has it, so a theme without them gives the same file as before.
pub fn render_theme(theme: &ThemeFile) -> String {
    let mut o = Obj::new();
    o.set("format", Value::Str(THEME_FORMAT.into()));
    o.set("version", Value::Num(1.0));
    o.set("name", Value::Str(theme.name.clone()));
    o.set("preset", Value::Num(theme.preset as f64));
    o.set(
        "background",
        Value::Str(theme.background.map(colour_text).unwrap_or_default()),
    );
    o.set(
        "accent",
        Value::Str(theme.accent.map(colour_text).unwrap_or_default()),
    );
    for (key, c) in further_colours(&theme.colours) {
        if let Some(c) = c {
            o.set(key, Value::Str(colour_text(c)));
        }
    }
    o.set("highContrast", Value::Bool(theme.high_contrast));
    json::write(&Value::Obj(o), 1)
}

/// The keys of the further colours, as in theme files.
pub fn further_colours(c: &ThemeColours) -> [(&'static str, Option<yamaar_gfx::Color>); 5] {
    [
        ("panel", c.panel),
        ("surface", c.surface),
        ("secondaryAccent", c.secondary_accent),
        ("text", c.text),
        ("border", c.border),
    ]
}

/// A name that is safe as a file name: the characters that file names cannot hold become `_`, leading dots are
/// dropped (so the name is never hidden or a relative path), the length is capped, and an empty name is "Theme".
pub fn clean_name(name: &str) -> String {
    let mut s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim_start_matches('.').trim().to_string();
    let s: String = s.chars().take(NAME_MAX).collect();
    if s.trim().is_empty() {
        DEFAULT_NAME.to_string()
    } else {
        s
    }
}

/// The saved themes, in a folder (`<config>/themes`, created on the first save).
pub struct FsThemeStore {
    dir: PathBuf,
}

impl FsThemeStore {
    pub fn new(dir: PathBuf) -> Self {
        FsThemeStore { dir }
    }

    fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.{THEME_EXT}", clean_name(name)))
    }
}

fn with_ext(path: &Path) -> PathBuf {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(THEME_EXT))
    {
        path.to_path_buf()
    } else {
        path.with_extension(THEME_EXT)
    }
}

fn stem_of(path: &Path) -> String {
    clean_name(
        &path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().to_string()),
    )
}

impl ThemeStore for FsThemeStore {
    fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case(THEME_EXT))
                    })
                    .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn save(&self, theme: &ThemeFile) -> Result<String, String> {
        let name = clean_name(&theme.name);
        let mut saved = theme.clone();
        saved.name = name.clone();
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| format!("Could not create the themes folder: {e}"))?;
        let path = self.path_of(&name);
        yamaar_project::store::write_atomic(&path, render_theme(&saved).as_bytes())
            .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(name)
    }

    fn load(&self, name: &str) -> Result<ThemeFile, String> {
        let path = self.path_of(name);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let file_name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        let mut theme = parse_theme(&text, &file_name)?;
        theme.name = clean_name(name);
        Ok(theme)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let path = self.path_of(name);
        std::fs::remove_file(&path).map_err(|e| format!("Could not delete {}: {e}", path.display()))
    }

    fn import(&self, path: &str) -> Result<String, String> {
        let src = PathBuf::from(path);
        let text = std::fs::read_to_string(&src)
            .map_err(|e| format!("Could not read {}: {e}", src.display()))?;
        let file_name = src
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        // checked before it is copied: a file that is not a theme never reaches the folder
        parse_theme(&text, &file_name)?;
        let name = stem_of(&src);
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| format!("Could not create the themes folder: {e}"))?;
        let dest = self.path_of(&name);
        yamaar_project::store::write_atomic(&dest, text.as_bytes())
            .map_err(|e| format!("Could not copy the theme to {}: {e}", dest.display()))?;
        Ok(name)
    }

    fn export(&self, path: &str, theme: &ThemeFile) -> Result<(), String> {
        let dest = with_ext(Path::new(path));
        let mut out = theme.clone();
        out.name = clean_name(&theme.name);
        std::fs::write(&dest, render_theme(&out))
            .map_err(|e| format!("Could not write {}: {e}", dest.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_gfx::Color;

    /// A theme file written by hand in the original's format, field by field.
    const GOLDEN: &str = r#"{
  "format": "YamAarStudioTheme",
  "version": 1,
  "name": "Night Sea",
  "preset": 3,
  "background": "FF10203A",
  "accent": "FFE0A030",
  "highContrast": true
}"#;

    /// A temporary folder the test owns; removed when the test ends.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("yamaar-theme-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            TempDir(d)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample() -> ThemeFile {
        ThemeFile {
            name: "Night Sea".into(),
            preset: 3,
            background: Some(Color::rgba(0x10, 0x20, 0x3A, 0xFF)),
            accent: Some(Color::rgba(0xE0, 0xA0, 0x30, 0xFF)),
            colours: ThemeColours::default(),
            high_contrast: true,
        }
    }

    #[test]
    fn a_golden_file_in_the_original_format_is_read_field_by_field() {
        let t = parse_theme(GOLDEN, "golden.yamtheme").unwrap();
        assert_eq!(t.preset, 3);
        assert_eq!(t.background, Some(Color::rgba(0x10, 0x20, 0x3A, 0xFF)));
        assert_eq!(t.accent, Some(Color::rgba(0xE0, 0xA0, 0x30, 0xFF)));
        assert!(t.high_contrast);
    }

    #[test]
    fn a_file_without_the_format_is_refused_with_the_original_message() {
        let text = r#"{"version": 1, "preset": 1}"#;
        assert_eq!(
            parse_theme(text, "mine.yamtheme").unwrap_err(),
            "\"mine.yamtheme\" is not a YamAarStudio theme file."
        );
        assert!(parse_theme("not json at all", "x.yamtheme").is_err());
        assert!(parse_theme("[1,2,3]", "x.yamtheme").is_err());
        let other = r#"{"format": "SomethingElse"}"#;
        assert!(parse_theme(other, "x.yamtheme").is_err());
    }

    #[test]
    fn a_bad_colour_is_refused_and_names_its_key() {
        let text = r#"{"format":"YamAarStudioTheme","background":"FF12"}"#;
        let err = parse_theme(text, "bad.yamtheme").unwrap_err();
        assert!(err.contains("background"), "{err}");
        let not_text = r#"{"format":"YamAarStudioTheme","accent":12345678}"#;
        assert!(parse_theme(not_text, "bad.yamtheme")
            .unwrap_err()
            .contains("accent"));
    }

    #[test]
    fn an_empty_colour_is_unset_and_a_missing_key_defaults() {
        let text = r#"{"format":"YamAarStudioTheme","background":"","accent":null}"#;
        let t = parse_theme(text, "x.yamtheme").unwrap();
        assert_eq!((t.background, t.accent), (None, None));
        assert_eq!(t.preset, 0);
        assert!(!t.high_contrast);
    }

    #[test]
    fn the_preset_is_clamped_like_the_original() {
        let high = r#"{"format":"YamAarStudioTheme","preset":99}"#;
        assert_eq!(parse_theme(high, "x").unwrap().preset, PRESET_COUNT - 1);
        let low = r#"{"format":"YamAarStudioTheme","preset":-4}"#;
        assert_eq!(parse_theme(low, "x").unwrap().preset, 0);
    }

    #[test]
    fn a_theme_written_and_read_again_is_the_same_theme() {
        let text = render_theme(&sample());
        let back = parse_theme(&text, "round.yamtheme").unwrap();
        assert_eq!(back.preset, 3);
        assert_eq!(back.background, sample().background);
        assert_eq!(back.accent, sample().accent);
        assert!(back.high_contrast);
        assert!(text.contains("\"format\": \"YamAarStudioTheme\""));
        assert!(text.contains("\"version\": 1"));
    }

    #[test]
    fn unset_colours_are_written_as_empty_strings() {
        let t = ThemeFile {
            name: "Plain".into(),
            preset: 1,
            background: None,
            accent: None,
            colours: ThemeColours::default(),
            high_contrast: false,
        };
        let text = render_theme(&t);
        assert!(text.contains("\"background\": \"\""), "{text}");
        assert!(text.contains("\"accent\": \"\""));
    }

    #[test]
    fn names_are_cleaned_for_file_names() {
        assert_eq!(clean_name("  My Theme  "), "My Theme");
        assert_eq!(clean_name("a/b\\c:d*e"), "a_b_c_d_e");
        assert_eq!(clean_name("..hidden"), "hidden");
        assert_eq!(clean_name("   "), "Theme");
        assert_eq!(clean_name("").len(), 5);
        assert_eq!(clean_name(&"x".repeat(200)).chars().count(), NAME_MAX);
    }

    #[test]
    fn the_store_saves_lists_loads_and_deletes_a_theme() {
        let d = TempDir::new("store");
        let store = FsThemeStore::new(d.0.join("themes"));
        assert!(store.list().is_empty(), "no folder yet is an empty list");
        let saved = store.save(&sample()).unwrap();
        assert_eq!(saved, "Night Sea");
        assert_eq!(store.list(), vec!["Night Sea".to_string()]);
        let back = store.load("Night Sea").unwrap();
        assert_eq!(back.background, sample().background);
        assert_eq!(back.name, "Night Sea");
        store.delete("Night Sea").unwrap();
        assert!(store.list().is_empty());
        assert!(store.load("Night Sea").is_err());
        assert!(store.delete("Night Sea").is_err(), "deleting twice says so");
    }

    #[test]
    fn saving_under_an_existing_name_replaces_it() {
        let d = TempDir::new("replace");
        let store = FsThemeStore::new(d.0.join("themes"));
        store.save(&sample()).unwrap();
        let mut other = sample();
        other.preset = 0;
        store.save(&other).unwrap();
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.load("Night Sea").unwrap().preset, 0);
    }

    #[test]
    fn import_checks_the_file_and_copies_it_into_the_folder() {
        let d = TempDir::new("import");
        let store = FsThemeStore::new(d.0.join("themes"));
        let src = d.0.join("Sunset.yamtheme");
        std::fs::write(&src, GOLDEN).unwrap();
        let name = store.import(src.to_str().unwrap()).unwrap();
        assert_eq!(name, "Sunset");
        assert_eq!(store.list(), vec!["Sunset".to_string()]);
        assert_eq!(store.load("Sunset").unwrap().preset, 3);
    }

    #[test]
    fn import_of_a_file_that_is_not_a_theme_changes_nothing() {
        let d = TempDir::new("import-bad");
        let store = FsThemeStore::new(d.0.join("themes"));
        let src = d.0.join("notes.yamtheme");
        std::fs::write(&src, r#"{"hello": "world"}"#).unwrap();
        let err = store.import(src.to_str().unwrap()).unwrap_err();
        assert_eq!(err, "\"notes.yamtheme\" is not a YamAarStudio theme file.");
        assert!(store.list().is_empty(), "nothing was copied");
    }

    #[test]
    fn export_writes_the_theme_and_adds_the_extension() {
        let d = TempDir::new("export");
        let store = FsThemeStore::new(d.0.join("themes"));
        let dest = d.0.join("Out");
        store.export(dest.to_str().unwrap(), &sample()).unwrap();
        let written = std::fs::read_to_string(d.0.join("Out.yamtheme")).unwrap();
        let back = parse_theme(&written, "Out.yamtheme").unwrap();
        assert_eq!(back.preset, 3);
        assert_eq!(back.accent, sample().accent);
    }
}
