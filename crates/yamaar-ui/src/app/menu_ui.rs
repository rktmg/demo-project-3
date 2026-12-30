//! The in-window menu bar on the Studio window (`AppMenu` + `MenuBarComponent`): opening the menus, carrying the commands
//! out, and the message box that Help > Keyboard Shortcuts / About show. What the menus contain is `crate::appmenu`.

use super::arr::{MenuItem, Popup, PopupKind};
use super::{hit, StudioApp};
use crate::appmenu::{self, cmd, Entry, Hooks, MenuRequest, State};
use crate::arrangement::RowKind;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::lookandfeel::menu_title_rects;
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Rect};

/// A message box with an OK button (`AlertWindow::showMessageBoxAsync`).
#[derive(Clone)]
pub(super) struct InfoBox {
    pub title: String,
    pub text: String,
}

const INFO_W: f32 = 560.0;
const INFO_LINE_H: f32 = 17.0;

impl InfoBox {
    pub fn rect(&self) -> Rect {
        let h = 66.0 + self.text.lines().count() as f32 * INFO_LINE_H + 56.0;
        let (w, vh) = (crate::studio::vw(), crate::studio::vh());
        Rect::new((w - INFO_W) * 0.5, ((vh - h) * 0.5).max(0.0), INFO_W, h)
    }
    pub fn ok_rect(&self) -> Rect {
        let r = self.rect();
        Rect::new(
            r.right() - 20.0 - 90.0,
            r.bottom() - 20.0 - 30.0,
            90.0,
            30.0,
        )
    }
}

/// What the window the host opened can do and its state (set by the host; a headless shell has no window).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowCaps {
    /// The window can be minimised / maximised (`hooks.minimizeWindow`, `hooks.toggleMaximize`).
    pub minimize: bool,
    pub maximize: bool,
    pub maximised: bool,
    /// Minimize is refused by the system while the window is full screen (`isMinimizeAvailable`).
    pub minimize_available: bool,
    /// The window has no operating-system frame: the menu row is also the title bar and carries the window controls.
    pub custom_titlebar: bool,
}

impl StudioApp {
    /// The menu hooks of this window: the Studio's own, plus Minimize / Maximize when the window can do them.
    pub fn menu_hooks(&self) -> Hooks {
        Hooks {
            minimize: self.window_caps.minimize,
            maximize: self.window_caps.maximize,
            ..Hooks::STUDIO
        }
    }

    /// The menu bar's view of the project and the window (read every time a menu opens or is drawn).
    pub fn menu_state(&self) -> State {
        let st = &self.studio;
        State {
            // the real history (the header icons of the demo project are lit without one)
            lane_silence: st.lane_silence,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            selected_clips: st.clips.iter().filter(|c| c.selected).count(),
            clip_count: st.clips.len(),
            has_audio_track: st.tracks.iter().any(|t| t.kind == RowKind::Audio),
            has_midi_track: st.tracks.iter().any(|t| t.kind == RowKind::Midi),
            tab: st.open_page,
            all_inserts: st.all_inserts,
            follow: st.header.follow_on,
            punch: st.header.punch_on,
            preroll: st.header.preroll_on,
            tool: st.selected_tool,
            theme: self.theme.active_preset().unwrap_or(usize::MAX),
            minimize_available: self.window_caps.minimize_available,
            maximised: self.window_caps.maximised,
            notes_open: st.notes.open,
            browser_open: !crate::studio::side_collapsed(),
            ..State::default()
        }
    }

    /// The content of menu `index` as it is right now.
    pub fn bar_menu(&self, index: usize) -> Vec<Entry> {
        appmenu::menu(
            index,
            &self.menu_state(),
            &self.menu_hooks(),
            &self.studio.settings.shortcuts,
            cfg!(target_os = "macos"),
        )
    }

    /// Index of the menu bar menu that is open.
    pub fn open_menu_index(&self) -> Option<usize> {
        match self.popup.as_ref()?.kind {
            PopupKind::Menu(i) => Some(i),
            _ => None,
        }
    }

    /// Opens menu `index` under its title (`x` = left edge of the title in window coordinates; the popup is placed at
    /// the top of the workspace, which is the bottom of the bar).
    /// Alt+letter: opens the menu whose title starts with the letter (File, Edit, View, Options, Window, Help).
    /// F10 (`ch` = None) opens the first one. A second press closes it again. False when the letter is no menu.
    pub fn menu_mnemonic(&mut self, ch: Option<char>, f: &UiFonts) -> bool {
        let index = match ch {
            None => Some(0),
            Some(c) => crate::lookandfeel::MENU_NAMES.iter().position(|n| {
                n.chars().next().map(|x| x.to_ascii_lowercase()) == Some(c.to_ascii_lowercase())
            }),
        };
        let Some(i) = index else { return false };
        if self.prompt.is_some() || self.info.is_some() {
            return false;
        }
        if self.open_menu_index() == Some(i) {
            self.popup = None;
        } else {
            self.popup = None;
            self.open_menu(i, menu_title_rects(f)[i].x);
        }
        true
    }

    pub fn open_menu(&mut self, index: usize, x: f32) {
        let items = entries_to_items(&self.bar_menu(index));
        if items.is_empty() {
            return;
        }
        self.popup = Some(Popup::new(PopupKind::Menu(index), x, 0.0, 0.0, items, None));
    }

    /// Pointer over the bar at window x (`None` = left the bar): lights a title; with a menu open, another title
    /// opens its menu instead (`MenuBarComponent`).
    pub fn menu_bar_move(&mut self, x: Option<f32>, f: &UiFonts) -> bool {
        let at = x.and_then(|x| title_at(f, x));
        let mut changed = self.menu_hover != at;
        self.menu_hover = at;
        if let (Some(i), Some(open)) = (at, self.open_menu_index()) {
            if i != open {
                self.open_menu(i, menu_title_rects(f)[i].x);
                changed = true;
            }
        }
        changed
    }

    /// A press on the bar: the title under it opens its menu, or closes it when it is the open one.
    pub fn menu_bar_down(&mut self, x: f32, f: &UiFonts) -> bool {
        if self.prompt.is_some() || self.info.is_some() {
            return true;
        }
        let was_open = self.open_menu_index();
        self.popup = None;
        if let Some(i) = title_at(f, x) {
            if was_open != Some(i) {
                self.open_menu(i, menu_title_rects(f)[i].x);
            }
        }
        true
    }

    /// Sets which window control the pointer is over and which one is pressed (custom title bar); true when that changes
    /// what is drawn.
    pub fn set_window_button_state(
        &mut self,
        over: Option<crate::lookandfeel::WindowButton>,
        down: Option<crate::lookandfeel::WindowButton>,
    ) -> bool {
        let changed = self.window_button_over != over || self.window_button_down != down;
        self.window_button_over = over;
        self.window_button_down = down;
        changed
    }

    /// Whether a window control can act now: the same rule as its Window menu command (`appmenu::is_enabled`), so the
    /// title bar and the menu never disagree (Minimise is refused while the window is full screen).
    pub fn window_button_enabled(&self, kind: crate::lookandfeel::WindowButton) -> bool {
        use crate::lookandfeel::WindowButton;
        let cmd = match kind {
            WindowButton::Minimise => appmenu::cmd::WIN_MINIMIZE,
            WindowButton::Maximise => appmenu::cmd::WIN_MAXIMIZE,
            WindowButton::Close => appmenu::cmd::WIN_CLOSE,
        };
        appmenu::is_enabled(cmd, &self.menu_state(), &self.menu_hooks())
    }

    /// The window control under the pointer and the one pressed, for hosts and tests.
    pub fn window_button_state(
        &self,
    ) -> (
        Option<crate::lookandfeel::WindowButton>,
        Option<crate::lookandfeel::WindowButton>,
    ) {
        (self.window_button_over, self.window_button_down)
    }

    /// Paints the bar (shell, above the workspace): the menu strip, or the title bar with the window controls when the
    /// window has no operating-system frame.
    pub fn draw_menu_bar(&self, c: &mut Canvas, f: &UiFonts) {
        let (w, _) = c.logical_size();
        if self.window_caps.custom_titlebar {
            crate::lookandfeel::draw_title_bar_states(
                c,
                self.theme.palette(),
                f,
                w,
                self.open_menu_index(),
                self.menu_hover,
                self.window_caps.maximised,
                self.window_button_over,
                self.window_button_down,
                &|kind| self.window_button_enabled(kind),
            );
        } else {
            crate::lookandfeel::draw_menu_strip(
                c,
                self.theme.palette(),
                f,
                w,
                self.open_menu_index(),
                self.menu_hover,
            );
        }
    }

    /// Title and text of the open message box (Help > Keyboard Shortcuts / About), for hosts and tests.
    pub fn info_box(&self) -> Option<(&str, &str)> {
        self.info
            .as_ref()
            .map(|b| (b.title.as_str(), b.text.as_str()))
    }

    /// Asks the host for the audio file chooser. `row`: the track to import into; without one the selected audio track,
    /// otherwise the first audio track (`MainComponent::importAudioWithChooser`); the clip starts at the playhead.
    pub fn request_audio_import(&mut self, at: Option<(usize, f64)>) {
        let st = &self.studio;
        let pick = at.or_else(|| {
            let sel = st
                .tracks
                .iter()
                .position(|t| t.kind == RowKind::Audio && t.header.name == st.selected_track_name);
            let row = sel.or_else(|| st.tracks.iter().position(|t| t.kind == RowKind::Audio))?;
            Some((row, st.view.playhead_beats.max(0.0)))
        });
        match pick {
            Some(p) => self.audio_import_requests.push(p),
            None => self.studio.status_message = "Add an audio track first to import audio.".into(),
        }
    }

    /// The chooser requests the Studio made (the host shows the dialog).
    pub fn take_audio_import_requests(&mut self) -> Vec<(usize, f64)> {
        std::mem::take(&mut self.audio_import_requests)
    }

    /// The chooser answered with `path`: an audio clip with the file's length goes to `row` at `beat` (one undo step).
    pub fn import_audio_file(&mut self, path: &str, row: usize, beat: f64) -> bool {
        let ok = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                ["wav", "aif", "aiff", "flac", "ogg", "oga"]
                    .contains(&e.to_ascii_lowercase().as_str())
            });
        if !ok {
            self.studio.status_message =
                format!("Cannot import {path}: not a WAV, AIFF, FLAC or Ogg Vorbis file.");
            return false;
        }
        if self
            .studio
            .tracks
            .get(row)
            .is_none_or(|t| t.kind != RowKind::Audio)
        {
            self.studio.status_message = "Add an audio track first to import audio.".into();
            return false;
        }
        // JUCE `importAudio` refuses a missing or unreadable file and adds no clip; the same check guards every
        // file placement (`unreadable_audio_message`, in `add_audio_clip`).
        let name = std::path::Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path);
        let it = crate::browser::BrowserItem::new("sample", name, "", path);
        if let Some(message) = self.unreadable_audio_message(path) {
            self.studio.status_message = message;
            return false;
        }
        self.add_audio_clip(&it, row, beat.max(0.0))
    }

    /// The requests the menu made for the window shell.
    pub fn take_menu_requests(&mut self) -> Vec<MenuRequest> {
        std::mem::take(&mut self.menu_requests)
    }

    /// Carries out a menu command (`AppMenu::perform`): does nothing when the item is disabled.
    pub fn menu_command(&mut self, id: u32) {
        // (a native menu's accelerator can fire while the button is held)
        if matches!(
            id,
            cmd::EDIT_UNDO
                | cmd::EDIT_REDO
                | cmd::EDIT_DELETE
                | cmd::EDIT_DUPLICATE
                | cmd::EDIT_SPLIT
        ) && self.edit_blocked()
        {
            return;
        }
        let st = self.menu_state();
        if !appmenu::is_enabled(id, &st, &self.menu_hooks()) {
            return;
        }
        match id {
            cmd::FILE_NEW => {
                let template = self.default_new_template();
                self.guard_unsaved(super::arr::Discard::NewProject(template, false))
            }
            cmd::FILE_SAVE => self.save_requested = true,
            cmd::IMPORT_AUDIO => self.request_audio_import(None),
            cmd::EXPORT_MIDI => self.menu_requests.push(MenuRequest::ExportMidi),
            cmd::VIEW_NOTES => self.toggle_notes(),
            cmd::FILE_OPEN => self
                .project_requests
                .push(crate::browser::ProjectRequest::BrowseOpen),
            cmd::VIEW_BROWSER => {
                let collapsed = crate::studio::side_collapsed();
                self.set_side_collapsed(!collapsed);
            }
            cmd::OPT_PLUGINS => self.show_plugin_manager(),
            cmd::VIEW_MIXER_GRAPH => self.open_mixer_graph(),
            cmd::VIEW_ALL_INSERTS => {
                self.studio.all_inserts = !self.studio.all_inserts;
                if self.studio.all_inserts {
                    self.open_editor_tab(0);
                    self.studio.status_message =
                        "Mixer: all Inserts. View > All Mixer Inserts shows the tracks again.".into();
                }
            }
            cmd::WIN_RESET_LAYOUT => {
                self.reset_layout();
                self.menu_requests.push(MenuRequest::ResetLayout);
            }
            cmd::FILE_EXIT | cmd::WIN_CLOSE => self.guard_unsaved(super::arr::Discard::Quit),
            cmd::WIN_MINIMIZE => self.menu_requests.push(MenuRequest::Minimize),
            cmd::WIN_MAXIMIZE => self.menu_requests.push(MenuRequest::ToggleMaximize),
            cmd::EDIT_UNDO => {
                self.undo();
            }
            cmd::EDIT_REDO => {
                self.redo();
            }
            cmd::EDIT_DELETE => {
                self.delete_selected_clips();
            }
            cmd::EDIT_DUPLICATE => {
                self.edit(Self::duplicate_selected);
            }
            cmd::EDIT_SPLIT => {
                self.edit(Self::split_selected);
            }
            cmd::EDIT_SELECT_ALL => self.select_all_clips(),
            cmd::EDIT_CLEAR_LANE_MUTE => {
                self.studio.status_message = match self
                    .apply_command(yamaar_edit::manager::ProjectCommand::ClearLaneMuteSolo)
                {
                    Ok(()) => "Lane Mute / Solo cleared (Undo brings it back).".into(),
                    Err(e) => e.to_string(),
                };
            }
            cmd::VIEW_ZOOM_IN => self.menu_requests.push(MenuRequest::ZoomStep(1)),
            cmd::VIEW_ZOOM_OUT => self.menu_requests.push(MenuRequest::ZoomStep(-1)),
            cmd::VIEW_ZOOM_AUTO => self.menu_requests.push(MenuRequest::ZoomAutomatic),
            cmd::EXPORT_RENDER => self.show_render_page(),
            cmd::OPT_PREFERENCES => self.studio.sidebar_page = crate::sidebar::Page::Setting,
            cmd::OPT_AUDIO => self.show_settings_section(0),
            cmd::OPT_MIDI => self.show_settings_section(1),
            cmd::OPT_PUNCH => self.toggle_punch(),
            cmd::OPT_PREROLL => {
                self.studio.header.preroll_on = !self.studio.header.preroll_on
            }
            cmd::OPT_FOLLOW => self.studio.header.follow_on = !self.studio.header.follow_on,
            cmd::HELP_SHORTCUTS => {
                self.info = Some(InfoBox {
                    title: "Keyboard Shortcuts".into(),
                    text: appmenu::shortcuts_text(&self.studio.settings.shortcuts),
                })
            }
            cmd::HELP_ABOUT => {
                self.info = Some(InfoBox {
                    title: "About YamAarStudio".into(),
                    text: format!(
                        "YamAarStudio {}\n\nA digital audio workstation by YamAar.\nBuilt in Rust with its own interface and audio engine.",
                        env!("CARGO_PKG_VERSION")
                    ),
                })
            }
            c if appmenu::tab_of(c).is_some() => {
                // JUCE View menu: showEditorTab, so a hidden panel is shown too
                self.open_editor_tab(appmenu::tab_of(c).unwrap_or(0));
            }
            c if (cmd::TOOL_BASE..cmd::TOOL_BASE + appmenu::TOOL_NAMES.len() as u32)
                .contains(&c) =>
            {
                let tool = (c - cmd::TOOL_BASE) as usize;
                self.studio.selected_tool = tool;
                self.studio.status_message = format!("Tool: {}", appmenu::TOOL_NAMES[tool]);
            }
            c if (cmd::THEME_BASE..cmd::THEME_BASE + crate::palette::PRESET_COUNT as u32)
                .contains(&c) =>
            {
                self.set_theme_preset((c - cmd::THEME_BASE) as usize)
            }
            _ => {}
        }
        self.studio.refresh_clip_bar();
    }

    /// Delete selected clips (Delete key, Edit > Delete and the trash button), one undo step.
    pub(super) fn delete_selected_clips(&mut self) -> bool {
        if !self.studio.clips.iter().any(|c| c.selected) {
            // a clip chosen in one of the lists of clips without a track
            let loose = self.picked_unassigned();
            return self.delete_unassigned(&loose);
        }
        if self.is_backed() {
            use yamaar_edit::manager::ProjectCommand as C;
            // a frozen track keeps its clips: the edit is refused and says why
            let m = self.mix();
            let frozen = m
                .clips
                .iter()
                .filter(|c| c.selected)
                .filter_map(|c| m.tracks.get(c.row))
                .find(|t| t.lane.frozen.is_some())
                .map(|t| t.header.name.clone());
            if let Some(name) = frozen {
                self.studio.status_message = super::frozen_message(&name);
                return false;
            }
            let ids: Vec<i64> = self
                .studio
                .clips
                .iter()
                .filter(|c| c.selected)
                .map(|c| c.id)
                .collect();
            let cmds = ids
                .iter()
                .map(|id| C::DeleteClip {
                    clip: yamaar_model::ids::ClipId::new(*id),
                })
                .collect();
            return match self.apply_command(C::Batch(cmds)) {
                Ok(()) => true,
                Err(e) => {
                    self.studio.status_message = e.to_string();
                    false
                }
            };
        }
        self.gesture = Some((self.mix(), false));
        self.studio.clips.retain(|c| !c.selected);
        self.commit_gesture();
        self.gesture = None;
        self.refresh_history_flags();
        true
    }

    /// Edit > Select All: every clip becomes selected.
    pub(super) fn select_all_clips(&mut self) {
        for c in &mut self.studio.clips {
            c.selected = true;
        }
    }

    /// A press while the message box is open: OK (or a press outside it) closes it; the press is consumed.
    pub(super) fn info_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let b = self.info.as_ref()?;
        if hit(b.ok_rect(), x, y) || !hit(b.rect(), x, y) {
            self.info = None;
        }
        Some(true)
    }

    pub(super) fn draw_info_box(&self, c: &mut Canvas, p: &Palette, f: &UiFonts) {
        let Some(b) = &self.info else { return };
        c.fill_rect(
            Rect::new(0.0, 0.0, crate::studio::vw(), crate::studio::vh()),
            yamaar_gfx::Color::BLACK.with_alpha_f(0.45),
        );
        let r = b.rect();
        c.fill_rounded_rect(r, radius::for_rect(r), p.overlay());
        c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
        draw_text(
            c,
            &f.bold,
            &b.title,
            Rect::new(r.x + 20.0, r.y + 14.0, r.w - 40.0, 22.0),
            15.0,
            Justify::Left,
            p.text,
        );
        for (i, line) in b.text.lines().enumerate() {
            draw_text(
                c,
                &f.regular,
                line,
                Rect::new(
                    r.x + 20.0,
                    r.y + 50.0 + i as f32 * INFO_LINE_H,
                    r.w - 40.0,
                    INFO_LINE_H,
                ),
                12.0,
                Justify::Left,
                p.text,
            );
        }
        // `on: true` makes this the accent-filled primary action; `material::draw_surface` suppresses the hover
        // wash whenever `selected` (here, `on`) is set, so a hover argument here would be a no-op (same as the
        // Prompt dialog's own "OK" button in `app/overlays.rs`, and every other "on"/selected control audited so far).
        crate::controls::draw_text_button_sized(
            c,
            p,
            f,
            b.ok_rect(),
            "OK",
            true,
            p.accent,
            false,
            false,
            true,
            13.0,
        );
    }
}

fn title_at(f: &UiFonts, x: f32) -> Option<usize> {
    menu_title_rects(f)
        .iter()
        .position(|r| x >= r.x && x < r.x + r.w)
}

fn entries_to_items(entries: &[Entry]) -> Vec<MenuItem> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Separator => MenuItem::separator(),
            Entry::Item(i) => MenuItem {
                shortcut: i.shortcut.clone(),
                ..MenuItem::ticked(i.id, &i.text, i.enabled, i.ticked)
            },
            Entry::Sub(name, sub) => MenuItem::submenu(name, entries_to_items(sub)),
        })
        .collect()
}
