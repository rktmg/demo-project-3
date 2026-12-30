//! Clicks on the transport, the mixer strips and the ruler (scrub, loop edges).

use super::*;

impl StudioApp {
    /// Transport buttons in the header (y 9..43): returns true when one was hit.
    pub(super) fn transport_click(&mut self, x: f32, y: f32) -> bool {
        let small = |bx: f32| hit(Rect::new(bx, 10.0, 30.0, 32.0), x, y);
        if small(220.0) {
            self.project_requests
                .push(crate::browser::ProjectRequest::BrowseOpen);
            return true;
        }
        if small(254.0) {
            self.save_requested = true;
            return true;
        }
        if small(288.0) && self.studio.header.can_undo {
            return self.undo();
        }
        if small(322.0) && self.studio.header.can_redo {
            return self.redo();
        }
        if hit(Rect::new(366.0, 9.0, 34.0, 34.0), x, y) {
            self.return_to_start();
            self.studio.refresh_position();
            return true;
        }
        let big = |bx: f32| hit(Rect::new(bx, 9.0, 34.0, 34.0), x, y);
        let small = |bx: f32| hit(Rect::new(bx, 10.0, 30.0, 32.0), x, y);
        if big(404.0) {
            self.toggle_play();
            return true;
        }
        let st = &mut self.studio;
        if big(442.0) {
            st.header.playing = false;
            st.header.recording = false;
            self.requests.push(TransportRequest::Pause);
        } else if big(480.0) {
            st.header.playing = false;
            st.header.recording = false;
            if !st.pattern_mode {
                st.view.playhead_beats = 0.0; // PAT: Stop stops the pattern; the song stays where it is
            }
            self.requests.push(TransportRequest::Stop);
        } else if big(518.0) && st.pattern_mode {
            st.status_message = "Turn PAT off (Beat Station) to record.".into();
        } else if big(518.0) {
            st.header.recording = !st.header.recording;
            if st.header.recording {
                // the recording starts first, then the transport rolls (the host stops it again when `recording` goes off)
                self.requests.push(TransportRequest::Record);
                if !st.header.playing {
                    st.header.playing = true;
                    self.requests.push(TransportRequest::Play);
                }
            }
        } else if small(954.0) {
            st.header.loop_on = !st.header.loop_on;
            st.view.loop_on = st.header.loop_on;
            self.requests.push(TransportRequest::Loop {
                on: st.header.loop_on,
                start: st.view.loop_start,
                end: st.view.loop_end,
            });
        } else if small(988.0) {
            let on = !st.header.metronome_on;
            if !self.typed_setting(yamaar_edit::manager::ProjectCommand::SetMetronome { on }) {
                self.studio.header.metronome_on = on;
            }
            self.studio.refresh_position();
            return true;
        } else if small(1022.0) {
            st.header.follow_on = !st.header.follow_on;
        } else if small(1056.0) {
            st.header.auto_read = !st.header.auto_read;
        } else if small(1090.0) {
            // (the status text is set on the studio state; `st` is not used again on this path)
            let on = !st.header.auto_write;
            st.header.auto_write = on;
            automation_write::switched(st, &mut self.auto_takes, on);
            if !on {
                self.insert_auto_takes.clear();
            }
        } else if crate::header::preroll_button(crate::studio::vw()).is_some_and(|r| hit(r, x, y)) {
            st.header.preroll_on = !st.header.preroll_on;
        } else {
            return false;
        }
        st.refresh_position();
        true
    }

    /// Mixer page: strips (select, R/M/S, fader, pan) and the Master strip.
    /// The mixer strip under the point: (track index, strip x, strip width, its state, the mixer area).
    pub(super) fn mixer_strip_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(usize, f32, f32, crate::mixer::StripState, Rect)> {
        use crate::mixer::{MASTER_GAP, MASTER_W, STRIP_W};
        let area = Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        );
        if self.studio.open_page != 0 || !hit(area, x, y) {
            return None;
        }
        let (strips, master) = crate::studio::mixer_strips(&self.studio);
        let mx = area.x + area.w - MASTER_W;
        let n = self.studio.tracks.len();
        let has_master = matches!(
            self.studio.tracks.last().map(|t| t.kind),
            Some(crate::arrangement::RowKind::Master)
        );
        if has_master && x >= mx {
            return Some((n - 1, mx, MASTER_W, master, area));
        }
        // the Insert view has no track strips (its Inserts are handled by `insert_click`)
        if x >= mx - MASTER_GAP || self.studio.all_inserts {
            return None;
        }
        let i = ((x - area.x) / STRIP_W) as usize;
        let vis = crate::insert_mixer::visible_count(area.w) as usize;
        let first = self.studio.mixer_scroll_clamped(vis);
        let row = *self.studio.strip_rows().get(first + i)?;
        let s = strips.get(i)?.clone();
        Some((row, area.x + i as f32 * STRIP_W, STRIP_W, s, area))
    }

    /// The mouse wheel over the insert rows of a mixer strip whose chain is longer than its three rows scrolls the rows (and
    /// leaves the fader alone). True if the wheel was used (also at the end of the chain, so the page does not scroll).
    pub fn mixer_insert_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let Some((idx, _, _, _, area)) = self.mixer_strip_at(x, y) else {
            return false;
        };
        let t = &self.studio.tracks[idx];
        let count = t.lane.inserts.len();
        if count <= crate::mixer::SLOT_COUNT || !crate::mixer::on_insert_rows(y - area.y) {
            return false;
        }
        let id = t.id;
        let cur = self.studio.insert_first(id, count);
        let next = if dy > 0.0 {
            (cur + 1).min(crate::mixer::max_insert_first(count))
        } else {
            cur.saturating_sub(1)
        };
        self.studio.insert_scroll.insert(id, next);
        true
    }

    /// The mouse wheel over the Studio Mixer's strips scrolls them sideways (the Inserts view's wheel,
    /// `insert_wheel`, is separate — `StudioState::mixer_scroll` is its own, independent position). True if used.
    pub fn mixer_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        use crate::mixer::{MASTER_GAP, MASTER_W};
        let area = Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        );
        if self.studio.all_inserts || self.studio.open_page != 0 || !hit(area, x, y) {
            return false;
        }
        if x >= area.x + area.w - MASTER_W - MASTER_GAP {
            return false;
        }
        let step = if dx != 0.0 { dx } else { dy };
        if step == 0.0 {
            return false;
        }
        let vis = crate::insert_mixer::visible_count(area.w) as usize;
        let first = self.studio.mixer_scroll_clamped(vis);
        let moved = if step > 0.0 {
            (first + 1).min(self.studio.strip_count().saturating_sub(vis))
        } else {
            first.saturating_sub(1)
        };
        self.studio.mixer_scroll = moved;
        true
    }

    /// A drag of the Studio Mixer's own scroll-bar thumb (`Drag::MixerScroll`), `grab` the x offset of the original
    /// press inside the thumb.
    pub(super) fn mixer_scroll_drag(&mut self, grab: f32, x: f32) -> bool {
        use crate::mixer::{MASTER_GAP, MASTER_W};
        let area = Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        );
        let vis = crate::insert_mixer::visible_count(area.w) as usize;
        let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
        let first = self
            .studio
            .mixer_first_for_thumb(x - area.x - 1.0 - grab, track_w, vis);
        self.studio.mixer_scroll = first.min(self.studio.strip_count().saturating_sub(vis));
        true
    }

    pub(super) fn mixer_click(&mut self, x: f32, y: f32) -> bool {
        use crate::mixer::{fader_value_at, strip_geometry, MASTER_GAP, MASTER_W, SCROLL_H};
        // the scroll bar under the strips (shown whenever there are more Studio tracks than fit, same bar the Inserts view
        // uses — `tracklist`/`mixer` share one painter; only the backing scroll position differs)
        {
            let area = Rect::new(
                crate::studio::side_w(),
                crate::studio::mixer_y(),
                crate::studio::vw() - crate::studio::side_w(),
                crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
            );
            if !self.studio.all_inserts && self.studio.open_page == 0 && hit(area, x, y) {
                let vis = crate::insert_mixer::visible_count(area.w) as usize;
                if vis < self.studio.strip_count() {
                    let bar_y = area.y + area.h - SCROLL_H;
                    let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
                    if y >= bar_y && x < area.x + track_w + 2.0 {
                        let (tx, tw) = self.studio.mixer_thumb(track_w, vis);
                        let thumb_x = area.x + 1.0 + tx;
                        if x >= thumb_x && x < thumb_x + tw {
                            self.drag = Some(Drag::MixerScroll(x - thumb_x));
                        } else {
                            // a press on the bar outside the thumb moves the view one page toward it
                            let page = (vis - 1).max(1);
                            let first = self.studio.mixer_scroll_clamped(vis);
                            let next = if x < thumb_x {
                                first.saturating_sub(page)
                            } else {
                                (first + page).min(self.studio.strip_count().saturating_sub(vis))
                            };
                            self.studio.mixer_scroll = next;
                        }
                        return true;
                    }
                }
            }
        }
        let Some((idx, sx, sw, s, area)) = self.mixer_strip_at(x, y) else {
            return false;
        };
        let s = &s;
        let g = strip_geometry(sw, area.h, s);
        let (lx, ly) = (x - sx, y - area.y);
        if g.input.is_some_and(|r| hit(r, lx, ly))
            && self.studio.tracks[idx].kind == crate::arrangement::RowKind::Audio
        {
            self.open_input_menu(idx, x, y);
            return true;
        }
        if !s.master
            && (crate::mixer::EFFECTS_BOTTOM..crate::mixer::EFFECTS_BOTTOM + crate::mixer::SENDS_H)
                .contains(&ly)
        {
            for (k, t) in self.studio.tracks.iter_mut().enumerate() {
                t.header.selected = k == idx;
            }
            self.studio.selected_track_name = self.studio.tracks[idx].header.name.clone();
            self.open_sends(idx, sx, sw);
            return true;
        }
        if g.output.is_some_and(|r| hit(r, lx, ly)) {
            self.open_output_menu(idx, x, y);
            return true;
        }
        let tr = &mut self.studio.tracks[idx];
        if let Some(r) = g.arm {
            if hit(r, lx, ly) {
                // a frozen track plays its rendered clip: recording into it is refused (arming is, disarming is not)
                if tr.lane.frozen.is_some() && !tr.header.armed {
                    let name = tr.header.name.clone();
                    self.studio.status_message = frozen_message(&name);
                    return true;
                }
                let on = !tr.header.armed;
                if !self.typed_track(idx, |track| yamaar_edit::Command::SetArm {
                    track,
                    value: on,
                }) {
                    self.studio.tracks[idx].header.armed = on;
                }
                return true;
            }
        }
        if hit(g.mute, lx, ly) {
            let on = !tr.header.mute;
            if !self.typed_track(idx, |track| yamaar_edit::Command::SetMute {
                track,
                value: on,
            }) {
                self.studio.tracks[idx].header.mute = on;
            }
            return true;
        }
        if hit(g.solo, lx, ly) {
            let on = !tr.header.solo;
            if !self.typed_track(idx, |track| yamaar_edit::Command::SetSolo {
                track,
                value: on,
            }) {
                self.studio.tracks[idx].header.solo = on;
            }
            return true;
        }
        let fader_abs = Rect::new(sx + g.fader.x, area.y + g.fader.y, g.fader.w, g.fader.h);
        if hit(fader_abs, x, y) {
            let v = fader_value_at(fader_abs, y);
            if !self.typed_track(idx, |track| yamaar_edit::Command::SetVolume {
                track,
                value: f64::from(v),
            }) {
                self.studio.tracks[idx].header.volume = v;
            }
            self.drag = Some(Drag::Fader(idx, fader_abs));
            self.record_automation(idx, crate::studio::AutoParam::Volume, v);
            return true;
        }
        if hit(g.pan, lx, ly) {
            self.drag = Some(Drag::Pan(idx, x, y, tr.header.pan));
            return true;
        }
        for (k, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = k == idx;
        }
        self.studio.selected_track_name = self.studio.tracks[idx].header.name.clone();
        true
    }

    /// The ruler above the arrangement: x origin, y, width and height of its hit area.
    pub(super) fn ruler_rect() -> Rect {
        let g = nav_geometry();
        Rect::new(g.hbar.x, 120.0, g.hbar.w, 24.0)
    }

    /// Beat under window x on the ruler, never before 0.
    pub(super) fn ruler_beat(&self, x: f32) -> f64 {
        let o = Self::ruler_rect().x;
        (((x - o) as f64 + self.studio.view.scroll_x) / self.studio.view.ppb).max(0.0)
    }

    /// Moves the playhead to the (snapped) beat under `x` and tells the engine. PAT mode keeps the song position.
    pub(super) fn ruler_scrub(&mut self, x: f32) -> bool {
        if self.studio.pattern_mode {
            return false;
        }
        let b = self.studio.snap(self.ruler_beat(x)).max(0.0);
        if (b - self.studio.view.playhead_beats).abs() < 1e-9 {
            return false;
        }
        self.studio.view.playhead_beats = b;
        self.studio.refresh_position();
        self.requests.push(TransportRequest::Seek(b));
        true
    }

    /// Moves one edge of the loop range to the (snapped) beat under `x`, keeping at least one snap step (or 1/4 beat) of range.
    pub(super) fn loop_edge_drag(&mut self, end: bool, x: f32) -> bool {
        let min = self.studio.snap_beats().max(0.25);
        let b = self.studio.snap(self.ruler_beat(x)).max(0.0);
        let v = &mut self.studio.view;
        let (s0, e0) = (v.loop_start, v.loop_end);
        if end {
            v.loop_end = b.max(v.loop_start + min);
        } else {
            v.loop_start = b.min(v.loop_end - min).max(0.0);
        }
        if (v.loop_start, v.loop_end) == (s0, e0) {
            return false;
        }
        self.requests.push(TransportRequest::Loop {
            on: self.studio.header.loop_on,
            start: self.studio.view.loop_start,
            end: self.studio.view.loop_end,
        });
        true
    }

    /// A press on the ruler: on a loop edge (within 6 px, while the loop is on) it drags that edge, anywhere else it puts the
    /// playhead there and follows the pointer.
    pub(super) fn ruler_click(&mut self, x: f32, y: f32) -> bool {
        let r = Self::ruler_rect();
        if self.studio.pattern_mode || !hit(r, x, y) {
            return false;
        }
        let v = &self.studio.view;
        if v.loop_on && v.loop_end > v.loop_start {
            let at = |b: f64| r.x + (b * v.ppb - v.scroll_x) as f32;
            let (xs, xe) = (at(v.loop_start), at(v.loop_end));
            if (x - xe).abs() <= 6.0 {
                self.drag = Some(Drag::LoopEdge(true));
                return true;
            }
            if (x - xs).abs() <= 6.0 {
                self.drag = Some(Drag::LoopEdge(false));
                return true;
            }
        }
        if self.marker_press(x, y) || self.tempo_press(x, y) {
            return true;
        }
        self.ruler_scrub(x);
        self.drag = Some(Drag::RulerScrub);
        true
    }
}
