//! Ported from `Tests/MenuTests.cpp` (the pure parts: content, order, enabled / ticked rules, shortcut help).

use super::*;
use crate::settings::ShortcutMap;

fn items(index: usize, s: &State, h: &Hooks) -> Vec<Item> {
    menu(index, s, h, &ShortcutMap::default(), false)
        .iter()
        .flat_map(|e| e.items().into_iter().cloned().collect::<Vec<_>>())
        .collect()
}

fn top(index: usize, s: &State, h: &Hooks) -> Vec<String> {
    menu(index, s, h, &ShortcutMap::default(), false)
        .into_iter()
        .filter_map(|e| match e {
            Entry::Item(i) => Some(i.text),
            Entry::Sub(n, _) => Some(n),
            Entry::Separator => None,
        })
        .collect()
}

fn find<'a>(v: &'a [Item], text: &str) -> &'a Item {
    v.iter()
        .find(|i| i.text == text)
        .unwrap_or_else(|| panic!("no item {text}"))
}

#[test]
fn exactly_six_menus_in_the_requested_order() {
    assert_eq!(NAMES, ["File", "Edit", "View", "Options", "Window", "Help"]);
    let (s, h) = (State::default(), Hooks::STUDIO);
    for i in 0..6 {
        assert!(!top(i, &s, &h).is_empty());
    }
    assert!(top(6, &s, &h).is_empty());
}

#[test]
fn the_approved_items_are_there() {
    let (s, h) = (State::default(), Hooks::STUDIO);
    let has = |i: usize, names: &[&str]| {
        let t = top(i, &s, &h);
        for n in names {
            assert!(t.iter().any(|x| x == n), "menu {i} lacks {n}");
        }
    };
    has(
        0,
        &[
            "New Project",
            "Open Project...",
            "Save Project",
            "Import Audio File...",
            "Export / Render...",
            "Export MIDI File...",
            "Exit",
        ],
    );
    has(
        1,
        &[
            "Undo",
            "Redo",
            "Delete",
            "Duplicate",
            "Split at Playhead",
            "Select All",
            "Tool",
        ],
    );
    has(
        2,
        &[
            "Browser Panel",
            "Notes Panel",
            "Mixer",
            "MIDI Editor",
            "Plugins",
            "Beat Station",
            "Interface Zoom In",
            "Interface Zoom Out",
            "Interface Zoom Automatic",
            "Theme",
        ],
    );
    has(
        3,
        &[
            "Preferences...",
            "Audio Settings...",
            "MIDI Settings...",
            "Plugin Manager...",
            "Follow Playhead",
            "Punch In / Out",
            "Pre-roll",
        ],
    );
    has(4, &["Minimize", "Maximize", "Close", "Reset Layout"]);
    has(5, &["Keyboard Shortcuts", "About YamAarStudio"]);
    assert!(!NAMES.contains(&"Audio Settings") && !NAMES.contains(&"Dashboard"));
}

#[test]
fn nothing_unavailable_or_mock_is_offered_not_even_disabled() {
    let (s, h) = (State::default(), Hooks::STUDIO);
    for word in [
        "not available",
        "Save As",
        "Cut",
        "Copy",
        "Paste",
        "Quantize",
        "Recent",
        "User Guide",
        "Manual",
        "Dashboard",
        "Home",
        "Metronome",
        "Updates",
        "License",
    ] {
        for i in 0..6 {
            for item in items(i, &s, &h) {
                // whole words: "Shortcuts" is not "Cut"
                let found = if word.contains(' ') {
                    item.text.to_lowercase().contains(&word.to_lowercase())
                } else {
                    item.text
                        .split(|c: char| " /.-()".contains(c))
                        .any(|w| w == word)
                };
                assert!(!found, "'{}' contains '{word}'", item.text);
            }
        }
    }
}

#[test]
fn without_hooks_nothing_that_needs_one_is_enabled() {
    let s = State {
        has_audio_track: true,
        has_midi_track: true,
        ..State::default()
    };
    let h = Hooks::NONE;
    for c in [
        FILE_OPEN,
        IMPORT_AUDIO,
        EXPORT_RENDER,
        FILE_EXIT,
        EXPORT_MIDI,
        VIEW_BROWSER,
        VIEW_NOTES,
        VIEW_MIXER,
        VIEW_MIDI_EDITOR,
        VIEW_PLUGINS,
        VIEW_CHANNEL_RACK,
        VIEW_MIXER_GRAPH,
        VIEW_ZOOM_IN,
        VIEW_ZOOM_OUT,
        VIEW_ZOOM_AUTO,
        OPT_PREFERENCES,
        OPT_AUDIO,
        OPT_MIDI,
        OPT_PLUGINS,
        WIN_MINIMIZE,
        WIN_MAXIMIZE,
        WIN_CLOSE,
        WIN_RESET_LAYOUT,
        HELP_SHORTCUTS,
        HELP_ABOUT,
        THEME_BASE + 2,
    ] {
        assert!(!is_enabled(c, &s, &h), "command {c}");
    }
    // always possible
    for c in [FILE_NEW, FILE_SAVE, OPT_FOLLOW, TOOL_BASE + 4] {
        assert!(is_enabled(c, &s, &h), "command {c}");
    }
}

#[test]
fn import_and_export_need_a_track_of_the_right_type_and_a_hook() {
    let all = Hooks {
        import_audio: true,
        export_midi: true,
        ..Hooks::NONE
    };
    let none = State::default();
    assert!(!is_enabled(IMPORT_AUDIO, &none, &all) && !is_enabled(EXPORT_MIDI, &none, &all));
    let audio = State {
        has_audio_track: true,
        ..State::default()
    };
    assert!(is_enabled(IMPORT_AUDIO, &audio, &all) && !is_enabled(EXPORT_MIDI, &audio, &all));
    assert!(!is_enabled(IMPORT_AUDIO, &audio, &Hooks::NONE));
    let midi = State {
        has_midi_track: true,
        ..State::default()
    };
    assert!(is_enabled(EXPORT_MIDI, &midi, &all));
}

#[test]
fn edit_items_follow_the_project_state() {
    let h = Hooks::STUDIO;
    let mut s = State::default();
    let e = |s: &State| items(1, s, &h);
    assert!(!find(&e(&s), "Undo").enabled && !find(&e(&s), "Redo").enabled);
    s.can_undo = true;
    assert!(find(&e(&s), "Undo").enabled && !find(&e(&s), "Redo").enabled);
    s.can_undo = false;
    s.can_redo = true;
    assert!(!find(&e(&s), "Undo").enabled && find(&e(&s), "Redo").enabled);
    // the clip commands need a selection; Select All needs clips
    for n in ["Delete", "Duplicate", "Split at Playhead", "Select All"] {
        assert!(!find(&e(&s), n).enabled, "{n}");
    }
    s.clip_count = 3;
    assert!(find(&e(&s), "Select All").enabled && !find(&e(&s), "Delete").enabled);
    s.selected_clips = 1;
    for n in ["Delete", "Duplicate", "Split at Playhead"] {
        assert!(find(&e(&s), n).enabled, "{n}");
    }
}

#[test]
fn ticks_follow_the_state() {
    let h = Hooks::STUDIO;
    let mut s = State {
        follow: true,
        ..State::default()
    };
    let view = |s: &State| items(2, s, &h);
    assert!(find(&view(&s), "Mixer").ticked && !find(&view(&s), "MIDI Editor").ticked);
    s.tab = 2;
    assert!(find(&view(&s), "MIDI Editor").ticked && !find(&view(&s), "Mixer").ticked);
    s.tab = 5;
    assert!(find(&view(&s), "Beat Station").ticked);
    s.tab = 1; // the Device tab has no View item
    assert!(view(&s)
        .iter()
        .all(
            |i| !["Mixer", "MIDI Editor", "Plugins", "Beat Station"].contains(&i.text.as_str())
                || !i.ticked
        ));
    assert!(find(&items(3, &s, &h), "Follow Playhead").ticked);
    s.follow = false;
    assert!(!find(&items(3, &s, &h), "Follow Playhead").ticked);
    // tools: the five that work, the current one ticked
    s.tool = 4;
    let edit = items(1, &s, &h);
    for n in ["Pointer", "Lasso", "Range", "Time Stretch", "Knife"] {
        assert_eq!(find(&edit, n).ticked, n == "Knife", "{n}");
    }
    // themes: one per preset, the current one ticked
    s.theme = 3;
    let themes: Vec<_> = items(2, &s, &h)
        .into_iter()
        .filter(|i| i.id >= THEME_BASE)
        .collect();
    assert_eq!(themes.len(), PRESET_NAMES.len());
    assert!(themes.iter().all(|t| t.ticked == (t.id == THEME_BASE + 3)));
}

#[test]
fn the_window_item_switches_between_maximize_and_restore_or_full_screen() {
    let h = Hooks {
        maximize: true,
        minimize: true,
        ..Hooks::NONE
    };
    let mut s = State {
        minimize_available: true,
        ..State::default()
    };
    let w = |s: &State| top(4, s, &h);
    assert!(w(&s).contains(&"Maximize".to_string()) && !w(&s).contains(&"Restore".to_string()));
    s.maximised = true;
    assert!(w(&s).contains(&"Restore".to_string()) && !w(&s).contains(&"Maximize".to_string()));
    s.full_screen_labels = true;
    assert!(w(&s).contains(&"Exit Full Screen".to_string()));
    s.maximised = false;
    assert!(w(&s).contains(&"Enter Full Screen".to_string()));
    // in full screen the system refuses to minimise
    assert!(is_enabled(WIN_MINIMIZE, &s, &h));
    s.minimize_available = false;
    assert!(!is_enabled(WIN_MINIMIZE, &s, &h));
    // the key beside the window item only with the native full-screen wording
    let key = |s: &State| {
        items(4, s, &h)
            .into_iter()
            .find(|i| i.id == WIN_MAXIMIZE)
            .map(|i| i.shortcut)
            .unwrap()
    };
    assert_eq!(key(&s), "\u{2303}\u{2318}F");
    s.full_screen_labels = false;
    assert_eq!(key(&s), "");
}

#[test]
fn shortcut_keys_beside_items_are_the_current_table() {
    let mut map = ShortcutMap::default();
    let (s, h) = (State::default(), Hooks::STUDIO);
    let get = |map: &ShortcutMap, i: usize, id: u32| {
        menu(i, &s, &h, map, false)
            .iter()
            .flat_map(|e| e.items().into_iter().cloned().collect::<Vec<_>>())
            .find(|x| x.id == id)
            .unwrap()
            .shortcut
    };
    assert_eq!(get(&map, 0, FILE_SAVE), "Ctrl+S");
    assert_eq!(get(&map, 1, EDIT_UNDO), "Ctrl+Z");
    assert_eq!(get(&map, 1, EDIT_DUPLICATE), "Ctrl+D");
    assert_eq!(get(&map, 1, EDIT_SELECT_ALL), "Ctrl+A");
    assert_eq!(get(&map, 1, EDIT_DELETE), "Del");
    assert_eq!(get(&map, 1, EDIT_SPLIT), "S");
    // rebinding Save changes the key the menu shows
    let f5 = crate::settings::Chord::plain(crate::settings::KeyCode::F(5));
    map.set_primary(ShortcutCommand::Save, f5);
    assert_eq!(get(&map, 0, FILE_SAVE), "F5");
    // the macOS wording
    let mac = menu(1, &s, &h, &map, true);
    let dup = mac
        .iter()
        .flat_map(Entry::items)
        .find(|i| i.id == EDIT_DUPLICATE)
        .unwrap();
    assert_eq!(dup.shortcut, "\u{2318}D");
}

#[test]
fn keyboard_shortcut_help_lists_only_real_shortcuts() {
    let t = shortcuts_text_for(&ShortcutMap::default(), false);
    for s in [
        "Space",
        "Home",
        "Undo",
        "Redo",
        "Save project",
        "Delete",
        "Duplicate",
        "Select all",
        "Split",
    ] {
        assert!(t.to_lowercase().contains(&s.to_lowercase()), "{s}");
    }
    // copy / paste / quantize exist in the MIDI Editor only
    let (arrangement, midi) = t.split_once("In the MIDI Editor").unwrap();
    let a = arrangement.to_lowercase();
    assert!(!a.contains("quantize") && !a.contains("copy") && !a.contains("paste"));
    let m = midi.to_lowercase();
    assert!(
        m.contains("quantize")
            && m.contains("copy")
            && m.contains("paste")
            && m.contains("transpose")
    );
    assert!(!t.contains("full screen"));
    assert!(shortcuts_text_for(&ShortcutMap::default(), true).contains("Enter / exit full screen"));
}

#[test]
fn the_ids_are_the_originals() {
    assert_eq!(
        (FILE_NEW, FILE_EXIT, EXPORT_MIDI, EDIT_UNDO, TOOL_BASE),
        (1, 6, 15, 20, 30)
    );
    assert_eq!(
        (VIEW_BROWSER, VIEW_CHANNEL_RACK, THEME_BASE, OPT_PREFERENCES),
        (50, 58, 70, 90)
    );
    assert_eq!(
        (WIN_MINIMIZE, WIN_RESET_LAYOUT, HELP_SHORTCUTS, HELP_ABOUT),
        (110, 113, 130, 131)
    );
}
