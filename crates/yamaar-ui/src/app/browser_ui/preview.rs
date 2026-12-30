//! The browser's preview player and adding the selected row to a track.

use super::*;

impl StudioApp {
    /// Stops the preview at once (the Browser's Stop and the Dashboard's Stop).
    pub(in crate::app) fn stop_preview(&mut self) {
        let p = &mut self.studio.browser.player;
        p.state = PlayerState::Idle;
        p.progress = 0.0;
        self.preview_requests.push(PreviewRequest::Stop);
    }

    pub(in crate::app) fn start_preview(&mut self, key: &str) {
        let secs = self.with_source(|s| s.audio_seconds(key)).unwrap_or(0.0);
        let p = &mut self.studio.browser.player;
        p.file = key.to_string();
        p.seconds = secs;
        p.progress = 0.0;
        p.message.clear();
        p.state = PlayerState::Playing;
        self.preview_requests
            .push(PreviewRequest::Play(key.to_string()));
    }

    pub(super) fn player_click(&mut self, lay: &BrowserLayout, x: f32, y: f32) -> Option<bool> {
        if matches!(self.studio.browser.open, Some(2) | Some(3)) {
            if !hit(lay.player, x, y) {
                return None;
            }
            self.add_selected_row_to_track();
            return Some(true);
        }
        // the expand / collapse toggle works in both states
        if hit(crate::browser::player_toggle(lay.player), x, y) {
            return Some(self.toggle_player_expanded());
        }
        let (play, stop, lp, vol) = self.player_controls(lay);
        if hit(play, x, y) {
            let st = self.studio.browser.player.state;
            let file = self.studio.browser.player.file.clone();
            match st {
                PlayerState::Playing => {
                    self.studio.browser.player.state = PlayerState::Paused;
                    self.preview_requests.push(PreviewRequest::Pause);
                }
                PlayerState::Paused => {
                    self.studio.browser.player.state = PlayerState::Playing;
                    self.preview_requests.push(PreviewRequest::Resume);
                }
                PlayerState::Idle => {
                    let sel = self
                        .studio
                        .browser
                        .selected
                        .and_then(|k| self.studio.browser.rows.get(k))
                        .filter(|r| r.is_audio())
                        .map(|r| r.key.clone());
                    match sel.or(Some(file).filter(|f| !f.is_empty())) {
                        Some(k) => self.start_preview(&k),
                        None => {
                            self.studio.browser.player.message = "Select a sample first.".into()
                        }
                    }
                }
            }
            return Some(true);
        }
        if hit(stop, x, y) {
            self.stop_preview();
            return Some(true);
        }
        if hit(lp, x, y) {
            let p = &mut self.studio.browser.player;
            p.looping = !p.looping;
            let on = p.looping;
            self.preview_requests.push(PreviewRequest::Loop(on));
            return Some(true);
        }
        if hit(vol, x, y) {
            self.slider_drag = true;
            self.set_volume_at(vol, x);
            return Some(true);
        }
        None
    }

    /// Play, Stop, Loop and the volume slider of the card as it is drawn (compact or expanded).
    pub(in crate::app) fn player_controls(&self, lay: &BrowserLayout) -> (Rect, Rect, Rect, Rect) {
        if self.studio.browser.player.expanded {
            crate::browser::player_buttons_ex(lay.player)
        } else {
            let c = crate::browser::player_compact(lay.player);
            (c.play, c.stop, c.looping, c.volume)
        }
    }

    /// Expands or collapses the Preview Player. The tree keeps its scroll inside its new height.
    pub(in crate::app) fn toggle_player_expanded(&mut self) -> bool {
        let p = &mut self.studio.browser.player;
        p.expanded = !p.expanded;
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        let view_h = lay.list.map_or(0.0, |l| l.h);
        let max = self.studio.browser.max_scroll(view_h);
        self.studio.browser.scroll = self.studio.browser.scroll.clamp(0.0, max);
        true
    }

    /// "Add to selected track" of the Instruments and Effects pages: the selected row goes on the selected track.
    pub(in crate::app) fn add_selected_row_to_track(&mut self) {
        let it = self
            .studio
            .browser
            .selected
            .and_then(|k| self.studio.browser.rows.get(k))
            .cloned();
        match it {
            Some(it) if it.kind == "plugin" => {
                let key = it.key.clone();
                self.add_plugin_row_to_selected(&key);
            }
            Some(it) if it.kind == "builtin" => self.add_insert_to_selected(&it),
            _ => {
                self.studio.status_message =
                    "Select an instrument or effect in the list first.".into()
            }
        }
    }

    pub(super) fn set_volume_at(&mut self, vol: Rect, x: f32) {
        let v = ((x - (vol.x + 2.0)) / crate::sidebar::LOOP_SPAN).clamp(0.0, 1.0);
        self.studio.browser.player.volume = v;
        self.preview_requests.push(PreviewRequest::Volume(v));
    }

    /// Pointer moved with the volume slider held.
    pub(in crate::app) fn slider_drag_to(&mut self, x: f32) -> bool {
        if !self.slider_drag {
            return false;
        }
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        let (_, _, _, vol) = self.player_controls(&lay);
        self.set_volume_at(vol, x);
        true
    }

    /// The host reports the preview: state, progress 0..1.
    pub fn set_preview_state(&mut self, state: PlayerState, progress: f32) -> bool {
        let p = &mut self.studio.browser.player;
        let changed = p.state != state || (p.progress - progress).abs() > 0.004;
        p.state = state;
        p.progress = progress;
        changed
    }

    /// The decoded waveform for `file` arrived (or failed). Ignored when the card has moved on to another sample.
    pub fn set_waveform(&mut self, file: &str, res: Result<Vec<(f32, f32)>, String>) -> bool {
        let p = &mut self.studio.browser.player;
        if p.file != file {
            return false;
        }
        p.peaks_file = file.to_string();
        match res {
            Ok(v) => {
                p.peaks = v;
                p.peaks_note.clear();
            }
            Err(e) => {
                p.peaks.clear();
                p.peaks_note = e;
            }
        }
        true
    }

    /// Forget the waveform (a different sample was chosen; the new one is decoded in the background).
    pub fn clear_waveform(&mut self) {
        let p = &mut self.studio.browser.player;
        p.peaks.clear();
        p.peaks_file.clear();
        p.peaks_note = "decoding…".into();
    }

    /// The host could not play the file (message goes on the player card).
    pub fn set_preview_message(&mut self, msg: &str) {
        let p = &mut self.studio.browser.player;
        p.message = msg.to_string();
        p.state = PlayerState::Idle;
    }

    pub(super) fn settings_click(&mut self, l: Rect, x: f32, y: f32) -> bool {
        let sl = SettingsLayout::new(l);
        if hit(sl.field, x, y) {
            self.studio.browser.path_focus = true;
            return true;
        }
        let path = self.studio.browser.path_text.trim().to_string();
        for (btn, files) in [(sl.add_samples, false), (sl.add_files, true)] {
            if hit(btn, x, y) {
                self.studio.browser.forget_search_index();
                let r = self.with_source(|s| s.add_folder(&path, files));
                match r {
                    Ok(m) => {
                        self.studio.status_message = m;
                        self.studio.browser.path_text.clear();
                    }
                    Err(e) => self.studio.status_message = e,
                }
                self.refresh_browser();
                return true;
            }
        }
        if hit(sl.remove, x, y) {
            if let Some((p, files)) = self
                .studio
                .browser
                .folder_sel
                .and_then(|k| self.studio.browser.folders.get(k))
                .cloned()
            {
                self.studio.browser.forget_search_index();
                self.with_source(|s| s.remove_folder(&p, files));
                self.studio.browser.folder_sel = None;
                self.refresh_browser();
            }
            return true;
        }
        if let Some(k) = sl.row_at(self.studio.browser.folders.len(), x, y) {
            self.studio.browser.folder_sel = Some(k);
        }
        true
    }
}
