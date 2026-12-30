//! Pointer and keyboard input of the Studio app: wheel, drag, key, press and release dispatch.

use super::*;

impl StudioApp {
    /// Left mouse button pressed at logical `(x, y)`. Returns `true` when something changed (a repaint is needed).
    /// Mouse wheel over the track list / arrangement (`dy` in notches, positive = down). Returns true if it scrolled.
    pub fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        // a wheel movement dismisses the tip (JUCE `TooltipWindow`)
        self.tip_wheel();
        // the Render window is modal: the wheel scrolls its body and nothing underneath moves
        if self.render_modal() {
            return self.render_wheel(x, y, dy);
        }
        if self.screen == Screen::Dashboard {
            let (sc, ox, oy) = dashboard_surface();
            return self.dashboard_wheel(x / sc - ox, y / sc - oy, dy);
        }
        if self.screen == Screen::Studio && self.mixer_insert_wheel(x, y, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.strip_wheel(x, y, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.insert_wheel(x, y, dx, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.mixer_wheel(x, y, dx, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.audio_wheel(x, y, dx, dy) {
            return true;
        }
        if self.piano_wheel(x, y, dx, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.chain_wheel(x, y, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.plugin_wheel(x, y, dy) {
            return true;
        }
        if self.screen == Screen::Studio && self.rack_wheel(x, y, dx, dy) {
            return true;
        }
        if self.screen == Screen::Studio
            && x < crate::studio::side_w()
            && self.browser_wheel(x, y, dy)
        {
            return true;
        }
        if self.screen != Screen::Studio
            || !(144.0..=crate::studio::tab_y() - 5.0).contains(&y)
            || x < crate::studio::side_w()
        {
            return false;
        }
        // Ctrl / Cmd + wheel zooms the timeline around the middle of the view (up = in), as the original's handleWheel
        if self.ctrl {
            if dy == 0.0 {
                return false;
            }
            let before = self.studio.view.ppb;
            let factor = if dy < 0.0 { 1.12 } else { 1.0 / 1.12 };
            self.studio.zoom_h(factor);
            return (self.studio.view.ppb - before).abs() > f64::EPSILON;
        }
        let desired = self.studio.nav.scroll_y + dy * 36.0;
        let max = self.studio.max_scroll_y();
        let next = desired.clamp(0.0, max);
        let mut moved = (next - self.studio.nav.scroll_y).abs() > f32::EPSILON;
        self.studio.nav.scroll_y = next;
        if dx != 0.0 {
            let hmax = self.studio.max_scroll_x();
            let nx = (self.studio.view.scroll_x + dx as f64 * 60.0).clamp(0.0, hmax);
            moved |= (nx - self.studio.view.scroll_x).abs() > f64::EPSILON;
            self.studio.view.scroll_x = nx;
        }
        moved
    }

    /// Left button moved while held. Returns true when a repaint is needed.
    pub fn mouse_drag(&mut self, x: f32, y: f32) -> bool {
        if self.screen == Screen::Dashboard && self.dashboard.picker_drag.is_some() {
            let (sc, ox, oy) = dashboard_surface();
            return self.dashboard_picker_drag(x / sc - ox, y / sc - oy);
        }
        if self.slider_drag {
            return self.slider_drag_to(x);
        }
        let r = self.mouse_drag_inner(x, y);
        self.commit_gesture();
        self.refresh_history_flags();
        r
    }

    pub(super) fn mouse_drag_inner(&mut self, x: f32, y: f32) -> bool {
        let g = nav_geometry();
        match self.drag.clone() {
            Some(d @ (Drag::SideSplit { .. } | Drag::LowerSplit { .. })) => {
                self.splitter_drag(d, x, y);
                true
            }
            Some(Drag::H(x0, s0)) => {
                let travel = (g.hbar.w - 2.0 - self.studio.h_thumb_len()).max(1.0) as f64;
                let max = self.studio.max_scroll_x();
                self.studio.view.scroll_x = (s0 + (x - x0) as f64 / travel * max).clamp(0.0, max);
                true
            }
            Some(Drag::V(y0, s0)) => {
                let travel = (g.vbar.h - 2.0 - self.studio.v_thumb_len()).max(1.0);
                let max0 = self.studio.max_scroll_y();
                let desired = s0 + (y - y0) / travel * max0;
                let max = self.studio.max_scroll_y();
                self.studio.nav.scroll_y = desired.clamp(0.0, max);
                true
            }
            Some(Drag::NavZoomH {
                left,
                start_beat,
                end_beat,
                ppb0,
                edge0,
                x0,
                unit,
            }) => {
                let edge = edge0 + f64::from(x - x0) * unit;
                let v = crate::navzoom::zoom_from_handle(
                    left,
                    start_beat,
                    end_beat,
                    edge / ppb0,
                    f64::from(g.arr_w),
                );
                self.studio.view.ppb = v.ppb;
                self.studio.view.scroll_x = v.scroll.clamp(0.0, self.studio.max_scroll_x());
                true
            }
            Some(Drag::NavZoomV {
                top,
                start,
                end,
                zoom0,
                edge0,
                y0,
                unit,
            }) => {
                let edge = edge0 + f64::from(y - y0) * unit;
                let v = crate::navzoom::track_zoom_from_handle(
                    top,
                    start,
                    end,
                    edge / zoom0,
                    f64::from(self.studio.visible_list_h()),
                );
                self.studio.track_zoom = v.zoom as f32;
                self.studio.nav.scroll_y = (v.scroll as f32).clamp(0.0, self.studio.max_scroll_y());
                true
            }
            Some(Drag::Fader(i, fader)) => {
                let v = crate::mixer::fader_value_at(fader, y);
                if !self.typed_track(i, |track| yamaar_edit::Command::SetVolume {
                    track,
                    value: f64::from(v),
                }) {
                    self.studio.tracks[i].header.volume = v;
                }
                self.record_automation(i, crate::studio::AutoParam::Volume, v);
                true
            }
            Some(Drag::SendLevel(r, s, sl)) => self.send_level_drag(r, s, sl, x),
            Some(Drag::RulerScrub) => self.ruler_scrub(x),
            Some(Drag::Marker { .. }) => self.marker_drag(x),
            Some(Drag::Tempo { .. }) => self.tempo_drag(x),
            Some(Drag::Strip(d)) => self.strip_drag(d, x, y),
            Some(Drag::LoopEdge(end)) => self.loop_edge_drag(end, x),
            Some(Drag::Arr(d)) => self.arr_drag(&d, x, y),
            Some(Drag::Piano(d)) => self.piano_drag(&d, x, y),
            Some(Drag::AudioSel(d)) => self.audio_drag(d, x, y),
            Some(Drag::HeaderEdge(i, h0, y0)) => {
                self.studio.tracks[i].height = (h0 + (y - y0)).round().clamp(44.0, 200.0);
                true
            }
            Some(Drag::Graph) => self.mixer_graph_move(x, y),
            Some(Drag::FxKnob(t, s, p, x0, y0, v0)) => {
                self.fx_knob_drag(t, s, p, v0 + ((x - x0) - (y - y0)) / 220.0)
            }
            Some(Drag::EqNode(t, s, b, g)) => self.fx_eq_drag(t, s, b, g, x, y),
            Some(Drag::InsertFx(d)) => self.insert_fx_drag(d, x, y),
            Some(Drag::HostedParam(t, e, i, tr)) => {
                self.hosted_param_set(t, e, i, crate::hostparams::value_at(tr, x))
            }
            Some(d @ (Drag::RackPaint(..) | Drag::RackVel(..) | Drag::RackKnob(..))) => {
                self.rack_drag(&d, x, y)
            }
            Some(Drag::BrowserRow(k, x0, y0)) => self.browser_drag(k, x0, y0, x, y),
            Some(Drag::PatternChip(id, x0, y0)) => self.pattern_chip_drag(id, x0, y0, x, y),
            Some(Drag::SettingsStep { .. }) => false, // repeats in `tick`, not with the pointer
            Some(Drag::ActionButton(..)) => false, // the pressed look follows `hover_pos`, nothing to do here
            Some(Drag::SettingsSlider(ctl, r)) => self.settings_slider_drag(ctl, r, x),
            Some(Drag::Insert(d)) => self.insert_drag_move(d, x, y),
            Some(Drag::MixerScroll(grab)) => self.mixer_scroll_drag(grab, x),
            Some(Drag::Pan(i, x0, y0, p0)) => {
                let p = (p0 + ((x - x0) - (y - y0)) / 100.0).clamp(-1.0, 1.0);
                if !self.typed_track(i, |track| yamaar_edit::Command::SetPan {
                    track,
                    value: f64::from(p),
                }) {
                    self.studio.tracks[i].header.pan = p;
                }
                self.record_automation(i, crate::studio::AutoParam::Pan, p);
                true
            }
            Some(Drag::HeaderBpm {
                start,
                anchor_y,
                fine,
                part,
                moved,
            }) => {
                let dy = anchor_y - y;
                if !moved && !crate::studio::bpm_is_drag(0.0, dy) {
                    return true; // under the 4 px threshold: still a potential click, nothing to do yet
                }
                let (start, anchor_y, moved) = if !moved {
                    (self.header_bpm().unwrap_or(start), y, true) // the threshold just crossed: the drag starts counting from here, as the original resets its anchor
                } else {
                    (start, anchor_y, true)
                };
                let steps = crate::studio::bpm_steps_for(anchor_y - y);
                let v = crate::studio::bpm_drag_value(start, steps, part, fine);
                let c = self.header_tempo_command(v);
                let first = matches!(c, yamaar_edit::manager::ProjectCommand::SetTempo { .. });
                let _ = self.typed_in_gesture(c);
                if first {
                    self.studio.header.bpm = format!("{v:.2}");
                }
                self.refresh_song();
                self.drag = Some(Drag::HeaderBpm {
                    start,
                    anchor_y,
                    fine,
                    part,
                    moved,
                });
                true
            }
            Some(Drag::HeaderSig {
                start_num,
                start_den,
                anchor_y,
                den_mode,
                moved,
            }) => {
                let dy = anchor_y - y;
                if !moved && !crate::studio::bpm_is_drag(0.0, dy) {
                    return true;
                }
                let (start_num, start_den, anchor_y, moved) = if !moved {
                    (start_num, start_den, y, true)
                } else {
                    (start_num, start_den, anchor_y, true)
                };
                let steps = crate::studio::sig_steps_for(anchor_y - y);
                let num = if den_mode {
                    start_num
                } else {
                    crate::studio::sig_drag_numerator(start_num, steps)
                };
                let den = if den_mode {
                    crate::studio::sig_drag_denominator(start_den, steps)
                } else {
                    start_den
                };
                let _ =
                    self.typed_in_gesture(yamaar_edit::manager::ProjectCommand::SetTimeSignature {
                        numerator: num,
                        denominator: den,
                    });
                self.studio.header.signature = format!("{num}/{den}");
                self.studio.view.sig_num = num as i32;
                self.drag = Some(Drag::HeaderSig {
                    start_num,
                    start_den,
                    anchor_y,
                    den_mode,
                    moved,
                });
                true
            }
            None => false,
        }
    }

    /// The tempo the header shows.
    pub(super) fn header_bpm(&self) -> Option<f64> {
        let h = &self.studio.header;
        h.bpm_now.as_ref().unwrap_or(&h.bpm).parse().ok()
    }

    /// A click on the header's tempo: it is typed there, or, in a song whose tempo changes, for the piece at the playhead.
    fn start_bpm_edit(&mut self) {
        match self.tempo_piece() {
            Some(beat) => self.ask_tempo(beat),
            None => {
                self.bpm_edit = Some(self.studio.header.bpm.clone());
                self.studio.header.bpm.clear();
            }
        }
    }

    /// Key press. Returns true when something changed.
    pub fn key(&mut self, k: AppKey) -> bool {
        self.end_knob_gesture();
        if k == AppKey::Escape && self.cancel_midi_learn() {
            return true;
        }
        // A real release never arrives mid-key (the button is still down), but a still-armed, never-moved press on
        // the header BPM / SIGNATURE field behaves as if it had already been released as a plain click: typing
        // starts the same text edit it would after `mouse_up` (`BpmField`/`SigField`'s own click-to-edit, which this
        // keeps exactly as before the drag feature existed).
        match self.drag.take() {
            Some(Drag::HeaderBpm { moved: false, .. }) => {
                self.start_bpm_edit();
            }
            Some(Drag::HeaderSig { moved: false, .. }) => {
                self.sig_edit = Some(self.studio.header.signature.clone());
                self.studio.header.signature.clear();
            }
            other => self.drag = other,
        }
        // while a drag holds content or a control, the keys that would edit under it do nothing (they are not kept for
        // later); a held tempo / time-signature drag is ended instead and the key acts (`drag_guard`)
        if matches!(
            k,
            AppKey::Undo
                | AppKey::Redo
                | AppKey::Delete
                | AppKey::Backspace
                | AppKey::Cut
                | AppKey::Paste
                | AppKey::Duplicate
                | AppKey::Split
        ) && self.edit_blocked()
        {
            return false;
        }
        if self.info.is_some() {
            if matches!(k, AppKey::Escape | AppKey::Enter) {
                self.info = None;
            }
            return true;
        }
        if self.prompt.is_some() {
            return self.prompt_key(k);
        }
        if self.render_modal() {
            return self.render_window_key(k);
        }
        if self.studio.inserts.edit.is_some() {
            return self.insert_edit_key(k);
        }
        if self.studio.clip_bar.editing.is_some() {
            return self.clip_edit_key(k);
        }
        if self.studio.audioed.field.is_some() {
            return self.audio_field_key(k);
        }
        if self.studio.piano.field.is_some() {
            return self.piano_field_key(k);
        }
        if k == AppKey::Escape && self.studio.audioed.pop.take().is_some() {
            return true;
        }
        if let Some(r) = self.render_key(k) {
            return r;
        }
        if let Some(r) = self.browser_key(k) {
            return r;
        }
        if let Some(r) = self.mixer_graph_key(k) {
            return r;
        }
        if self.icon_panel.is_some() {
            if k == AppKey::Escape {
                self.icon_panel = None;
            }
            return true;
        }
        if self.sends_panel.is_some() && k == AppKey::Escape {
            self.sends_panel = None;
            return true;
        }
        if self.popup.is_some() && k == AppKey::Escape {
            self.popup = None;
            return true;
        }
        if self.plugin_settings_open() && self.dashboard.plugins.typing() {
            let pm = &mut self.dashboard.plugins;
            let handled = match k {
                AppKey::Backspace => pm.backspace(),
                AppKey::Enter => pm.enter(),
                AppKey::Escape => pm.escape(),
                _ => false,
            };
            self.sync_plugins_view();
            return handled;
        }
        if self.screen == Screen::Dashboard && self.dashboard.picker_hex_focus {
            // the hex field takes the typing; Enter applies it (and leaves on success), Escape cancels
            if k == AppKey::Backspace {
                self.dashboard.picker_hex.pop();
            }
            if k == AppKey::Enter {
                self.commit_picker_hex();
            }
            if k == AppKey::Escape {
                self.cancel_picker_hex();
            }
            return true;
        }
        if self.screen == Screen::Dashboard
            && (self.dashboard.sample_search_focus
                || self.dashboard.template_name_focus
                || self.dashboard.theme_name_focus)
        {
            // the Samples search, the template name or the theme name takes the typing; Enter and Escape leave it
            let field = if self.dashboard.sample_search_focus {
                &mut self.dashboard.sample_search
            } else if self.dashboard.theme_name_focus {
                &mut self.dashboard.theme_name
            } else {
                &mut self.dashboard.template_name
            };
            if k == AppKey::Backspace {
                field.pop();
                self.dashboard.sample_scroll = 0;
            }
            if matches!(k, AppKey::Enter | AppKey::Escape) {
                self.dashboard.sample_search_focus = false;
                self.dashboard.template_name_focus = false;
                self.dashboard.theme_name_focus = false;
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.search_focus {
            match k {
                AppKey::Backspace => {
                    self.dashboard.search.pop();
                }
                AppKey::Escape => {
                    self.dashboard.search.clear();
                    self.dashboard.search_focus = false;
                }
                AppKey::Enter if !crate::dashboard::recent_matches(&self.dashboard).is_empty() => {
                    self.dashboard.search_focus = false;
                    self.dashboard_action(crate::dashboard::DashAction::Recent(0));
                }
                _ => {}
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.page == crate::pluginmgr::PAGE {
            let pm = &mut self.dashboard.plugins;
            let handled = match k {
                AppKey::Backspace => pm.backspace(),
                AppKey::Enter => pm.enter(),
                AppKey::Escape if pm.typing() => pm.escape(),
                _ => false,
            };
            if handled {
                return true;
            }
        }
        if self.screen != Screen::Studio {
            // on the Dashboard the transport and editing keys do nothing; saving works, and Escape goes back
            match k {
                AppKey::Save => self.save_requested = true,
                // what the page has open is closed first
                AppKey::Escape if self.dashboard.theme_picker.is_some() => {
                    self.dashboard.theme_picker = None
                }
                AppKey::Escape if self.dashboard.template_delete_pending.is_some() => {
                    self.dashboard.template_delete_pending = None
                }
                AppKey::Escape => self.screen = Screen::Studio,
                _ => return false,
            }
            return true;
        }
        match k {
            AppKey::Undo if self.bpm_edit.is_none() => return self.undo(),
            AppKey::Redo if self.bpm_edit.is_none() => return self.redo(),
            AppKey::Split if self.bpm_edit.is_none() => return self.edit(Self::split_selected),
            AppKey::Duplicate if self.bpm_edit.is_none() => {
                return self.edit(Self::duplicate_selected)
            }
            AppKey::Copy if self.bpm_edit.is_none() => return self.copy_selected_clips(false),
            AppKey::Cut if self.bpm_edit.is_none() => return self.copy_selected_clips(true),
            AppKey::Paste if self.bpm_edit.is_none() => return self.paste_clips(),
            AppKey::Delete | AppKey::Backspace
                if self.bpm_edit.is_none() && self.studio.selected_auto.is_some() =>
            {
                return self.delete_selected_auto()
            }
            AppKey::Delete | AppKey::Backspace
                if self.bpm_edit.is_none()
                    && (self.studio.strip.as_ref()).is_some_and(|s| s.selected.is_some()) =>
            {
                return self.delete_strip_point()
            }
            AppKey::Delete if self.bpm_edit.is_none() => return self.delete_selected_clips(),
            AppKey::Save => {
                self.save_requested = true;
                return true;
            }
            AppKey::Home if self.bpm_edit.is_none() => {
                self.return_to_start();
                return true;
            }
            _ => {}
        }
        let st = &mut self.studio;
        if let Some(old) = self.bpm_edit.clone() {
            match k {
                AppKey::Char(c) if (c.is_ascii_digit() || c == '.') && st.header.bpm.len() < 6 => {
                    st.header.bpm.push(c);
                }
                AppKey::Backspace => {
                    st.header.bpm.pop();
                }
                AppKey::Enter => {
                    let typed = st.header.bpm.parse::<f64>();
                    match typed {
                        Ok(v) if (20.0..=300.0).contains(&v) => {
                            // the typed tempo is a project command (one undo step); the view keeps the old text until the
                            // project answers, so the mirror cannot write it as a step of its own first
                            st.header.bpm = old.clone();
                            self.bpm_edit = None; // the editor is over: the project's answer is shown in the box
                            let shown = format!("{v:.2}");
                            if !self.typed_setting(yamaar_edit::manager::ProjectCommand::SetTempo {
                                bpm: v,
                            }) {
                                self.studio.header.bpm = shown.clone();
                            }
                            if self.studio.header.bpm != old {
                                self.mark_dirty();
                            }
                        }
                        _ => st.header.bpm = old,
                    }
                    self.bpm_edit = None;
                    self.studio.refresh_position();
                }
                AppKey::Escape => {
                    st.header.bpm = old;
                    self.bpm_edit = None;
                }
                _ => return false,
            }
            return true;
        }
        if let Some(old) = self.sig_edit.clone() {
            match k {
                AppKey::Char(c)
                    if (c.is_ascii_digit() || c == '/') && st.header.signature.len() < 6 =>
                {
                    st.header.signature.push(c);
                }
                AppKey::Backspace => {
                    st.header.signature.pop();
                }
                AppKey::Enter => {
                    let typed = crate::studio::parse_signature_entry(&st.header.signature);
                    match typed {
                        Some((num, den)) => {
                            // same pattern as the BPM editor: the typed signature is a project command (one undo step); the
                            // view keeps the old text until the project answers, so the mirror does not write it twice
                            st.header.signature = old.clone();
                            self.sig_edit = None;
                            let shown = format!("{num}/{den}");
                            if !self.typed_setting(
                                yamaar_edit::manager::ProjectCommand::SetTimeSignature {
                                    numerator: num,
                                    denominator: den,
                                },
                            ) {
                                self.studio.header.signature = shown.clone();
                            }
                            if self.studio.header.signature != old {
                                self.mark_dirty();
                            }
                        }
                        None => st.header.signature = old,
                    }
                    self.sig_edit = None;
                    self.studio.refresh_position();
                }
                AppKey::Escape => {
                    st.header.signature = old;
                    self.sig_edit = None;
                }
                _ => return false,
            }
            return true;
        }
        if k == AppKey::Space {
            self.toggle_play();
            return true;
        }
        false
    }

    /// The engine reports the audible position; `playing` mirrors its transport state.
    /// Feeds the real output peaks (linear, since the last call) into the Master meter: instant attack, 24 dB/s fall,
    /// peak hold falling at 6 dB/s, clip lamp lit by a peak of 1.0 or more until playback starts again. True if it changed.
    /// Moves the playhead to the start of the song (the |< button and the Home key).
    pub(super) fn return_to_start(&mut self) {
        if self.studio.pattern_mode {
            return; // PAT: the song position is not touched
        }
        self.studio.view.playhead_beats = 0.0;
        self.requests.push(TransportRequest::Seek(0.0));
    }

    /// Whether the icon picker is open.
    pub fn icon_panel_open(&self) -> bool {
        self.icon_panel.is_some()
    }

    pub fn mouse_up(&mut self) {
        self.mouse_up_at(None);
    }

    /// Button released at `(x, y)` (the legacy lane drag needs the drop position).
    pub fn mouse_up_at(&mut self, at: Option<(f32, f32)>) {
        self.slider_drag = false;
        self.dashboard.picker_drag = None;
        self.notes_release();
        let value_drag = self.drag_sets_values();
        if matches!(
            self.drag,
            Some(Drag::SideSplit { .. } | Drag::LowerSplit { .. })
        ) {
            // a splitter's size is saved when it is let go, as JUCE's `saveBrowserWidth`
            self.drag = None;
            self.prefs_changed = true;
        }
        match self.drag.take() {
            Some(Drag::HeaderBpm { moved, .. }) => {
                if moved {
                    // the drag already applied the value live, on every tick (`HeaderBar::onDrag`, matching JUCE: only
                    // the status message is deferred to release). Neither `header.bpm` nor `view.sig_num` is part of
                    // `Mix` (tracks/clips/rack/inserts), so `commit_gesture`'s Mix-diff never sees a change here and
                    // never cuts the step itself: the whole drag is closed into one step by hand, right here.
                    self.close_header_gesture();
                    self.studio.status_message = {
                        let h = &self.studio.header;
                        format!("Tempo {} BPM.", h.bpm_now.as_ref().unwrap_or(&h.bpm))
                    };
                } else {
                    // a press that never moved is a click, not a drag: start text-editing, exactly as before this change.
                    self.start_bpm_edit();
                }
            }
            Some(Drag::HeaderSig { moved, .. }) => {
                if moved {
                    self.close_header_gesture();
                    self.studio.status_message =
                        format!("Time signature {}.", self.studio.header.signature);
                } else {
                    self.sig_edit = Some(self.studio.header.signature.clone());
                    self.studio.header.signature.clear();
                }
            }
            Some(Drag::SettingsSlider(..)) => self.settings_slider_release(),
            Some(Drag::Graph) => self.mixer_graph_release(at),
            Some(Drag::Marker {
                id, beat0, moved, ..
            }) => self.marker_release(id, beat0, moved),
            Some(Drag::Tempo {
                from, to, moved, ..
            }) => self.tempo_release(from, to, moved),
            Some(Drag::Strip(d)) => self.strip_release(d, at),
            Some(Drag::Insert(d)) => self.insert_release(d, at),
            Some(Drag::Arr(d)) => self.arr_release(&d),
            Some(Drag::Piano(d)) => self.piano_release(&d),
            Some(Drag::AudioSel(d)) => self.audio_release(&d),
            Some(Drag::BrowserRow(k, ..)) => {
                if let Some((x, y)) = at {
                    self.gesture = None;
                    self.browser_drop(k, x, y);
                } else {
                    self.studio.browser.drag = None;
                    self.drop_hint = None;
                }
            }
            Some(Drag::PatternChip(id, ..)) => {
                // a press that never moved 6 px was a click, not a drag
                let started = self.pattern_ghost.take().is_some();
                if let (true, Some((x, y))) = (started, at) {
                    self.gesture = None;
                    self.pattern_chip_drop(id, x, y);
                }
            }
            // release-inside commits the action exactly once; release-outside (including a position-less
            // release) cancels it — either way `action_press` below clears so nothing stays stuck pressed
            Some(Drag::ActionButton(i, r)) if at.is_some_and(|(x, y)| hit(r, x, y)) => {
                self.fire_action_button(i);
            }
            Some(Drag::ActionButton(..)) => {}
            _ => {}
        }
        self.studio.action_press = None;
        self.studio.toolbar_press = None;
        self.drag = None;
        self.finish_drag_writes();
        if value_drag && self.gesture.as_ref().is_some_and(|(_, pushed)| *pushed) {
            self.finish_value_drag();
        }
        self.gesture = None;
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.tip_hide();
        self.end_knob_gesture();
        // a drag whose release never came ends here; what it last did still belongs to its own step
        self.release_abandoned_drag();
        self.finish_drag_writes();
        // the Render window is modal: an open dropdown (drawn on top of it) gets the press first, then the window
        if self.render_modal() {
            if self.popup.is_some() {
                return self.popup_click(x, y).unwrap_or(true);
            }
            return self.render_window_press(x, y);
        }
        if let Some(r) = self.info_click(x, y) {
            return r;
        }
        if let Some(r) = self.prompt_click(x, y) {
            return r;
        }
        if let Some(r) = self.mixer_graph_click(x, y) {
            return r;
        }
        if let Some(r) = self.icon_panel_click(x, y) {
            return r;
        }
        // A fast second press, in place, while an Insert selector's own click menu is open: the selector's single
        // click already opened this menu on the first press's release (`insert_release` -> `open_selector_menu`), so
        // a genuine double click on the selector always arrives as "menu open, then an immediate repeat press" rather
        // than reaching the generic double-click dispatch below. Recognising it here, before the press would
        // otherwise just interact with that menu, opens the "type a number" box directly instead (the original's
        // `InsertSelector::mouseDown` checks the click count itself, ahead of anything the previous mouseUp did).
        if let Some(PopupKind::InsertPick(t)) = self.popup.as_ref().map(|p| p.kind) {
            let dbl = self.last_click.is_some_and(|(time, lx, ly)| {
                self.clock - time < 0.4 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0
            });
            if dbl {
                self.start_insert_type(t);
                self.last_click = None;
                return true;
            }
        }
        if let Some(r) = self.popup_click(x, y) {
            return r;
        }
        // the Notes panel covers the arrangement area: a press on it never reaches what lies underneath
        if self.studio.notes.open && self.screen == Screen::Studio {
            let g = self.notes_geometry();
            if hit(g.panel, x, y) || hit(g.splitter, x, y) {
                return true;
            }
        }
        if let Some(r) = self.sends_panel_click(x, y) {
            return r;
        }
        let dbl = self.last_click.is_some_and(|(t, lx, ly)| {
            self.clock - t < 0.4 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0
        });
        // the splitters come after the overlays above (popups, Notes, Sends), which keep their own presses, and before
        // the sidebar and the arrangement, which must not take the gutter or the editor panel's top edge
        if self.splitter_down(x, y) {
            return true;
        }
        if let Some(r) = self.sidebar_click(x, y) {
            return r;
        }
        if let Some(r) = self.browser_click(x, y) {
            self.last_click = if dbl { None } else { Some((self.clock, x, y)) };
            if dbl && self.browser_double_click(x, y) {
                self.drag = None;
                return true;
            }
            return r;
        }
        if self.studio.clip_bar.editing.is_some() {
            let rects = crate::clipbar::field_rects(Rect::new(
                crate::studio::side_w(),
                88.0,
                crate::studio::vw() - crate::studio::side_w(),
                32.0,
            ));
            if !rects.iter().any(|r| hit(*r, x, y)) {
                self.finish_clip_edit(true); // focus moves away: the edit is committed
            }
        }
        // pressing anywhere ends a number typed into an Insert selector (the focus moves away: it is committed)
        self.insert_edit_finish(true);
        // (a button press whose release never arrived must not make this press drop its gesture below)
        self.studio.toolbar_press = None;
        self.gesture = Some((self.mix(), false));
        let r = match self.screen {
            Screen::Studio => {
                self.piano_down(x, y) || self.audio_down(x, y) || self.studio_click(x, y)
            }
            Screen::Dashboard => {
                let (sc, ox, oy) = dashboard_surface();
                let took = self.dashboard_click(x / sc - ox, y / sc - oy);
                // a list opened by the page is placed in the page's coordinates; it is drawn and pressed in the window's
                if let Some(p) = self.popup.as_mut() {
                    let r = &mut p.rect;
                    (r.x, r.y, r.w) = ((r.x + ox) * sc, (r.y + oy) * sc, r.w * sc);
                    r.y = r.y.min(crate::studio::vh() - r.h).max(0.0);
                }
                took
            }
        };
        self.commit_gesture();
        // no toolbar press starts a drag that edits: left open, the gesture makes the next write-back copy the whole project
        if self.studio.toolbar_press.is_some() {
            self.gesture = None;
        }
        self.refresh_history_flags();
        // two presses close together in time and place make a double click
        let double = self.last_click.is_some_and(|(t, lx, ly)| {
            self.clock - t < 0.4 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0
        });
        self.last_click = if double {
            None
        } else {
            Some((self.clock, x, y))
        };
        if double && self.screen == Screen::Studio {
            return self.double_click(x, y) || r;
        }
        // a double-click on a Plugin Manager row adds that plugin (JUCE: the list's double-click activates the row)
        if double
            && self.screen == Screen::Dashboard
            && self.dashboard.page == crate::pluginmgr::PAGE
        {
            let (sc, ox, oy) = dashboard_surface();
            let y = y / sc - oy + crate::dashboard::scroll_of(&self.dashboard);
            if self.dashboard.plugins.activate(x / sc - ox, y) {
                return true;
            }
        }
        r
    }
}
