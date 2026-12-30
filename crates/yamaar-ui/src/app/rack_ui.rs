//! Beat Station input: pattern picker, channel rows (select, knobs, M / S, routing), step painting and the velocity lane.
//! Everything edits `StudioState::rack`; each press-drag-release is one undo step.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::arrangement::RowKind;
use crate::beatstation as bs;
use yamaar_model::rack::ChannelParams;

/// Said when a creation is refused at the Beat Station's layout caps (it has no vertical scrolling for more channels or chip overflow
/// for more patterns). Files with more rows still load, play and save untouched (Campaign 10, `rack_caps_data_safety.rs`).
const PATTERN_CAP: &str = "A project keeps at most 64 patterns.";

impl StudioApp {
    fn rack_zone(&self) -> Option<Rect> {
        let z = crate::studio::lower_zone_rect();
        (self.studio.open_page == 5).then_some(z)
    }

    /// The rows' vertical scroll, kept inside what the current number of channels allows (a deleted channel can shrink it).
    pub(super) fn rack_scroll_y_now(&self, zone_h: f32) -> f32 {
        self.studio.rack_scroll_y.clamp(
            0.0,
            bs::max_scroll_y(self.studio.rack.channels.len(), zone_h),
        )
    }

    /// The clamped vertical scroll, for tests.
    #[doc(hidden)]
    pub fn rack_scroll_y_for_test(&self, zone_h: f32) -> f32 {
        self.rack_scroll_y_now(zone_h)
    }

    /// The cursor to show while hovering a row's Insert selector in the Beat Station / Channel Rack (JUCE's
    /// `InsertSelector`, static `UpDownResizeCursor` set once in its constructor), matching the press handling below, same
    /// scroll offset.
    pub(super) fn rack_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        let z = self.rack_zone()?;
        if !hit(z, x, y) {
            return None;
        }
        let (lx, ly) = (x - z.x, y - z.y);
        let ly = ly + self.rack_scroll_y_now(z.h);
        let n = self.studio.rack.channels.len();
        (0..n)
            .any(|i| hit(bs::insert_selector(i), lx, ly))
            .then_some(crate::input::Cursor::ResizeV)
    }

    /// Scrolls the rows so the selected channel is fully visible.
    pub(super) fn rack_reveal_selected_channel(&mut self) {
        let Some(z) = self.rack_zone() else { return };
        if let Some(i) = self.studio.rack.channel_row() {
            self.studio.rack_scroll_y = bs::scroll_to_row(
                self.studio.rack_scroll_y,
                i,
                self.studio.rack.channels.len(),
                z.h,
            );
        }
    }

    /// Scrolls the pattern strip so the selected pattern's chip is fully visible.
    pub(super) fn rack_chip_follow(&mut self) {
        let names: Vec<String> = self
            .studio
            .rack
            .patterns
            .iter()
            .map(|p| p.name.clone())
            .collect();
        if let Some(sel) = self.studio.rack.pattern_index() {
            self.studio.rack_chip_scroll =
                bs::chip_first_showing(&names, self.studio.rack_chip_scroll, sel);
        }
    }

    fn rack_steps(&self) -> usize {
        self.studio.rack.pattern().map_or(16, |p| p.steps)
    }

    pub(super) fn rack_click(&mut self, x: f32, y: f32) -> bool {
        let Some(z) = self.rack_zone() else {
            return false;
        };
        if !hit(z, x, y) {
            return false;
        }
        let (lx, ly) = (x - z.x, y - z.y);
        let rack = &mut self.studio.rack;
        // ---- pattern picker ----
        if ly < bs::PICKER_H {
            if hit(bs::PREV_PATTERN_BTN, lx, ly) {
                rack.select_pattern_by_offset(-1);
            } else if hit(bs::NEXT_PATTERN_BTN, lx, ly) {
                rack.select_pattern_by_offset(1);
            } else if hit(bs::ADD_PATTERN_BTN, lx, ly) {
                let full = rack.patterns.len() >= crate::rack::MAX_PATTERNS;
                rack.add_pattern();
                if full {
                    self.studio.status_message = PATTERN_CAP.into();
                }
            } else if hit(bs::DUP_PATTERN_BTN, lx, ly) {
                if rack.duplicate_pattern().is_none() {
                    self.studio.status_message = PATTERN_CAP.into();
                }
            } else if hit(bs::DELETE_PATTERN_BTN, lx, ly) {
                rack.delete_pattern();
            } else if hit(bs::RENAME_PATTERN_BTN, lx, ly) {
                self.open_rename_pattern();
            } else if hit(bs::PAT_BTN, lx, ly) {
                let on = !self.studio.pattern_mode;
                self.set_pattern_mode(on);
            } else if hit(bs::PLAY_BTN, lx, ly) {
                // same as the transport Play / Pause button
                self.toggle_play();
            } else if hit(bs::PLACE_BTN, lx, ly) {
                self.rack_place();
            } else if let Some((n, _)) = bs::step_buttons()
                .into_iter()
                .find(|(_, r)| hit(*r, lx, ly))
            {
                rack.set_pattern_steps(n);
                self.studio.rack_scroll = 0;
            } else {
                let names: Vec<String> = rack.patterns.iter().map(|p| p.name.clone()).collect();
                if hit(Rect::new(90.0, 5.0, 621.0, 26.0), lx, ly) {
                    if let Some(i) = bs::chip_rects_from(&names, self.studio.rack_chip_scroll)
                        .iter()
                        .position(|r| hit(*r, lx, ly))
                    {
                        let id = rack.patterns[i].id;
                        rack.selected_pattern = id;
                        rack.selected_step = None;
                        self.drag = Some(Drag::PatternChip(id, x, y));
                    }
                }
            }
            self.rack_chip_follow();
            return true;
        }
        // ---- velocity lane ----
        let lane = bs::lane_area(z.w, z.h);
        if ly >= z.h - bs::LANE_H {
            if hit(lane, lx, ly) {
                if let Some(k) = bs::step_at(lx, self.studio.rack_scroll, self.rack_steps(), z.w) {
                    let ch = self.studio.rack.selected_channel;
                    self.studio.rack.selected_step = Some(k);
                    self.studio
                        .rack
                        .set_step_velocity(ch, k, bs::lane_velocity(lane, ly));
                    self.drag = Some(Drag::RackVel(lane));
                }
            }
            return true;
        }
        // ---- add channel ----
        // From here the pointer is over the scrolled rows: row geometry is in content coordinates.
        let n = self.studio.rack.channels.len();
        let ly = ly + self.rack_scroll_y_now(z.h);
        if hit(bs::add_channel_btn(n), lx, ly) {
            let mut items: Vec<MenuItem> = crate::rack::DRUM_SOURCES
                .iter()
                .enumerate()
                .map(|(i, d)| MenuItem::new(i as u32 + 1, d.1))
                .collect();
            items.push(MenuItem::separator());
            items.push(MenuItem::new(10, "Synth"));
            items.extend(self.installed_instruments_menu());
            self.popup = Some(Popup::new(PopupKind::RackAdd, x, y, 0.0, items, None));
            return true;
        }
        // ---- rows ----
        for i in 0..n {
            let id = self.studio.rack.channels[i].id;
            if hit(bs::insert_selector(i), lx, ly) {
                self.studio.rack.selected_channel = id;
                self.selector_press(crate::insert_selector::Target::Channel(id), y);
                return true;
            }
            if hit(bs::volume_knob(i), lx, ly) {
                self.studio.rack.selected_channel = id;
                self.drag = Some(Drag::RackKnob(
                    i,
                    false,
                    x,
                    y,
                    self.studio.rack.channels[i].volume / 1.25,
                ));
                return true;
            }
            if hit(bs::pan_knob(i), lx, ly) {
                self.studio.rack.selected_channel = id;
                self.drag = Some(Drag::RackKnob(
                    i,
                    true,
                    x,
                    y,
                    (self.studio.rack.channels[i].pan + 1.0) * 0.5,
                ));
                return true;
            }
            if hit(bs::mute_btn(i), lx, ly) {
                if !self.rack_channel_set(i, |p| p.mute = !p.mute) {
                    let c = &mut self.studio.rack.channels[i];
                    c.mute = !c.mute;
                }
                return true;
            }
            if hit(bs::solo_btn(i), lx, ly) {
                if !self.rack_channel_set(i, |p| p.solo = !p.solo) {
                    let c = &mut self.studio.rack.channels[i];
                    c.solo = !c.solo;
                }
                return true;
            }
            if hit(bs::route_btn(i), lx, ly) {
                self.rack_route_menu(id, x, y);
                return true;
            }
            if hit(bs::name_area(i), lx, ly) {
                self.studio.rack.selected_channel = id;
                return true;
            }
            let row = Rect::new(
                bs::CONTROLS_W,
                bs::row_y(i),
                z.w - bs::CONTROLS_W,
                bs::ROW_H,
            );
            if hit(row, lx, ly) {
                if let Some(k) = bs::step_at(lx, self.studio.rack_scroll, self.rack_steps(), z.w) {
                    let rack = &mut self.studio.rack;
                    rack.selected_channel = id;
                    if rack
                        .pattern()
                        .is_some_and(|p| p.notes_of(id).is_some_and(|s| !s.notes.is_empty()))
                    {
                        // the channel plays notes here: the steps are not used (the row is a preview)
                        self.studio.status_message = "This channel plays notes in this pattern (preview). Edit them in the MIDI Editor.".into();
                        return true;
                    }
                    rack.selected_step = Some(k);
                    let on = !rack.step(id, k).0;
                    rack.set_step(id, k, on, None);
                    self.drag = Some(Drag::RackPaint(id, on));
                }
                return true;
            }
        }
        true
    }

    /// Opens the MIDI Editor on channel `channel` of the selected pattern.
    pub(super) fn open_channel_notes(&mut self, channel: i64) {
        self.studio.rack.selected_channel = channel;
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        self.studio.piano_pattern = true;
        self.open_editor_tab(2);
    }

    fn rack_route_menu(&mut self, channel: i64, x: f32, y: f32) {
        let cur = self
            .studio
            .rack
            .channels
            .iter()
            .find(|c| c.id == channel)
            .map_or(-1, |c| c.route_track);
        let to_insert = self
            .studio
            .rack
            .channels
            .iter()
            .any(|c| c.id == channel && c.insert > 0);
        let mut items = vec![MenuItem::ticked(
            1000,
            "Master",
            true,
            cur <= 0 && !to_insert,
        )];
        for (row, t) in self.studio.tracks.iter().enumerate() {
            if t.id > 0 && matches!(t.kind, RowKind::Audio | RowKind::Midi) {
                items.push(MenuItem::ticked(
                    1001 + row as u32,
                    &t.header.name,
                    true,
                    t.id == cur,
                ));
            }
        }
        self.popup = Some(Popup::new(
            PopupKind::RackRoute(channel),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    pub(super) fn rack_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some(z) = self.rack_zone() else {
            return false;
        };
        if !hit(z, x, y) {
            return false;
        }
        let (lx, ly) = (x - z.x, y - z.y);
        if hit(Rect::new(90.0, 5.0, 621.0, 26.0), lx, ly) && ly < bs::PICKER_H {
            let names: Vec<String> = self
                .studio
                .rack
                .patterns
                .iter()
                .map(|p| p.name.clone())
                .collect();
            if let Some(i) = bs::chip_rects_from(&names, self.studio.rack_chip_scroll)
                .iter()
                .position(|r| hit(*r, lx, ly))
            {
                let id = self.studio.rack.patterns[i].id;
                self.studio.rack.selected_pattern = id;
                self.studio.rack.selected_step = None;
                let items = self.chip_menu_items(i);
                self.popup = Some(Popup::new(PopupKind::RackChip(id), x, y, 0.0, items, None));
                return true;
            }
        }
        // rows: only between the picker and the lane, in scrolled content coordinates
        let ly = if ly >= bs::PICKER_H && ly < z.h - bs::LANE_H {
            ly + self.rack_scroll_y_now(z.h)
        } else {
            f32::NEG_INFINITY
        };
        for i in 0..self.studio.rack.channels.len() {
            if hit(
                Rect::new(0.0, bs::row_y(i), bs::CONTROLS_W, bs::ROW_H),
                lx,
                ly,
            ) {
                let id = self.studio.rack.channels[i].id;
                self.studio.rack.selected_channel = id;
                let mut items = vec![MenuItem::new(1, "Delete channel")];
                if self.rack_plugin(id).is_some() {
                    items.extend([
                        MenuItem::separator(),
                        MenuItem::new(2, "Open plug-in editor"),
                        MenuItem::new(3, "Reactivate plug-in"),
                    ]);
                }
                items.extend([
                    MenuItem::separator(),
                    MenuItem::new(4, "Edit in Piano Roll"),
                ]);
                self.popup = Some(Popup::new(
                    PopupKind::RackChannel(id),
                    x,
                    y,
                    0.0,
                    items,
                    None,
                ));
                return true;
            }
        }
        false
    }

    /// The instrument plug-in of Beat Station channel `id`.
    fn rack_plugin(&self, id: i64) -> Option<yamaar_model::Effect> {
        let rack = yamaar_model::rack::Rack::read(&self.manager.as_ref()?.project().raw)?;
        let c = rack.channels.iter().find(|c| c.id.get() == id)?;
        yamaar_model::rack_instruments::plugin_of(c)
    }

    /// Adds a Beat Station channel that plays an instrument plug-in, one undo step, and selects it. Returns the channel's id.
    pub fn add_plugin_channel(
        &mut self,
        make: impl FnOnce(i64) -> Result<yamaar_model::Effect, String>,
    ) -> Result<i64, String> {
        self.sync_to_model();
        if self.manager.is_none() {
            return Err("no project is open".into());
        }
        let plugin = Box::new(make(1)?);
        let c = yamaar_edit::manager::ProjectCommand::AddPluginChannel {
            plugin,
            colour: 0xffba68c8,
        };
        self.apply_command(c).map_err(|e| e.to_string())?;
        let id = self.studio.rack.channels.iter().map(|c| c.id).max();
        let id = id.ok_or("no channel was made")?;
        self.studio.rack.selected_channel = id;
        self.rack_reveal_selected_channel();
        Ok(id)
    }

    pub(super) fn rack_menu_action(&mut self, kind: &PopupKind, id: u32) {
        match kind {
            PopupKind::RackAdd if self.installed_plugin_request(id, 0).is_some() => {
                let request = self.installed_plugin_request(id, 0).map(Box::new);
                self.plugin_requests
                    .extend(request.map(|request| PluginRequest::OnChannel {
                        channel: 0,
                        request,
                    }));
            }
            PopupKind::RackAdd => {
                let src = crate::rack::DRUM_SOURCES
                    .get(id as usize - 1)
                    .map_or("synth", |d| d.0);
                let made = match self.rack_channel_add(src) {
                    Some(made) => made,
                    None => self.studio.rack.add_channel(src),
                };
                if let Some(c) = made {
                    self.studio.rack.selected_channel = c;
                    self.rack_reveal_selected_channel();
                } else if self.studio.rack.channels.len() >= crate::rack::MAX_CHANNELS {
                    self.studio.status_message = format!(
                        "A rack keeps at most {} channels.",
                        crate::rack::MAX_CHANNELS
                    );
                }
            }
            PopupKind::RackChannel(ch) => {
                if id == 4 {
                    self.open_channel_notes(*ch);
                }
                if id == 1 && self.rack_channel_delete(*ch).is_none() {
                    self.studio.rack.delete_channel(*ch);
                }
                if let (2 | 3, Some(e)) = (id, self.rack_plugin(*ch)) {
                    let request = if id == 2 {
                        PluginRequest::OpenEditor {
                            row: 0,
                            effect_id: e.id,
                            title: format!("{} - Beat Station", e.name),
                        }
                    } else {
                        PluginRequest::Reactivate {
                            row: 0,
                            effect_id: e.id,
                        }
                    };
                    self.plugin_requests.push(PluginRequest::OnChannel {
                        channel: *ch,
                        request: Box::new(request),
                    });
                }
            }
            PopupKind::RackRoute(ch) => {
                let track = if id == 1000 {
                    -1
                } else {
                    self.studio
                        .tracks
                        .get(id as usize - 1001)
                        .map_or(-1, |t| t.id)
                };
                if !self.rack_route_set(*ch, track) {
                    if let Some(c) = self.studio.rack.channels.iter_mut().find(|c| c.id == *ch) {
                        c.route_track = track;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn rack_drag(&mut self, d: &Drag, x: f32, y: f32) -> bool {
        let Some(z) = self.rack_zone() else {
            return false;
        };
        let (lx, ly) = (x - z.x, y - z.y);
        match d {
            Drag::RackPaint(ch, on) => {
                match bs::step_at(lx, self.studio.rack_scroll, self.rack_steps(), z.w) {
                    Some(k) => match self.rack_step_set(*ch, k, *on, None) {
                        Some(changed) => changed,
                        None => self.studio.rack.set_step(*ch, k, *on, None),
                    },
                    None => false,
                }
            }
            Drag::RackVel(lane) => {
                let ch = self.studio.rack.selected_channel;
                match bs::step_at(lx, self.studio.rack_scroll, self.rack_steps(), z.w) {
                    Some(k) => {
                        self.studio.rack.selected_step = Some(k);
                        let vel = bs::lane_velocity(*lane, ly);
                        let on = self.studio.rack.step(ch, k).0;
                        match self.rack_step_set(ch, k, on, Some(vel)) {
                            Some(changed) => changed,
                            None => self.studio.rack.set_step_velocity(ch, k, vel),
                        }
                    }
                    None => false,
                }
            }
            Drag::RackKnob(i, pan, x0, y0, v0) => {
                let v = (v0 + ((x - x0) - (y - y0)) / 120.0).clamp(0.0, 1.0);
                let (pan, i) = (*pan, *i);
                let set = move |p: &mut ChannelParams| {
                    if pan {
                        p.pan = f64::from((v * 2.0 - 1.0).clamp(-1.0, 1.0));
                    } else {
                        p.volume = f64::from(v * 1.25);
                    }
                };
                if !self.rack_channel_set(i, set) {
                    if let Some(c) = self.studio.rack.channels.get_mut(i) {
                        if pan {
                            c.pan = (v * 2.0 - 1.0).clamp(-1.0, 1.0);
                        } else {
                            c.volume = v * 1.25;
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Double click on a volume / pan knob resets it.
    pub(super) fn rack_double_click(&mut self, x: f32, y: f32) -> bool {
        let Some(z) = self.rack_zone() else {
            return false;
        };
        let (lx, ly) = (x - z.x, y - z.y);
        if ly < bs::PICKER_H && hit(Rect::new(90.0, 5.0, 621.0, 26.0), lx, ly) {
            let names: Vec<String> = self
                .studio
                .rack
                .patterns
                .iter()
                .map(|p| p.name.clone())
                .collect();
            // on a chip: rename (the first click selected it); on the empty part of the strip: a new pattern
            if bs::chip_rects_from(&names, self.studio.rack_chip_scroll)
                .iter()
                .any(|r| hit(*r, lx, ly))
            {
                self.open_rename_pattern();
            } else {
                if self.rack_pattern_add().is_none() {
                    self.edit(|a| a.studio.rack.add_pattern() > 0);
                }
                if self.studio.rack.patterns.len() >= crate::rack::MAX_PATTERNS {
                    self.studio.status_message = PATTERN_CAP.into();
                }
            }
            return true;
        }
        let ly = if ly >= bs::PICKER_H && ly < z.h - bs::LANE_H {
            ly + self.rack_scroll_y_now(z.h)
        } else {
            f32::NEG_INFINITY
        };
        for i in 0..self.studio.rack.channels.len() {
            if hit(bs::volume_knob(i), lx, ly) {
                if !self.rack_channel_set(i, |p| p.volume = 1.0) {
                    self.studio.rack.channels[i].volume = 1.0;
                }
                return true;
            }
            if hit(bs::pan_knob(i), lx, ly) {
                if !self.rack_channel_set(i, |p| p.pan = 0.0) {
                    self.studio.rack.channels[i].pan = 0.0;
                }
                return true;
            }
        }
        false
    }

    /// Wheel over the step grid scrolls it sideways when the pattern is longer than the window shows.
    pub(super) fn rack_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let Some(z) = self.rack_zone() else {
            return false;
        };
        if !hit(z, x, y) {
            return false;
        }
        // over a channel's Insert selector the wheel steps that channel's Insert number (like the click)
        let (lx, ly0) = (x - z.x, y - z.y);
        // over the pattern strip the wheel scrolls the chips
        if ly0 < bs::PICKER_H {
            if hit(bs::CHIP_AREA, lx, ly0) {
                let n = self.studio.rack.patterns.len();
                let d = if dx != 0.0 { dx } else { dy };
                let next = (self.studio.rack_chip_scroll as f32
                    + if d == 0.0 { 0.0 } else { d.signum() })
                .clamp(0.0, n.saturating_sub(1) as f32) as usize;
                let moved = next != self.studio.rack_chip_scroll;
                self.studio.rack_chip_scroll = next;
                return moved;
            }
            return false;
        }
        let rows_ly = if ly0 < z.h - bs::LANE_H {
            ly0 + self.rack_scroll_y_now(z.h)
        } else {
            f32::NEG_INFINITY
        };
        {
            let ly = rows_ly;
            let n = self.studio.rack.channels.len();
            for i in 0..n {
                if hit(bs::insert_selector(i), lx, ly) {
                    let id = self.studio.rack.channels[i].id;
                    return self.selector_wheel(crate::insert_selector::Target::Channel(id), dy);
                }
            }
        }
        // the rows are taller than the band: the plain wheel scrolls them (sideways wheel / no overflow: the step grid below)
        let max_y = bs::max_scroll_y(self.studio.rack.channels.len(), z.h);
        if max_y > 0.0 && dx == 0.0 && dy != 0.0 && rows_ly > f32::NEG_INFINITY {
            let cur = self.rack_scroll_y_now(z.h);
            let next = (cur + dy.signum() * bs::ROW_H).clamp(0.0, max_y);
            self.studio.rack_scroll_y = next;
            return next != cur;
        }
        let steps = self.rack_steps();
        let max = steps.saturating_sub(bs::visible_steps(z.w));
        let d = if dx != 0.0 { dx } else { dy };
        let next = (self.studio.rack_scroll as f32 + if d == 0.0 { 0.0 } else { d.signum() * 4.0 })
            .clamp(0.0, max as f32) as usize;
        let moved = next != self.studio.rack_scroll;
        self.studio.rack_scroll = next;
        moved
    }
}
