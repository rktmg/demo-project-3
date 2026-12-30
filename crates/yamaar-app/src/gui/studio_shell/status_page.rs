//! Keeps the Dashboard's Studio Status page current: the audio output, MIDI ports, memory, disk and system facts that only
//! the app layer can read (see `crate::studio_status`). The page is read about once a second while it is shown. The disk
//! is asked for at most every five seconds (it is a process), and again when the folder it is for changes.

use super::*;
use crate::studio_status as ss;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often the device lines are read while the Studio Status page is shown (the original refreshes every second).
const STATUS_INTERVAL: Duration = Duration::from_secs(1);
/// How long a disk reading is kept before the disk is asked again.
const DISK_INTERVAL: Duration = Duration::from_secs(5);

impl StudioShell {
    /// Reads the device lines again when the Studio Status page is shown and the last reading is old enough.
    pub(super) fn drive_studio_status(&mut self) {
        let on_page = self.app.screen == Screen::Dashboard
            && self.app.dashboard.page == yamaar_ui::dashboard_pages::STATUS_PAGE;
        if !on_page {
            return;
        }
        let due = match self.status_refreshed {
            None => true,
            Some(t) => t.elapsed() >= STATUS_INTERVAL,
        };
        if due {
            self.status_refreshed = Some(Instant::now());
            self.refresh_studio_status();
            self.dirty = true;
        }
    }

    /// The disk of `dir`, asked again only when the last reading is older than `DISK_INTERVAL` or was for another folder.
    fn cached_disk(&mut self, dir: &Path) -> Option<ss::DiskUsage> {
        if let Some((at, folder, usage)) = &self.status_disk {
            if folder == dir && at.elapsed() < DISK_INTERVAL {
                return *usage;
            }
        }
        let usage = ss::disk_usage(dir);
        self.status_disk = Some((Instant::now(), dir.to_path_buf(), usage));
        usage
    }

    /// Reads the audio output, the MIDI ports and the system figures and gives them to the Studio Status page.
    pub(super) fn refresh_studio_status(&mut self) {
        // read from the open stream now, each refresh: an atomic load, no lock and no work on the audio thread
        let live = self.live_output_latency();
        let audio = {
            let engine = self.devices.as_ref();
            let running = engine.and_then(|d| d.running());
            let kind = engine.map(|d| d.audio.backend_name());
            let device_name = engine.and_then(|d| d.active_output());
            let kind_text = kind.unwrap_or("");
            ss::audio_text(&ss::AudioFacts {
                engine: engine.is_some(),
                running: running.is_some(),
                last_error: engine.map_or("", |d| d.status.as_str()),
                device: device_name.as_deref().map(|n| (n, kind_text)),
                sample_rate: running.map(|r| r.setup.sample_rate),
                buffer: running.map(|r| r.setup.buffer),
                latency: ss::latency_reading(running.is_some(), live),
            })
        };
        let (inputs, outputs, error): (
            Vec<(String, bool, bool)>,
            Vec<(String, bool)>,
            Option<String>,
        ) = match self.devices.as_ref() {
            Some(d) => (
                d.midi
                    .inputs()
                    .iter()
                    .map(|e| (e.name.clone(), e.present, e.enabled))
                    .collect(),
                d.midi
                    .outputs()
                    .iter()
                    .map(|e| (e.name.clone(), e.present))
                    .collect(),
                d.midi.list_error().map(str::to_string),
            ),
            None => (Vec::new(), Vec::new(), None),
        };
        let in_facts: Vec<ss::MidiInput> = inputs
            .iter()
            .map(|(name, present, enabled)| ss::MidiInput {
                name,
                present: *present,
                enabled: *enabled,
            })
            .collect();
        let out_facts: Vec<ss::MidiOutput> = outputs
            .iter()
            .map(|(name, present)| ss::MidiOutput {
                name,
                present: *present,
            })
            .collect();
        let midi = ss::midi_text(&in_facts, &out_facts, error.as_deref());
        // the folder of the open project, else the settings folder, else none (shown as "not available")
        let target: Option<(PathBuf, ss::FolderSource)> = self
            .project_path
            .as_deref()
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf))
            .map(|d| (d, ss::FolderSource::OpenProject))
            .or_else(|| {
                self.config_dir
                    .clone()
                    .map(|d| (d, ss::FolderSource::Settings))
            });
        let disk = target.as_ref().and_then(|(d, _)| self.cached_disk(d));
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let folder: Option<String> = target.as_ref().map(|(d, _)| d.display().to_string());
        let system = ss::system_text(&ss::SystemFacts {
            process_memory: ss::process_memory_bytes(),
            installed_mb: ss::installed_memory_mb(),
            disk,
            folder: folder.as_deref().zip(target.as_ref().map(|(_, k)| *k)),
            os: std::env::consts::OS,
            cpu_model: ss::cpu_model(),
            cores,
        });
        self.app.dashboard.device_audio = audio;
        self.app.dashboard.device_midi = midi;
        self.app.dashboard.device_system = system;
        self.app.fill_dashboard_status();
    }
}
