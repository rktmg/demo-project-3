//! The Dashboard's Samples page: the list, its search, category and view filters, favourites, recently used samples and the
//! sample folders. The sample list itself comes from the Browser's sample folders (`refresh_dashboard_samples`).

use super::*;
use crate::dashboard::{
    self as dash, DashAction, DashDialog, FAVORITE_SAMPLES_MAX, RECENT_SAMPLES_MAX,
    SAMPLE_CATEGORIES, SAMPLE_VIEWS,
};

impl StudioApp {
    /// Reads the sample folders the Browser keeps (the Samples page lists them).
    pub(super) fn refresh_dashboard_sample_folders(&mut self) {
        self.dashboard.sample_folders = self.with_source(|s| s.sample_folders());
    }

    /// Re-reads the sample list and the folder list, and says how many samples there are.
    pub(super) fn rescan_dashboard_samples(&mut self) {
        // the source keeps the last scan; a rescan must read the folders again (JUCE BrowserPanel::rescan)
        self.studio.browser.forget_search_index();
        self.with_source(|s| s.rescan());
        self.refresh_dashboard_sample_folders();
        self.refresh_dashboard_samples();
        let folders = self.dashboard.sample_folders.len();
        self.dashboard.sample_status = if folders == 0 {
            "Add a sample folder to browse your samples.".into()
        } else {
            format!(
                "{} sample(s) in {folders} folder(s).",
                self.dashboard.samples.len()
            )
        };
    }

    /// Records a sample as used (the recently used list keeps the newest first, without repeats).
    pub(super) fn note_sample_used(&mut self, key: &str) {
        let list = &mut self.dashboard.recent_samples;
        list.retain(|k| k != key);
        list.insert(0, key.to_string());
        list.truncate(RECENT_SAMPLES_MAX);
        self.prefs_changed = true;
    }

    /// Marks or unmarks the sample at `index` (into `samples`) as a favourite.
    pub(super) fn toggle_favorite_sample(&mut self, index: usize) {
        let Some(key) = self.dashboard.samples.get(index).map(|s| s.key.clone()) else {
            return;
        };
        let fav = &mut self.dashboard.favorite_samples;
        match fav.iter().position(|k| *k == key) {
            Some(i) => {
                fav.remove(i);
            }
            None if fav.len() < FAVORITE_SAMPLES_MAX => fav.push(key),
            None => {
                self.dashboard.sample_status =
                    format!("The favourite list holds at most {FAVORITE_SAMPLES_MAX} samples.");
                return;
            }
        }
        self.prefs_changed = true;
    }

    /// Plays the sample at `index` (into `samples`) and records it as recently used.
    fn select_sample(&mut self, index: usize) {
        let Some(key) = self.dashboard.samples.get(index).map(|s| s.key.clone()) else {
            return;
        };
        self.dashboard.sample_selected = Some(index);
        self.dashboard.sample_info = self.with_source(|s| s.audio_info(&key)).map(|i| {
            (
                i.sample_rate,
                i.channels,
                i.frames as f64 / i.sample_rate.max(1.0),
            )
        });
        self.note_sample_used(&key);
        self.start_preview(&key);
    }

    /// "Add to Beat Station" (ADR-0016): the chosen sample becomes a Sample channel of the open project's Channel Rack. The file
    /// must be readable now (a missing one is refused with its name, nothing is added). The project learns the file as an asset
    /// when it does not know it yet; both happen in one typed command (`AddSampleChannel`, or `AddChannel` for a known asset), so
    /// one Undo takes the channel (and a newly listed asset) away exactly. The status line says what happened or why nothing did.
    fn add_selected_sample_to_beat(&mut self) {
        let Some(key) = self
            .dashboard
            .sample_selected
            .and_then(|i| self.dashboard.samples.get(i))
            .map(|s| s.key.clone())
        else {
            self.dashboard.sample_status = "Choose a sample first.".into();
            return;
        };
        let file = std::path::Path::new(&key)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&key)
            .to_string();
        if !self.is_backed() {
            self.dashboard.sample_status =
                "Open or create a project first: a sample channel belongs to a project's Beat Station.".into();
            return;
        }
        let Some(info) = self.with_source(|s| s.audio_info(&key)) else {
            self.dashboard.sample_status = format!(
                "{file} is missing or is not an audio file we can read; no channel was added."
            );
            return;
        };
        let known = self.manager.as_ref().and_then(|m| {
            m.project()
                .assets
                .iter()
                .find(|a| a.path == key)
                .map(|a| a.id.clone())
        });
        let name = std::path::Path::new(&key)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Sample")
            .to_string();
        const COLOUR: u32 = 0xff80_cbc4;
        // a file the project already lists is reused; a new one is listed and the channel made as ONE command (an asset nothing
        // uses yet is pruned at the next view sync, so it cannot be listed first and the channel added afterwards)
        let cmd = match known {
            Some(asset) => yamaar_edit::manager::ProjectCommand::AddChannel {
                name: name.clone(),
                source: "sample".into(),
                colour: COLOUR,
                sample: Some(asset),
            },
            None => {
                let Some(taken) = self.manager.as_ref().map(|m| {
                    m.project()
                        .assets
                        .iter()
                        .map(|a| a.id.clone())
                        .collect::<Vec<_>>()
                }) else {
                    return;
                };
                let mut n = taken.len() + 1;
                while taken.iter().any(|t| *t == format!("asset-{n}")) {
                    n += 1;
                }
                yamaar_edit::manager::ProjectCommand::AddSampleChannel {
                    name: name.clone(),
                    colour: COLOUR,
                    asset: yamaar_model::Asset {
                        id: format!("asset-{n}"),
                        storage: "absolute".into(),
                        path: key.clone(),
                        relative_path: String::new(),
                        sample_rate: info.sample_rate,
                        duration_seconds: info.frames as f64 / info.sample_rate.max(1.0),
                        channels: info.channels,
                        raw: yamaar_core::Obj::new(),
                    },
                }
            }
        };
        self.dashboard.sample_status = match self.apply_command(cmd) {
            Ok(()) => {
                self.note_sample_used(&key);
                format!("Added {name} to the Beat Station as a sample channel.")
            }
            Err(e) => e.to_string(),
        };
    }

    /// Every Dashboard action the Samples page and the Dashboard's Interface controls send that the main dispatch does
    /// not handle itself: samples, folders, zoom, the browser-on-start setting and the template page.
    pub(super) fn dashboard_more_action(&mut self, a: DashAction) {
        match a {
            DashAction::SelectSample(i) => self.select_sample(i),
            DashAction::PlaySample => {
                if let Some(i) = self.dashboard.sample_selected {
                    self.select_sample(i);
                }
            }
            DashAction::FocusSampleSearch => self.dashboard.sample_search_focus = true,
            DashAction::SampleCategory(d) => {
                let n = SAMPLE_CATEGORIES.len() as i32;
                self.dashboard.sample_category =
                    (self.dashboard.sample_category as i32 + d).rem_euclid(n) as usize;
                self.dashboard.sample_scroll = 0;
            }
            DashAction::SampleView(d) => {
                let n = SAMPLE_VIEWS.len() as i32;
                self.dashboard.sample_view =
                    (self.dashboard.sample_view as i32 + d).rem_euclid(n) as usize;
                self.dashboard.sample_scroll = 0;
            }
            DashAction::ScrollSamples(d) => {
                let max = dash::sample_rows(&self.dashboard)
                    .len()
                    .saturating_sub(dash::sample_rows_visible());
                self.dashboard.sample_scroll =
                    (self.dashboard.sample_scroll as i64 + d as i64).clamp(0, max as i64) as usize;
            }
            DashAction::ToggleFavoriteSample(i) => self.toggle_favorite_sample(i),
            DashAction::AddSampleToBeat => self.add_selected_sample_to_beat(),
            DashAction::ShowSampleFile => {
                let key = self
                    .dashboard
                    .sample_selected
                    .and_then(|i| self.dashboard.samples.get(i))
                    .map(|s| s.key.clone());
                match key {
                    Some(key) => self.reveal_requests.push(key),
                    None => self.dashboard.sample_status = "Choose a sample first.".into(),
                }
            }
            DashAction::AddSampleFolder => self.dashboard_dialogs.push(DashDialog::AddSampleFolder),
            DashAction::RemoveSampleFolder => match self.dashboard.sample_folders.last().cloned() {
                Some(folder) => {
                    self.studio.browser.forget_search_index();
                    self.with_source(|s| s.remove_folder(&folder, false));
                    self.rescan_dashboard_samples();
                    self.dashboard.sample_status = format!("Removed {folder}.");
                }
                None => {
                    self.dashboard.sample_status = "There is no sample folder to remove.".into()
                }
            },
            DashAction::RescanSamples => self.rescan_dashboard_samples(),
            DashAction::ChooseLibraryFolder => {
                self.dashboard_dialogs.push(DashDialog::ChooseLibraryFolder)
            }
            DashAction::ClearLibraryFolder => self.clear_library_root_for_dashboard(),
            DashAction::ZoomStep(d) => self
                .menu_requests
                .push(crate::appmenu::MenuRequest::ZoomStep(d)),
            DashAction::ZoomAutomatic(on) => {
                let request = if on {
                    crate::appmenu::MenuRequest::ZoomAutomatic
                } else {
                    crate::appmenu::MenuRequest::ZoomManual
                };
                self.menu_requests.push(request);
            }
            DashAction::ToggleBrowserOnStart => {
                self.dashboard.browser_open_on_start = !self.dashboard.browser_open_on_start;
                self.prefs_changed = true;
            }
            other => self.dashboard_template_action(other),
        }
    }
}
