//! Browser context menu and favourites, MIDI import, templates and project rows.

use super::*;

impl StudioApp {
    pub(super) fn toggle_favorite(&mut self, k: usize) {
        let Some(it) = self.studio.browser.rows.get(k).cloned() else {
            return;
        };
        self.with_source(|s| s.set_favorite(&it, !it.favorite));
        self.refresh_browser();
    }

    /// Right button on a Browser row (`BrowserPanel::showMenu`).
    pub(in crate::app) fn browser_context_click(&mut self, x: f32, y: f32) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        if self.studio.sidebar_page != crate::sidebar::Page::Browser {
            return false;
        }
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        let Some(k) = lay.row_at(&self.studio.browser, x, y) else {
            return false;
        };
        let it = self.studio.browser.rows[k].clone();
        if it.kind == "header" {
            return false;
        }
        self.studio.browser.selected = Some(k);
        let mut items = Vec::new();
        if it.is_audio() {
            items.push(MenuItem::new(1, "Preview"));
            items.push(MenuItem::new(2, "Add to project"));
        } else if it.kind == "file" {
            items.push(MenuItem::new(2, "Add to project"));
        } else if it.is_folder() {
            items.push(MenuItem::new(
                3,
                if self.studio.browser.open_folders.contains(&it.key) {
                    "Close"
                } else {
                    "Open"
                },
            ));
        } else if (it.kind == "builtin" && it.key != "builtin:synth") || it.kind == "plugin" {
            items.push(MenuItem::new(5, "Add to selected track"));
        } else if it.kind == "template" || it.kind == "demo" {
            items.push(MenuItem::new(
                4,
                if it.kind == "template" {
                    "Create a project from this template"
                } else {
                    "Open"
                },
            ));
        } else if it.kind == "project" {
            self.project_row_menu_items(&it, &mut items);
        }
        if let Some(clip) = super::unassigned::clip_id_of(&it) {
            items.extend(self.unassigned_row_menu(clip));
        }
        if it.favoritable() {
            items.push(MenuItem::new(
                9,
                if it.favorite {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                },
            ));
        }
        if self.studio.browser.open == Some(7) && it.depth == 0 && it.kind != "header" {
            items.push(MenuItem::new(10, "Remove from Files"));
        }
        if items.is_empty() {
            return false;
        }
        self.popup = Some(Popup::new(PopupKind::BrowserRow(k), x, y, 0.0, items, None));
        true
    }

    pub(in crate::app) fn browser_menu_action(&mut self, k: usize, id: u32) {
        let Some(it) = self.studio.browser.rows.get(k).cloned() else {
            return;
        };
        match id {
            1 => self.start_preview(&it.key),
            2 if it.kind == "file" => {
                self.import_midi(&it);
            }
            5 if it.kind == "plugin" => {
                let key = it.key.clone();
                self.add_plugin_row_to_selected(&key);
            }
            5 => self.add_insert_to_selected(&it),
            4 if it.kind == "template" => self.new_from_template(&it),
            4 => self.open_project_row(&it),
            21 if it.kind == "project" => self.start_rename_project(&it),
            22 if it.kind == "project" => self.start_duplicate_project(&it),
            23 if it.kind == "project" => self.start_delete_project(&it),
            2 => {
                let row = self
                    .studio
                    .tracks
                    .iter()
                    .position(|t| t.header.selected && t.kind == RowKind::Audio)
                    .or_else(|| {
                        self.studio
                            .tracks
                            .iter()
                            .position(|t| t.kind == RowKind::Audio)
                    });
                match row {
                    Some(row) => {
                        let beat = self.studio.snap(self.studio.view.playhead_beats);
                        self.add_audio_clip(&it, row, beat);
                    }
                    None => {
                        self.studio.status_message =
                            "Add an audio track first to import a sample.".into()
                    }
                }
            }
            3 => {
                let b = &mut self.studio.browser;
                if let Some(p) = b.open_folders.iter().position(|f| *f == it.key) {
                    b.open_folders.remove(p);
                } else {
                    b.open_folders.push(it.key.clone());
                }
                self.refresh_browser();
            }
            super::unassigned::FIRST_ID..=super::unassigned::LAST_ID => {
                if let Some(clip) = super::unassigned::clip_id_of(&it) {
                    self.unassigned_action(&[clip], id);
                }
            }
            9 => self.toggle_favorite(k),
            10 => {
                self.studio.browser.forget_search_index();
                self.with_source(|s| s.remove_folder(&it.key, true));
                self.refresh_browser();
            }
            _ => {}
        }
    }

    /// The recent-project row's own menu (JUCE `ProjectsPage::list.onContextMenu`): Open, Rename..., Duplicate...,
    /// Delete..., with JUCE's own enabled-state rules. A recovered autosave copy (key ends ".yrec") and the
    /// already-open placeholder row (key "current", the `StaticSource` fallback) are not a stored project this host
    /// can rename, duplicate or delete, so they keep just "Open", as before this menu existed.
    fn project_row_menu_items(
        &self,
        it: &crate::browser::BrowserItem,
        items: &mut Vec<super::arr::MenuItem>,
    ) {
        use super::arr::MenuItem;
        if it.key == "current" || it.key.ends_with(".yrec") {
            items.push(MenuItem::new(4, "Open"));
            return;
        }
        let is_open = self.studio.open_project_path.as_deref() == Some(it.key.as_str());
        let on_disk = std::path::Path::new(&it.key).is_file();
        items.push(MenuItem::enabled(
            4,
            if is_open {
                "Open Project (already open)"
            } else {
                "Open Project"
            },
            !is_open,
        ));
        items.push(MenuItem::enabled(
            21,
            "Rename Project...",
            on_disk || is_open,
        ));
        items.push(MenuItem::enabled(
            22,
            "Duplicate Project...",
            on_disk || is_open,
        ));
        items.push(MenuItem::enabled(
            23,
            "Delete Project...",
            on_disk && !is_open,
        ));
    }

    /// Opens the "Rename Project..." dialog (JUCE `askToRename`), pre-filled with the project's current name.
    pub(in crate::app) fn start_rename_project(&mut self, it: &crate::browser::BrowserItem) {
        self.prompt = Some(super::arr::Prompt {
            title: "Rename project".into(),
            label: format!("New name for \"{}\":", it.name),
            text: it.name.clone(),
            target: super::arr::PromptTarget::RenameProject(it.key.clone(), it.name.clone()),
        });
    }

    /// Opens the "Duplicate Project..." dialog (JUCE `askToDuplicate`), defaulting to "<name> copy".
    pub(in crate::app) fn start_duplicate_project(&mut self, it: &crate::browser::BrowserItem) {
        self.prompt = Some(super::arr::Prompt {
            title: "Duplicate project".into(),
            label: format!("Name for the copy of \"{}\":", it.name),
            text: format!("{} copy", it.name),
            target: super::arr::PromptTarget::DuplicateProject(it.key.clone(), it.name.clone()),
        });
    }

    /// Opens the "Delete Project..." confirmation (JUCE `askToDelete`). Re-checks that the row is not the open
    /// project even though the menu item was already disabled for it (defense in depth, matching JUCE's own re-check
    /// in `deleteSavedProject`).
    pub(in crate::app) fn start_delete_project(&mut self, it: &crate::browser::BrowserItem) {
        if self.studio.open_project_path.as_deref() == Some(it.key.as_str()) {
            self.studio.status_message = format!("'{}' is open and cannot be deleted.", it.name);
            return;
        }
        self.prompt = Some(super::arr::Prompt {
            title: "Delete project?".into(),
            label: format!(
                "Delete the project \"{}\"? This removes its saved project file and its backup. \
                 Your audio files (WAV etc.) and your other projects are not touched.",
                it.name
            ),
            text: String::new(),
            target: super::arr::PromptTarget::ConfirmDeleteProject(it.key.clone(), it.name.clone()),
        });
    }

    /// "Rename Project..." commit (JUCE `askToRename`'s callback / `MockProject::renameSavedProject`). Renaming the
    /// open project updates its displayed name directly, leaving unsaved edits and dirty state untouched; since the
    /// file this host saves to also moves, the host's own open-file path is told to follow
    /// (`ProjectRequest::ProjectFileRenamed`).
    pub(in crate::app) fn commit_rename_project(
        &mut self,
        path: &str,
        new_name: &str,
        old_name: &str,
    ) {
        if new_name.is_empty() {
            self.studio.status_message = "The name cannot be empty. Nothing was renamed.".into();
            return;
        }
        if new_name == old_name {
            return; // JUCE: an unchanged name is a silent no-op
        }
        match self.with_source(|s| s.rename_project(path, new_name)) {
            Ok(new_path) => {
                self.forget_recent_project(path);
                self.note_recent_project(&new_path);
                if self.studio.open_project_path.as_deref() == Some(path) {
                    self.studio.open_project_path = Some(new_path.clone());
                    self.studio.project_name = new_name.to_string();
                    self.project_requests
                        .push(crate::browser::ProjectRequest::ProjectFileRenamed(new_path));
                }
                self.studio.status_message = format!("Renamed '{old_name}' to '{new_name}'.");
            }
            Err(e) => {
                self.studio.status_message = if e.is_empty() {
                    "Project not renamed.".to_string()
                } else {
                    format!("Project not renamed: {e}")
                };
            }
        }
    }

    /// "Duplicate Project..." commit (JUCE `askToDuplicate`'s callback / `MockProject::duplicateProject`). The open
    /// project's copy is made from its live, authoritative document, so unsaved edits are included, matching JUCE's
    /// `ProjectStore::saveCopy`; any other project's copy is made from its file on disk. The original is never
    /// touched or re-pointed to the copy either way.
    pub(in crate::app) fn commit_duplicate_project(
        &mut self,
        path: &str,
        new_name: &str,
        old_name: &str,
    ) {
        if new_name.is_empty() {
            self.studio.status_message = "The name cannot be empty. Nothing was duplicated.".into();
            return;
        }
        let is_open = self.studio.open_project_path.as_deref() == Some(path);
        let result = if is_open {
            match self.manager.as_ref().map(|m| m.project().clone()) {
                Some(project) => {
                    self.with_source(|s| s.duplicate_open_project(&project, path, new_name))
                }
                None => Err("There is no open project to duplicate.".into()),
            }
        } else {
            self.with_source(|s| s.duplicate_project(path, new_name))
        };
        match result {
            Ok(new_path) => {
                self.note_recent_project(&new_path);
                self.studio.status_message = format!(
                    "Created '{new_name}' as a copy of '{old_name}'. Audio files are shared, not copied."
                );
            }
            Err(e) => self.studio.status_message = format!("Project not duplicated: {e}"),
        }
    }

    /// "Delete Project..." commit (JUCE `askToDelete`'s callback / `MockProject::deleteSavedProject`). Re-checks that
    /// the project is not the open one, even though the dialog was already refused for it (defense in depth).
    pub(in crate::app) fn commit_delete_project(&mut self, path: &str, name: &str) {
        if self.studio.open_project_path.as_deref() == Some(path) {
            self.studio.status_message = format!("'{name}' is open and cannot be deleted.");
            return;
        }
        match self.with_source(|s| s.delete_project(path)) {
            Ok(()) => {
                self.forget_recent_project(path);
                self.studio.status_message = format!("Deleted project '{name}'.");
            }
            Err(e) => self.studio.status_message = format!("Project not deleted: {e}"),
        }
    }
}

impl StudioApp {
    /// `MockProject::importMidiFile`: one MIDI track per file track with notes, a clip of whole bars from beat 0.
    pub fn import_midi_item(&mut self, it: &crate::browser::BrowserItem) {
        self.import_midi(it);
    }

    /// Imports a MIDI file as MIDI tracks, with no status message. Returns how many tracks were added, or the read
    /// error. The callers set their own message (JUCE: the Browser and the Dashboard differ).
    pub(in crate::app) fn import_midi_tracks(
        &mut self,
        it: &crate::browser::BrowserItem,
    ) -> Result<usize, String> {
        let parts = self.with_source(|s| s.read_midi(&it.key))?;
        let stem = std::path::Path::new(&it.key)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&it.name)
            .to_string();
        let mut n = 0;
        self.edit(|a| {
            n = a.add_midi_parts(&stem, &parts);
            n > 0
        });
        self.studio.refresh_clip_bar();
        Ok(n)
    }

    /// Imports a MIDI file from the Browser (JUCE `BrowserPanel`): the status names the file and the track count, or
    /// the failure. Returns how many tracks were added (0 when it failed).
    pub(in crate::app) fn import_midi(&mut self, it: &crate::browser::BrowserItem) -> usize {
        match self.import_midi_tracks(it) {
            Ok(n) => {
                self.studio.status_message = format!("Imported {} as {n} MIDI track(s).", it.name);
                n
            }
            Err(e) => {
                self.studio.status_message = format!("MIDI import: {e}");
                0
            }
        }
    }
}

impl StudioApp {
    /// Asks the host to replace the project with one built from the template row.
    pub(in crate::app) fn new_from_template(&mut self, it: &crate::browser::BrowserItem) {
        self.project_requests
            .push(crate::browser::ProjectRequest::NewFromTemplate(
                it.name.clone(),
            ));
        self.studio.status_message = format!("Creating a project from \"{}\"...", it.name);
    }
}

impl StudioApp {
    /// The Projects page buttons (`ProjectsPage`: New / Load / Save): true when `key` is one of them.
    pub(in crate::app) fn project_action(&mut self, key: &str) -> bool {
        use crate::browser::ProjectRequest;
        match key {
            "newproject" => {
                self.project_requests
                    .push(ProjectRequest::NewFromTemplate("Empty Project".into()));
                self.studio.status_message = "Creating a new project...".into();
            }
            "openproject" => {
                self.project_requests.push(ProjectRequest::BrowseOpen);
                self.studio.status_message = "Choose a project file...".into();
            }
            "saveproject" => {
                self.save_requested = true;
                self.studio.status_message = "Saving...".into();
            }
            "saveasproject" => {
                self.project_requests.push(ProjectRequest::SaveAs);
                self.studio.status_message = "Choose a file name...".into();
            }
            _ => return false,
        }
        true
    }

    /// Remembers an opened or saved project file in the Projects page's recent list.
    pub fn note_recent_project(&mut self, path: &str) {
        if let Some(s) = self.browser_source.as_deref() {
            s.note_recent(path);
        }
        self.refresh_dashboard_recent();
        if self.studio.browser.open == Some(crate::sidebar::SECTION_PROJECTS) {
            self.refresh_browser();
        }
    }

    /// Drops a path from the Projects page's recent list (after a rename or a delete).
    pub fn forget_recent_project(&mut self, path: &str) {
        if let Some(s) = self.browser_source.as_deref() {
            s.forget_recent(path);
        }
        self.refresh_dashboard_recent();
        if self.studio.browser.open == Some(crate::sidebar::SECTION_PROJECTS) {
            self.refresh_browser();
        }
    }

    /// Demo / Project rows: the demo and project files are opened by the host; the open project is already shown.
    pub(in crate::app) fn open_project_row(&mut self, it: &crate::browser::BrowserItem) {
        use crate::browser::ProjectRequest;
        match (it.kind.as_str(), it.key.as_str()) {
            ("demo", _) => {
                self.project_requests.push(ProjectRequest::OpenDemo);
                self.studio.status_message = format!("Opening \"{}\"...", it.name);
            }
            (_, "current") => {
                self.studio.status_message = format!("\"{}\" is already open.", it.name)
            }
            (_, path) => {
                self.project_requests
                    .push(ProjectRequest::OpenFile(path.to_string()));
                self.studio.status_message = format!("Opening \"{}\"...", it.name);
            }
        }
    }
}
