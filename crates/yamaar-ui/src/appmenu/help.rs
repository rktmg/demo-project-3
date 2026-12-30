//! `AppMenu::shortcutsText`: the keyboard shortcuts that really exist, as text for Help > Keyboard Shortcuts and the
//! list under the Settings shortcut rows.

use crate::settings::ShortcutMap;

/// The "command" key as the original writes it in menus and help: `Ctrl+` (Windows, Linux) or the Command sign (macOS).
pub fn cmd_key(rest: &str, mac: bool) -> String {
    if mac {
        format!("\u{2318}{rest}")
    } else {
        format!("Ctrl+{rest}")
    }
}

/// The help text for the current operating system.
pub fn shortcuts_text(map: &ShortcutMap) -> String {
    shortcuts_text_for(map, cfg!(target_os = "macos"))
}

pub fn shortcuts_text_for(map: &ShortcutMap, mac: bool) -> String {
    let c = cmd_key("", mac);
    let full_screen = if mac {
        format!("  Ctrl+{c}F  -  Enter / exit full screen\n")
    } else {
        String::new()
    };
    format!(
        "Always available (Settings > Shortcuts changes these):\n{}{}\n\
         In the timeline (click it first):\n\
         \x20 Delete / Backspace  -  Delete selected clips\n\
         \x20 {c}D  -  Duplicate selected clips\n\
         \x20 {c}A  -  Select all clips\n\
         \x20 S  -  Split selected clips at the playhead\n\
         \x20 Esc  -  Clear the selection\n\
         \n\
         In the MIDI Editor (click it first):\n\
         \x20 1 - 5  -  Draw, Select, Erase, Slice, Chord tool\n\
         \x20 {c}C / {c}X / {c}V / {c}D  -  Copy, cut, paste, duplicate notes\n\
         \x20 {c}A / {c}Shift+A / {c}I  -  Select all, none, invert\n\
         \x20 Up / Down  -  Transpose a semitone (Shift: an octave)\n\
         \x20 Left / Right  -  Nudge one grid step (Alt: one tick)\n\
         \x20 Q  -  Quantize (last settings)    L  -  Legato\n\
         \x20 Delete / Backspace  -  Delete the selected notes and events",
        map.help_block(),
        full_screen
    )
}
