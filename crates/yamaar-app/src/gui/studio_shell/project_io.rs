//! Project files: load / show / autosave / recovery, notes, saving, file dialogs and project requests.

use super::*;
use yamaar_ui::browser::{TemplateSettings, TemplateSource};

/// The file name of a project path, for the activity log ("Opened song.yamaar").
fn project_file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string())
}

impl StudioShell {
    /// Shows a project and (when `audio`) opens the audio stream for it.
    /// The file the open project is saved to (None for a project that has no file yet).
    pub fn project_path(&self) -> Option<&str> {
        self.project_path.as_deref()
    }

    pub fn load_project(&mut self, path: &str, audio: bool) -> Result<(), String> {
        self.read_project(path, audio, false)
    }

    /// [`Self::load_project`]. `fresh`: the caller starts a new undo history (Open, the project reopened at startup).
    fn read_project(&mut self, path: &str, audio: bool, fresh: bool) -> Result<(), String> {
        self.flush_notes_now();
        // The open project and its path stay as they are until the new file has been read: a failed open must never
        // leave the old project pointing at the file that did not open (HI-1). An unreadable file is moved aside and
        // its `.bak` is used when there is one (`store::load_project`).
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
            .to_string();
        let loaded = yamaar_project::store::load_project(std::path::Path::new(path), &stamp)
            .map_err(|e| format!("{path}: {e}"))?;
        let mut p = loaded.project;
        // ADR-0018: lane clips an older project left Unassigned are shown by their category Studio track (same ids)
        yamaar_model::lanes::bind_legacy_lane_clips(&mut p);
        let mut warnings: Vec<String> = Vec::new();
        if let Some(yamaar_project::store::LoadNote::RecoveredFromBackup { damaged_copy }) =
            &loaded.note
        {
            warnings.push(format!(
                "the file was damaged; opened its backup instead (the damaged file is kept as {})",
                damaged_copy.display()
            ));
        }
        if p.is_newer_than_known() {
            warnings.push(format!(
                "this file was made by a newer version (version {}). You can edit it here, but it will not be saved by this version, so nothing is overwritten.",
                p.version
            ));
        }
        let issues = yamaar_model::validate::validate(&p);
        if let Some(first) = issues.first() {
            warnings.push(format!(
                "{} problem(s) found in the file, first: {}: {}",
                issues.len(),
                first.path,
                first.message
            ));
        }
        self.project_path = Some(path.to_string());
        if !warnings.is_empty() {
            self.notice = Some(warnings.join("; "));
        }
        self.show_replacing(&p, fresh);
        if audio {
            let dir = std::path::Path::new(path)
                .parent()
                .map(|d| d.to_path_buf())
                .unwrap_or_default();
            let opened = if self.devices.is_some() {
                self.open_project_stream().map(|_| None)
            } else {
                EngineBridge::open(&p, &dir, 48000, None).map(Some)
            };
            match opened {
                Ok(Some(e)) => {
                    self.engine = Some(e);
                    self.app.external_clock = true;
                }
                Ok(None) => {}
                Err(e) => {
                    self.notice = Some(format!("no audio output ({e}); using the silent clock"))
                }
            }
        }
        Ok(())
    }

    /// Replacing the shown project must not lose its unsaved changes: they go into a recovery copy first (Campaign 9). Returns the
    /// sentence to add to the status line when a copy was written (or could not be).
    pub(super) fn protect_unsaved(&mut self) -> Option<String> {
        let p = self.app.manager.as_ref()?.project();
        let p = crate::plugins::with_live_settings(p).unwrap_or_else(|| p.clone());
        match self.autosave.protect(&p)? {
            Ok(_) => Some(format!(
                " The unsaved changes of '{}' were kept as a recovery copy.",
                p.name
            )),
            Err(e) => Some(format!(
                " The unsaved changes of '{}' could not be kept: {e}",
                p.name
            )),
        }
    }

    pub fn show_project(&mut self, p: &yamaar_model::Project) {
        self.show_replacing(p, false);
    }

    /// [`Self::show_project`]. With `fresh` the old undo history is dropped before the project takes its place.
    fn show_replacing(&mut self, p: &yamaar_model::Project, fresh: bool) {
        let kept = self.protect_unsaved();
        crate::plugins::project_replaced();
        let side = self.app.studio.take_side();
        self.app.studio = studio_from_project(p);
        self.app.studio.put_side(side);
        self.app.studio.open_project_path = self.project_path.clone();
        if self.app.studio.notes.area.text() != p.notes
            || self.app.studio.notes.project_name != p.name
        {
            self.app.studio.notes.load(&p.notes, &p.name);
        }
        self.app.refresh_browser();
        match self.app.manager.as_mut() {
            Some(m) => {
                // history that the caller discards is dropped first, not converted for a project that will not use it
                if fresh {
                    m.clear_history();
                }
                m.replace(p.clone());
            }
            None => self.app.manager = Some(yamaar_edit::manager::ProjectManager::new(p.clone())),
        }
        self.engine_rev = self.app.manager.as_ref().map_or(0, |m| m.revision());
        self.autosave.note_baseline(p);
        if let Some(k) = kept {
            self.app.studio.status_message.push_str(&k);
        }
        self.dirty = true;
    }

    /// Writes the open project when the user asked for it (Save, the Projects page, Ctrl+S). A project that has no file yet
    /// asks for a file name first ("Save as"). With backups on, the file that is replaced is kept as `<name>.bak`.
    /// Once per frame: writes a recovery copy when the switch is on and the open project has unsaved changes.
    pub(super) fn drive_autosave(&mut self) {
        let st = &self.app.studio.settings;
        let (on, secs) = (st.auto_save, st.auto_save_secs);
        let now = Instant::now();
        let project = self.app.manager.as_ref().map(|m| m.project());
        // the settings of the running plug-ins are not in the project until it is saved: a recovery copy needs them
        let live = project
            .filter(|_| self.autosave.due(now, on, secs))
            .and_then(crate::plugins::with_live_settings);
        if let Some(Err(e)) = self.autosave.tick(now, on, secs, live.as_ref().or(project)) {
            self.notice = Some(e);
            self.dirty = true;
        }
    }

    /// Opens a recovery copy as an *unsaved* project: it has no file, so Save asks where to put it and the original is
    /// never replaced unless the user chooses that file on purpose.
    pub(super) fn open_recovered(&mut self, path: &str) -> Result<(), String> {
        self.flush_notes_now();
        let p = crate::autosave::open_recovered(std::path::Path::new(path))?;
        self.project_path = None;
        self.show_replacing(&p, true);
        // the copy differs from any saved file by definition: make sure the next auto-save writes it again
        self.autosave
            .note_baseline(&yamaar_model::Project::new("", ""));
        if self.devices.is_some() {
            let _ = self.open_project_stream();
        }
        self.app.mark_dirty();
        Ok(())
    }

    /// The Project Notes: the text goes into the project (so recovery copies and Save carry it) and is written to the project's
    /// file 1.2 s after the last keystroke (`NotesSession`), again every 5 s after a failure, at once when the panel closes.
    pub(super) fn drive_notes(&mut self) {
        let text = self.app.studio.notes.area.text();
        let changed = self
            .app
            .manager
            .as_ref()
            .is_some_and(|m| m.project().notes != text)
            && self.app.studio.notes.shown == text;
        if changed {
            if let Some(m) = self.app.manager.as_mut() {
                if m.maintain(|p| p.notes = text).is_ok() {
                    self.dirty = true;
                }
            }
        }
        if !self.app.notes_flush_due() {
            return;
        }
        let ok = if self.app.manager.is_none() {
            // the demo workspace has nowhere to keep notes
            Ok(())
        } else if self.project_path.is_none() {
            // an unsaved project: the text is in the project (recovery copies keep it) and goes to disk with the first Save
            self.app.studio.notes.flush_requested = false;
            self.app.studio.notes.due_ms = None;
            if self.app.studio.notes.closing {
                self.app.notes_saved(Ok(()));
            }
            return;
        } else {
            self.save_result = None;
            self.app.save_requested = true;
            self.save_is_automatic = true; // a notes save never upgrades a legacy file (ADR-0006: only the user's Save does)
            self.save_if_requested();
            self.save_is_automatic = false;
            self.save_result
                .take()
                .unwrap_or_else(|| Err("the project could not be written".into()))
        };
        self.app.notes_saved(ok);
        self.dirty = true;
    }

    /// Writes unsaved notes now (before another project replaces this one, and when the program closes).
    /// False when they could not be written; a project without a file keeps its notes in the project (recovery copies).
    pub(super) fn flush_notes_now(&mut self) -> bool {
        if self.app.studio.notes.state == yamaar_ui::notes::SaveState::Saved {
            return true;
        }
        self.app.studio.notes.flush_requested = true;
        self.drive_notes();
        self.app.studio.notes.state == yamaar_ui::notes::SaveState::Saved
            || (self.app.manager.is_some() && self.project_path.is_none())
    }

    pub(super) fn save_if_requested(&mut self) {
        if !self.app.save_requested {
            return;
        }
        // a newer-version project is refused before anything else: no dialog, no upgrade, no write (see `project_guard`)
        if let Some(p) = self.app.manager.as_ref().map(|m| m.project()) {
            if p.is_newer_than_known() {
                let msg = crate::project_guard::newer_version_refusal(p.version);
                self.save_result = Some(Err(msg.clone()));
                self.notice = Some(msg.clone());
                self.app.studio.status_message = msg;
                self.app.save_requested = false;
                self.dirty = true;
                return;
            }
        }
        // hosted plug-ins: their live settings go into the project before it is written (CP09d)
        if let (Some(reg), Some(m)) = (crate::plugins::existing(), self.app.manager.as_mut()) {
            if crate::plugins::has_plugin_effects(m.project()) {
                match m.maintain(|p| reg.capture_state(p)) {
                    Ok(problems) => {
                        if let Some(first) = problems.first() {
                            self.notice = Some(format!("plug-in settings: {first}"));
                        }
                    }
                    Err(e) => {
                        self.notice = Some(format!("plug-in settings were not captured: {e}"))
                    }
                }
            }
        }
        if self.app.manager.is_some() && self.project_path.is_none() {
            // nothing to save to yet: ask where (the save goes on when a name is chosen)
            self.app.save_requested = false;
            self.app
                .project_requests
                .push(yamaar_ui::browser::ProjectRequest::SaveAs);
            self.drive_project_requests();
            self.dirty = true;
            return;
        }
        if let (Some(p), Some(path)) = (
            self.app.manager.as_ref().map(|m| m.project()),
            self.project_path.clone(),
        ) {
            // ADR-0006: a legacy project is never rewritten as v21 silently. The first Save only explains; the next one
            // (the confirmation) keeps the original in `<file>.v<N>.bak`, migrates, validates and writes.
            let legacy = !self.save_is_automatic
                && yamaar_project::migrate::needs_upgrade_confirmation(p)
                && !p.is_newer_than_known();
            if legacy && self.upgrade_armed.as_deref() != Some(path.as_str()) {
                let r = yamaar_project::migrate::plan(p);
                let mut msg = format!(
                    "This project is version {}. Saving converts it to version {} (older versions of YamAarStudio cannot open it); the original is kept as \"{path}.v{}.bak\".",
                    r.from_version, r.to_version, r.from_version
                );
                if r.lanes_now_always_applied > 0 {
                    msg.push_str(&format!(
                        " {} muted/soloed lane(s) now apply in Studio Mode too.",
                        r.lanes_now_always_applied
                    ));
                }
                if !r.routing.unassigned.is_empty() {
                    msg.push_str(&format!(
                        " {} clip(s) have no track and are kept as Unassigned content.",
                        r.routing.unassigned.len()
                    ));
                }
                if !r.rack_issues.is_empty() {
                    msg.push_str(&format!(
                        " The Channel Rack has {} reference(s) that do not resolve (kept as they are): {}.",
                        r.rack_issues.len(),
                        r.rack_issues[0]
                    ));
                }
                msg.push_str(" Save again to confirm.");
                self.upgrade_armed = Some(path.clone());
                self.app.save_requested = false;
                self.app.studio.status_message = msg.clone();
                self.notice = Some(msg);
                self.dirty = true;
                return;
            }
            let upgraded = if legacy {
                match yamaar_project::migrate::save_upgraded(std::path::Path::new(&path), p) {
                    Ok(_) => {
                        self.upgrade_armed = None;
                        if let Some(m) = self.app.manager.as_mut() {
                            let _ = m.maintain(|pm| {
                                pm.version = pm.version.max(yamaar_project::migrate::TARGET_VERSION)
                            });
                        }
                        Some(Ok(()))
                    }
                    Err(e) => Some(Err(std::io::Error::other(e.to_string()))),
                }
            } else {
                None
            };
            let Some(p) = self.app.manager.as_ref().map(|m| m.project()) else {
                self.save_result = Some(Err("no project is open".into()));
                self.notice = Some("save failed: no project is open".into());
                self.app.save_requested = false;
                return;
            };
            let text = yamaar_project::write_project_string(p);
            let keep = self.app.studio.settings.keep_backups;
            match upgraded.unwrap_or_else(|| write_project_file(&path, &text, keep)) {
                Ok(()) => {
                    self.save_result = Some(Ok(()));
                    let notes_match = p.notes == self.app.studio.notes.shown;
                    self.autosave.note_manual_save(p, &text);
                    if notes_match {
                        self.app.studio.notes.saved(Ok(()), 0.0);
                    }
                    self.app.mark_saved();
                    self.app.note_recent_project(&path);
                    self.app
                        .log_activity(format!("Saved {}", project_file_name(&path)));
                    self.app.studio.status_message = format!("Saved \"{path}\".");
                }
                Err(e) => {
                    self.save_result = Some(Err(e.to_string()));
                    self.notice = Some(format!("save failed: {e}"));
                    self.app.save_requested = false;
                }
            }
        } else {
            self.app.save_requested = false; // nothing to save (demo state)
            self.app.studio.status_message =
                "There is no project to save: open or create one first.".into();
        }
        self.dirty = true;
    }

    /// Opens a native file dialog for `what` (one dialog per purpose at a time).
    pub(super) fn start_dialog(
        &mut self,
        what: DialogFor,
        kind: crate::file_dialog::Kind,
        title: &str,
    ) {
        if self.dialogs.iter().any(|(w, _)| *w == what) {
            self.app.studio.status_message = "That dialog is already open.".into();
            return;
        }
        match (self.dialog_starter)(&kind, title) {
            Ok(d) => self.dialogs.push((what, d)),
            Err(e) => self.app.studio.status_message = e,
        }
    }

    /// Replaces the program that shows file dialogs (tests).
    pub fn set_file_dialog_starter(&mut self, s: DialogStarter) {
        self.dialog_starter = s;
    }

    /// True while a file dialog waits for an answer (the event loop then wakes up often).
    pub fn dialog_open(&self) -> bool {
        !self.dialogs.is_empty()
    }

    /// One frame of dialog work now (tests and hosts without a window loop).
    pub fn pump_dialogs(&mut self) {
        self.drive_dialogs();
    }

    /// Takes the answers of finished file dialogs and does what they were opened for.
    pub(super) fn drive_dialogs(&mut self) {
        let mut done = Vec::new();
        let mut i = 0;
        while i < self.dialogs.len() {
            match self.dialogs[i].1.poll() {
                Some(r) => {
                    let (what, _) = self.dialogs.remove(i);
                    done.push((what, r));
                }
                None => i += 1,
            }
        }
        for (what, r) in done {
            self.dirty = true;
            let path = match r {
                Ok(Some(p)) => p,
                Ok(None) => {
                    self.app.studio.status_message = "Cancelled.".into();
                    continue;
                }
                Err(e) => {
                    self.app.studio.status_message = e;
                    continue;
                }
            };
            let text = path.to_string_lossy().to_string();
            match what {
                DialogFor::OpenProject => {
                    self.app
                        .project_requests
                        .push(yamaar_ui::browser::ProjectRequest::OpenFile(text));
                    self.drive_project_requests();
                }
                DialogFor::SaveProjectAs => {
                    // the open project keeps its path: a newer-version project is not saved under any name
                    if let Some(pr) = self.app.manager.as_ref().map(|m| m.project()) {
                        if pr.is_newer_than_known() {
                            let msg = crate::project_guard::newer_version_refusal(pr.version);
                            self.notice = Some(msg.clone());
                            self.app.studio.status_message = msg;
                            self.dirty = true;
                            return;
                        }
                    }
                    let mut p = path;
                    if p.extension().is_none() {
                        p.set_extension(PROJECT_EXT);
                    }
                    self.project_path = Some(p.to_string_lossy().to_string());
                    self.app.studio.open_project_path = self.project_path.clone();
                    self.app.save_requested = true;
                    self.save_if_requested();
                }
                DialogFor::ExportMidi => {
                    let mut p = path;
                    if !p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi")
                    }) {
                        p.set_extension("mid");
                    }
                    self.sync_edits();
                    self.app.studio.status_message =
                        match self.app.manager.as_ref().map(|m| m.project()) {
                            None => "There is no project to export.".into(),
                            Some(pr) => match crate::export_midi::export_midi_file(pr, &p) {
                                Ok(()) => format!("MIDI file written and checked: {}", p.display()),
                                Err(e) => format!("MIDI export failed: {e}"),
                            },
                        };
                }
                DialogFor::ImportAudio => {
                    if let Some((row, beat)) = self.pending_import.take() {
                        self.app.import_audio_file(&text, row, beat);
                    }
                }
                DialogFor::RenderFolder => {
                    self.app.studio.render.set_destination(&text);
                    self.app.studio.status_message = format!("Destination: {text}");
                }
                DialogFor::ImportMidi => self.app.import_midi_file_for_dashboard(&text),
                DialogFor::AddSampleFolder => self.app.add_sample_folder_for_dashboard(&text),
                DialogFor::ImportTheme => self.app.import_theme_file_for_dashboard(&text),
                DialogFor::ExportTheme => self.app.export_theme_file_for_dashboard(&text),
                DialogFor::ChooseLibraryFolder => self.app.set_library_root_for_dashboard(&text),
            }
        }
    }

    /// Whole-project requests from the Browser: a new project from a template replaces the shown project.
    pub fn pump_project_requests(&mut self) {
        self.drive_project_requests();
    }

    pub(super) fn drive_project_requests(&mut self) {
        use yamaar_ui::browser::ProjectRequest;
        let reqs = std::mem::take(&mut self.app.project_requests);
        for r in reqs {
            self.flush_notes_now();
            match r {
                ProjectRequest::OpenDemo => {
                    let kept = self.protect_unsaved().unwrap_or_default();
                    let side = self.app.studio.take_side();
                    self.app.manager = None;
                    self.drop_project_stream();
                    self.project_path = None;
                    self.app.studio = yamaar_ui::studio::demo_state();
                    self.app.studio.put_side(side);
                    self.app.refresh_browser();
                    self.app.clear_history();
                    self.app.studio.status_message =
                        format!("Opened the demo project as a working copy.{kept}");
                    self.dirty = true;
                }
                ProjectRequest::BrowseOpen => self.start_dialog(
                    DialogFor::OpenProject,
                    crate::file_dialog::Kind::OpenFile(PROJECT_EXT),
                    "Open a project",
                ),
                ProjectRequest::SaveAs => {
                    if self.app.manager.is_none() {
                        self.app.studio.status_message =
                            "There is no project to save: open or create one first.".into();
                    } else if self
                        .app
                        .manager
                        .as_ref()
                        .is_some_and(|m| m.project().is_newer_than_known())
                    {
                        let v = self.app.manager.as_ref().map_or(0, |m| m.project().version);
                        self.app.studio.status_message =
                            crate::project_guard::newer_version_refusal(v);
                    } else {
                        let name = self.app.studio.project_name.clone();
                        self.start_dialog(
                            DialogFor::SaveProjectAs,
                            crate::file_dialog::Kind::SaveFile(PROJECT_EXT, name),
                            "Save the project as",
                        );
                    }
                }
                ProjectRequest::OpenFile(path) => {
                    let side = self.app.studio.take_side();
                    let recovered = path.ends_with(&format!(".{}", crate::autosave::EXT));
                    let opened = if recovered {
                        self.open_recovered(&path)
                    } else {
                        self.read_project(&path, self.engine.is_some(), true)
                    };
                    match opened {
                        Ok(()) => {
                            if !recovered {
                                self.app.note_recent_project(&path);
                                self.log_opened(&path);
                            }
                            self.app.studio.put_side(side);
                            self.app.refresh_browser();
                            self.app.clear_history();
                            if recovered {
                                // a recovered copy has no saved state of its own: it stays unsaved until Save
                                self.app.mark_unsaved_project();
                            }
                            self.app.studio.status_message = if recovered {
                                "Opened a recovered copy as an unsaved project: choose Save to keep it.".to_string()
                            } else {
                                format!("Opened \"{path}\".")
                            };
                        }
                        Err(e) => {
                            self.app.studio.put_side(side);
                            self.app.studio.status_message = e;
                        }
                    }
                }
                ProjectRequest::NewFromTemplate(name) => {
                    let had_audio = self.engine.is_some();
                    self.new_project_from_template(&name, had_audio);
                }
                ProjectRequest::NewFromTemplateWith(settings) => {
                    let had_audio = self.engine.is_some();
                    self.new_from_template_settings(&settings, had_audio);
                }
                ProjectRequest::SaveTemplate(name) => self.save_custom_template(&name),
                ProjectRequest::DeleteTemplate(path) => {
                    self.app.studio.status_message = match std::fs::remove_file(&path) {
                        Ok(()) => "Deleted the custom template.".into(),
                        Err(e) => format!("Could not delete the template: {e}"),
                    };
                    self.refresh_custom_templates();
                }
                ProjectRequest::ProjectFileRenamed(new_path) => {
                    // The Projects page already renamed the file (and the UI's own mirror of the path); keep this
                    // host's notion of where to Save in step with it. Nothing else about the open project changes.
                    self.project_path = Some(new_path);
                }
            }
        }
    }

    /// Writes "Opened <name>" to the Dashboard's activity log.
    fn log_opened(&mut self, path: &str) {
        self.app
            .log_activity(format!("Opened {}", project_file_name(path)));
    }

    /// Starts without a project file. With "Show Dashboard on Startup" on (the default) the Dashboard opens over a new,
    /// unsaved Empty Project. With it off, the most recent project that still opens comes back, and the Dashboard opens
    /// only when none does. Recovered copies are not used here: they are offered on the Dashboard instead.
    pub fn start_without_file(&mut self, audio: bool) {
        let mut failed = false;
        if !self.app.dashboard.show_on_startup {
            self.app.refresh_dashboard_recent();
            let suffix = format!(".{}", crate::autosave::EXT);
            let candidates: Vec<String> = self
                .app
                .dashboard
                .recent
                .iter()
                .map(|(_, key)| key.clone())
                .filter(|key| !key.ends_with(&suffix))
                .collect();
            failed = !candidates.is_empty();
            for path in candidates {
                if self.read_project(&path, audio, true).is_ok() {
                    self.app.note_recent_project(&path);
                    self.log_opened(&path);
                    self.app.refresh_browser();
                    self.app.clear_history();
                    self.app.screen = yamaar_ui::app::Screen::Studio;
                    return;
                }
            }
        }
        self.new_project_from_template("Empty Project", audio);
        self.app.show_dashboard();
        if failed {
            self.app.dashboard.notice =
                "The last project could not be opened. Pick one from the list, or start a new project.".into();
        }
    }

    /// Replaces the open project with a new, real (unsaved) one built from the named template and, when `audio`, opens the
    /// audio stream for it. This is also how the application starts without a project file: a fresh `Empty Project`, never
    /// the built-in demo state.
    pub fn new_project_from_template(&mut self, name: &str, audio: bool) {
        let (bpm, sig) = self
            .app
            .manager
            .as_ref()
            .map(|m| m.project())
            .map_or((120.0, 4), |p| (p.settings.bpm, p.settings.sig_num));
        let p = crate::templates::build(name, bpm, sig);
        self.start_template_project(&p, audio, name);
    }

    /// A new project from a template with the Dashboard's template settings: a built-in template with that tempo, time
    /// signature and metronome, or a custom template file with them applied.
    pub fn new_from_template_settings(&mut self, ts: &TemplateSettings, audio: bool) {
        let mut p = match &ts.source {
            TemplateSource::Builtin(name) => crate::templates::build_tuned(
                name,
                &crate::templates::Tune {
                    bpm: ts.bpm,
                    sig_num: ts.sig_num,
                    sig_den: ts.sig_den,
                    metronome: ts.metronome,
                    explicit: true,
                },
            ),
            TemplateSource::File(path) => {
                let text = match std::fs::read_to_string(path) {
                    Ok(t) => t,
                    Err(e) => {
                        self.app.studio.status_message =
                            format!("Could not read the template: {e}");
                        return;
                    }
                };
                match yamaar_project::read_project_str(&text) {
                    Ok(mut p) => {
                        p.settings.bpm = ts.bpm.clamp(20.0, 300.0);
                        p.settings.sig_num = ts.sig_num.clamp(1, 16);
                        p.settings.sig_den = ts.sig_den.clamp(1, 16);
                        p.settings.metronome_on = ts.metronome;
                        p
                    }
                    Err(e) => {
                        self.app.studio.status_message =
                            format!("Could not open the template: {e}");
                        return;
                    }
                }
            }
        };
        if !ts.name.is_empty() {
            p.name = ts.name.clone();
        }
        crate::project_view::choose_key(&mut p.settings, ts.key);
        let label = p.name.clone();
        self.start_template_project(&p, audio, &label);
    }

    /// Makes `p` the open project as a new, unsaved project and starts its audio when `audio` is set.
    fn start_template_project(&mut self, p: &yamaar_model::Project, audio: bool, label: &str) {
        if self.devices.is_none() {
            self.engine = None;
        }
        self.project_path = None;
        self.show_replacing(p, true);
        self.app.clear_history();
        self.app.studio.status_message = format!("New project from the \"{label}\" template.");
        self.app
            .log_activity(format!("Started a new project \"{}\"", p.name));
        if audio {
            let opened = if self.devices.is_some() {
                self.open_project_stream().map(|_| None)
            } else {
                EngineBridge::open(p, &std::env::temp_dir(), 48000, None).map(Some)
            };
            match opened {
                Ok(e) => self.engine = e.or(self.engine.take()),
                Err(e) => self.notice = Some(format!("no audio output ({e})")),
            }
        }
    }

    /// The folder the custom templates are kept in: `templates` inside the settings folder.
    pub fn template_dir(&self) -> Option<std::path::PathBuf> {
        self.config_dir.as_ref().map(|d| d.join("templates"))
    }

    /// Reads the custom templates from their folder and gives the list to the Dashboard (sorted by name).
    pub fn refresh_custom_templates(&mut self) {
        let mut list: Vec<(String, String)> = Vec::new();
        if let Some(dir) = self.template_dir() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some(PROJECT_EXT) {
                        let name = path
                            .file_stem()
                            .map_or_else(String::new, |s| s.to_string_lossy().to_string());
                        list.push((name, path.to_string_lossy().to_string()));
                    }
                }
            }
        }
        list.sort();
        self.app.set_custom_templates(list);
    }

    /// Saves a copy of the open project as a custom template named `name` (the file name keeps letters, digits, spaces,
    /// `-` and `_`; the project itself is not changed).
    pub fn save_custom_template(&mut self, name: &str) {
        let label = if name.trim().is_empty() {
            "My template".to_string()
        } else {
            name.trim().to_string()
        };
        let Some(mut copy) = self.app.manager.as_ref().map(|m| m.project().clone()) else {
            self.app.studio.status_message = "There is no project to save as a template.".into();
            return;
        };
        let Some(dir) = self.template_dir() else {
            self.app.studio.status_message =
                "No settings folder is set, so the template cannot be saved.".into();
            return;
        };
        let file: String = label
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.app.studio.status_message = format!("Could not create the templates folder: {e}");
            return;
        }
        copy.name = label.clone();
        let path = dir.join(format!("{file}.{PROJECT_EXT}"));
        self.app.studio.status_message = match yamaar_project::store::save_project(&path, &copy) {
            Ok(()) => format!("Saved the template \"{label}\"."),
            Err(e) => format!("Could not save the template: {e}"),
        };
        self.refresh_custom_templates();
    }
}
