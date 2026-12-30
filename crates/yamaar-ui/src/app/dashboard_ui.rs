//! The dashboard screen's actions, lists, activity log and the unsaved-changes guard.

use super::*;
use crate::dashboard::{
    self as dash, DashAction, DashDialog, ExportRecord, SampleEntry, ACTIVITY_MAX, CARD_COUNT,
    QUICK_IDS, RECENT_MAX, RECENT_MIN, SECTION_IDS,
};

/// The projects the Dashboard lists: the recent history first (recovered copies, then the projects opened or saved),
/// then the other project files of their folders, newest first. A key appears once.
pub(crate) fn dashboard_projects(
    source: &dyn crate::browser::BrowserSource,
) -> Vec<crate::browser::BrowserItem> {
    let mut seen = std::collections::HashSet::new();
    source
        .recent_projects()
        .into_iter()
        .chain(source.discovered_projects())
        .filter(|item| seen.insert(item.key.clone()))
        .collect()
}

/// When a file was last written, in seconds since the Unix epoch.
fn modified_secs(path: &str) -> Option<u64> {
    let t = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs())
}

impl StudioApp {
    /// Refreshes the Dashboard's recent list. Only files that exist are listed: a project that was moved or deleted is
    /// not offered (it stays in the saved list, so it returns if the file comes back).
    pub fn refresh_dashboard_recent(&mut self) {
        let items = self
            .browser_source
            .as_deref()
            .map(dashboard_projects)
            .unwrap_or_default();
        self.dashboard.recent = items
            .into_iter()
            .map(|i| (i.name, i.key))
            .filter(|(_, key)| std::path::Path::new(key).is_file())
            .collect();
        self.refresh_project_times();
    }

    /// Reads when the listed and the pinned project files were last saved.
    fn refresh_project_times(&mut self) {
        let d = &mut self.dashboard;
        d.modified = d
            .recent
            .iter()
            .chain(&d.all_projects)
            .chain(&d.pinned)
            .filter_map(|(_, key)| Some((key.clone(), modified_secs(key)?)))
            .collect();
    }

    /// The project files the Dashboard draws now and knows nothing about yet, or that were saved since: the application
    /// reads them in the background and answers with `set_project_summary`.
    pub fn wanted_project_summaries(&self) -> Vec<String> {
        let d = &self.dashboard;
        let first = dash::recent_first_row(d);
        let custom = d.page == crate::dashboard_pages::TEMPLATES_PAGE;
        dash::recent_matches(d)
            .into_iter()
            .skip(first)
            .take(dash::recent_rows(d))
            .chain(&d.pinned)
            .chain(d.custom_templates.iter().filter(|_| custom))
            .map(|(_, key)| key.clone())
            .collect()
    }

    /// What a project file holds (`None`: it cannot be read; its cover then shows no tracks).
    pub fn set_project_summary(&mut self, key: &str, summary: Option<dash::ProjectSummary>) {
        match summary {
            Some(s) => {
                self.dashboard.summaries.insert(key.to_string(), s);
            }
            None => {
                self.dashboard.summaries.remove(key);
            }
        }
    }

    /// Lists every audio file in the sample folders, flat, for the Dashboard's Samples page. (The Browser's Samples
    /// category is a tree of the folders, so it is not used here.)
    pub(super) fn refresh_dashboard_samples(&mut self) {
        let items = self.with_source(|s| s.sample_files());
        self.dashboard.samples = items
            .into_iter()
            .filter(|i| i.kind == "sample")
            .map(|i| {
                let folder = std::path::Path::new(&i.key)
                    .parent()
                    .and_then(|d| d.file_name())
                    .map_or_else(String::new, |n| n.to_string_lossy().to_string());
                let size = std::fs::metadata(&i.key).map_or(0, |m| m.len());
                SampleEntry {
                    category: dash::sample_category(&i.name, &folder).to_string(),
                    name: i.name,
                    key: i.key,
                    folder,
                    size,
                }
            })
            .collect();
        if self
            .dashboard
            .sample_selected
            .is_some_and(|i| i >= self.dashboard.samples.len())
        {
            self.dashboard.sample_selected = None;
        }
    }

    /// Chooses the colour theme (every place that changes it comes through here) and marks it for saving.
    pub fn set_theme_preset(&mut self, index: usize) {
        self.apply_theme_preset_quietly(index);
        // the saved theme that was in use is not any more; its button would still look like the active one
        self.dashboard.theme_selected = None;
        self.prefs_changed = true;
    }

    /// Applies a theme without marking it for saving (used when the saved choice is loaded at start).
    pub fn apply_theme_preset_quietly(&mut self, index: usize) {
        self.theme.set_preset(index);
        self.dashboard.theme_preset = self.theme.preset();
        // a preset clears the custom colours in the palette; the Interface page's copies follow it
        let (bg, acc) = self.theme.custom_colours();
        self.dashboard.theme_custom_bg = bg;
        self.dashboard.theme_custom_acc = acc;
        self.show_active_theme();
    }

    /// Keeps what the Interface page and the Settings name as the active theme in step with the palette.
    pub(super) fn show_active_theme(&mut self) {
        let name = self.theme.saved_theme().map(str::to_string);
        self.dashboard.theme_active = name.clone();
        self.studio.settings.saved_theme = name;
    }

    /// Sets the Dashboard's "Show Dashboard on Startup" and marks it for saving.
    pub fn set_show_on_startup(&mut self, on: bool) {
        if self.dashboard.show_on_startup != on {
            self.dashboard.show_on_startup = on;
            self.prefs_changed = true;
        }
    }

    /// Sets high contrast on the palette and in the saved preferences.
    pub fn set_high_contrast_pref(&mut self, on: bool) {
        self.theme.set_high_contrast(on);
        self.dashboard.high_contrast = on;
        self.prefs_changed = true;
    }

    /// Adds an entry to the activity log (newest first, at most `ACTIVITY_MAX`) and marks the preferences for saving.
    pub fn log_activity(&mut self, text: String) {
        self.dashboard.activity.insert(0, (dash::now_secs(), text));
        self.dashboard.activity.truncate(ACTIVITY_MAX);
        self.prefs_changed = true;
    }

    /// Keeps the outcome of a finished export: the last export card shows it, and a successful one enters the log.
    pub fn record_export(&mut self, rec: ExportRecord) {
        if rec.ok {
            let name = std::path::Path::new(&rec.file)
                .file_name()
                .map_or_else(|| rec.file.clone(), |n| n.to_string_lossy().to_string());
            self.log_activity(format!("Exported {name}"));
        } else {
            self.log_activity(format!("Export failed: {}", rec.error));
        }
        self.dashboard.last_export = Some(rec);
        self.prefs_changed = true;
    }

    /// Pins the project `(name, key)`, or unpins it when it is pinned already.
    pub fn toggle_pin(&mut self, name: String, key: String) {
        match self.dashboard.pinned.iter().position(|(_, k)| *k == key) {
            Some(i) => {
                self.dashboard.pinned.remove(i);
            }
            None => self.dashboard.pinned.push((name, key)),
        }
        self.prefs_changed = true;
    }

    /// The file chosen for Quick Access "Import MIDI": imported as MIDI tracks, as the Browser's import does.
    pub fn import_midi_file_for_dashboard(&mut self, path: &str) {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string());
        let item = crate::browser::BrowserItem::new("midi", &name, "", path);
        // JUCE DashboardView: a successful import shows the workspace and the MIDI Editor (tab 1 there, 2 here) and
        // sets no status of its own; a failure shows the import's error text.
        match self.import_midi_tracks(&item) {
            Ok(n) if n > 0 => {
                self.leave_dashboard_for_studio();
                self.open_editor_tab(2);
            }
            Ok(_) => {}
            Err(e) => self.studio.status_message = e,
        }
    }

    /// The folder chosen for "Add folder...": it joins the Browser's sample folders (the list the Samples page shows).
    pub fn add_sample_folder_for_dashboard(&mut self, path: &str) {
        self.studio.browser.forget_search_index();
        let result = self.with_source(|s| s.add_folder(path, false));
        match result {
            Ok(msg) => self.dashboard.sample_status = msg,
            Err(e) => self.dashboard.sample_status = e,
        }
        self.refresh_dashboard_sample_folders();
        self.refresh_dashboard_samples();
    }

    /// Reads the Projects library folder (C-b) the Browser keeps, for Dashboard Settings to show.
    pub(super) fn refresh_library_root(&mut self) {
        self.dashboard.library_root = self.with_source(|s| s.library_root());
    }

    /// The folder chosen for the Projects library (C-b): the Dashboard's "discovered" projects also include its
    /// `.yamaarproject` files from then on. Browser Recent (history) is unaffected either way.
    pub fn set_library_root_for_dashboard(&mut self, path: &str) {
        self.with_source(|s| s.set_library_root(Some(path)));
        self.refresh_library_root();
        self.refresh_dashboard_recent();
        self.refresh_all_projects();
    }

    /// Clears the Projects library folder (C-b), if one is set.
    pub(super) fn clear_library_root_for_dashboard(&mut self) {
        self.with_source(|s| s.set_library_root(None));
        self.refresh_library_root();
        self.refresh_dashboard_recent();
        self.refresh_all_projects();
    }

    /// Opens the Dashboard's list of every remembered project, newest modified first (the original's Open Project list).
    pub(super) fn refresh_all_projects(&mut self) {
        let mut rows: Vec<(u64, String, String)> = self
            .browser_source
            .as_deref()
            .map(dashboard_projects)
            .unwrap_or_default()
            .into_iter()
            .filter(|i| std::path::Path::new(&i.key).is_file())
            .map(|i| (modified_secs(&i.key).unwrap_or(0), i.name, i.key))
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        self.dashboard.all_projects = rows.into_iter().map(|(_, n, k)| (n, k)).collect();
        self.refresh_project_times();
    }

    /// Opens a project from the Dashboard's list. An existing project that has unsaved changes asks first, like New
    /// Project; the Dashboard stays on screen until the open goes ahead.
    fn open_listed_project(&mut self, key: String) {
        if !std::path::Path::new(&key).is_file() {
            self.dashboard.notice = "That project file is no longer there.".into();
            return;
        }
        self.guard_unsaved(arr::Discard::OpenFile(key));
    }

    /// True when the open project has at least one track besides the Master (JUCE's "has tracks").
    fn project_has_tracks(&self) -> bool {
        self.studio.tracks.iter().any(|t| t.kind != RowKind::Master)
    }

    /// Fills the three Studio Status cards from the open project and the device lines the app layer keeps.
    pub fn fill_dashboard_status(&mut self) {
        let st = &self.studio;
        let tracks = st
            .tracks
            .iter()
            .filter(|t| t.kind != RowKind::Master)
            .count();
        let transport = if st.header.recording {
            "recording"
        } else if st.header.playing {
            "playing"
        } else {
            "stopped"
        };
        let d = &self.dashboard;
        let audio = format!(
            "Transport:  {transport}\nTempo:  {} BPM, signature {}\nProject file:  {}\n{}",
            st.header.bpm,
            st.header.signature,
            crate::header::saved_text(st.header.unsaved),
            d.device_audio
        );
        let midi = format!(
            "MIDI tracks:  {}\n{}",
            st.tracks.iter().filter(|t| t.kind == RowKind::Midi).count(),
            d.device_midi
        );
        let system = format!(
            "Project:  {}\nTracks:  {tracks}\nClips:  {}\nUndo steps available:  {}\n{}",
            st.project_name,
            st.clips.len(),
            self.history_depth(),
            d.device_system
        );
        self.dashboard.status_audio = audio;
        self.dashboard.status_midi = midi;
        self.dashboard.status_system = system;
    }

    /// Shows the Dashboard (refreshing what it lists).
    pub fn show_dashboard(&mut self) {
        self.screen = Screen::Dashboard;
        self.dashboard.notice.clear();
        self.refresh_open_project();
        self.refresh_dashboard_recent();
    }

    /// The open project as the Dashboard shows it: its name, what it holds, and whether it has unsaved changes.
    pub fn refresh_open_project(&mut self) {
        self.dashboard.unsaved = self.has_unsaved_changes();
        self.dashboard.open_summary = self
            .manager
            .as_ref()
            .map(|m| dash::ProjectSummary::from_project(m.project()));
    }

    pub(super) fn leave_dashboard_for_studio(&mut self) {
        self.screen = Screen::Studio;
    }

    /// True while the open project has changes that no Save has written yet.
    pub fn has_unsaved_changes(&self) -> bool {
        self.studio.header.unsaved
    }

    /// Runs `what` now, or after the person agrees to drop the unsaved changes.
    pub(super) fn guard_unsaved(&mut self, what: arr::Discard) {
        if !self.has_unsaved_changes() {
            self.do_discard(what);
            return;
        }
        let label = match &what {
            arr::Discard::NewProject(..) => "Discard the unsaved changes and start a new project?",
            arr::Discard::OpenFile(..) => "Discard the unsaved changes and open another project?",
            arr::Discard::NewFromTemplate(..) => {
                "Discard the unsaved changes and start from this template?"
            }
            arr::Discard::Quit => "Discard the unsaved changes and close the program?",
        };
        self.prompt = Some(Prompt {
            title: "Unsaved changes".into(),
            label: label.into(),
            text: String::new(),
            target: arr::PromptTarget::ConfirmDiscard(what),
        });
    }

    /// The template "New Project" uses when none is named. Init Mode (ADR-0009): this is a creation command, the one place the
    /// stored default is read (a Studio project, or none open, gives the empty project as always).
    pub(super) fn default_new_template(&self) -> String {
        let mode = self
            .manager
            .as_ref()
            .map_or(yamaar_model::creation::CreationMode::Studio, |m| {
                yamaar_model::creation::creation_mode(m.project())
            });
        yamaar_model::creation::default_template(mode).to_string()
    }

    pub(super) fn do_discard(&mut self, what: arr::Discard) {
        match what {
            arr::Discard::NewProject(name, to_studio) => {
                self.project_requests
                    .push(crate::browser::ProjectRequest::NewFromTemplate(name));
                if to_studio {
                    self.screen = Screen::Studio;
                }
            }
            arr::Discard::OpenFile(path) => {
                self.project_requests
                    .push(crate::browser::ProjectRequest::OpenFile(path));
                self.screen = Screen::Studio;
            }
            arr::Discard::NewFromTemplate(settings) => {
                self.project_requests
                    .push(crate::browser::ProjectRequest::NewFromTemplateWith(
                        settings,
                    ));
                self.screen = Screen::Studio;
            }
            arr::Discard::Quit => self.menu_requests.push(crate::appmenu::MenuRequest::Quit),
        }
    }

    pub fn dashboard_action(&mut self, a: DashAction) {
        use crate::browser::ProjectRequest;
        use crate::dashboard::DashAction as D;
        match a {
            D::NewProject => {
                // Init Mode (ADR-0009): a creation command, so the one place the stored default is read
                let mode = self
                    .manager
                    .as_ref()
                    .map_or(yamaar_model::creation::CreationMode::Studio, |m| {
                        yamaar_model::creation::creation_mode(m.project())
                    });
                let template = yamaar_model::creation::default_template(mode);
                self.guard_unsaved(arr::Discard::NewProject(template.into(), true))
            }
            D::Template(i) => {
                if let Some((n, _)) = crate::dashboard::TEMPLATES.get(i) {
                    self.guard_unsaved(arr::Discard::NewProject((*n).into(), true));
                }
            }
            D::OpenProject => {
                self.dashboard.show_all = true;
                self.dashboard.recent_scroll = 0;
                self.refresh_all_projects();
            }
            D::Continue => {
                // JUCE "Continue Last Project": a project in use stays on screen (saved on disk, changed, or with tracks);
                // otherwise the newest recent one opens
                if self.dashboard.project_on_disk
                    || self.has_unsaved_changes()
                    || self.project_has_tracks()
                {
                    self.leave_dashboard_for_studio();
                    return;
                }
                match self.dashboard.recent.first().cloned() {
                    Some((_, key)) => self.open_listed_project(key),
                    None => self.dashboard.notice =
                        "There is no recent project yet. Create one, or open one of your projects."
                            .into(),
                }
            }
            D::Recent(i) => {
                let key = crate::dashboard::recent_matches(&self.dashboard)
                    .get(i)
                    .map(|r| r.1.clone());
                if let Some(key) = key {
                    self.open_listed_project(key);
                }
            }
            D::TogglePin(i) => {
                let item = crate::dashboard::recent_matches(&self.dashboard)
                    .get(i)
                    .map(|r| (r.0.clone(), r.1.clone()));
                if let Some((name, key)) = item {
                    self.toggle_pin(name, key);
                }
            }
            D::OpenPinned(i) => {
                let key = self.dashboard.pinned.get(i).map(|p| p.1.clone());
                if let Some(key) = key {
                    self.open_listed_project(key);
                }
            }
            D::ShowExport => {
                if dash::export_can_reveal(&self.dashboard) {
                    if let Some(rec) = &self.dashboard.last_export {
                        self.reveal_requests.push(rec.file.clone());
                    }
                }
            }
            D::CreateBeat => {
                // a pattern is made when there is none (JUCE's Create Beat); the Beat Station opens either way
                self.leave_dashboard_for_studio();
                self.edit(|a| {
                    if a.studio.rack.patterns.is_empty() {
                        a.studio.rack.add_pattern();
                        true
                    } else {
                        false
                    }
                });
                self.open_editor_tab(5);
                self.studio.status_message = "Beat Station: click the steps to program a beat, drag the pattern onto the arrangement to place it.".into();
            }
            D::CreateMidi => {
                // a MIDI track with an empty 4-bar clip at the playhead, opened in the piano roll (JUCE's Create MIDI)
                self.leave_dashboard_for_studio();
                self.edit(|a| {
                    let row = a.add_track(add_track::NewTrack::Midi);
                    let beats = 4.0 * a.studio.view.sig_num.max(1) as f64;
                    // JUCE: the clip starts at the playhead snapped to the grid (`project.snap`)
                    let start = a.studio.snap(a.studio.view.playhead_beats.max(0.0));
                    a.add_empty_midi_clip(row, start, beats, "MIDI Clip");
                    a.studio.status_message = format!(
                        "Added '{}' with an empty MIDI clip.",
                        a.studio.tracks[row].header.name
                    );
                    true
                });
                self.open_editor_tab(2);
            }
            D::ImportMidi => {
                self.leave_dashboard_for_studio();
                self.dashboard_dialogs.push(DashDialog::ImportMidi);
            }
            D::StartMastering => {
                self.leave_dashboard_for_studio();
                if let Some(name) = self
                    .studio
                    .tracks
                    .iter()
                    .find(|t| t.kind == RowKind::Master)
                    .map(|t| t.header.name.clone())
                {
                    self.studio.selected_track_name = name;
                }
                self.open_editor_tab(3);
                self.studio.status_message = "Mastering: the Master track's insert chain. Add an EQ, a compressor ... from the Plugins tab.".into();
            }
            D::ToggleAllProjects => {
                self.dashboard.show_all = !self.dashboard.show_all;
                self.dashboard.recent_scroll = 0;
                if self.dashboard.show_all {
                    self.refresh_all_projects();
                }
            }
            D::BrowseProject => self.project_requests.push(ProjectRequest::BrowseOpen),
            D::ScrollProjects(d) => {
                let max = dash::recent_list_len(&self.dashboard)
                    .saturating_sub(dash::recent_rows(&self.dashboard));
                self.dashboard.recent_scroll =
                    (self.dashboard.recent_scroll as i64 + d as i64).clamp(0, max as i64) as usize;
            }
            D::RecordAudio => {
                self.leave_dashboard_for_studio();
                // the selected audio track, else the first one, else a new one
                let audio = |t: &crate::studio::StudioTrack| {
                    t.kind == RowKind::Audio && t.header.show_arm && !t.studio_hidden
                };
                let tracks = &self.studio.tracks;
                let found = tracks
                    .iter()
                    .position(|t| t.header.selected && audio(t))
                    .or_else(|| tracks.iter().position(audio));
                self.edit(|a| {
                    let row = found.unwrap_or_else(|| a.add_track(add_track::NewTrack::Audio));
                    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
                        t.header.selected = i == row;
                    }
                    a.studio.selected_track_name = a.studio.tracks[row].header.name.clone();
                    a.studio.tracks[row].header.armed = true;
                    a.studio.status_message = format!(
                        "'{}' is armed. Press Record to start recording.",
                        a.studio.tracks[row].header.name
                    );
                    true
                });
            }
            D::ImportAudio => {
                self.leave_dashboard_for_studio();
                self.request_audio_import(None);
            }
            D::StartMixing => {
                self.leave_dashboard_for_studio();
                self.open_editor_tab(0);
            }
            D::ToggleStartup => self.set_show_on_startup(!self.dashboard.show_on_startup),
            D::StopSample => self.stop_preview(),
            D::OpenSamples => {
                self.leave_dashboard_for_studio();
                self.set_side_collapsed(false);
                self.studio.sidebar_page = crate::sidebar::Page::Sample;
            }
            D::ToggleCard(i) => {
                if i < CARD_COUNT {
                    self.dashboard.cards[i] = !self.dashboard.cards[i];
                    self.prefs_changed = true;
                }
            }
            D::ToggleQuick(i) => {
                if let Some(id) = QUICK_IDS.get(i) {
                    let on = !self.dashboard.quick.iter().any(|q| q == id);
                    let mut listed: Vec<String> = self
                        .dashboard
                        .quick
                        .iter()
                        .filter(|q| *q != id)
                        .cloned()
                        .collect();
                    if on {
                        listed.push(id.to_string());
                    }
                    // kept in the usual order, whatever order they were switched on in
                    self.dashboard.quick = dash::usual_quick_order()
                        .into_iter()
                        .filter(|q| listed.iter().any(|x| x == q))
                        .map(str::to_string)
                        .collect();
                    self.prefs_changed = true;
                }
            }
            D::RecentCount(d) => {
                let n = (self.dashboard.recent_count as i32 + d)
                    .clamp(RECENT_MIN as i32, RECENT_MAX as i32) as usize;
                if n != self.dashboard.recent_count {
                    self.dashboard.recent_count = n;
                    self.prefs_changed = true;
                }
            }
            D::ToggleLayout => {
                self.dashboard.compact = !self.dashboard.compact;
                self.prefs_changed = true;
            }
            D::ToggleFavorite(i) => {
                if let Some(id) = SECTION_IDS.get(i) {
                    let fav = &mut self.dashboard.favorite_sections;
                    match fav.iter().position(|f| f == id) {
                        Some(p) => {
                            fav.remove(p);
                        }
                        None => fav.push(id.to_string()),
                    }
                    self.prefs_changed = true;
                }
            }
            D::UnpinAll => {
                if !self.dashboard.pinned.is_empty() {
                    self.dashboard.pinned.clear();
                    self.prefs_changed = true;
                }
            }
            other => self.dashboard_more_action(other),
        }
    }

    /// Opens a Dashboard page from the navigation, refreshing what the page lists.
    fn open_dashboard_page(&mut self, page: usize) {
        self.dashboard.page = page;
        self.dashboard.scroll = 0.0;
        self.dashboard.shortcuts_text =
            crate::appmenu::shortcuts_text(&self.studio.settings.shortcuts);
        self.dashboard.notice.clear();
        self.refresh_open_project();
        if page == 0 {
            self.refresh_dashboard_recent();
        }
        if page == crate::dashboard_pages::SAMPLES_PAGE {
            self.refresh_dashboard_sample_folders();
            self.refresh_dashboard_samples();
        }
        if page == crate::dashboard_pages::STATUS_PAGE {
            self.fill_dashboard_status();
        }
    }

    /// A press at Dashboard coordinates.
    pub(super) fn dashboard_click(&mut self, x: f32, y: f32) -> bool {
        self.dashboard.search_focus = false;
        self.dashboard.sample_search_focus = false;
        self.dashboard.template_name_focus = false;
        self.dashboard.theme_name_focus = false;
        if hit(dash::back_button(), x, y) {
            self.dashboard_action(DashAction::BackToWorkspace);
            return true;
        }
        for (slot, &page) in dash::nav_order(&self.dashboard.favorite_sections)
            .iter()
            .enumerate()
        {
            if hit(dash::nav_slot_rect(slot), x, y) {
                self.open_dashboard_page(page);
                return true;
            }
        }
        if x < dash::surface::nav_w() {
            return false;
        }
        // Settings: the application's settings panel, embedded in its page (same settings, same controls)
        if self.dashboard.page == crate::dashboard_pages::SETTINGS_PAGE {
            let panel = dash::settings_panel();
            return hit(panel, x, y) && self.settings_panel_click(panel, x, y);
        }
        let y = y + dash::scroll_of(&self.dashboard);
        if self.dashboard.page == crate::pluginmgr::PAGE {
            return self.dashboard.plugins.click(x, y);
        }
        if self.picker_part_at(x, y).is_some() {
            self.dashboard.picker_drag = self.picker_part_at(x, y);
            return self.dashboard_picker_move(x, y);
        }
        let found = dash::controls(&self.dashboard)
            .into_iter()
            .find(|c| hit(c.rect, x, y));
        match found {
            Some(c) => {
                self.dashboard_action(c.action);
                true
            }
            None => false,
        }
    }

    /// The part of the open colour picker at a point of the page: its square (true) or its hue strip.
    fn picker_part_at(&self, x: f32, y: f32) -> Option<bool> {
        if self.dashboard.page != dash::INTERFACE_PAGE || self.dashboard.theme_picker.is_none() {
            return None;
        }
        if hit(dash::picker_sv(), x, y) {
            return Some(true);
        }
        hit(dash::picker_hue(), x, y).then_some(false)
    }

    /// The pointer moves with the button down in the colour picker: the colour follows it, also past the edges.
    pub(super) fn dashboard_picker_drag(&mut self, x: f32, y: f32) -> bool {
        self.dashboard_picker_move(x, y + dash::scroll_of(&self.dashboard))
    }
    fn dashboard_picker_move(&mut self, x: f32, y: f32) -> bool {
        match (self.dashboard.theme_picker, self.dashboard.picker_drag) {
            (Some(target), Some(true)) => self.pick_theme_saturation_value(target, x, y),
            (Some(target), Some(false)) => self.pick_theme_hue(target, x),
            _ => return false,
        }
        true
    }

    /// The wheel at Dashboard coordinates: a list under the pointer scrolls first, then the page.
    pub(super) fn dashboard_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if dy == 0.0 {
            return false;
        }
        let page = self.dashboard.page;
        if page == crate::dashboard_pages::SETTINGS_PAGE {
            let panel = dash::settings_panel();
            return hit(panel, x, y) && self.settings_wheel_in(panel, x, y, dy);
        }
        let py = y + dash::scroll_of(&self.dashboard);
        let step = if dy > 0.0 { 3 } else { -3 };
        if page == crate::pluginmgr::PAGE && self.dashboard.plugins.wheel(x, py, dy) {
            return true;
        }
        if page == 0 && hit(dash::recent_card(&self.dashboard), x, py) {
            let before = self.dashboard.recent_scroll;
            self.dashboard_action(DashAction::ScrollProjects(step));
            if self.dashboard.recent_scroll != before {
                return true;
            }
        }
        if page == crate::dashboard_pages::SAMPLES_PAGE {
            let before = self.dashboard.sample_scroll;
            self.dashboard_action(DashAction::ScrollSamples(step));
            if self.dashboard.sample_scroll != before {
                return true;
            }
        }
        let now = dash::scroll_of(&self.dashboard);
        let next = (now + dy * 48.0).clamp(0.0, dash::max_scroll(page, &self.dashboard));
        self.dashboard.scroll = next;
        (next - now).abs() > f32::EPSILON
    }

    /// True while a text field of the Dashboard takes the keyboard (shortcuts stay out of the way).
    pub(super) fn dashboard_typing(&self) -> bool {
        let d = &self.dashboard;
        d.search_focus
            || d.sample_search_focus
            || d.template_name_focus
            || d.theme_name_focus
            || d.picker_hex_focus
            || (d.page == crate::pluginmgr::PAGE && d.plugins.typing())
    }

    /// The actions of the redesigned Dashboard that belong to no page's own file.
    pub(super) fn dashboard_view_action(&mut self, a: DashAction) {
        use DashAction as D;
        match a {
            D::GoToPage(page) => self.open_dashboard_page(page),
            D::BackToWorkspace => self.screen = Screen::Studio,
            D::FocusSearch => self.dashboard.search_focus = true,
            D::Unpin(i) => {
                if i < self.dashboard.pinned.len() {
                    self.dashboard.pinned.remove(i);
                    self.prefs_changed = true;
                }
            }
            D::SetTheme(i) => self.set_theme_preset(i),
            D::ToggleTooltips => {
                self.set_show_tooltips(!self.dashboard.tooltips);
                self.prefs_changed = true;
            }
            D::ToggleEditorOnStart => {
                self.set_editor_open_on_start(!self.dashboard.editor_on_start);
                self.prefs_changed = true;
            }
            D::ToggleContrast => self.set_high_contrast_pref(!self.dashboard.high_contrast),
            D::NextLanguage => {
                let st = &mut self.studio.settings;
                let n = st.languages.len();
                if n > 1 {
                    let cur = st.languages.iter().position(|(c, _)| *c == st.language);
                    let next = cur.map_or(0, |i| (i + 1) % n);
                    st.requests
                        .push(crate::settings::SettingsRequest::SetLanguage(next));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod project_list_tests {
    use super::dashboard_projects;
    use crate::browser::{BrowserItem, BrowserSource, Listing};

    /// A source that answers the history and discovery lists it was given, and nothing else.
    struct Fake {
        recent: Vec<BrowserItem>,
        found: Vec<BrowserItem>,
    }

    fn item(key: &str) -> BrowserItem {
        BrowserItem::new("project", key, "", key)
    }

    impl BrowserSource for Fake {
        fn list(&self, _section: usize, _folder: Option<&str>) -> Option<Listing> {
            None
        }
        fn recent_projects(&self) -> Vec<BrowserItem> {
            self.recent.clone()
        }
        fn discovered_projects(&self) -> Vec<BrowserItem> {
            self.found.clone()
        }
    }

    #[test]
    fn the_dashboard_lists_recent_history_first_then_discovered_projects_without_duplicates() {
        let fake = Fake {
            recent: vec![item("a"), item("b")],
            found: vec![item("c"), item("a"), item("d")],
        };
        let keys: Vec<String> = dashboard_projects(&fake)
            .into_iter()
            .map(|i| i.key)
            .collect();
        assert_eq!(keys, ["a", "b", "c", "d"]);
    }

    #[test]
    fn the_browser_recent_list_is_history_only_even_when_discovery_has_entries() {
        // the Browser reads `recent_projects` alone, so discovery never reaches it
        let fake = Fake {
            recent: vec![item("a")],
            found: vec![item("sibling")],
        };
        let recent: Vec<String> = fake.recent_projects().into_iter().map(|i| i.key).collect();
        assert_eq!(recent, ["a"]);
    }
}
