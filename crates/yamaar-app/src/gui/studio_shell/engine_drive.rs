//! Keeps the audio engine in step with edits and drives it each frame.

use super::*;

impl StudioShell {
    /// Waits (5 s at most) until the renderer requested by the last edit has been built and handed to the audio thread.
    /// The GUI never needs this (edits reach the sound a moment later); tests that listen right after an edit do.
    pub fn settle_engine(&mut self) {
        if let Some(e) = self.engine.as_mut() {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while e.build_pending() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    /// Writes what the Studio shows into the project (the manager's) and gives the engine the project when its revision moved.
    pub(in crate::gui) fn sync_edits(&mut self) {
        if self.app.manager.is_none() {
            return;
        }
        self.app.sync_to_model();
        let Some(m) = self.app.manager.as_ref() else {
            return;
        };
        if m.revision() != self.engine_rev {
            self.engine_rev = m.revision();
            let p = m.project();
            if let Some(e) = self.engine.as_mut() {
                e.set_clock(yamaar_model::tempo::Clock::of(p));
                e.request_update(p);
            }
        }
    }

    pub(super) fn drive_engine(&mut self) {
        self.handle_plugin_requests();
        self.flush_param_sync();
        self.drive_plugin_manager();
        self.refresh_hosted_status();
        self.refresh_hosted_params();
        self.drive_settings();
        let names = self
            .devices
            .as_ref()
            .map_or_else(Vec::new, |d| d.input_channel_names());
        self.app.studio.input_channels = names.len();
        self.app.studio.input_channel_names = names;
        self.drive_project_requests();
        self.drive_preview();
        self.drive_audio_editor();
        self.drive_clip_waves();
        if let Some(e) = self.engine.as_mut() {
            let v = &self.app.studio.view;
            e.keep_loop(v.loop_on, v.loop_start, v.loop_end);
        }
        if self
            .app
            .requests
            .iter()
            .any(|r| matches!(r, yamaar_ui::app::TransportRequest::Record))
        {
            self.start_recording();
        }
        self.app
            .requests
            .retain(|r| !matches!(r, yamaar_ui::app::TransportRequest::Record));
        self.drive_recording();
        self.drive_monitoring();
        self.show_recordings_folder_if_asked();
        let Some(engine) = self.engine.as_mut() else {
            // without a sound device nothing plays: there is no change-over to wait for, and nothing to report
            self.app.reorder_under_way = false;
            return;
        };
        for r in self.app.requests.drain(..) {
            match (r, self.app.manager.as_ref().map(|m| m.project())) {
                (yamaar_ui::app::TransportRequest::PatternMode(id), Some(p)) => {
                    engine.set_pattern_mode(id, p);
                    // the old mode's stop is still fading out: do not copy its position into the playhead
                    self.engine_playing = false;
                    self.mode_settling = true;
                }
                (yamaar_ui::app::TransportRequest::PatternMode(_), None) => {}
                _ => {
                    if r == yamaar_ui::app::TransportRequest::Play {
                        self.mode_settling = false; // the user started playback: follow the engine again
                    }
                    engine.send(r)
                }
            }
        }
        let (pl, pr) = engine.take_peaks();
        let dt = self.last_meter.elapsed().as_secs_f32().min(0.25);
        self.last_meter = Instant::now();
        let (beats, playing) = engine.poll();
        // (also a move that came by undo or redo, or by dragging)
        if engine.take_reordered() && playing {
            self.app.reorder_under_way = true;
        }
        let preparing = engine.preparing_seconds();
        if preparing > 0.0 {
            let text = format!(
                "Preparing the new plug-in order... {} s",
                preparing.ceil() as u32
            );
            if self.app.studio.status_message != text {
                self.app.studio.status_message = text;
                self.dirty = true;
            }
        }
        // (only once the engine was handed the project with the move in it)
        if self.app.reorder_under_way
            && self.app.manager.as_ref().map(|m| m.revision()) == Some(self.engine_rev)
            && (engine.change_is_in_place() || !playing)
        {
            if playing {
                self.app.reorder_is_in_place();
                if let Some(caveat) = engine.reorder_caveat() {
                    let said = &mut self.app.studio.status_message;
                    said.push(' ');
                    said.push_str(caveat);
                }
            } else {
                // stopped meanwhile: nothing is playing, so nothing is said to be
                self.app.reorder_under_way = false;
                self.app.studio.status_message = "The plug-in order is changed.".into();
            }
            self.dirty = true;
        }
        for (is_error, text) in engine.take_plugin_notes() {
            // plug-in trouble must be visible in the window, not only in the terminal
            if is_error {
                self.app.studio.status_message = format!("Plug-in: {text}");
                self.dirty = true;
            }
        }
        if let Some(reg) = crate::plugins::existing() {
            // what is wrong now, not everything that ever was
            let now = reg.current_problems();
            let pm = &mut self.app.dashboard.plugins;
            if pm.host_problems != now {
                pm.host_problems = now;
                if let Some(h) = self.plugin_manager.as_mut() {
                    h.left_page(); // filled again when it is shown
                }
                self.dirty = true;
            }
            // a parameter moved here or in the plug-in's own window is a change of the project like any other
            if !self.app.has_unsaved_changes()
                && self.app.manager.is_some()
                && reg.has_unsaved_settings()
            {
                self.app.mark_unsaved_project();
                self.dirty = true;
            }
        }
        if engine.take_plugin_rebuild() {
            // a hosted plug-in changed its latency: rebuild so delay compensation follows
            if let Some(p) = self.app.manager.as_ref().map(|m| m.project()) {
                engine.update_project(p);
            }
        }
        if self.app.set_output_peaks(pl, pr, dt) {
            self.dirty = true;
        }
        engine.take_track_peaks(&mut self.track_peaks);
        if self.app.set_track_peaks(&self.track_peaks, dt) {
            self.dirty = true;
        }
        engine.take_fx_peaks(&mut self.fx_peaks);
        if self.app.set_fx_peaks(&self.fx_peaks, dt) {
            self.dirty = true;
        }
        engine.take_spectra(&mut self.spectra);
        if self.app.set_fx_spectra(&self.spectra) {
            self.dirty = true;
        }
        // the command queue is asynchronous: only follow the engine while it plays, or when it has just stopped
        if self.mode_settling {
            if !playing {
                self.mode_settling = false;
            }
        } else if self.app.studio.pattern_mode {
            // PAT: the engine plays the pattern loop; the song playhead stays where it is
            if (playing || self.engine_playing) && self.app.set_pattern_playing(playing) {
                self.dirty = true;
            }
            self.engine_playing = playing;
        } else if playing {
            self.engine_playing = true;
            if self.app.set_playhead(beats, true) {
                self.dirty = true;
            }
        } else if self.engine_playing {
            self.engine_playing = false;
            if self.app.set_playhead(beats, false) {
                self.dirty = true;
            }
        }
    }
}
