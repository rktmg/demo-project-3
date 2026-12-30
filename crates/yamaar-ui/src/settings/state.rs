//! Settings panel state and behaviour (`Components/SettingsPanel.cpp`): which page is open, the shortcut table, the
//! computer keyboard, the interface-scale view and the requests the host carries out (saving the shortcut file, applying
//! a zoom). No drawing here.

use super::chord::Chord;
use super::keyboard::ComputerKeyboard;
use super::shortcuts::{ShortcutCommand, ShortcutMap};
use crate::uiscale;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// The Sidebar's Setting page: Audio, MIDI, General, Keyboard shortcuts, Computer MIDI keyboard.
    Sidebar,
    /// Dashboard > Settings: the same without General.
    Dashboard,
}

/// The legacy numbers of the Options menu (`SettingsPanel::Kind`): 0 Audio, 1 MIDI, 2 Plugin management, 3 General, 4 Shortcuts, 5 Computer MIDI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Audio,
    Midi,
    /// A compact view of the Plugin Manager (Sidebar flavour only; the Dashboard has its own page).
    Plugins,
    General,
    Shortcuts,
    ComputerMidi,
}

impl Section {
    pub fn kind(self) -> i32 {
        match self {
            Section::Audio => 0,
            Section::Midi => 1,
            Section::Plugins => 2,
            Section::General => 3,
            Section::Shortcuts => 4,
            Section::ComputerMidi => 5,
        }
    }
    pub fn from_kind(k: i32) -> Option<Section> {
        Some(match k {
            0 => Section::Audio,
            1 => Section::Midi,
            2 => Section::Plugins,
            3 => Section::General,
            4 => Section::Shortcuts,
            5 => Section::ComputerMidi,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Section::Audio => "Audio",
            Section::Midi => "MIDI",
            Section::Plugins => "Plugin management",
            Section::General => "General",
            Section::Shortcuts => "Keyboard shortcuts",
            Section::ComputerMidi => "Computer MIDI keyboard",
        }
    }
}

/// What the host must do after a Settings action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsRequest {
    /// The shortcut table changed: write (or remove) `shortcuts.json`.
    SaveShortcuts,
    /// Manual interface zoom (1.0 = 100 %), already a valid 5 % step.
    SetZoom(f64),
    /// Automatic interface zoom on / off.
    SetZoomAutomatic(bool),
    /// Audio page: use output device number `i` of the shown list.
    /// Audio page: use line `i` of the shown outputs (`None` = `Default Output`).
    SetOutput(Option<usize>),
    /// Audio page: use input device number `i` of the shown list of present inputs (`None` = `No Input`).
    SetInput(Option<usize>),
    /// Audio page: the recording offset in samples (-10000..10000 on the page).
    SetRecOffset(i32),
    /// Audio page: "Play test tone" (a short 440 Hz tone on the output).
    PlayTestTone,
    /// Audio page: use this sample rate (a value of the shown list).
    SetRate(u32),
    /// Audio page: use this buffer size (a value of the shown list).
    SetBuffer(u32),
    /// MIDI page: switch input number `index` on or off.
    SetMidiInput {
        index: usize,
        on: bool,
    },
    /// 0 = all channels, else 1..16.
    SetMidiChannel(u8),
    /// Index into `SettingsState::languages`.
    SetLanguage(usize),
    SetMidiClock(bool),
    SetMidiThru(bool),
    /// MIDI page: list the ports again.
    RefreshMidi,
    /// Audio page: list the audio devices again now.
    RefreshAudio,
}

#[derive(Clone, Debug)]
pub struct SettingsState {
    pub flavour: Flavour,
    sections: Vec<Section>,
    current: usize,
    pub shortcuts: ShortcutMap,
    pub keyboard: ComputerKeyboard,
    /// A shortcut row waiting for its new key.
    pub capturing: Option<ShortcutCommand>,
    pub message: String,
    /// Interface scale as the host reports it.
    pub zoom_automatic: bool,
    pub zoom_percent: i32,
    pub max_percent: i32,
    /// Slider thumb while it is dragged (applied on release, like the original).
    pub scale_drag: Option<i32>,
    /// Scroll offset of the current page's form.
    pub scroll: f32,
    pub requests: Vec<SettingsRequest>,
    /// What the Audio and MIDI pages show (filled by the host).
    pub audio: super::devices::AudioView,
    pub midi: super::devices::MidiView,
    /// General: tooltips on / off (`showTooltips`, shared with the Dashboard switch).
    pub show_tooltips: bool,
    /// General: keep the previous file as `<name>.bak` when a project is saved.
    pub keep_backups: bool,
    /// Auto-save recovery copies (default on) and how often, in seconds.
    pub auto_save: bool,
    pub auto_save_secs: u32,
    /// Interface languages: (code, name) with English first, and the code in use.
    pub languages: Vec<(String, String)>,
    /// The saved theme in use, by name; the Theme box shows it. `None`: the built-in theme.
    pub saved_theme: Option<String>,
    pub language: String,
    /// Plugin management: a snapshot of the Plugin Manager's state (the host refreshes it while the page is open).
    pub plugins: super::plugins::PluginsView,
}

pub const SHORTCUTS_HINT: &str =
    "Click a key, then press the new one. Keys that type or belong to the editors cannot be used.";

impl SettingsState {
    /// The note under the Language box: what is installed and when a change applies.
    pub fn language_hint(&self) -> String {
        if self.languages.len() <= 1 {
            "Only English is installed. A language is a text file in the \"languages\" folder of the settings folder (see docs/LANGUAGES.md). A change applies at once; no restart is needed.".into()
        } else {
            "A change applies at once; no restart is needed. Text a language does not translate stays in English.".into()
        }
    }

    pub fn language_name(&self) -> String {
        self.languages
            .iter()
            .find(|(c, _)| *c == self.language)
            .map_or_else(|| "English".to_string(), |(_, n)| n.clone())
    }

    pub fn new(flavour: Flavour) -> SettingsState {
        let sections = match flavour {
            Flavour::Sidebar => vec![
                Section::Audio,
                Section::Midi,
                Section::Plugins,
                Section::General,
                Section::Shortcuts,
                Section::ComputerMidi,
            ],
            Flavour::Dashboard => vec![
                Section::Audio,
                Section::Midi,
                Section::Shortcuts,
                Section::ComputerMidi,
            ],
        };
        // the Sidebar opens on General; the Dashboard on its first page
        let current = sections
            .iter()
            .position(|s| flavour == Flavour::Sidebar && *s == Section::General)
            .unwrap_or(0);
        SettingsState {
            flavour,
            sections,
            current,
            shortcuts: ShortcutMap::default(),
            keyboard: ComputerKeyboard::default(),
            capturing: None,
            message: SHORTCUTS_HINT.to_string(),
            zoom_automatic: true,
            zoom_percent: 100,
            max_percent: 150,
            scale_drag: None,
            scroll: 0.0,
            requests: Vec::new(),
            audio: Default::default(),
            midi: Default::default(),
            show_tooltips: true,
            keep_backups: true,
            auto_save: true,
            auto_save_secs: 60,
            languages: vec![("en".into(), "English".into())],
            language: "en".into(),
            saved_theme: None,
            plugins: Default::default(),
        }
    }

    // ---- navigation ----
    pub fn num_sections(&self) -> usize {
        self.sections.len()
    }
    pub fn section_name(&self, i: usize) -> &'static str {
        self.sections.get(i).map_or("", |s| s.name())
    }
    pub fn current_index(&self) -> usize {
        self.current
    }
    pub fn section(&self) -> Section {
        self.sections[self.current]
    }
    pub fn show_section_at(&mut self, i: usize) {
        if i < self.sections.len() && i != self.current {
            self.cancel_capture_silently();
            self.current = i;
            self.scroll = 0.0;
        }
    }
    /// Shows one page by its Options-menu number; a page this Settings does not have is ignored.
    pub fn select_section(&mut self, kind: i32) {
        if let Some(s) = Section::from_kind(kind) {
            if let Some(i) = self.sections.iter().position(|x| *x == s) {
                self.show_section_at(i);
            }
        }
    }

    // ---- interface scale (General) ----
    /// The host reports the zoom now applied.
    pub fn set_zoom_view(&mut self, automatic: bool, zoom: f64, max_zoom: f64) {
        self.zoom_automatic = automatic;
        self.zoom_percent = uiscale::to_percent(zoom);
        self.max_percent = uiscale::to_percent(max_zoom).clamp(75, 150);
        self.scale_drag = None;
    }
    pub fn scale_max_slider(&self) -> i32 {
        self.max_percent.max(80)
    }
    pub fn scale_value(&self) -> i32 {
        self.scale_drag.unwrap_or(self.zoom_percent)
    }
    pub fn scale_hint(&self) -> String {
        format!("This screen: up to {} %.  Ctrl + / - / 0", self.max_percent)
    }
    /// Slider position (0..1) -> a 5 % step in 75 ..= max.
    pub fn scale_from_fraction(&self, f: f32) -> i32 {
        let (lo, hi) = (75.0, self.scale_max_slider() as f32);
        let v = lo + f.clamp(0.0, 1.0) * (hi - lo);
        (((v / 5.0).round() * 5.0) as i32).clamp(75, self.scale_max_slider())
    }
    pub fn scale_drag_to(&mut self, f: f32) {
        if self.zoom_automatic {
            return;
        }
        self.scale_drag = Some(self.scale_from_fraction(f));
    }
    /// The mouse was released: apply the dragged value.
    pub fn scale_drag_end(&mut self) {
        if let Some(p) = self.scale_drag.take() {
            if p != self.zoom_percent {
                self.requests
                    .push(SettingsRequest::SetZoom(uiscale::clamp_zoom(
                        p as f64 / 100.0,
                    )));
            }
        }
    }
    pub fn toggle_automatic(&mut self) {
        let on = !self.zoom_automatic;
        self.requests.push(SettingsRequest::SetZoomAutomatic(on));
    }

    // ---- keyboard shortcuts ----
    pub fn begin_capture(&mut self, c: ShortcutCommand) {
        self.capturing = Some(c);
        self.message = format!("Press the new key for \"{}\".", c.label());
    }
    fn cancel_capture_silently(&mut self) {
        self.capturing = None;
    }
    pub fn cancel_capture(&mut self, say: &str) {
        self.capturing = None;
        self.message = say.to_string();
    }
    /// A key press while a row waits for its key. Returns true when it was used (always, while capturing).
    pub fn capture_key(&mut self, chord: Option<Chord>) -> bool {
        let Some(cmd) = self.capturing.take() else {
            return false;
        };
        let Some(k) = chord else {
            self.message = "That is not a key.".into();
            return true;
        };
        if k == Chord::plain(super::chord::KeyCode::Escape) {
            self.message = "Cancelled.".into();
            return true;
        }
        let (res, changed) = self.shortcuts.set_primary(cmd, k);
        self.message = ShortcutMap::explain(res, &k);
        if changed {
            self.requests.push(SettingsRequest::SaveShortcuts);
        }
        true
    }
    pub fn reset_command(&mut self, c: ShortcutCommand) {
        self.capturing = None;
        let (back, changed) = self.shortcuts.reset(c);
        self.message = if back {
            format!("Reset: {}.", c.label())
        } else {
            "Its default key is used by another command now. Change that one first.".into()
        };
        if changed {
            self.requests.push(SettingsRequest::SaveShortcuts);
        }
    }
    pub fn reset_all_shortcuts(&mut self) {
        self.capturing = None;
        if self.shortcuts.reset_all() {
            self.requests.push(SettingsRequest::SaveShortcuts);
        }
        self.message = "All shortcuts are back to their defaults.".into();
    }
    /// The list under the shortcut rows (`AppMenu::shortcutsText`).
    pub fn shortcuts_text(&self) -> String {
        crate::appmenu::shortcuts_text(&self.shortcuts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::chord::KeyCode;

    #[test]
    fn sidebar_has_six_pages_and_opens_on_general() {
        // CHANGED ON PURPOSE (sidebar completion, part G): the Sidebar's Setting page now has a "Plugin management" page
        // (a compact view of the one Plugin Manager). It used to be five pages with no plugin page. The Dashboard's Settings
        // still has none (it has the full Plugin Manager page instead): see `dashboard_has_four_pages...`.
        let s = SettingsState::new(Flavour::Sidebar);
        let names: Vec<&str> = (0..s.num_sections()).map(|i| s.section_name(i)).collect();
        assert_eq!(
            names,
            [
                "Audio",
                "MIDI",
                "Plugin management",
                "General",
                "Keyboard shortcuts",
                "Computer MIDI keyboard"
            ]
        );
        assert_eq!(s.current_index(), 3);
        assert_eq!(s.section(), Section::General);
    }

    #[test]
    fn dashboard_has_four_pages_without_general_and_is_separate() {
        let mut d = SettingsState::new(Flavour::Dashboard);
        let mut sb = SettingsState::new(Flavour::Sidebar);
        let names: Vec<&str> = (0..d.num_sections()).map(|i| d.section_name(i)).collect();
        assert_eq!(
            names,
            [
                "Audio",
                "MIDI",
                "Keyboard shortcuts",
                "Computer MIDI keyboard"
            ]
        );
        assert_eq!(d.current_index(), 0);
        d.show_section_at(1);
        sb.show_section_at(0);
        assert_eq!((d.current_index(), sb.current_index()), (1, 0));
        d.select_section(3); // General: not there, ignored
        d.select_section(2); // Plugin management: the Dashboard has the full Plugin Manager page instead, so not there either
        assert_eq!(d.current_index(), 1);
        assert_eq!(d.current_index(), 1);
    }

    #[test]
    fn the_options_menu_numbers_reach_their_pages_and_unknown_ones_are_ignored() {
        let mut s = SettingsState::new(Flavour::Sidebar);
        s.select_section(1);
        assert_eq!(s.current_index(), 1);
        s.select_section(2); // Plugin management (CHANGED ON PURPOSE: it used to be ignored; part G added the page)
        assert_eq!(s.current_index(), 2);
        assert_eq!(s.section(), Section::Plugins);
        s.select_section(3);
        assert_eq!(s.current_index(), 3);
        s.select_section(5);
        assert_eq!(s.section(), Section::ComputerMidi);
        s.select_section(99);
        assert_eq!(s.section(), Section::ComputerMidi);
        s.show_section_at(40);
        assert_eq!(s.section(), Section::ComputerMidi);
    }

    #[test]
    fn click_and_press_rebinds_and_a_taken_key_is_refused() {
        let mut s = SettingsState::new(Flavour::Sidebar);
        let f5 = Chord::plain(KeyCode::F(5));
        // a press without "click first" is not used
        assert!(!s.capture_key(Some(f5)));
        assert!(s.shortcuts.is_default(ShortcutCommand::PlayPause));
        s.begin_capture(ShortcutCommand::PlayPause);
        assert!(s.message.contains("Press the new key for \"Play / pause\""));
        assert!(s.capture_key(Some(f5)));
        assert_eq!(s.shortcuts.find(&f5), Some(ShortcutCommand::PlayPause));
        assert_eq!(s.requests, vec![SettingsRequest::SaveShortcuts]);
        assert_eq!(s.message, "F5 is set.");
        assert!(s.shortcuts_text().contains("F5  -  Play / pause"));
        // a key another command uses: refused, table unchanged
        s.requests.clear();
        s.begin_capture(ShortcutCommand::PlayPause);
        s.capture_key(Some(Chord::ctrl('z')));
        assert_eq!(
            s.shortcuts.find(&Chord::ctrl('z')),
            Some(ShortcutCommand::Undo)
        );
        assert_eq!(s.shortcuts.keys(ShortcutCommand::PlayPause), [f5]);
        assert!(s.message.contains("Undo") && s.requests.is_empty());
        // Escape cancels; afterwards a press is not caught
        s.begin_capture(ShortcutCommand::PlayPause);
        assert!(s.capture_key(Some(Chord::plain(KeyCode::Escape))));
        assert_eq!(s.message, "Cancelled.");
        assert!(!s.capture_key(Some(Chord::plain(KeyCode::F(7)))));
        assert_eq!(s.shortcuts.keys(ShortcutCommand::PlayPause), [f5]);
        // reset all
        s.reset_all_shortcuts();
        assert!(!s.shortcuts.has_overrides());
        assert_eq!(s.requests, vec![SettingsRequest::SaveShortcuts]);
        assert_eq!(s.message, "All shortcuts are back to their defaults.");
    }

    #[test]
    fn leaving_the_page_cancels_a_pending_capture() {
        let mut s = SettingsState::new(Flavour::Sidebar);
        s.select_section(4);
        s.begin_capture(ShortcutCommand::Save);
        s.select_section(0);
        assert_eq!(s.capturing, None);
    }

    #[test]
    fn the_scale_slider_applies_on_release_in_five_percent_steps() {
        let mut s = SettingsState::new(Flavour::Sidebar);
        s.set_zoom_view(false, 1.0, 1.5);
        assert_eq!((s.scale_value(), s.max_percent), (100, 150));
        assert_eq!(s.scale_hint(), "This screen: up to 150 %.  Ctrl + / - / 0");
        s.scale_drag_to(0.0);
        assert_eq!(s.scale_value(), 75);
        assert!(s.requests.is_empty(), "nothing is applied while dragging");
        s.scale_drag_to(1.0);
        assert_eq!(s.scale_value(), 150);
        s.scale_drag_to(0.33); // 75 + 0.33 * 75 = 99.75 -> 100
        assert_eq!(s.scale_value(), 100);
        s.scale_drag_to(0.5); // 112.5 -> 115 (round half away)
        s.scale_drag_end();
        assert_eq!(s.requests, vec![SettingsRequest::SetZoom(1.15)]);
        // a smaller screen limits the slider
        s.set_zoom_view(false, 0.9, 0.8);
        assert_eq!((s.max_percent, s.scale_max_slider()), (80, 80));
        s.scale_drag_to(1.0);
        assert_eq!(s.scale_value(), 80);
        // automatic: the slider is disabled
        s.set_zoom_view(true, 1.0, 1.5);
        s.scale_drag_to(0.0);
        assert_eq!(s.scale_drag, None);
        s.toggle_automatic();
        assert_eq!(
            s.requests.last(),
            Some(&SettingsRequest::SetZoomAutomatic(false))
        );
    }
}
