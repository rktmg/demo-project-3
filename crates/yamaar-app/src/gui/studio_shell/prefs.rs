//! UI / dashboard preferences, languages, shortcuts and the Settings window bridge.

use super::*;

impl StudioShell {
    /// Lists the installed languages for the Settings page and switches to the saved one. A saved language whose file is gone
    /// or damaged falls back to English and says so.
    pub(super) fn load_languages(&mut self, config: &std::path::Path) {
        let found = yamaar_ui::i18n::discover(config);
        let st = &mut self.app.studio.settings;
        st.languages = std::iter::once(("en".to_string(), "English".to_string()))
            .chain(found.iter().map(|(i, _)| (i.code.clone(), i.name.clone())))
            .collect();
        let want = crate::settings_io::load_language(config);
        self.apply_language(&want, config, false);
    }

    /// Makes `code` the interface language. `save`: also remember the choice.
    pub(super) fn apply_language(&mut self, code: &str, config: &std::path::Path, save: bool) {
        let listed = self
            .app
            .studio
            .settings
            .languages
            .iter()
            .any(|(c, _)| c == code);
        let result = if code == "en" {
            Ok(None)
        } else if !listed {
            Err(format!("language \"{code}\" is not installed"))
        } else {
            yamaar_ui::i18n::load(config, code).map(Some)
        };
        match result {
            Ok(pack) => {
                yamaar_ui::i18n::set_active(pack);
                self.app.studio.settings.language = code.to_string();
                if save {
                    if let Err(e) = crate::settings_io::save_language(config, code) {
                        self.notice = Some(format!("dashboard-preferences.json: {e}"));
                    }
                }
            }
            Err(e) => {
                yamaar_ui::i18n::set_active(None);
                self.app.studio.settings.language = "en".into();
                self.notice = Some(format!("{e}; using English"));
            }
        }
        self.dirty = true;
    }

    pub(super) fn save_dashboard_prefs(&mut self) {
        if !self.app.take_prefs_changed() {
            return;
        }
        if let Some(d) = &self.config_dir {
            if let Err(e) = crate::settings_io::save_show_tooltips(d, self.app.tooltips_on) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let theme = self.app.theme.preset();
            if let Err(e) = crate::settings_io::save_theme_preset(d, theme) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let (custom_bg, custom_acc) = self.app.theme.custom_colours();
            if let Err(e) = crate::settings_io::save_custom_colours(d, custom_bg, custom_acc) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let further = self.app.theme.theme_colours();
            if let Err(e) = crate::settings_io::save_theme_colours(d, &further) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let saved = self.app.theme.saved_theme();
            if let Err(e) = crate::settings_io::save_saved_theme(d, saved) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let startup = self.app.dashboard.show_on_startup;
            if let Err(e) = crate::settings_io::save_show_on_startup(d, startup) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            if let Err(e) = crate::settings_io::save_dashboard_state(d, &self.app.dashboard) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let open = self.app.dashboard.editor_on_start;
            if let Err(e) = crate::settings_io::save_editor_open_on_start(d, open) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            // the splitters' sizes: the side panel's width and the docked editor panel's height
            let side = yamaar_ui::studio::side_width();
            if let Err(e) = crate::settings_io::save_sidebar_width(d, side) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            // the docked editor panel's total height; when the user has not set one (or Reset Layout cleared it) the saved
            // value is removed, so the next start uses the default and never an old custom size
            let saved_total = match yamaar_ui::studio::lower_override() {
                Some(total) => crate::settings_io::save_editor_total_height(d, total),
                None => crate::settings_io::clear_editor_total_height(d),
            };
            if let Err(e) = saved_total {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let keep = self.app.studio.settings.keep_backups;
            if let Err(e) = crate::settings_io::save_keep_backups(d, keep) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
            let s = &self.app.studio.settings;
            if let Err(e) = crate::settings_io::save_auto_save(d, s.auto_save, s.auto_save_secs) {
                self.notice = Some(format!("dashboard-preferences.json: {e}"));
            }
        }
    }

    pub(super) fn save_shortcuts(&mut self) {
        if let Some(d) = &self.config_dir {
            if let Err(e) =
                crate::settings_io::save_shortcuts(d, &self.app.studio.settings.shortcuts)
            {
                self.notice = Some(format!("shortcuts.json: {e}"));
            }
        }
    }

    /// Runs the settings requests now (tests and hosts without a window loop).
    pub fn pump_settings(&mut self) {
        self.drive_settings();
    }

    /// Carries out what the Settings page asked for.
    pub(super) fn drive_settings(&mut self) {
        use yamaar_ui::settings::SettingsRequest as R;
        for r in self.app.take_settings_requests() {
            match r {
                R::SaveShortcuts => self.save_shortcuts(),
                R::SetZoom(z) => {
                    self.zoom_prefs = yamaar_ui::uiscale::Prefs {
                        automatic: false,
                        zoom: z,
                    };
                    self.apply_zoom();
                }
                R::SetZoomAutomatic(on) => {
                    self.zoom_prefs.automatic = on;
                    self.apply_zoom();
                }
                R::PlayTestTone => self.play_test_tone(),
                R::SetLanguage(i) => match self.config_dir.clone() {
                    Some(d) => {
                        let code = self
                            .app
                            .studio
                            .settings
                            .languages
                            .get(i)
                            .map(|l| l.0.clone());
                        if let Some(code) = code {
                            self.apply_language(&code, &d, true);
                        }
                    }
                    None => {
                        self.notice = Some(
                            "There is no settings folder, so the language cannot be changed."
                                .into(),
                        )
                    }
                },
                other => self.drive_device_request(other),
            }
            self.dirty = true;
        }
    }
}
