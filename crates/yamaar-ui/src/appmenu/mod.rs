//! The in-window menu bar's content (`Components/AppMenu`): File | Edit | View | Options | Window | Help, exactly these
//! six in this order. Pure model: what the menus contain, which items are enabled and ticked, and the keys shown beside
//! them. The window code that opens the menus and carries the commands out is `app/menu_ui.rs`.
//!
//! The original's rules, kept:
//! * an item whose action this build does not have (no hook) is disabled, never a button that seems to work and does
//!   nothing; functions the original does not have at all are not in the menu;
//! * the menu is built again every time it opens, so enabled / ticked states are always current.

pub mod help;

pub use help::{cmd_key, shortcuts_text, shortcuts_text_for};

use crate::palette::PRESET_NAMES;
use crate::settings::{ShortcutCommand, ShortcutMap};

/// Menu titles (`AppMenu::menuNames`).
pub use crate::lookandfeel::MENU_NAMES as NAMES;

/// Command ids, the same numbers as `AppMenu::Command`.
pub mod cmd {
    pub const FILE_NEW: u32 = 1;
    pub const FILE_OPEN: u32 = 2;
    pub const FILE_SAVE: u32 = 3;
    pub const IMPORT_AUDIO: u32 = 4;
    pub const EXPORT_RENDER: u32 = 5;
    pub const FILE_EXIT: u32 = 6;
    pub const EXPORT_MIDI: u32 = 15;
    pub const EDIT_UNDO: u32 = 20;
    pub const EDIT_REDO: u32 = 21;
    pub const EDIT_DELETE: u32 = 22;
    pub const EDIT_DUPLICATE: u32 = 23;
    pub const EDIT_SPLIT: u32 = 24;
    pub const EDIT_SELECT_ALL: u32 = 25;
    /// Switches off the Mute / Solo an older project's lanes still hold (ADR-0032).
    pub const EDIT_CLEAR_LANE_MUTE: u32 = 26;
    /// + tool index (0 Pointer, 1 Lasso, 2 Range, 3 Stretch, 4 Knife).
    pub const TOOL_BASE: u32 = 30;
    pub const VIEW_BROWSER: u32 = 50;
    pub const VIEW_NOTES: u32 = 51;
    pub const VIEW_MIXER: u32 = 52;
    pub const VIEW_MIDI_EDITOR: u32 = 53;
    pub const VIEW_PLUGINS: u32 = 54;
    pub const VIEW_ZOOM_IN: u32 = 55;
    pub const VIEW_ZOOM_OUT: u32 = 56;
    pub const VIEW_ZOOM_AUTO: u32 = 57;
    pub const VIEW_CHANNEL_RACK: u32 = 58;
    /// The Mixer Graph overlay (routing editor).
    pub const VIEW_MIXER_GRAPH: u32 = 59;
    /// The Mixer shows every Mixer Insert, empty ones too.
    pub const VIEW_ALL_INSERTS: u32 = 60;
    /// + preset index.
    pub const THEME_BASE: u32 = 70;
    pub const OPT_PREFERENCES: u32 = 90;
    pub const OPT_AUDIO: u32 = 91;
    pub const OPT_MIDI: u32 = 92;
    pub const OPT_PLUGINS: u32 = 93;
    pub const OPT_FOLLOW: u32 = 94;
    pub const OPT_PUNCH: u32 = 95;
    pub const OPT_PREROLL: u32 = 96;
    pub const WIN_MINIMIZE: u32 = 110;
    pub const WIN_MAXIMIZE: u32 = 111;
    pub const WIN_CLOSE: u32 = 112;
    pub const WIN_RESET_LAYOUT: u32 = 113;
    pub const HELP_SHORTCUTS: u32 = 130;
    pub const HELP_ABOUT: u32 = 131;
}

use cmd::*;

/// The tools the menu offers (those that really work), in the original's order: names for `Tool` > ...
pub const TOOL_NAMES: [&str; 5] = ["Pointer", "Lasso", "Range", "Time Stretch", "Knife"];

/// Which actions this build has (`AppMenu::Hooks`: an empty function means "not available").
#[derive(Clone, Copy, Debug, Default)]
pub struct Hooks {
    pub open_projects: bool,
    pub import_audio: bool,
    pub render: bool,
    pub export_midi: bool,
    pub toggle_browser: bool,
    pub toggle_notes: bool,
    pub show_tab: bool,
    pub zoom: bool,
    pub preferences: bool,
    pub audio_settings: bool,
    pub midi_settings: bool,
    pub plugin_manager: bool,
    /// Punch In / Out and Pre-roll (they belong to recording).
    pub record_options: bool,
    pub minimize: bool,
    pub maximize: bool,
    pub close: bool,
    pub reset_layout: bool,
    pub mixer_graph: bool,
    pub shortcuts: bool,
    pub about: bool,
    pub set_theme: bool,
    pub quit: bool,
}

impl Hooks {
    /// What the Rust Studio window can do today. Each `false` is a function that does not exist yet (see
    /// `docs/APP_MENU_TRACEABILITY.md`), so its item is disabled.
    pub const STUDIO: Hooks = Hooks {
        render: true,
        show_tab: true,
        zoom: true,
        preferences: true,
        audio_settings: true,
        midi_settings: true,
        record_options: true,
        close: true,
        shortcuts: true,
        about: true,
        set_theme: true,
        quit: true,
        import_audio: true,
        export_midi: true,
        toggle_notes: true,
        open_projects: true,
        toggle_browser: true,
        plugin_manager: true,
        reset_layout: true,
        mixer_graph: true,
        ..Hooks::NONE
    };
    pub const NONE: Hooks = Hooks {
        open_projects: false,
        import_audio: false,
        render: false,
        export_midi: false,
        toggle_browser: false,
        toggle_notes: false,
        show_tab: false,
        zoom: false,
        preferences: false,
        audio_settings: false,
        midi_settings: false,
        plugin_manager: false,
        record_options: false,
        minimize: false,
        maximize: false,
        close: false,
        reset_layout: false,
        mixer_graph: false,
        shortcuts: false,
        about: false,
        set_theme: false,
        quit: false,
    };
}

/// What the project and the window are doing right now (read each time a menu opens).
#[derive(Clone, Debug, Default)]
pub struct State {
    pub lane_silence: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub selected_clips: usize,
    pub clip_count: usize,
    pub has_audio_track: bool,
    pub has_midi_track: bool,
    /// Lower-zone tab: 0 Mixer, 1 Device, 2 MIDI Editor, 3 Plugins, 4 Audio Editor, 5 Beat Station.
    pub tab: usize,
    pub all_inserts: bool,
    pub browser_open: bool,
    pub notes_open: bool,
    pub follow: bool,
    pub punch: bool,
    pub preroll: bool,
    pub tool: usize,
    /// The built-in theme in use; a number past the last one while a saved theme is.
    pub theme: usize,
    pub maximised: bool,
    /// macOS: the window button is native Full Screen, so the menu says "Enter / Exit Full Screen".
    pub full_screen_labels: bool,
    /// Minimize is refused by the system while the window is full screen.
    pub minimize_available: bool,
}

/// The lower-zone tab a View item shows (the original's tab numbers 0 / 1 / 2 / 4 are Mixer / MIDI Editor / Plugins /
/// Channel Rack; here they are 0 / 2 / 3 / 5).
pub fn tab_of(command: u32) -> Option<usize> {
    match command {
        VIEW_MIXER => Some(0),
        VIEW_MIDI_EDITOR => Some(2),
        VIEW_PLUGINS => Some(3),
        VIEW_CHANNEL_RACK => Some(5),
        _ => None,
    }
}

pub fn is_enabled(c: u32, s: &State, h: &Hooks) -> bool {
    match c {
        FILE_NEW | FILE_SAVE => true,
        FILE_OPEN => h.open_projects,
        IMPORT_AUDIO => s.has_audio_track && h.import_audio,
        EXPORT_RENDER => h.render,
        FILE_EXIT => h.quit,
        EXPORT_MIDI => s.has_midi_track && h.export_midi,
        EDIT_UNDO => s.can_undo,
        EDIT_REDO => s.can_redo,
        EDIT_DELETE | EDIT_DUPLICATE | EDIT_SPLIT => s.selected_clips > 0,
        EDIT_SELECT_ALL => s.clip_count > 0,
        EDIT_CLEAR_LANE_MUTE => s.lane_silence,
        VIEW_BROWSER => h.toggle_browser,
        VIEW_NOTES => h.toggle_notes,
        VIEW_MIXER | VIEW_MIDI_EDITOR | VIEW_PLUGINS | VIEW_CHANNEL_RACK | VIEW_ALL_INSERTS => {
            h.show_tab
        }
        VIEW_ZOOM_IN | VIEW_ZOOM_OUT | VIEW_ZOOM_AUTO => h.zoom,
        OPT_PREFERENCES => h.preferences,
        OPT_AUDIO => h.audio_settings,
        OPT_MIDI => h.midi_settings,
        OPT_PLUGINS => h.plugin_manager,
        OPT_FOLLOW => true,
        OPT_PUNCH | OPT_PREROLL => h.record_options,
        WIN_MINIMIZE => h.minimize && s.minimize_available,
        WIN_MAXIMIZE => h.maximize,
        WIN_CLOSE => h.close,
        WIN_RESET_LAYOUT => h.reset_layout,
        VIEW_MIXER_GRAPH => h.mixer_graph,
        HELP_SHORTCUTS => h.shortcuts,
        HELP_ABOUT => h.about,
        c if (TOOL_BASE..TOOL_BASE + 8).contains(&c) => true,
        c if (THEME_BASE..THEME_BASE + PRESET_NAMES.len() as u32).contains(&c) => h.set_theme,
        _ => false,
    }
}

pub fn is_ticked(c: u32, s: &State) -> bool {
    match c {
        VIEW_BROWSER => s.browser_open,
        VIEW_NOTES => s.notes_open,
        VIEW_MIXER | VIEW_MIDI_EDITOR | VIEW_PLUGINS | VIEW_CHANNEL_RACK => {
            tab_of(c) == Some(s.tab)
        }
        VIEW_ALL_INSERTS => s.all_inserts,
        OPT_FOLLOW => s.follow,
        OPT_PUNCH => s.punch,
        OPT_PREROLL => s.preroll,
        c if (TOOL_BASE..TOOL_BASE + 8).contains(&c) => s.tool == (c - TOOL_BASE) as usize,
        c if (THEME_BASE..THEME_BASE + PRESET_NAMES.len() as u32).contains(&c) => {
            s.theme == (c - THEME_BASE) as usize
        }
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u32,
    pub text: String,
    /// The key shown beside the item.
    pub shortcut: String,
    pub enabled: bool,
    pub ticked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Separator,
    Item(Item),
    /// A sub menu (Edit > Tool, View > Theme).
    Sub(String, Vec<Entry>),
}

impl Entry {
    /// Every item of this entry, sub menus included.
    pub fn items(&self) -> Vec<&Item> {
        match self {
            Entry::Separator => Vec::new(),
            Entry::Item(i) => vec![i],
            Entry::Sub(_, v) => v.iter().flat_map(Entry::items).collect(),
        }
    }
}

/// The key of a command as the shortcut table has it now (`keyOf`); empty when the command has none.
fn key_of(map: &ShortcutMap, c: ShortcutCommand) -> String {
    map.keys(c).first().map(|k| k.display()).unwrap_or_default()
}

struct Maker<'a> {
    s: &'a State,
    h: &'a Hooks,
}

impl Maker<'_> {
    fn add(&self, out: &mut Vec<Entry>, id: u32, text: &str, shortcut: &str) {
        out.push(Entry::Item(Item {
            id,
            text: text.to_string(),
            shortcut: shortcut.to_string(),
            enabled: is_enabled(id, self.s, self.h),
            ticked: is_ticked(id, self.s),
        }));
    }
}

/// The content of menu `index` (`AppMenu::getMenuForIndex`); an index past the six gives an empty menu.
pub fn menu(index: usize, s: &State, h: &Hooks, keys: &ShortcutMap, mac: bool) -> Vec<Entry> {
    use Entry::Separator as Sep;
    let m = Maker { s, h };
    let mut v = Vec::new();
    let k = |c| key_of(keys, c);
    let ck = |rest: &str| cmd_key(rest, mac);
    match index {
        0 => {
            m.add(&mut v, FILE_NEW, "New Project", "");
            m.add(&mut v, FILE_OPEN, "Open Project...", "");
            m.add(&mut v, FILE_SAVE, "Save Project", &k(ShortcutCommand::Save));
            v.push(Sep);
            m.add(&mut v, IMPORT_AUDIO, "Import Audio File...", "");
            m.add(&mut v, EXPORT_RENDER, "Export / Render...", "");
            m.add(&mut v, EXPORT_MIDI, "Export MIDI File...", "");
            v.push(Sep);
            m.add(&mut v, FILE_EXIT, "Exit", "");
        }
        1 => {
            m.add(&mut v, EDIT_UNDO, "Undo", &k(ShortcutCommand::Undo));
            m.add(&mut v, EDIT_REDO, "Redo", &k(ShortcutCommand::Redo));
            v.push(Sep);
            m.add(&mut v, EDIT_DELETE, "Delete", "Del");
            m.add(&mut v, EDIT_DUPLICATE, "Duplicate", &ck("D"));
            m.add(&mut v, EDIT_SPLIT, "Split at Playhead", "S");
            m.add(&mut v, EDIT_SELECT_ALL, "Select All", &ck("A"));
            m.add(
                &mut v,
                EDIT_CLEAR_LANE_MUTE,
                "Clear Legacy Lane Mute / Solo",
                "",
            );
            v.push(Sep);
            let mut tools = Vec::new();
            for (i, name) in TOOL_NAMES.iter().enumerate() {
                m.add(&mut tools, TOOL_BASE + i as u32, name, "");
            }
            v.push(Entry::Sub("Tool".into(), tools));
        }
        2 => {
            m.add(&mut v, VIEW_BROWSER, "Browser Panel", "");
            m.add(&mut v, VIEW_NOTES, "Notes Panel", "");
            v.push(Sep);
            m.add(&mut v, VIEW_MIXER, "Mixer", "");
            m.add(&mut v, VIEW_MIDI_EDITOR, "MIDI Editor", "");
            m.add(&mut v, VIEW_PLUGINS, "Plugins", "");
            m.add(&mut v, VIEW_CHANNEL_RACK, "Beat Station", "");
            m.add(&mut v, VIEW_MIXER_GRAPH, "Mixer Graph", "");
            m.add(&mut v, VIEW_ALL_INSERTS, "All Mixer Inserts", "");
            v.push(Sep);
            m.add(
                &mut v,
                VIEW_ZOOM_IN,
                "Interface Zoom In",
                &k(ShortcutCommand::ScaleUp),
            );
            m.add(
                &mut v,
                VIEW_ZOOM_OUT,
                "Interface Zoom Out",
                &k(ShortcutCommand::ScaleDown),
            );
            m.add(
                &mut v,
                VIEW_ZOOM_AUTO,
                "Interface Zoom Automatic",
                &k(ShortcutCommand::ScaleAuto),
            );
            v.push(Sep);
            let mut themes = Vec::new();
            for (i, name) in PRESET_NAMES.iter().enumerate() {
                m.add(&mut themes, THEME_BASE + i as u32, name, "");
            }
            v.push(Entry::Sub("Theme".into(), themes));
        }
        3 => {
            m.add(&mut v, OPT_PREFERENCES, "Preferences...", "");
            v.push(Sep);
            m.add(&mut v, OPT_AUDIO, "Audio Settings...", "");
            m.add(&mut v, OPT_MIDI, "MIDI Settings...", "");
            m.add(&mut v, OPT_PLUGINS, "Plugin Manager...", "");
            v.push(Sep);
            m.add(&mut v, OPT_FOLLOW, "Follow Playhead", "");
            m.add(&mut v, OPT_PUNCH, "Punch In / Out", "");
            m.add(&mut v, OPT_PREROLL, "Pre-roll", "");
        }
        4 => {
            m.add(&mut v, WIN_MINIMIZE, "Minimize", "");
            let text = match (s.full_screen_labels, s.maximised) {
                (true, true) => "Exit Full Screen",
                (true, false) => "Enter Full Screen",
                (false, true) => "Restore",
                (false, false) => "Maximize",
            };
            let key = if s.full_screen_labels {
                "\u{2303}\u{2318}F"
            } else {
                ""
            };
            m.add(&mut v, WIN_MAXIMIZE, text, key);
            m.add(&mut v, WIN_CLOSE, "Close", "");
            v.push(Sep);
            m.add(&mut v, WIN_RESET_LAYOUT, "Reset Layout", "");
        }
        5 => {
            m.add(&mut v, HELP_SHORTCUTS, "Keyboard Shortcuts", "");
            m.add(&mut v, HELP_ABOUT, "About YamAarStudio", "");
        }
        _ => {}
    }
    v
}

/// Something the menu asks the window shell to do (the app logic cannot: it owns no window, no zoom, no process).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuRequest {
    /// File > Exit and Window > Close: the normal close path.
    Quit,
    /// Interface zoom one preset up (+1) or down (-1).
    ZoomStep(i32),
    ZoomAutomatic,
    /// Interface zoom leaves automatic zoom and keeps the zoom it has now (the Dashboard's Auto scale switch off).
    ZoomManual,
    /// File > Export MIDI File...: the host shows the save dialog and writes the file.
    ExportMidi,
    /// Window > Reset Layout: the host puts its own layout values (zoom is not part of the layout) back to the defaults.
    ResetLayout,
    /// Window > Minimize (`hooks.minimizeWindow`).
    Minimize,
    /// Window > Maximize / Restore (`hooks.toggleMaximize`).
    ToggleMaximize,
}

#[cfg(test)]
mod tests;
