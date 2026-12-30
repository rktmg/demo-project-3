//! Settings page interaction (Sidebar, `SettingsPanel`): the rail's Setting button, the section menu, the page controls,
//! sliders, scrolling and the key-capture of the shortcut rows. Drawing is `settings::draw`, geometry
//! `settings::layout`, behaviour `settings::state`.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::settings::draw::{offset_parts, slider_fraction, KB_BOX_W, OFFSET_LIMIT, SCALE_BOX_W};
use crate::settings::keyboard::{Layout, LAYOUT_NAMES};
use crate::settings::layout::{compute_panel, Ctl, RAIL_W, TITLE_H};
use crate::settings::shortcuts::ALL_COMMANDS;
use crate::settings::{Chord, SettingsRequest};
use crate::sidebar::Page;

/// The settings panel beside the Studio rail (what `side_area` holds, without the rail).
pub(super) fn side_panel() -> Rect {
    let a = side_area();
    Rect::new(a.x + RAIL_W, a.y, a.w - RAIL_W, a.h)
}

pub(super) fn side_area() -> Rect {
    Rect::new(
        0.0,
        52.0,
        crate::studio::side_w() - 5.0,
        crate::studio::vh() - 52.0 - 24.0,
    )
}

/// Rail button rows of the original: 34 px buttons with 4 px gaps from y 52 + 6.
fn rail_page_at(x: f32, y: f32) -> Option<Page> {
    // the same buttons the rail draws, in the same order: the seven pages, then Home (the Dashboard) below Settings
    let pages = crate::sidebar::RAIL_PAGES
        .iter()
        .copied()
        .chain(std::iter::once(Page::Dashboard));
    pages.enumerate().find_map(|(i, p)| {
        let r = Rect::new(5.0, 52.0 + 6.0 + i as f32 * 38.0, 34.0, 34.0);
        hit(r, x, y).then_some(p)
    })
}

impl StudioApp {
    /// True while Settings > Plugin management is the page on screen.
    pub fn plugin_settings_open(&self) -> bool {
        self.screen == Screen::Studio
            && self.studio.sidebar_page == Page::Setting
            && self.studio.settings.section() == crate::settings::Section::Plugins
    }

    /// Copies the Plugin Manager's state into the Settings page (the host calls this every frame while the page is open).
    pub fn sync_plugins_view(&mut self) {
        let v = crate::settings::PluginsView::from_pm(&self.dashboard.plugins);
        if self.studio.settings.plugins != v {
            self.studio.settings.plugins = v;
        }
    }

    /// A click on a Plugin management control: it operates the one Plugin Manager state (`dashboard.plugins`), the same
    /// operations the Dashboard page uses; the host's Plugin Manager back end carries them out.
    fn plugin_settings_click(&mut self, ctl: Ctl, r: Rect, x: f32) -> bool {
        let pm = &mut self.dashboard.plugins;
        pm.search_focus = false;
        pm.folder_focus = false;
        let row_key = |i: usize| {
            self.studio
                .settings
                .plugins
                .rows
                .get(i)
                .map(|r| (r.key.clone(), r.favorite))
        };
        match ctl {
            Ctl::PluginTab => {
                pm.set_tab(if pm.tab == 0 { 1 } else { 0 });
            }
            Ctl::PluginFilter => pm.cycle_view(),
            Ctl::PluginSearch => pm.search_focus = true,
            Ctl::PluginFolderField => pm.folder_focus = true,
            Ctl::PluginRow(i) => {
                if let Some((key, fav)) = row_key(i) {
                    if x < r.x + 22.0 {
                        pm.request_favorite(&key, !fav);
                    }
                    pm.select(&key);
                }
            }
            Ctl::PluginFav => {
                if let Some(row) = pm.selected_row().cloned() {
                    pm.request_favorite(&row.key, !row.favorite);
                }
            }
            Ctl::PluginEnable => {
                if let Some(row) = pm.selected_row().cloned() {
                    pm.request_enable(&row.key, !row.enabled);
                }
            }
            Ctl::PluginScan => {
                pm.request_scan(false);
            }
            Ctl::PluginRescan => {
                pm.request_scan(true);
            }
            Ctl::PluginCancel => {
                pm.request_cancel();
            }
            Ctl::PluginFolder(i) => pm.folder_sel = Some(i),
            Ctl::PluginAddFolder => {
                pm.request_add_folder();
            }
            Ctl::PluginBrowse => pm.request_browse(),
            Ctl::PluginRemoveFolder => {
                pm.request_remove_folder();
            }
            _ => {}
        }
        self.sync_plugins_view();
        true
    }

    pub fn settings_open(&self) -> bool {
        self.studio.sidebar_page == Page::Setting
    }

    /// Opens the Settings page on a page of its own (`SideBrowser::showSettingsSection`, Options menu).
    pub fn show_settings_section(&mut self, kind: i32) {
        self.studio.sidebar_page = Page::Setting;
        self.studio.browser.search_focus = false;
        self.studio.browser.path_focus = false;
        self.studio.settings.select_section(kind);
    }

    /// A text field has the keyboard (so shortcuts and the computer keyboard stay out of the way).
    pub fn text_focus(&self) -> bool {
        (self.screen == Screen::Dashboard && self.dashboard_typing())
            || self.prompt.is_some()
            || self.notes_focused()
            || self.studio.clip_bar.editing.is_some()
            || self.studio.audioed.field.is_some()
            || self.studio.piano.field.is_some()
            || self.bpm_edit.is_some()
            || self.studio.browser.search_focus
            || self.studio.browser.path_focus
            || (self.plugin_settings_open() && self.dashboard.plugins.typing())
            || self.render_text_focus()
    }

    /// A key press while a shortcut row waits for its key. `None` chord = a key that is not bindable at all.
    pub fn settings_capture(&mut self, chord: Option<Chord>) -> bool {
        self.studio.settings.capture_key(chord)
    }

    pub fn settings_capturing(&self) -> bool {
        self.studio.settings.capturing.is_some()
    }

    /// The window lost the focus: a pending capture is cancelled and every sounding computer-keyboard note stops.
    pub fn focus_lost(&mut self) {
        if self.studio.settings.capturing.is_some() {
            self.studio.settings.cancel_capture("Cancelled.");
        }
        self.release_keyboard_notes();
    }

    /// Every MIDI track that hears the MIDI input, in track order: the armed ones and the ones that play it without arming
    /// (`monitorInput`); each listens with its own input choice and sends to its own MIDI output.
    pub fn live_midi_tracks(&self) -> Vec<LiveMidi<'_>> {
        self.studio
            .tracks
            .iter()
            .filter(|t| t.kind == RowKind::Midi && (t.header.armed || t.lane.input.monitor))
            .map(|t| LiveMidi {
                track: t.id,
                name: t.header.name.as_str(),
                input: t.lane.midi.input.as_str(),
                input_channel: t.lane.midi.input_channel,
                output: t.lane.midi.output.as_str(),
                channel: t.lane.midi.channel,
            })
            .collect()
    }

    /// Name of the first live MIDI track (see `live_midi_tracks`), if any.
    pub fn armed_midi_track(&self) -> Option<&str> {
        self.live_midi_tracks().first().map(|t| t.name)
    }

    /// The track the computer keyboard plays: the first live one that listens to all inputs
    /// (`MockProject::computerKeyboardTarget`: `(armed || monitorInput) && midiInput == "all"`).
    pub fn keyboard_midi_track(&self) -> Option<&str> {
        self.live_midi_tracks()
            .into_iter()
            .find(|t| t.input == "all")
            .map(|t| t.name)
    }

    /// The Beat Station channel that live notes play (ADR-0024): the selected one, while the Beat Station is open, as
    /// long as no MIDI track listens. A channel that is not heard (Mute, or another one's Solo) takes no notes.
    pub fn live_rack_channel(&self) -> Option<i64> {
        let st = &self.studio;
        let notes_of_channel = st.open_page == 2
            && matches!(
                crate::studio::editor_target(st),
                Some(crate::pianoroll::EditTarget::Pattern { .. })
            );
        let shown = st.open_page == 5 || notes_of_channel;
        if !shown || !self.is_backed() || !self.live_midi_tracks().is_empty() {
            return None;
        }
        let c = &st.rack.channels[st.rack.channel_row()?];
        let solo = st.rack.channels.iter().any(|c| c.solo);
        (!c.mute && (c.solo || !solo)).then_some(c.id)
    }

    /// What the computer keyboard plays, in words; `None` = nothing.
    fn keyboard_plays(&self) -> Option<String> {
        if let Some(name) = self.keyboard_midi_track() {
            return Some(format!("{name} (armed MIDI track)"));
        }
        let id = self.live_rack_channel()?;
        let c = self.studio.rack.channels.iter().find(|c| c.id == id)?;
        Some(format!("{} (Beat Station channel)", c.name))
    }

    /// Every sounding computer-keyboard note gets its note-off (always queued, so a note can never outlive its key).
    pub fn release_keyboard_notes(&mut self) {
        let out = &mut self.live_notes;
        let mut off = |p: i32, _: i32, _: bool| {
            out.push(LiveNote {
                pitch: p.clamp(0, 127) as u8,
                velocity: 0,
                on: false,
            });
            true
        };
        self.studio.settings.keyboard.release_all(&mut off);
    }

    /// Keeps the keyboard's target line true and stops its notes when the target goes away (track disarmed or deleted,
    /// audio stopped). The host calls this every frame.
    pub fn sync_keyboard_target(&mut self) {
        let target = match self.live_notes_ready {
            true => self.keyboard_plays().unwrap_or_default(),
            false => String::new(),
        };
        if target != self.studio.settings.keyboard.target {
            // (a held key belongs to what it started on)
            self.release_keyboard_notes();
            self.studio.settings.keyboard.target = target;
            self.studio.settings.keyboard.revision += 1;
        }
    }

    /// Notes for the instrument path, in the order they were played.
    pub fn take_live_notes(&mut self) -> Vec<LiveNote> {
        std::mem::take(&mut self.live_notes)
    }

    /// A character key went down (`down`) or up. Returns true when the computer keyboard used it.
    pub fn computer_key(&mut self, c: char, down: bool, ctrl: bool, alt: bool) -> bool {
        let tf = self.text_focus();
        self.sync_keyboard_target();
        let accept = self.live_notes_ready && self.keyboard_plays().is_some();
        let out = &mut self.live_notes;
        // A note-on needs a destination (armed MIDI track + running audio); a note-off is always passed on.
        let mut sink = |p: i32, v: i32, on: bool| {
            if on && !accept {
                return false;
            }
            out.push(LiveNote {
                pitch: p.clamp(0, 127) as u8,
                velocity: v.clamp(0, 127) as u8,
                on,
            });
            true
        };
        if down {
            self.studio
                .settings
                .keyboard
                .key_down(c, ctrl, alt, tf, &mut sink)
        } else {
            self.studio.settings.keyboard.key_up(c, &mut sink);
            false
        }
    }

    pub fn computer_keyboard_captures(&self, c: char, ctrl: bool, alt: bool) -> bool {
        self.studio
            .settings
            .keyboard
            .would_capture(c, ctrl, alt, self.text_focus())
    }

    /// Collapses the side panel to its rail or brings it back (the button at the foot of the rail).
    pub fn set_side_collapsed(&mut self, v: bool) {
        crate::studio::set_side_collapsed(v);
        self.studio.browser.search_focus = false;
        self.studio.browser.path_focus = false;
        if v && self.studio.sidebar_page == Page::Setting {
            self.studio.settings.cancel_capture("Cancelled.");
        }
    }

    /// A press on a rail page button (`SideBrowser::buttonClicked`): the page that is already showing collapses the panel,
    /// any other page expands it and shows that page.
    pub fn rail_press(&mut self, page: Page) {
        if page == Page::Dashboard {
            // Home: the Dashboard, without touching the open project or the side panel
            self.show_dashboard();
            return;
        }
        if page == Page::Render {
            // the rail's Render button opens the Render window; the sidebar keeps its page
            self.show_render_page();
            return;
        }
        let shown = crate::sidebar::shown_page(self.studio.sidebar_page, self.studio.browser.open);
        if shown == page && !crate::studio::side_collapsed() {
            self.set_side_collapsed(true);
            return;
        }
        self.set_side_collapsed(false);
        let target = match page {
            Page::Setting => page,
            _ => Page::Browser,
        };
        if self.studio.sidebar_page == Page::Setting && target != Page::Setting {
            self.studio.settings.cancel_capture("Cancelled.");
        }
        self.studio.sidebar_page = target;
        self.studio.browser.search_focus = false;
        self.studio.browser.path_focus = false;
        if target == Page::Browser && shown != page {
            let b = &mut self.studio.browser;
            b.open = crate::sidebar::section_of_page(page);
            b.selected = None;
            b.scroll = 0.0;
            b.search.clear();
            b.category = None;
            self.refresh_browser();
        }
    }

    /// Left press in the rail or the Settings page. `None`: not ours.
    pub(super) fn sidebar_click(&mut self, x: f32, y: f32) -> Option<bool> {
        if self.screen != Screen::Studio {
            return None;
        }
        let rail = Rect::new(0.0, 52.0, 44.0, crate::studio::vh() - 52.0 - 24.0);
        if hit(crate::sidebar::collapse_button_rect(rail), x, y) {
            self.set_side_collapsed(!crate::studio::side_collapsed());
            return Some(true);
        }
        if let Some(page) = rail_page_at(x, y) {
            self.rail_press(page);
            return Some(true);
        }
        if crate::studio::side_collapsed() {
            return None;
        }
        if self.studio.sidebar_page != Page::Setting {
            return None;
        }
        let panel = side_panel();
        if x < panel.x || x >= panel.right() || y < panel.y + TITLE_H || y >= panel.bottom() {
            return None;
        }
        Some(self.settings_panel_click(panel, x, y))
    }

    /// A click on the settings panel laid out in `panel`: the Studio's side panel, or the Dashboard's embedded one. Both
    /// use the same settings and the same controls. Returns false only when the click is outside any control handling.
    pub(super) fn settings_panel_click(&mut self, panel: Rect, x: f32, y: f32) -> bool {
        let lay = compute_panel(panel, &self.studio.settings);
        let Some((ctl, r)) = lay.control_at(x, y) else {
            // a click on the page that is not a control: a pending capture ends like a focus loss
            if self.studio.settings.capturing.is_some() {
                self.studio.settings.cancel_capture("Cancelled.");
            }
            return true;
        };
        if matches!(
            ctl,
            Ctl::PluginTab
                | Ctl::PluginFilter
                | Ctl::PluginSearch
                | Ctl::PluginRow(_)
                | Ctl::PluginFav
                | Ctl::PluginEnable
                | Ctl::PluginScan
                | Ctl::PluginRescan
                | Ctl::PluginCancel
                | Ctl::PluginFolder(_)
                | Ctl::PluginFolderField
                | Ctl::PluginAddFolder
                | Ctl::PluginBrowse
                | Ctl::PluginRemoveFolder
        ) {
            return self.plugin_settings_click(ctl, r, x);
        }
        self.dashboard.plugins.search_focus = false;
        self.dashboard.plugins.folder_focus = false;
        let st = &mut self.studio.settings;
        match ctl {
            Ctl::SectionMenu => {
                let items = (0..st.num_sections())
                    .map(|i| MenuItem::new(i as u32 + 1, st.section_name(i)))
                    .collect();
                let cur = st.current_index();
                self.popup = Some(Popup::new(
                    PopupKind::SettingsSection,
                    r.x,
                    r.bottom() + 1.0,
                    r.w,
                    items,
                    Some(cur),
                ));
            }
            Ctl::ThemeMenu => {
                let items = crate::palette::PRESET_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
                    .collect();
                self.popup = Some(Popup::new(
                    PopupKind::SettingsTheme,
                    r.x,
                    r.bottom() + 1.0,
                    r.w,
                    items,
                    self.theme.active_preset(),
                ));
            }
            Ctl::KbLayoutMenu => {
                let items = LAYOUT_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
                    .collect();
                let cur = st.keyboard.layout().index();
                self.popup = Some(Popup::new(
                    PopupKind::SettingsKbLayout,
                    r.x,
                    r.bottom() + 1.0,
                    r.w,
                    items,
                    Some(cur),
                ));
            }
            Ctl::AudioOutput | Ctl::AudioInput => {
                let (kind, lines, cur) = if ctl == Ctl::AudioOutput {
                    (
                        PopupKind::SettingsAudioOutput,
                        st.audio.output_lines(),
                        st.audio.output,
                    )
                } else {
                    (
                        PopupKind::SettingsAudioInput,
                        st.audio.input_lines(),
                        st.audio.input,
                    )
                };
                let items = lines
                    .iter()
                    .enumerate()
                    .map(|(i, (n, ok))| MenuItem::enabled(i as u32 + 1, n, *ok))
                    .collect();
                // the first entry is not a device: the devices start at line 1
                let cur = Some(cur.map_or(0, |i| i + 1));
                self.popup = Some(Popup::new(kind, r.x, r.bottom() + 1.0, r.w, items, cur));
            }
            Ctl::AudioRefresh => st.requests.push(SettingsRequest::RefreshAudio),
            Ctl::AudioRate | Ctl::AudioBuffer => {
                let (kind, names, cur) = match ctl {
                    Ctl::AudioRate => (
                        PopupKind::SettingsAudioRate,
                        st.audio.rate_names(),
                        st.audio.rates.iter().position(|v| *v == st.audio.rate),
                    ),
                    _ => (
                        PopupKind::SettingsAudioBuffer,
                        st.audio.buffer_names(),
                        st.audio.buffers.iter().position(|v| *v == st.audio.buffer),
                    ),
                };
                if !names.is_empty() {
                    let items = names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
                        .collect();
                    self.popup = Some(Popup::new(kind, r.x, r.bottom() + 1.0, r.w, items, cur));
                }
            }
            Ctl::MidiInput(i) => {
                if let Some(row) = st.midi.inputs.get(i) {
                    if row.selectable {
                        let on = !row.enabled;
                        st.requests
                            .push(SettingsRequest::SetMidiInput { index: i, on });
                    }
                }
            }
            Ctl::MidiRefresh => st.requests.push(SettingsRequest::RefreshMidi),
            // handled above (they operate the Plugin Manager state, not the Settings state)
            Ctl::PluginTab
            | Ctl::PluginFilter
            | Ctl::PluginSearch
            | Ctl::PluginRow(_)
            | Ctl::PluginFav
            | Ctl::PluginEnable
            | Ctl::PluginScan
            | Ctl::PluginRescan
            | Ctl::PluginCancel
            | Ctl::PluginFolder(_)
            | Ctl::PluginFolderField
            | Ctl::PluginAddFolder
            | Ctl::PluginBrowse
            | Ctl::PluginRemoveFolder => {}
            Ctl::MidiChannel => {
                if st.midi.available {
                    let items = crate::settings::MidiView::channel_names()
                        .iter()
                        .enumerate()
                        .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
                        .collect();
                    self.popup = Some(Popup::new(
                        PopupKind::SettingsMidiChannel,
                        r.x,
                        r.bottom() + 1.0,
                        r.w,
                        items,
                        Some(st.midi.channel as usize),
                    ));
                }
            }
            Ctl::MidiClock => {
                if st.midi.available {
                    let on = !st.midi.send_clock;
                    st.requests.push(SettingsRequest::SetMidiClock(on));
                }
            }
            Ctl::MidiThru => {
                if st.midi.available {
                    let on = !st.midi.thru;
                    st.requests.push(SettingsRequest::SetMidiThru(on));
                }
            }
            Ctl::AudioOffset => {
                let (_, dec, inc) = offset_parts(r);
                let dir = if hit(dec, x, y) {
                    -1
                } else if hit(inc, x, y) {
                    1
                } else {
                    0
                };
                if dir != 0 && st.audio.available {
                    Self::step_offset(st, dir);
                    self.drag = Some(Drag::SettingsStep {
                        dir,
                        next: self.clock + 0.3,
                        interval: 0.1,
                    });
                }
            }
            Ctl::AudioDriver => {}
            Ctl::AutoScale => st.toggle_automatic(),
            Ctl::TestTone => {
                st.requests.push(SettingsRequest::PlayTestTone);
                st.message = "Playing a test tone...".into();
            }
            Ctl::Tooltips => {
                let on = !st.show_tooltips;
                self.set_show_tooltips(on);
                self.prefs_changed = true;
            }
            Ctl::Language => {
                let items = st
                    .languages
                    .iter()
                    .enumerate()
                    .map(|(i, (_, n))| MenuItem::new(i as u32 + 1, n))
                    .collect();
                let cur = st.languages.iter().position(|(c, _)| *c == st.language);
                self.popup = Some(Popup::new(
                    PopupKind::SettingsLanguage,
                    r.x,
                    r.bottom() + 1.0,
                    r.w,
                    items,
                    cur,
                ));
            }
            Ctl::AutoSave => {
                st.auto_save = !st.auto_save;
                self.prefs_changed = true;
            }
            Ctl::AutoSaveInterval => {
                if st.auto_save {
                    let items = crate::settings::draw::AUTO_SAVE_CHOICES
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            MenuItem::new(i as u32 + 1, &crate::settings::draw::interval_name(*s))
                        })
                        .collect();
                    let cur = crate::settings::draw::AUTO_SAVE_CHOICES
                        .iter()
                        .position(|s| *s == st.auto_save_secs);
                    self.popup = Some(Popup::new(
                        PopupKind::SettingsAutoSave,
                        r.x,
                        r.bottom() + 1.0,
                        r.w,
                        items,
                        cur,
                    ));
                }
            }
            Ctl::Backups => {
                st.keep_backups = !st.keep_backups;
                self.prefs_changed = true;
            }
            Ctl::ScaleSlider => {
                if !st.zoom_automatic {
                    st.scale_drag_to(slider_fraction(r, SCALE_BOX_W, x));
                    self.drag = Some(Drag::SettingsSlider(ctl, r));
                }
            }
            Ctl::KbOctave | Ctl::KbVelocity => {
                Self::set_kb_slider(st, ctl, slider_fraction(r, KB_BOX_W, x));
                self.drag = Some(Drag::SettingsSlider(ctl, r));
            }
            Ctl::KbEnable => {
                let on = !st.keyboard.enabled();
                let out = &mut self.live_notes;
                let mut off = |p: i32, _: i32, _: bool| {
                    out.push(LiveNote {
                        pitch: p.clamp(0, 127) as u8,
                        velocity: 0,
                        on: false,
                    });
                    true
                };
                st.keyboard.set_enabled(on, &mut off);
            }
            Ctl::ShortcutKey(i) => st.begin_capture(ALL_COMMANDS[i]),
            Ctl::ShortcutReset(i) => {
                if !st.shortcuts.is_default(ALL_COMMANDS[i]) {
                    st.reset_command(ALL_COMMANDS[i]);
                }
            }
            Ctl::ResetAll => {
                if st.shortcuts.has_overrides() {
                    st.reset_all_shortcuts();
                }
            }
        }
        true
    }

    /// One step of the recording offset (limited to the page's range); the host is told when the value changed.
    pub(super) fn step_offset(st: &mut crate::settings::SettingsState, dir: i32) {
        let v = (st.audio.rec_offset + dir).clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
        if v != st.audio.rec_offset {
            st.audio.rec_offset = v;
            st.requests.push(SettingsRequest::SetRecOffset(v));
        }
    }

    fn set_kb_slider(st: &mut crate::settings::SettingsState, ctl: Ctl, f: f32) {
        let mut off = |_: i32, _: i32, _: bool| true;
        let _ = &mut off;
        match ctl {
            Ctl::KbOctave => st.keyboard.set_octave((-3.0 + f * 6.0).round() as i32),
            _ => st.keyboard.set_velocity((1.0 + f * 126.0).round() as i32),
        }
    }

    pub(super) fn settings_slider_drag(&mut self, ctl: Ctl, r: Rect, x: f32) -> bool {
        let st = &mut self.studio.settings;
        match ctl {
            Ctl::ScaleSlider => st.scale_drag_to(slider_fraction(r, SCALE_BOX_W, x)),
            _ => Self::set_kb_slider(st, ctl, slider_fraction(r, KB_BOX_W, x)),
        }
        true
    }

    pub(super) fn settings_slider_release(&mut self) {
        self.studio.settings.scale_drag_end();
    }

    pub(super) fn settings_menu_action(&mut self, kind: &PopupKind, id: u32) {
        let i = (id as usize).saturating_sub(1);
        match kind {
            PopupKind::SettingsSection => self.studio.settings.show_section_at(i),
            PopupKind::SettingsTheme => self.set_theme_preset(i),
            PopupKind::SettingsKbLayout => {
                let out = &mut self.live_notes;
                let mut off = |p: i32, _: i32, _: bool| {
                    out.push(LiveNote {
                        pitch: p.clamp(0, 127) as u8,
                        velocity: 0,
                        on: false,
                    });
                    true
                };
                self.studio
                    .settings
                    .keyboard
                    .set_layout(Layout::from_index(i), &mut off);
            }
            PopupKind::SettingsAudioOutput => self
                .studio
                .settings
                .requests
                .push(SettingsRequest::SetOutput(i.checked_sub(1))),
            PopupKind::SettingsAudioInput => self
                .studio
                .settings
                .requests
                .push(SettingsRequest::SetInput(i.checked_sub(1))),
            PopupKind::SettingsAudioRate => {
                if let Some(v) = self.studio.settings.audio.rates.get(i).copied() {
                    self.studio
                        .settings
                        .requests
                        .push(SettingsRequest::SetRate(v));
                }
            }
            PopupKind::SettingsLanguage => {
                if i < self.studio.settings.languages.len() {
                    self.studio
                        .settings
                        .requests
                        .push(SettingsRequest::SetLanguage(i));
                }
            }
            PopupKind::SettingsAutoSave => {
                if let Some(v) = crate::settings::draw::AUTO_SAVE_CHOICES.get(i).copied() {
                    self.studio.settings.auto_save_secs = v;
                    self.prefs_changed = true;
                }
            }
            PopupKind::SettingsMidiChannel => {
                if i <= 16 {
                    self.studio
                        .settings
                        .requests
                        .push(SettingsRequest::SetMidiChannel(i as u8));
                }
            }
            PopupKind::SettingsAudioBuffer => {
                if let Some(v) = self.studio.settings.audio.buffers.get(i).copied() {
                    self.studio
                        .settings
                        .requests
                        .push(SettingsRequest::SetBuffer(v));
                }
            }
            _ => {}
        }
    }

    pub(super) fn settings_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if self.studio.sidebar_page != Page::Setting {
            return false;
        }
        self.settings_wheel_in(side_panel(), x, y, dy)
    }

    /// Scrolls the settings panel laid out in `panel` when the wheel is over its body.
    pub(super) fn settings_wheel_in(&mut self, panel: Rect, x: f32, y: f32, dy: f32) -> bool {
        let lay = compute_panel(panel, &self.studio.settings);
        if !hit(lay.body, x, y) {
            return false;
        }
        let max = lay.max_scroll();
        let st = &mut self.studio.settings;
        let next = (st.scroll - dy * 38.0).clamp(0.0, max);
        let moved = next != st.scroll;
        st.scroll = next;
        moved || max > 0.0
    }

    /// Settings requests for the host to carry out (saving shortcuts, applying a zoom).
    pub fn take_settings_requests(&mut self) -> Vec<SettingsRequest> {
        std::mem::take(&mut self.studio.settings.requests)
    }
}

/// A MIDI track that hears the live MIDI input (`StudioApp::live_midi_tracks`).
pub struct LiveMidi<'a> {
    /// Id of the track.
    pub track: i64,
    pub name: &'a str,
    /// Saved text: "all", "none" or a port id.
    pub input: &'a str,
    /// 0 = every channel, else 1..16.
    pub input_channel: i64,
    /// Port id of its MIDI output, empty = none.
    pub output: &'a str,
    /// Channel of its output events, 1..16.
    pub channel: i64,
}
