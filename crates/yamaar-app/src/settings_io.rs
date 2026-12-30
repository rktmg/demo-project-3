//! Files of the Settings page, in the program's config folder (the original's `userApplicationData/YamAarStudio`):
//! `shortcuts.json` (only the changed shortcuts; no file when everything is default) and `ui-preferences.json`
//! (`{"version":1,"uiScaleMode":"auto"|"manual","uiZoomPercent":N}`), `audio-device.json` (the chosen output device, sample
//! rate and buffer size) and `midi-devices.json` (the MIDI inputs that were switched off).
//! A missing or damaged file means the defaults.

use std::path::{Path, PathBuf};
use yamaar_core::{Obj, Value};
use yamaar_project::json;
use yamaar_ui::dashboard::{DashboardState, ExportRecord, RECENT_MAX, RECENT_MIN, SECTION_IDS};
use yamaar_ui::settings::ShortcutMap;
use yamaar_ui::uiscale::{self, Prefs};

pub const SHORTCUTS_FILE: &str = "shortcuts.json";
pub const UI_PREFS_FILE: &str = "ui-preferences.json";
pub const AUDIO_FILE: &str = "audio-device.json";
pub const MIDI_FILE: &str = "midi-devices.json";

/// `YAMAAR_CONFIG_DIR`, else the platform's usual place (`XDG_CONFIG_HOME`, `APPDATA`, `~/.config`) + `YamAarStudio`.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("YAMAAR_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("YamAarStudio"))
        })
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("YamAarStudio")))
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".config").join("YamAarStudio"))
        })
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    json::parse(&text, json::DEFAULT_MAX_DEPTH).ok()
}

fn write_file(dir: &Path, name: &str, v: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    yamaar_project::store::write_atomic(&dir.join(name), json::write(v, 1).as_bytes())
        .map_err(|e| std::io::Error::other(e.to_string()))
}

pub fn shortcuts_to_value(m: &ShortcutMap) -> Value {
    let mut bind = Obj::new();
    for (id, keys) in m.to_overrides() {
        bind.set(&id, Value::Arr(keys.into_iter().map(Value::Str).collect()));
    }
    let mut root = Obj::new();
    root.set("version", Value::Num(1.0));
    root.set("shortcuts", Value::Obj(bind));
    Value::Obj(root)
}

pub fn shortcuts_from_value(v: &Value) -> ShortcutMap {
    let Some(bind) = v
        .as_obj()
        .and_then(|o| o.get("shortcuts"))
        .and_then(|b| b.as_obj())
    else {
        return ShortcutMap::default();
    };
    let items: Vec<(String, Vec<String>)> = bind
        .iter()
        .map(|(id, keys)| {
            let list = keys
                .as_arr()
                .map(|a| {
                    a.iter()
                        .filter_map(|k| k.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            (id.to_string(), list)
        })
        .collect();
    ShortcutMap::from_overrides(&items)
}

pub fn load_shortcuts(dir: &Path) -> ShortcutMap {
    read_json(&dir.join(SHORTCUTS_FILE))
        .map(|v| shortcuts_from_value(&v))
        .unwrap_or_default()
}

/// Writes the changes; with nothing changed the file is removed (back to the defaults: no file).
pub fn save_shortcuts(dir: &Path, m: &ShortcutMap) -> std::io::Result<()> {
    let file = dir.join(SHORTCUTS_FILE);
    if !m.has_overrides() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    write_file(dir, SHORTCUTS_FILE, &shortcuts_to_value(m))
}

pub const DASHBOARD_FILE: &str = "dashboard-preferences.json";

/// `showTooltips` of `dashboard-preferences.json` (default on).
pub fn load_show_tooltips(dir: &Path) -> bool {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("showTooltips"))
                .map(|b| b.bool_or(true))
        })
        .unwrap_or(true)
}

/// `showOnStartup` of `dashboard-preferences.json` (default on): open the Dashboard at start. Off: the last project that
/// still opens comes back instead.
pub fn load_show_on_startup(dir: &Path) -> bool {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("showOnStartup"))
                .map(|b| b.bool_or(true))
        })
        .unwrap_or(true)
}

/// Writes `showOnStartup` and keeps every other key of the file.
pub fn save_show_on_startup(dir: &Path, on: bool) -> std::io::Result<()> {
    write_dashboard_key(dir, "showOnStartup", Value::Bool(on))
}

/// `themePreset` of `dashboard-preferences.json` (default: the first theme). A value that is not a theme is the first one.
pub fn load_theme_preset(dir: &Path) -> usize {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("themePreset"))
                .and_then(|n| n.as_f64())
        })
        .filter(|n| {
            n.fract() == 0.0 && *n >= 0.0 && (*n as usize) < yamaar_ui::palette::PRESET_COUNT
        })
        .map_or(0, |n| n as usize)
}

/// Writes `themePreset` and keeps every other key of the file.
pub fn save_theme_preset(dir: &Path, index: usize) -> std::io::Result<()> {
    write_dashboard_key(dir, "themePreset", Value::Num(index as f64))
}

/// `customBackground` and `customAccent` of `dashboard-preferences.json` (the original's key names): eight hex digits
/// each, or empty (or missing, or not eight hex digits) for the preset's own colour.
pub fn load_custom_colours(dir: &Path) -> (Option<yamaar_gfx::Color>, Option<yamaar_gfx::Color>) {
    let read = |key: &str| {
        read_json(&dir.join(DASHBOARD_FILE))
            .and_then(|v| {
                v.as_obj()
                    .and_then(|o| o.get(key))
                    .and_then(|s| s.as_str().map(str::to_string))
            })
            .and_then(|s| yamaar_ui::palette::parse_colour_text(&s))
    };
    (read("customBackground"), read("customAccent"))
}

/// Writes `customBackground` and `customAccent` and keeps every other key of the file. An unset colour is written as an
/// empty string, as the original does.
pub fn save_custom_colours(
    dir: &Path,
    background: Option<yamaar_gfx::Color>,
    accent: Option<yamaar_gfx::Color>,
) -> std::io::Result<()> {
    let text = |c: Option<yamaar_gfx::Color>| {
        Value::Str(c.map(yamaar_ui::palette::colour_text).unwrap_or_default())
    };
    write_dashboard_key(dir, "customBackground", text(background))?;
    write_dashboard_key(dir, "customAccent", text(accent))
}

/// The keys of `dashboard-preferences.json` for the further colours of an applied theme file, in the order of `ThemeColours`.
const THEME_COLOUR_KEYS: [&str; 5] = [
    "customPanel",
    "customSurface",
    "customSecondaryAccent",
    "customText",
    "customBorder",
];

/// The further colours of the theme in use; what is missing or not a colour is worked out from the background and accent.
pub fn load_theme_colours(dir: &Path) -> yamaar_ui::palette::ThemeColours {
    let root = read_json(&dir.join(DASHBOARD_FILE));
    let read = |i: usize| {
        let o = root.as_ref()?.as_obj()?;
        yamaar_ui::palette::parse_colour_text(o.get(THEME_COLOUR_KEYS[i])?.as_str()?)
    };
    yamaar_ui::palette::ThemeColours {
        panel: read(0),
        surface: read(1),
        secondary_accent: read(2),
        text: read(3),
        border: read(4),
    }
}

/// Writes the further colours and keeps every other key of the file. A colour that is not set is an empty string, and only
/// where the key is there already: a user who never applied such a theme has no new keys.
pub fn save_theme_colours(
    dir: &Path,
    colours: &yamaar_ui::palette::ThemeColours,
) -> std::io::Result<()> {
    let set = crate::theme_file::further_colours(colours).map(|(_, c)| c);
    for (key, c) in THEME_COLOUR_KEYS.into_iter().zip(set) {
        let there = read_json(&dir.join(DASHBOARD_FILE))
            .and_then(|v| v.as_obj().map(|o| o.get(key).is_some()))
            .unwrap_or(false);
        if c.is_some() || there {
            let text = c.map(yamaar_ui::palette::colour_text).unwrap_or_default();
            write_dashboard_key(dir, key, Value::Str(text))?;
        }
    }
    Ok(())
}

const SAVED_THEME_KEY: &str = "savedTheme";

/// The name of the saved theme in use (`savedTheme`); `None` for a built-in one.
pub fn load_saved_theme(dir: &Path) -> Option<String> {
    let root = read_json(&dir.join(DASHBOARD_FILE))?;
    let name = root.as_obj()?.get(SAVED_THEME_KEY)?.as_str()?.to_string();
    (!name.is_empty()).then_some(name)
}

/// Writes `savedTheme`, empty for a built-in theme, and then only where the key is there already.
pub fn save_saved_theme(dir: &Path, name: Option<&str>) -> std::io::Result<()> {
    if name.is_none() && load_saved_theme(dir).is_none() {
        return Ok(());
    }
    let text = name.unwrap_or_default().to_string();
    write_dashboard_key(dir, SAVED_THEME_KEY, Value::Str(text))
}

/// The Dashboard's lists and choices, kept in `dashboard-preferences.json` next to the startup and theme keys: pinned
/// projects (`pinned`), the activity log (`activity`), the last export (`lastExport`, an empty object when none), the
/// number of recent projects (`recentCount`, 3 to 30), the Home cards (`cards`), Quick Access (`quickAccess`), the
/// favourite navigation sections (`favoriteSections`), the layout (`layout`) and high contrast (`highContrast`).
/// A key that is missing or of the wrong type keeps its default; a list keeps only the entries that are known.
pub fn load_dashboard_state(dir: &Path, st: &mut DashboardState) {
    let Some(Value::Obj(o)) = read_json(&dir.join(DASHBOARD_FILE)) else {
        return;
    };
    let arr = |key: &str| o.get(key).and_then(|v| v.as_arr());
    if let Some(a) = arr("pinned") {
        st.pinned = a
            .iter()
            .filter_map(|x| {
                let ob = x.as_obj()?;
                Some((
                    ob.get("name")?.as_str()?.to_string(),
                    ob.get("key")?.as_str()?.to_string(),
                ))
            })
            .collect();
    }
    if let Some(a) = arr("activity") {
        st.activity = a
            .iter()
            .filter_map(|x| {
                let ob = x.as_obj()?;
                let when = ob.get("when")?.as_f64()?;
                let text = ob.get("text")?.as_str()?.to_string();
                (when >= 0.0 && when.fract() == 0.0).then_some((when as u64, text))
            })
            .take(yamaar_ui::dashboard::ACTIVITY_MAX)
            .collect();
    }
    if let Some(ob) = o.get("lastExport").and_then(|v| v.as_obj()) {
        st.last_export = ob
            .get("file")
            .and_then(|v| v.as_str())
            .map(|file| ExportRecord {
                file: file.to_string(),
                format: ob
                    .get("format")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                seconds: ob.get("seconds").and_then(|v| v.as_f64()).unwrap_or(0.0),
                ok: ob.get("ok").is_some_and(|v| v.bool_or(false)),
                error: ob
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                when: ob
                    .get("when")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .max(0.0) as u64,
            });
    }
    if let Some(n) = o.get("recentCount").and_then(|v| v.as_f64()) {
        if n.is_finite() {
            st.recent_count = (n as i64).clamp(RECENT_MIN as i64, RECENT_MAX as i64) as usize;
        }
    }
    if let Some(a) = arr("cards") {
        for (i, card) in st.cards.iter_mut().enumerate() {
            if let Some(b) = a.get(i).and_then(|v| v.as_bool()) {
                *card = b;
            }
        }
    }
    if let Some(a) = arr("quickAccess") {
        // always the usual order (see `usual_quick_order`); unknown ids are dropped
        let listed: Vec<&str> = a.iter().filter_map(|v| v.as_str()).collect();
        st.quick = yamaar_ui::dashboard::usual_quick_order()
            .into_iter()
            .filter(|id| listed.contains(id))
            .map(str::to_string)
            .collect();
    }
    if let Some(a) = arr("favoriteSections") {
        let listed: Vec<&str> = a.iter().filter_map(|v| v.as_str()).collect();
        st.favorite_sections = SECTION_IDS
            .iter()
            .filter(|id| listed.contains(id))
            .map(|id| id.to_string())
            .collect();
    }
    if let Some(s) = o.get("layout").and_then(|v| v.as_str()) {
        st.compact = s == "compact";
    }
    if let Some(b) = o.get("highContrast").and_then(|v| v.as_bool()) {
        st.high_contrast = b;
    }
    if let Some(a) = arr("favoriteSamples") {
        st.favorite_samples = a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .take(yamaar_ui::dashboard::FAVORITE_SAMPLES_MAX)
            .collect();
    }
    if let Some(a) = arr("recentSamples") {
        st.recent_samples = a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .take(yamaar_ui::dashboard::RECENT_SAMPLES_MAX)
            .collect();
    }
    if let Some(b) = o.get("browserOpenOnStart").and_then(|v| v.as_bool()) {
        st.browser_open_on_start = b;
    }
}

/// Writes the Dashboard's lists and choices (see `load_dashboard_state`) and keeps every other key of the file.
pub fn save_dashboard_state(dir: &Path, st: &DashboardState) -> std::io::Result<()> {
    let mut root = match read_json(&dir.join(DASHBOARD_FILE)) {
        Some(Value::Obj(o)) => o,
        _ => {
            let mut o = Obj::new();
            o.set(
                "format",
                Value::Str("YamAarStudioDashboardPreferences".into()),
            );
            o.set("version", Value::Num(1.0));
            o
        }
    };
    let pinned = st
        .pinned
        .iter()
        .map(|(name, key)| {
            let mut ob = Obj::new();
            ob.set("name", Value::Str(name.clone()));
            ob.set("key", Value::Str(key.clone()));
            Value::Obj(ob)
        })
        .collect();
    root.set("pinned", Value::Arr(pinned));
    let activity = st
        .activity
        .iter()
        .map(|(when, text)| {
            let mut ob = Obj::new();
            ob.set("when", Value::Num(*when as f64));
            ob.set("text", Value::Str(text.clone()));
            Value::Obj(ob)
        })
        .collect();
    root.set("activity", Value::Arr(activity));
    let mut last = Obj::new();
    if let Some(e) = &st.last_export {
        last.set("file", Value::Str(e.file.clone()));
        last.set("format", Value::Str(e.format.clone()));
        last.set("seconds", Value::Num(e.seconds));
        last.set("ok", Value::Bool(e.ok));
        last.set("error", Value::Str(e.error.clone()));
        last.set("when", Value::Num(e.when as f64));
    }
    root.set("lastExport", Value::Obj(last));
    root.set("recentCount", Value::Num(st.recent_count as f64));
    root.set(
        "cards",
        Value::Arr(st.cards.iter().map(|b| Value::Bool(*b)).collect()),
    );
    root.set(
        "quickAccess",
        Value::Arr(st.quick.iter().map(|q| Value::Str(q.clone())).collect()),
    );
    root.set(
        "favoriteSections",
        Value::Arr(
            st.favorite_sections
                .iter()
                .map(|q| Value::Str(q.clone()))
                .collect(),
        ),
    );
    root.set(
        "layout",
        Value::Str(if st.compact { "compact" } else { "comfortable" }.into()),
    );
    root.set("highContrast", Value::Bool(st.high_contrast));
    root.set(
        "favoriteSamples",
        Value::Arr(
            st.favorite_samples
                .iter()
                .map(|k| Value::Str(k.clone()))
                .collect(),
        ),
    );
    root.set(
        "recentSamples",
        Value::Arr(
            st.recent_samples
                .iter()
                .map(|k| Value::Str(k.clone()))
                .collect(),
        ),
    );
    root.set("browserOpenOnStart", Value::Bool(st.browser_open_on_start));
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

/// `editorOpenOnStart` of `dashboard-preferences.json` (default on): whether the editor panel is shown at start.
pub fn load_editor_open_on_start(dir: &Path) -> bool {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("editorOpenOnStart"))
                .map(|b| b.bool_or(true))
        })
        .unwrap_or(true)
}

/// `keepBackups` of `dashboard-preferences.json` (default on): keep the previous project file as `<name>.bak` when saving.
pub fn load_keep_backups(dir: &Path) -> bool {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("keepBackups"))
                .map(|b| b.bool_or(true))
        })
        .unwrap_or(true)
}

/// `autoSave` (default on) and `autoSaveSeconds` (default 60) of `dashboard-preferences.json`.
pub fn load_auto_save(dir: &Path) -> (bool, u32) {
    let v = read_json(&dir.join(DASHBOARD_FILE));
    let o = v.as_ref().and_then(|v| v.as_obj());
    let on = o
        .and_then(|o| o.get("autoSave"))
        .is_none_or(|b| b.bool_or(true));
    let secs = o
        .and_then(|o| o.get("autoSaveSeconds"))
        .and_then(|n| n.as_f64())
        .map_or(crate::autosave::DEFAULT_INTERVAL, |n| {
            n.clamp(5.0, 3600.0) as u32
        });
    (on, secs)
}

/// `language` of `dashboard-preferences.json` (a language code, default "en").
pub fn load_language(dir: &Path) -> String {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("language"))
                .and_then(|s| s.as_str().map(str::to_string))
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "en".into())
}

pub fn save_language(dir: &Path, code: &str) -> std::io::Result<()> {
    let mut root = match read_json(&dir.join(DASHBOARD_FILE)) {
        Some(Value::Obj(o)) => o,
        _ => {
            let mut o = Obj::new();
            o.set(
                "format",
                Value::Str("YamAarStudioDashboardPreferences".into()),
            );
            o.set("version", Value::Num(1.0));
            o
        }
    };
    root.set("language", Value::Str(code.into()));
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

/// Writes `autoSave` and `autoSaveSeconds` and keeps every other key of the file.
pub fn save_auto_save(dir: &Path, on: bool, secs: u32) -> std::io::Result<()> {
    let mut root = match read_json(&dir.join(DASHBOARD_FILE)) {
        Some(Value::Obj(o)) => o,
        _ => {
            let mut o = Obj::new();
            o.set(
                "format",
                Value::Str("YamAarStudioDashboardPreferences".into()),
            );
            o.set("version", Value::Num(1.0));
            o
        }
    };
    root.set("autoSave", Value::Bool(on));
    root.set("autoSaveSeconds", Value::Num(secs as f64));
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

/// Writes `keepBackups` and keeps every other key of the file.
pub fn save_keep_backups(dir: &Path, on: bool) -> std::io::Result<()> {
    let mut root = match read_json(&dir.join(DASHBOARD_FILE)) {
        Some(Value::Obj(o)) => o,
        _ => {
            let mut o = Obj::new();
            o.set(
                "format",
                Value::Str("YamAarStudioDashboardPreferences".into()),
            );
            o.set("version", Value::Num(1.0));
            o
        }
    };
    root.set("keepBackups", Value::Bool(on));
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

/// Writes `editorOpenOnStart` and keeps every other key of the file as it was.
pub fn save_editor_open_on_start(dir: &Path, on: bool) -> std::io::Result<()> {
    write_dashboard_key(dir, "editorOpenOnStart", Value::Bool(on))
}

/// `sidebarWidth` of `dashboard-preferences.json`: the side panel's width set with its splitter (`None` when never set).
pub fn load_sidebar_width(dir: &Path) -> Option<f32> {
    read_json(&dir.join(DASHBOARD_FILE))
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("sidebarWidth"))
                .and_then(|n| n.as_f64())
        })
        .map(|n| n as f32)
}

/// Writes `sidebarWidth` and keeps every other key of the file as it was.
pub fn save_sidebar_width(dir: &Path, width: f32) -> std::io::Result<()> {
    write_dashboard_key(dir, "sidebarWidth", Value::Num(width as f64))
}

/// Key of the docked editor panel's TOTAL height (tab strip included) in `dashboard-preferences.json`.
const EDITOR_TOTAL_KEY: &str = "editorTotalHeight";
/// The key the earlier build used for the BODY height (below the tab strip). Read once and converted, never written.
const LEGACY_EDITOR_BODY_KEY: &str = "editorHeight";
/// The tab strip's height, added to a legacy body height to get the total it meant on screen.
const LEGACY_TAB_STRIP_H: f64 = 30.0;

/// A finite number stored under `key`, or `None` (missing, not a number, or not finite).
fn finite_num(o: &Obj, key: &str) -> Option<f64> {
    o.get(key)
        .and_then(|n| n.as_f64())
        .filter(|n| n.is_finite())
}

/// The docked editor panel's TOTAL height (tab strip included) that the user set with its splitter. A file written by the
/// earlier build holds the BODY height under `editorHeight`; it is converted (+ the 30 px tab strip) so the panel keeps the
/// size the user saw. `None` = never set (the default applies) or an unusable value.
pub fn load_editor_total_height(dir: &Path) -> Option<f32> {
    let root = read_json(&dir.join(DASHBOARD_FILE))?;
    let o = root.as_obj()?;
    if let Some(total) = finite_num(o, EDITOR_TOTAL_KEY) {
        return Some(total as f32);
    }
    finite_num(o, LEGACY_EDITOR_BODY_KEY).map(|body| (body + LEGACY_TAB_STRIP_H) as f32)
}

/// Writes the TOTAL height (and only that; the legacy key is dropped so it is never read again).
pub fn save_editor_total_height(dir: &Path, total: f32) -> std::io::Result<()> {
    remove_dashboard_key(dir, LEGACY_EDITOR_BODY_KEY)?;
    write_dashboard_key(dir, EDITOR_TOTAL_KEY, Value::Num(total as f64))
}

/// Forgets the user's editor height (Reset Layout): the next start uses the default total height.
pub fn clear_editor_total_height(dir: &Path) -> std::io::Result<()> {
    remove_dashboard_key(dir, LEGACY_EDITOR_BODY_KEY)?;
    remove_dashboard_key(dir, EDITOR_TOTAL_KEY)
}

/// Removes `key` from `dashboard-preferences.json` and keeps every other key as it was. A missing file is not an error.
fn remove_dashboard_key(dir: &Path, key: &str) -> std::io::Result<()> {
    let path = dir.join(DASHBOARD_FILE);
    let Some(Value::Obj(mut root)) = read_json(&path) else {
        return Ok(());
    };
    if root.remove(key).is_none() {
        return Ok(());
    }
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

/// Writes `showTooltips` and keeps every other key of the file (the original's other preferences) as they were.
pub fn save_show_tooltips(dir: &Path, on: bool) -> std::io::Result<()> {
    write_dashboard_key(dir, "showTooltips", Value::Bool(on))
}

/// Sets one key of `dashboard-preferences.json`, keeping every other key, and writes the file back.
fn write_dashboard_key(dir: &Path, key: &str, value: Value) -> std::io::Result<()> {
    let mut root = match read_json(&dir.join(DASHBOARD_FILE)) {
        Some(Value::Obj(o)) => o,
        _ => {
            let mut o = Obj::new();
            o.set(
                "format",
                Value::Str("YamAarStudioDashboardPreferences".into()),
            );
            o.set("version", Value::Num(1.0));
            o
        }
    };
    root.set(key, value);
    write_file(dir, DASHBOARD_FILE, &Value::Obj(root))
}

pub fn ui_prefs_to_value(p: &Prefs) -> Value {
    let mut root = Obj::new();
    root.set("version", Value::Num(1.0));
    root.set(
        "uiScaleMode",
        Value::Str(if p.automatic { "auto" } else { "manual" }.into()),
    );
    root.set(
        "uiZoomPercent",
        Value::Num(uiscale::to_percent(p.zoom) as f64),
    );
    Value::Obj(root)
}

pub fn ui_prefs_from_value(v: &Value) -> Prefs {
    let Some(o) = v.as_obj() else {
        return Prefs::default();
    };
    Prefs {
        automatic: o.get("uiScaleMode").and_then(|m| m.as_str()) != Some("manual"),
        zoom: o
            .get("uiZoomPercent")
            .and_then(|z| z.as_f64())
            .map_or(uiscale::DEFAULT_ZOOM, |z| uiscale::clamp_zoom(z / 100.0)),
    }
}

pub fn load_ui_prefs(dir: &Path) -> Prefs {
    read_json(&dir.join(UI_PREFS_FILE))
        .map(|v| ui_prefs_from_value(&v))
        .unwrap_or_default()
}

pub fn save_ui_prefs(dir: &Path, p: &Prefs) -> std::io::Result<()> {
    write_file(dir, UI_PREFS_FILE, &ui_prefs_to_value(p))
}

/// `{"version":1,"output":"<id>"|null,"outputName":"…","input":"<id>"|null,"inputName":"…","sampleRate":N,"bufferSize":N,"recordOffset":N}`; 0 = the
/// engine's default (`recordOffset`: samples, -100000..100000, like the original's `AudioDevice.xml`).
pub fn audio_setup_to_value(s: &yamaar_audio_io::devices::Setup, record_offset: i32) -> Value {
    let mut root = Obj::new();
    root.set("version", Value::Num(1.0));
    root.set("output", s.device.clone().map_or(Value::Null, Value::Str));
    root.set("input", s.input.clone().map_or(Value::Null, Value::Str));
    // only shown while the device is missing; a device is found by its id alone
    for (key, name) in [("outputName", &s.device_name), ("inputName", &s.input_name)] {
        if let Some(n) = name {
            root.set(key, Value::Str(n.clone()));
        }
    }
    root.set("sampleRate", Value::Num(s.sample_rate as f64));
    root.set("bufferSize", Value::Num(s.buffer as f64));
    root.set("recordOffset", Value::Num(record_offset as f64));
    Value::Obj(root)
}

/// Out-of-range numbers (a hand-edited or damaged file) mean "default", never an invalid stream request.
pub fn audio_setup_from_value(v: &Value) -> yamaar_audio_io::devices::Setup {
    let Some(o) = v.as_obj() else {
        return Default::default();
    };
    let num = |k: &str, lo: f64, hi: f64| {
        o.get(k)
            .and_then(|x| x.as_f64())
            .filter(|n| n.fract() == 0.0 && (lo..=hi).contains(n))
            .map_or(0, |n| n as u32)
    };
    let name = |k: &str| {
        o.get(k)
            .and_then(|d| d.as_str())
            .filter(|d| !d.trim().is_empty() && d.len() < 512)
            .map(str::to_string)
    };
    yamaar_audio_io::devices::Setup {
        device_name: name("outputName"),
        input_name: name("inputName"),
        device: o
            .get("output")
            .and_then(|d| d.as_str())
            .filter(|d| !d.is_empty() && d.len() < 512)
            .map(str::to_string),
        input: o
            .get("input")
            .and_then(|d| d.as_str())
            .filter(|d| !d.is_empty() && d.len() < 512)
            .map(str::to_string),
        sample_rate: num("sampleRate", 8000.0, 384000.0),
        buffer: num("bufferSize", 16.0, 16384.0),
    }
}

pub fn load_audio_setup(dir: &Path) -> yamaar_audio_io::devices::Setup {
    read_json(&dir.join(AUDIO_FILE))
        .map(|v| audio_setup_from_value(&v))
        .unwrap_or_default()
}

/// The recording offset in samples (0 when missing or damaged), limited like the original's `jlimit (-100000, 100000)`.
pub fn load_record_offset(dir: &Path) -> i32 {
    read_json(&dir.join(AUDIO_FILE))
        .and_then(|v| v.as_obj().and_then(|o| o.get("recordOffset")?.as_f64()))
        .filter(|n| n.fract() == 0.0)
        .map_or(0, |n| n.clamp(-100_000.0, 100_000.0) as i32)
}

pub fn save_audio_setup(
    dir: &Path,
    s: &yamaar_audio_io::devices::Setup,
    record_offset: i32,
) -> std::io::Result<()> {
    write_file(dir, AUDIO_FILE, &audio_setup_to_value(s, record_offset))
}

/// `{"version":1,"disabledInputs":["<id>",...]}`.
pub fn midi_disabled_to_value(ids: &[String]) -> Value {
    let mut root = Obj::new();
    root.set("version", Value::Num(1.0));
    root.set(
        "disabledInputs",
        Value::Arr(ids.iter().cloned().map(Value::Str).collect()),
    );
    Value::Obj(root)
}

pub fn midi_disabled_from_value(v: &Value) -> Vec<String> {
    v.as_obj()
        .and_then(|o| o.get("disabledInputs"))
        .and_then(|a| a.as_arr())
        .map(|a| {
            a.iter()
                .filter_map(|k| k.as_str())
                .filter(|k| !k.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_midi_disabled(dir: &Path) -> Vec<String> {
    read_json(&dir.join(MIDI_FILE))
        .map(|v| midi_disabled_from_value(&v))
        .unwrap_or_default()
}

/// Nothing switched off = no file.
pub fn save_midi_disabled(dir: &Path, ids: &[String]) -> std::io::Result<()> {
    if ids.is_empty() {
        return match std::fs::remove_file(dir.join(MIDI_FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    write_file(dir, MIDI_FILE, &midi_disabled_to_value(ids))
}

pub const MIDI_OPTIONS_FILE: &str = "midi-options.json";

/// `{"version":1,"channel":0,"sendClock":false,"thru":false}`. A missing or damaged file gives the defaults.
pub fn load_midi_options(dir: &Path) -> crate::midi_options::MidiOptions {
    let Some(o) = read_json(&dir.join(MIDI_OPTIONS_FILE)) else {
        return Default::default();
    };
    let Some(o) = o.as_obj() else {
        return Default::default();
    };
    crate::midi_options::MidiOptions {
        channel: o
            .get("channel")
            .and_then(|v| v.as_f64())
            .map_or(0, |n| n.clamp(0.0, 16.0) as u8),
        send_clock: o
            .get("sendClock")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        thru: o.get("thru").and_then(|v| v.as_bool()).unwrap_or(false),
    }
}

pub fn save_midi_options(dir: &Path, m: &crate::midi_options::MidiOptions) -> std::io::Result<()> {
    let mut root = Obj::new();
    root.set("version", Value::Num(1.0));
    root.set("channel", Value::Num(m.channel as f64));
    root.set("sendClock", Value::Bool(m.send_clock));
    root.set("thru", Value::Bool(m.thru));
    write_file(dir, MIDI_OPTIONS_FILE, &Value::Obj(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_ui::settings::{Chord, KeyCode, ShortcutCommand as C};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn shortcut_file_keeps_only_changes_and_vanishes_at_defaults() {
        let dir = tmp("sc");
        let mut m = ShortcutMap::default();
        save_shortcuts(&dir, &m).unwrap();
        assert!(!dir.join(SHORTCUTS_FILE).exists(), "no changes: no file");
        m.set_primary(C::PlayPause, Chord::plain(KeyCode::F(5)));
        m.set_primary(C::Save, Chord::ctrl_shift('s'));
        save_shortcuts(&dir, &m).unwrap();
        let text = std::fs::read_to_string(dir.join(SHORTCUTS_FILE)).unwrap();
        assert!(text.contains("playPause") && text.contains("save"));
        assert!(!text.contains("undo") && !text.contains("scaleUp"));
        assert_eq!(load_shortcuts(&dir), m);
        m.reset_all();
        save_shortcuts(&dir, &m).unwrap();
        assert!(!dir.join(SHORTCUTS_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_shortcut_files_mean_the_defaults() {
        let dir = tmp("bad");
        std::fs::create_dir_all(&dir).unwrap();
        for text in [
            "",
            "not json at all {{{",
            "[1,2,3]",
            "{\"shortcuts\": 5}",
            "{\"shortcuts\": {\"playPause\": [\"\"]}}",
        ] {
            std::fs::write(dir.join(SHORTCUTS_FILE), text).unwrap();
            assert!(!load_shortcuts(&dir).has_overrides(), "{text:?}");
        }
        // a hand-edited file: unknown commands, reserved / plain keys and a key given twice are ignored or repaired
        std::fs::write(
            dir.join(SHORTCUTS_FILE),
            "{\"version\":1,\"shortcuts\":{\"nonsense\":[\"F1\"],\"undo\":[\"escape\"],\"redo\":[\"S\"],\"playPause\":[\"F6\"],\"returnToStart\":[\"F6\"],\"save\":[\"ctrl + shift + S\", \"nonsense key\"]}}",
        )
        .unwrap();
        let m = load_shortcuts(&dir);
        assert!(m.is_default(C::Undo) && m.is_default(C::Redo) && m.is_default(C::ReturnToStart));
        assert_eq!(m.keys(C::PlayPause), [Chord::plain(KeyCode::F(6))]);
        assert_eq!(m.keys(C::Save).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_prefs_round_trip_in_the_original_format() {
        let dir = tmp("ui");
        assert_eq!(
            load_ui_prefs(&dir),
            Prefs::default(),
            "missing file: automatic"
        );
        let p = Prefs {
            automatic: false,
            zoom: 1.1,
        };
        save_ui_prefs(&dir, &p).unwrap();
        let text = std::fs::read_to_string(dir.join(UI_PREFS_FILE)).unwrap();
        assert!(
            text.contains("\"uiScaleMode\": \"manual\"") && text.contains("\"uiZoomPercent\": 110"),
            "{text}"
        );
        assert_eq!(load_ui_prefs(&dir), p);
        // damaged / odd values: automatic, zoom clamped to 5 % steps in 75..150
        std::fs::write(dir.join(UI_PREFS_FILE), "{{{").unwrap();
        assert_eq!(load_ui_prefs(&dir), Prefs::default());
        std::fs::write(
            dir.join(UI_PREFS_FILE),
            "{\"uiScaleMode\":\"manual\",\"uiZoomPercent\":400}",
        )
        .unwrap();
        assert_eq!(
            load_ui_prefs(&dir),
            Prefs {
                automatic: false,
                zoom: 1.5
            }
        );
        std::fs::write(
            dir.join(UI_PREFS_FILE),
            "{\"uiScaleMode\":\"banana\",\"uiZoomPercent\":\"x\"}",
        )
        .unwrap();
        assert_eq!(load_ui_prefs(&dir), Prefs::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod device_prefs_tests {
    use super::*;
    use yamaar_audio_io::devices::Setup;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-prefs-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn audio_choice_round_trips() {
        let d = dir("a");
        let s = Setup {
            device: Some("hw:1,0".into()),
            device_name: Some("USB Interface".into()),
            input: Some("mic".into()),
            input_name: Some("Desk Mic".into()),
            sample_rate: 44100,
            buffer: 256,
        };
        save_audio_setup(&d, &s, 0).unwrap();
        assert_eq!(load_audio_setup(&d), s);
    }

    #[test]
    fn the_recording_offset_round_trips_is_limited_and_defaults_to_zero() {
        let d = dir("recoff");
        assert_eq!(load_record_offset(&d), 0);
        save_audio_setup(&d, &Setup::default(), -240).unwrap();
        assert_eq!(load_record_offset(&d), -240);
        assert_eq!(load_audio_setup(&d), Setup::default());
        std::fs::write(d.join(AUDIO_FILE), r#"{"recordOffset": 9999999}"#).unwrap();
        assert_eq!(load_record_offset(&d), 100_000);
        std::fs::write(d.join(AUDIO_FILE), r#"{"recordOffset": "x"}"#).unwrap();
        assert_eq!(load_record_offset(&d), 0);
    }

    #[test]
    fn the_input_choice_round_trips_and_a_bad_one_means_none() {
        let d = dir("input");
        let s = Setup {
            input: Some("hw:2,0".into()),
            ..Default::default()
        };
        save_audio_setup(&d, &s, 0).unwrap();
        assert_eq!(load_audio_setup(&d), s);
        // a file from before audio input existed has no "input": none
        std::fs::write(
            d.join(AUDIO_FILE),
            r#"{"version":1,"output":"a","sampleRate":48000,"bufferSize":512}"#,
        )
        .unwrap();
        assert_eq!(load_audio_setup(&d).input, None);
        std::fs::write(d.join(AUDIO_FILE), r#"{"input":7}"#).unwrap();
        assert_eq!(load_audio_setup(&d).input, None);
        std::fs::write(d.join(AUDIO_FILE), r#"{"input":""}"#).unwrap();
        assert_eq!(load_audio_setup(&d).input, None);
    }

    #[test]
    fn missing_damaged_and_out_of_range_files_mean_defaults() {
        let d = dir("b");
        assert_eq!(load_audio_setup(&d), Setup::default());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(AUDIO_FILE), "garbage").unwrap();
        assert_eq!(load_audio_setup(&d), Setup::default());
        std::fs::write(
            d.join(AUDIO_FILE),
            r#"{"output":5,"sampleRate":-1,"bufferSize":1e12}"#,
        )
        .unwrap();
        assert_eq!(load_audio_setup(&d), Setup::default());
        std::fs::write(
            d.join(AUDIO_FILE),
            r#"{"output":"","sampleRate":48000.5,"bufferSize":512}"#,
        )
        .unwrap();
        assert_eq!(
            load_audio_setup(&d),
            Setup {
                device: None,
                sample_rate: 0,
                buffer: 512,
                ..Default::default()
            }
        );
    }

    #[test]
    fn disabled_midi_inputs_round_trip_and_an_empty_list_removes_the_file() {
        let d = dir("c");
        let ids = vec!["a".to_string(), "b c".to_string()];
        save_midi_disabled(&d, &ids).unwrap();
        assert_eq!(load_midi_disabled(&d), ids);
        save_midi_disabled(&d, &[]).unwrap();
        assert!(!d.join(MIDI_FILE).exists());
        assert!(load_midi_disabled(&d).is_empty());
        std::fs::write(d.join(MIDI_FILE), r#"{"disabledInputs":[1,"x",""]}"#).unwrap();
        assert_eq!(load_midi_disabled(&d), ["x"]);
    }
}

#[cfg(test)]
mod splitter_size_tests {
    use super::*;

    #[test]
    fn splitter_sizes_are_saved_and_restored_and_keep_other_keys() {
        let dir = std::env::temp_dir().join(format!("yamaar-splitters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // a file that already has other keys: they must survive the splitter saves
        std::fs::write(dir.join(DASHBOARD_FILE), r#"{"showTooltips":false}"#).unwrap();
        assert_eq!(
            load_sidebar_width(&dir),
            None,
            "never set: the design width is used"
        );
        assert_eq!(
            load_editor_total_height(&dir),
            None,
            "never set: the design height is used"
        );

        save_sidebar_width(&dir, 402.5).unwrap();
        save_editor_total_height(&dir, 361.0).unwrap();
        assert_eq!(load_sidebar_width(&dir), Some(402.5));
        assert_eq!(load_editor_total_height(&dir), Some(361.0));
        let text = std::fs::read_to_string(dir.join(DASHBOARD_FILE)).unwrap();
        assert!(text.contains("showTooltips"), "other keys are kept: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn fresh_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yamaar-splitter-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_legacy_body_height_is_converted_to_the_total_it_meant() {
        // the earlier build stored the BODY height (290 = the default body) under `editorHeight`
        let dir = fresh_dir("legacy");
        std::fs::write(dir.join(DASHBOARD_FILE), r#"{"editorHeight":290}"#).unwrap();
        assert_eq!(
            load_editor_total_height(&dir),
            Some(320.0),
            "290 body + 30 tab strip"
        );
        // a new value wins over a legacy one, and saving drops the legacy key
        save_editor_total_height(&dir, 410.0).unwrap();
        assert_eq!(load_editor_total_height(&dir), Some(410.0));
        let text = std::fs::read_to_string(dir.join(DASHBOARD_FILE)).unwrap();
        assert!(
            !text.contains("editorHeight"),
            "the legacy key is gone: {text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_value_wins_over_a_legacy_one() {
        let dir = fresh_dir("both");
        std::fs::write(
            dir.join(DASHBOARD_FILE),
            r#"{"editorHeight":200,"editorTotalHeight":500}"#,
        )
        .unwrap();
        assert_eq!(load_editor_total_height(&dir), Some(500.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_or_missing_values_mean_no_saved_size() {
        let dir = fresh_dir("invalid");
        assert_eq!(load_editor_total_height(&dir), None, "no file");
        std::fs::write(dir.join(DASHBOARD_FILE), r#"{"editorTotalHeight":"tall"}"#).unwrap();
        assert_eq!(load_editor_total_height(&dir), None, "not a number");
        std::fs::write(
            dir.join(DASHBOARD_FILE),
            r#"{"editorTotalHeight":null,"editorHeight":true}"#,
        )
        .unwrap();
        assert_eq!(load_editor_total_height(&dir), None, "null and a boolean");
        std::fs::write(dir.join(DASHBOARD_FILE), "this is not json").unwrap();
        assert_eq!(load_editor_total_height(&dir), None, "a damaged file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clearing_removes_both_keys_and_keeps_the_rest() {
        let dir = fresh_dir("clear");
        std::fs::write(
            dir.join(DASHBOARD_FILE),
            r#"{"showTooltips":false,"editorTotalHeight":500,"editorHeight":200}"#,
        )
        .unwrap();
        clear_editor_total_height(&dir).unwrap();
        assert_eq!(load_editor_total_height(&dir), None, "back to the default");
        let text = std::fs::read_to_string(dir.join(DASHBOARD_FILE)).unwrap();
        assert!(text.contains("showTooltips"), "other keys are kept: {text}");
        assert!(
            !text.contains("editorTotalHeight") && !text.contains("editorHeight"),
            "{text}"
        );
        // clearing with no file is fine
        let empty = fresh_dir("clear-empty");
        clear_editor_total_height(&empty).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&empty);
    }
}
