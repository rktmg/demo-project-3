//! The shell's side of recording: starts it when the Record button goes on, stops it when the button goes off or the
//! transport stops, and puts the finished takes into the project as clips. What a recording means is in
//! `crate::recording` and `yamaar_engine::recorder::session`.

use super::*;
use crate::device_host::DeviceHost;
use crate::recording::{recordings_folder, Recording, StartAt};
use yamaar_engine::recorder::session::lead_in;
use yamaar_model::recorded::add_recorded_takes;

impl StudioShell {
    /// Replaces how folders are shown (a test double instead of the file manager).
    pub fn set_folder_opener(&mut self, f: crate::reveal::FolderOpener) {
        self.folder_opener = f;
    }

    /// Record menu > "Show the recordings folder" (`HeaderBar::showRecordMenu`, result 3): the folder opens when it
    /// exists; before the first recording the status line says where recordings will go.
    pub(super) fn show_recordings_folder_if_asked(&mut self) {
        let asked = |r: &yamaar_ui::app::TransportRequest| {
            matches!(r, yamaar_ui::app::TransportRequest::ShowRecordings)
        };
        if !self.app.requests.iter().any(asked) {
            return;
        }
        self.app.requests.retain(|r| !asked(r));
        let Some(project) = self.app.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        let folder = recordings_folder(
            self.project_path.as_deref().map(std::path::Path::new),
            &project.id,
        );
        if !folder.is_dir() {
            self.app.studio.status_message = format!(
                "Nothing has been recorded in this project yet (recordings go to {}).",
                folder.display()
            );
        } else if let Err(e) = (self.folder_opener)(&folder) {
            // the original shows nothing when the file manager opens; a failure to start it is said here
            self.app.studio.status_message =
                format!("The recordings folder could not be shown: {e}");
        }
    }

    /// True while a recording runs or is still being written to disk.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some() || self.midi_recording.is_some()
    }

    /// The project the shell shows (`None`: the demo).
    pub fn project(&self) -> Option<&yamaar_model::Project> {
        self.app.manager.as_ref().map(|m| m.project())
    }

    /// The Record button went on.
    pub(super) fn start_recording(&mut self) {
        let fail = |s: &mut StudioShell, msg: String| {
            s.app.studio.header.recording = false;
            s.app.studio.status_message = msg;
            s.dirty = true;
        };
        if self.is_recording() {
            return;
        }
        let (Some(devices), Some(engine), Some(project)) = (
            self.devices.as_ref(),
            self.engine.as_ref(),
            self.app.manager.as_ref().map(|m| m.project()),
        ) else {
            return fail(self, "No audio device is running.".into());
        };
        let folder = recordings_folder(
            self.project_path.as_deref().map(std::path::Path::new),
            &project.id,
        );
        let from = self.app.studio.view.playhead_beats;
        // the recording opens the device itself (and carries the monitored input on): the monitor's own stream closes
        let monitored = yamaar_engine::monitor::wants_monitoring(project);
        self.monitor.close();
        let ring = monitored.then(|| engine.monitor_ring());
        let h = &self.app.studio.header;
        let (start, lead_bars) = lead_in(
            from,
            engine.transport().state() == yamaar_audio_io::TransportState::Playing,
            h.metronome_on,
            h.count_in_bars,
            h.preroll_on,
            project.settings.sig_num,
        );
        let counted_in = lead_bars > 0 && h.metronome_on;
        // punch: only the loop range is recorded (the original: punch on and a loop range that has a length)
        let view = &self.app.studio.view;
        let punch = (h.punch_on && view.loop_end > view.loop_start)
            .then_some((view.loop_start, view.loop_end));
        // audio and MIDI are recorded together: every armed audio track and every armed MIDI track
        let midi_tracks: Vec<i64> = project
            .tracks
            .iter()
            .filter(|t| t.armed && t.kind == yamaar_model::TrackKind::Midi)
            .map(|t| t.id)
            .collect();
        // every round of the loop a take (audio only: MIDI is recorded in one straight pass)
        let rounds = h.loop_takes
            && midi_tracks.is_empty()
            && view.loop_on
            && view.loop_end > view.loop_start
            && from < view.loop_end;
        // a round ends with the loop: the input goes on for the rest of its period after the transport went back
        let round = rounds.then_some((from.min(view.loop_start), view.loop_end));
        let at = StartAt {
            from_beats: from,
            punch: punch.or(round),
            monitor: ring,
        };
        let audio_armed = project
            .tracks
            .iter()
            .any(|t| t.armed && t.kind == yamaar_model::TrackKind::Audio);
        let audio = if audio_armed || midi_tracks.is_empty() {
            match Recording::start(devices, engine.transport(), project, folder, at) {
                Ok(r) => Some(r),
                Err(e) => return fail(self, e),
            }
        } else {
            None
        };
        let midi = (!midi_tracks.is_empty()).then(|| {
            let transport = engine.transport();
            let rate = DeviceHost::config_of(&devices.audio.resolve()).sample_rate as f64;
            let clock = yamaar_model::tempo::Clock::of(project);
            let loop_end =
                (view.loop_on && view.loop_end > view.loop_start).then_some(view.loop_end);
            crate::midi_recording::MidiRecording::start(
                midi_tracks,
                from,
                punch,
                loop_end,
                Box::new(move || {
                    (transport.state() == yamaar_audio_io::TransportState::Playing)
                        .then(|| clock.beat(transport.audible_position() as f64 / rate))
                }),
            )
        });
        if let Some(m) = &midi {
            devices.target.set_tap(Some(m.tap()));
        }
        let with_midi = midi.is_some();
        self.monitor.in_recording = monitored && audio.is_some();
        self.recording = audio;
        self.midi_recording = midi;
        if let Some(e) = self.engine.as_ref() {
            // the transport runs on past the project's end while recording
            e.set_free_run(!rounds);
        }
        if lead_bars > 0 {
            // the transport starts earlier; the takes still begin at `from`
            if let Some(e) = self.engine.as_mut() {
                e.send(yamaar_ui::app::TransportRequest::Seek(start));
            }
            // only the playhead moves (`set_playhead` would also switch the Record button off)
            self.app.studio.view.playhead_beats = start;
            self.app.studio.refresh_position();
        }
        let what = if rounds {
            "Recording (every round of the loop is a take)"
        } else if punch.is_some() {
            "Recording (punch in / out at the loop range)"
        } else {
            "Recording"
        };
        let midi_text = match (with_midi, self.app.studio.header.midi_replace) {
            (false, _) => "",
            (true, true) => " MIDI (replace)",
            (true, false) => " MIDI (overdub)",
        };
        self.app.studio.status_message = if counted_in {
            format!("{what}{midi_text} after a {lead_bars}-bar count-in ...")
        } else {
            format!("{what}{midi_text} ...")
        };
        self.dirty = true;
    }

    /// The MIDI notes of a finished recording go into the project (`MockProject::addRecordedMidi`): one undo step.
    fn finish_midi_recording(&mut self) {
        let Some(m) = self.midi_recording.take() else {
            return;
        };
        if let Some(d) = self.devices.as_ref() {
            d.target.set_tap(None);
        }
        let done = m.finish(self.app.studio.view.playhead_beats);
        if self.app.manager.is_none() {
            return;
        }
        if done.takes.is_empty() {
            self.app.studio.status_message = "No MIDI was recorded.".into();
            return;
        }
        let beats = self.app.studio.view.playhead_beats;
        // one undo step for the whole MIDI recording
        let before = self.app.manager.as_ref().map(|m| m.revision());
        let added = self
            .app
            .edit_project(|p| yamaar_model::add_recorded_midi(p, &done.takes, done.from, done.to))
            .unwrap_or(0);
        if self.app.manager.as_ref().map(|m| m.revision()) != before {
            self.sync_edits();
            self.app.set_playhead(beats, false);
            self.app.studio.status_message = format!(
                "Recorded {added} MIDI {}.",
                if added == 1 { "note" } else { "notes" }
            );
        }
        self.dirty = true;
    }

    /// Every frame: stops a recording whose button went off and takes in what has been written.
    pub(super) fn drive_recording(&mut self) {
        if self.midi_recording.is_some() && !self.app.studio.header.recording {
            self.finish_midi_recording();
        }
        self.keep_to_the_chosen_input();
        let Some(rec) = self.recording.as_mut() else {
            return;
        };
        if !self.app.studio.header.recording {
            rec.stop();
        }
        if let Some(d) = self.devices.as_ref() {
            d.note_capture(d.input_channel_count(), rec.input_latency_frames());
        }
        let live = rec.live().map(|l| {
            (
                l.start_beats,
                l.beats_per_peak,
                l.visible_from,
                l.visible_to,
                l.peaks.into_iter().map(|(id, p)| (id as i64, p)).collect(),
            )
        });
        self.app.studio.set_live_recording(live);
        self.dirty = true;
        let Some(project) = self.app.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        let was_open = rec.capture().is_some();
        let done = rec.poll(project);
        let closed = was_open && rec.capture().is_none();
        if closed {
            // it may have been unplugged: known now, before anything tries to open it again
            if let Some(h) = self.devices.as_mut() {
                h.audio.poll();
            }
        }
        let Some(done) = done else {
            return;
        };
        self.recording = None;
        self.monitor.in_recording = false;
        self.monitor.after_recording = true;
        if let Some(e) = self.engine.as_ref() {
            e.set_free_run(false);
        }
        self.app.studio.set_live_recording(None);
        self.app.studio.header.recording = false;
        if self.app.manager.is_some() {
            let beats = self.app.studio.view.playhead_beats;
            // the whole recording is one undo step (the original pushes undo before it adds the takes)
            let added = self
                .app
                .edit_project(|p| {
                    let new = add_recorded_takes(p, &done.takes);
                    let of = |id: &i64| p.clips.iter().find(|c| c.id == *id);
                    let mut groups = new.iter().filter_map(of);
                    (new.len(), groups.find_map(yamaar_model::takes::group_of))
                })
                .unwrap_or((0, None));
            if added.0 > 0 {
                self.sync_edits();
                self.app.set_playhead(beats, false);
            }
            if let Some(group) = added.1 {
                // what was there before is kept: the takes are shown under the tracks, ready to be chosen from
                self.app.show_takes(group);
            }
        }
        self.app.studio.status_message = done.text;
        self.dirty = true;
    }
}
