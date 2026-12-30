//! The Interface page's colour themes: the custom background and accent (chosen with the picker), the preset reset,
//! the saved themes (save, list, apply, delete) and the import and export of `.yamtheme` files. The palette is the
//! `ThemeState`; the saved themes live in the application's `ThemeStore`.

use super::*;
use crate::dashboard::{self as dash, DashAction, DashDialog, PickerTarget};
use crate::palette::{color_to_hsv, colour_text, hsv_to_color, parse_colour_text};
use crate::theme_files::ThemeFile;
use yamaar_gfx::Color;

impl StudioApp {
    /// Installs the application's theme store and lists its themes.
    pub fn set_theme_store(&mut self, store: Box<dyn crate::theme_files::ThemeStore>) {
        self.theme_store = Some(store);
        self.refresh_theme_list();
    }

    /// Lists the saved themes on the Interface page. The selection stays when its theme is still there.
    pub fn refresh_theme_list(&mut self) {
        self.dashboard.theme_names = self
            .theme_store
            .as_deref()
            .map(|s| s.list())
            .unwrap_or_default();
        if self
            .dashboard
            .theme_selected
            .is_some_and(|i| i >= self.dashboard.theme_names.len())
        {
            self.dashboard.theme_selected = None;
        }
    }

    /// Sets the custom colours without marking them for saving (used when the saved choice is loaded at start).
    pub fn apply_custom_colours_quietly(&mut self, bg: Option<Color>, acc: Option<Color>) {
        self.theme.set_custom_colours(bg, acc);
        self.dashboard.theme_custom_bg = bg;
        self.dashboard.theme_custom_acc = acc;
        self.show_active_theme();
    }

    /// The saved theme whose colours were loaded at the start: named as the active one, and chosen in the list as it is
    /// after an import.
    pub fn restore_saved_theme(&mut self, name: Option<String>) {
        self.theme.set_saved_theme(name);
        self.show_active_theme();
        self.choose_active_theme();
    }

    fn choose_active_theme(&mut self) {
        let d = &mut self.dashboard;
        if let Some(name) = &d.theme_active {
            d.theme_selected = d.theme_names.iter().position(|n| n == name);
        }
    }

    /// Sets the custom colours and marks them for saving.
    pub fn set_custom_colours_pref(&mut self, bg: Option<Color>, acc: Option<Color>) {
        self.apply_custom_colours_quietly(bg, acc);
        self.prefs_changed = true;
    }

    /// The theme in use, as a theme file would keep it.
    fn current_theme_file(&self, name: String) -> ThemeFile {
        let (background, accent) = self.theme.custom_colours();
        ThemeFile {
            name,
            preset: self.theme.preset(),
            background,
            accent,
            colours: self.theme.theme_colours(),
            high_contrast: self.theme.is_high_contrast(),
        }
    }

    /// Applies a theme: its preset, its colours (set after the preset, which clears them), and high contrast.
    pub fn apply_theme_file(&mut self, t: &ThemeFile) {
        self.apply_theme_preset_quietly(t.preset);
        self.apply_custom_colours_quietly(t.background, t.accent);
        self.theme.set_theme_colours(t.colours);
        self.theme.set_saved_theme(Some(t.name.clone()));
        self.show_active_theme();
        self.set_high_contrast_pref(t.high_contrast);
    }

    /// The colour the picker starts from: the custom colour, or the preset's own.
    fn picker_start_colour(&self, target: PickerTarget) -> Color {
        match target {
            PickerTarget::Background => self
                .dashboard
                .theme_custom_bg
                .unwrap_or(self.theme.palette().bg),
            PickerTarget::Accent => self
                .dashboard
                .theme_custom_acc
                .unwrap_or(self.theme.palette().accent),
        }
    }

    fn set_picker_colour(&mut self, target: PickerTarget, c: Color) {
        let (mut bg, mut acc) = (
            self.dashboard.theme_custom_bg,
            self.dashboard.theme_custom_acc,
        );
        match target {
            PickerTarget::Background => bg = Some(c),
            PickerTarget::Accent => acc = Some(c),
        }
        self.set_custom_colours_pref(bg, acc);
    }

    /// A click or press in the saturation and value square: the saturation is the x position, the value the height.
    pub(super) fn pick_theme_saturation_value(&mut self, target: PickerTarget, x: f32, y: f32) {
        let (hue, _, _) = color_to_hsv(self.picker_start_colour(target));
        let r = dash::picker_sv();
        let sat = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let val = 1.0 - ((y - r.y) / r.h).clamp(0.0, 1.0);
        let c = hsv_to_color(hue, sat, val);
        self.set_picker_colour(target, c);
    }

    /// A click in the hue strip: the hue is the x position; saturation and value stay.
    pub(super) fn pick_theme_hue(&mut self, target: PickerTarget, x: f32) {
        let (_, sat, val) = color_to_hsv(self.picker_start_colour(target));
        let r = dash::picker_hue();
        let hue = ((x - r.x) / r.w).clamp(0.0, 1.0) * 360.0;
        let c = hsv_to_color(hue, sat, val);
        self.set_picker_colour(target, c);
    }

    /// Enter in the picker's hex field: applies the typed colour (exactly eight hex digits, `AARRGGBB`) and leaves
    /// the field. An invalid value is left in place with a status message so the user can correct it.
    pub(super) fn commit_picker_hex(&mut self) {
        let Some(target) = self.dashboard.theme_picker else {
            self.dashboard.picker_hex_focus = false;
            return;
        };
        match parse_colour_text(&self.dashboard.picker_hex) {
            Some(c) => {
                self.set_picker_colour(target, c);
                self.dashboard.picker_hex_focus = false;
            }
            None => {
                self.dashboard.theme_status =
                    "Not a colour: give exactly eight hex digits (AARRGGBB).".into();
            }
        }
    }

    /// Escape in the picker's hex field: leaves the field without applying anything.
    pub(super) fn cancel_picker_hex(&mut self) {
        self.dashboard.picker_hex_focus = false;
        self.dashboard.picker_hex.clear();
    }

    /// Carries out an Interface action about the colours or the saved themes.
    pub(super) fn theme_action(&mut self, a: DashAction) {
        match a {
            DashAction::PickThemeColour(background) => {
                let target = if background {
                    PickerTarget::Background
                } else {
                    PickerTarget::Accent
                };
                self.dashboard.theme_picker = if self.dashboard.theme_picker == Some(target) {
                    None
                } else {
                    Some(target)
                };
                self.dashboard.picker_hex_focus = false;
                self.dashboard.picker_hex.clear();
            }
            DashAction::ResetThemeColours => {
                let preset = self.theme.preset();
                self.set_theme_preset(preset);
                self.dashboard.theme_status = "The preset's own colours are back.".into();
            }
            DashAction::FocusThemeName => {
                self.dashboard.theme_name_focus = true;
                self.dashboard.sample_search_focus = false;
                self.dashboard.template_name_focus = false;
                self.dashboard.picker_hex_focus = false;
            }
            DashAction::FocusPickerHex => {
                if let Some(target) = self.dashboard.theme_picker {
                    self.dashboard.picker_hex = colour_text(self.picker_start_colour(target));
                    self.dashboard.picker_hex_focus = true;
                    self.dashboard.sample_search_focus = false;
                    self.dashboard.template_name_focus = false;
                    self.dashboard.theme_name_focus = false;
                }
            }
            DashAction::SaveTheme => self.save_current_theme(),
            DashAction::SelectTheme(i) => {
                if i < self.dashboard.theme_names.len() {
                    self.dashboard.theme_selected = Some(i);
                }
            }
            DashAction::ApplyTheme => {
                if let Some(name) = self.selected_theme_name() {
                    self.apply_saved_theme(&name);
                }
            }
            DashAction::DeleteTheme => self.delete_selected_theme(),
            DashAction::ImportTheme => self.dashboard_dialogs.push(DashDialog::ImportTheme),
            DashAction::ExportTheme => self.dashboard_dialogs.push(DashDialog::ExportTheme),
            other => self.dashboard_view_action(other),
        }
    }

    fn selected_theme_name(&self) -> Option<String> {
        self.dashboard
            .theme_selected
            .and_then(|i| self.dashboard.theme_names.get(i).cloned())
    }

    fn save_current_theme(&mut self) {
        let typed = self.dashboard.theme_name.trim().to_string();
        let file = self.current_theme_file(typed);
        let Some(store) = self.theme_store.as_deref() else {
            self.dashboard.theme_status = "This build cannot store themes.".into();
            return;
        };
        match store.save(&file) {
            Ok(name) => {
                self.dashboard.theme_status = format!("Saved the theme \"{name}\".");
                self.refresh_theme_list();
                self.dashboard.theme_selected =
                    self.dashboard.theme_names.iter().position(|n| *n == name);
                if !self.theme.has_own_colours() {
                    return;
                }
                // the colours in use are those of the theme just saved
                self.theme.set_saved_theme(Some(name));
                self.show_active_theme();
                self.prefs_changed = true;
            }
            Err(e) => self.dashboard.theme_status = e,
        }
    }

    fn apply_saved_theme(&mut self, name: &str) {
        let loaded = match self.theme_store.as_deref() {
            Some(store) => store.load(name),
            None => Err("This build cannot store themes.".into()),
        };
        match loaded {
            Ok(file) => {
                self.apply_theme_file(&file);
                self.dashboard.theme_status = format!("Applied the theme \"{name}\".");
            }
            Err(e) => self.dashboard.theme_status = e,
        }
    }

    fn delete_selected_theme(&mut self) {
        let Some(name) = self.selected_theme_name() else {
            return;
        };
        let result = match self.theme_store.as_deref() {
            Some(store) => store.delete(&name),
            None => Err("This build cannot store themes.".into()),
        };
        match result {
            Ok(()) => {
                self.dashboard.theme_status = format!("Deleted the theme \"{name}\".");
                self.dashboard.theme_selected = None;
                self.refresh_theme_list();
            }
            Err(e) => self.dashboard.theme_status = e,
        }
    }

    /// The import dialog's file: checked and copied into the saved themes, then applied and listed.
    pub fn import_theme_file_for_dashboard(&mut self, path: &str) {
        let imported = match self.theme_store.as_deref() {
            Some(store) => store.import(path).and_then(|name| store.load(&name)),
            None => Err("This build cannot store themes.".into()),
        };
        match imported {
            Ok(file) => {
                self.apply_theme_file(&file);
                self.refresh_theme_list();
                self.dashboard.theme_selected = self
                    .dashboard
                    .theme_names
                    .iter()
                    .position(|n| *n == file.name);
                self.dashboard.theme_status =
                    format!("Imported and applied the theme \"{}\".", file.name);
            }
            Err(e) => self.dashboard.theme_status = e,
        }
    }

    /// The export dialog's file: the theme in use is written to it.
    pub fn export_theme_file_for_dashboard(&mut self, path: &str) {
        let stem = std::path::Path::new(path)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().to_string());
        let file = self.current_theme_file(stem);
        let result = match self.theme_store.as_deref() {
            Some(store) => store.export(path, &file),
            None => Err("This build cannot store themes.".into()),
        };
        self.dashboard.theme_status = match result {
            Ok(()) => format!("Exported the theme to {path}."),
            Err(e) => e,
        };
    }
}
