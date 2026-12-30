//! Adding built-in and hosted effects to a track's insert slots, and the insert context menu.

use super::*;

/// Kind tag of a built-in effect row (`builtin:<n>`), or None for the synth.
pub(in crate::app) fn insert_tag(it: &crate::browser::BrowserItem) -> Option<&'static str> {
    match it.key.as_str() {
        "builtin:1" => Some("eq"),
        "builtin:2" => Some("compressor"),
        "builtin:3" => Some("reverb"),
        "builtin:4" => Some("delay"),
        "builtin:6" => Some("tune"),
        _ => None,
    }
}

impl StudioApp {
    pub(super) fn add_insert_to_selected(&mut self, it: &crate::browser::BrowserItem) {
        match self
            .studio
            .tracks
            .iter()
            .position(|t| t.header.selected && t.kind != RowKind::Folder)
        {
            Some(row) => self.add_insert(it, row),
            None => self.studio.status_message = "Select a track first.".into(),
        }
    }

    /// `BrowserPanel::addToProject` for a built-in effect: a free insert slot (32 per strip) of track `row`.
    pub(in crate::app) fn add_insert(&mut self, it: &crate::browser::BrowserItem, row: usize) {
        let Some(tag) = insert_tag(it) else {
            self.studio.status_message =
                "Nebula Synth is the instrument of every MIDI track.".into();
            return;
        };
        self.add_insert_tag(tag, row);
    }

    /// Puts a hosted plug-in into a free insert slot of track `row`; the application creates the project effect on the next
    /// sync (`write_inserts`) and the engine loads it. Returns why it cannot be done, or the new effect id.
    pub fn add_hosted_insert(
        &mut self,
        row: usize,
        mut view: crate::studio::HostedView,
    ) -> Result<i64, String> {
        let Some(t) = self.studio.tracks.get(row) else {
            return Err("no such track".into());
        };
        if t.kind == RowKind::Folder {
            return Err("a folder has no inserts".into());
        }
        if view.instrument {
            if t.kind != RowKind::Midi {
                return Err(
                    "An instrument plug-in plays MIDI notes: add it to a MIDI track.".into(),
                );
            }
            if t.lane.hosted.iter().any(|h| h.instrument) {
                return Err(
                    "This track already has an instrument plug-in; remove it first.".into(),
                );
            }
        }
        let id = t.lane.next_hosted_id();
        view.effect_id = id;
        let name = view.name.clone();
        let first = view.instrument;
        self.edit(|a| {
            let l = &mut a.studio.tracks[row].lane;
            l.ensure_params();
            l.insert_off.resize(l.inserts.len(), false);
            l.insert_disabled.resize(l.inserts.len(), false);
            l.insert_sc.resize(l.inserts.len(), (-1, true));
            // an instrument is the source of the chain: it goes in front of the effects, which then follow it
            let at = if first { 0 } else { l.inserts.len() };
            if first {
                l.shift_slots_up();
            }
            l.inserts.insert(at, crate::studio::hosted_tag(id));
            l.insert_off.insert(at, false);
            l.insert_disabled.insert(at, false);
            l.insert_params.insert(at, Vec::new());
            l.insert_sc.insert(at, (-1, true));
            l.hosted.push(view.clone());
            if first {
                a.studio.device_expanded.insert_front();
            }
            a.studio.plugin_sel = at;
            true
        });
        let tn = self.studio.tracks[row].header.name.clone();
        self.studio.status_message = format!("Added {name} to {tn}.");
        Ok(id)
    }

    /// [`add_hosted_insert`](Self::add_hosted_insert) through the project: with a project open the plug-in becomes the typed
    /// `AddHostedEffect` (the project validates it, ONE undo step) and `make` builds its effect for the id the project offers;
    /// without one the view path adds it. Returns the effect id or why it cannot be done.
    pub fn add_hosted_insert_with(
        &mut self,
        row: usize,
        view: crate::studio::HostedView,
        make: impl FnOnce(i64) -> Result<yamaar_model::Effect, String>,
    ) -> Result<i64, String> {
        let mut make = Some(make);
        let typed = self.add_hosted_typed(row, view.instrument, |id| {
            make.take()
                .map_or_else(|| Err("no plug-in".to_string()), |f| f(id))
        });
        match typed {
            Some(r) => r,
            // the view path: the gate still applies before the insert is added
            None => match make.take() {
                Some(f) => f(0).and_then(|_| self.add_hosted_insert(row, view)),
                None => Err("no plug-in".into()),
            },
        }
    }

    /// Adds a built-in effect (`"eq"`, `"compressor"`, `"reverb"`, `"delay"`, `"tune"`) to the track at `row` (the Plugin Manager's
    /// "Add to selected track" for a built-in row; `"tune"` is YamAar Tune). The reason is returned when it cannot be done.
    pub fn add_builtin_insert(&mut self, row: usize, tag: &str) -> Result<(), String> {
        let tag: &'static str = match tag {
            "eq" => "eq",
            "compressor" => "compressor",
            "reverb" => "reverb",
            "delay" => "delay",
            "tune" => "tune",
            other => return Err(format!("'{other}' is not a built-in effect")),
        };
        let t = self.studio.tracks.get(row).ok_or("no such track")?;
        if t.kind == RowKind::Folder {
            return Err("a folder has no inserts".into());
        }
        self.add_insert_tag(tag, row);
        Ok(())
    }

    pub(in crate::app) fn add_insert_tag(&mut self, tag: &'static str, row: usize) {
        if self.studio.tracks[row].kind == RowKind::Folder {
            self.studio.status_message = "A folder has no inserts.".into();
            return;
        }
        if self.fx_add_typed(row, tag) {
            return;
        }
        self.edit(|a| {
            let l = &mut a.studio.tracks[row].lane;
            l.ensure_params();
            l.inserts.push(tag.to_string());
            l.insert_params
                .push(crate::fxmath::default_params(tag).unwrap_or_default());
            a.studio.plugin_sel = l.inserts.len() - 1;
            true
        });
        let tn = self.studio.tracks[row].header.name.clone();
        self.studio.status_message = format!("Added {} to {tn}.", crate::studio::insert_name(tag));
    }
}

impl StudioApp {
    /// The Studio Mixer area (the strips below the arrangement).
    pub(in crate::app) fn studio_mixer_area() -> Rect {
        Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        )
    }

    /// The Studio Mixer insert slot under the point: (track row, chain position). Studio Mixer page only; the position may
    /// be past the end of the chain (an empty slot), which is where a dropped effect is added.
    pub(in crate::app) fn studio_mixer_slot_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        use crate::mixer::{insert_slot_at, MASTER_GAP, MASTER_W, STRIP_W};
        let area = Self::studio_mixer_area();
        if self.studio.all_inserts || self.studio.open_page != 0 || !hit(area, x, y) {
            return None;
        }
        let n = self.studio.tracks.len();
        let has_master = matches!(
            self.studio.tracks.last().map(|t| t.kind),
            Some(RowKind::Master)
        );
        let mx = area.x + area.w - MASTER_W;
        let (idx, sx, sw) = if has_master && x >= mx {
            (n.checked_sub(1)?, mx, MASTER_W)
        } else if x < mx - MASTER_GAP {
            let i = ((x - area.x) / STRIP_W) as usize;
            let row = *self.studio.strip_rows().get(i)?;
            (row, area.x + i as f32 * STRIP_W, STRIP_W)
        } else {
            return None;
        };
        let slot_row = insert_slot_at(sw, x - sx, y - area.y)?;
        let t = self.studio.tracks.get(idx)?;
        let slot = slot_row + self.studio.insert_first(t.id, t.lane.inserts.len());
        Some((idx, slot))
    }

    /// Right click on a filled insert slot of a Mixer strip: Bypass / Remove / Move.
    pub(in crate::app) fn insert_context_click(&mut self, x: f32, y: f32) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        let Some((idx, slot)) = self.studio_mixer_slot_at(x, y) else {
            return false;
        };
        let t = &self.studio.tracks[idx];
        let lane = &t.lane;
        if slot >= lane.inserts.len() {
            return false;
        }
        let off = lane.insert_off.get(slot).copied().unwrap_or(false);
        let last = lane.inserts.len() - 1;
        let hosted = lane.hosted_at(slot).is_some();
        let faulted = lane.hosted_at(slot).is_some_and(|h| !h.problem.is_empty());
        let mut items = vec![
            MenuItem::new(1, if off { "Enable" } else { "Bypass" }),
            MenuItem::new(2, "Remove"),
            MenuItem::enabled(3, "Move Up", slot > 0),
            MenuItem::enabled(4, "Move Down", slot < last),
            MenuItem::new(5, "Power Off / On"),
        ];
        if hosted {
            items.push(MenuItem::enabled(6, "Open plug-in editor", !faulted));
            items.push(MenuItem::enabled(7, "Reactivate plug-in", faulted));
        }
        self.popup = Some(Popup::new(
            PopupKind::InsertSlot(idx, slot),
            x,
            y,
            0.0,
            items,
            None,
        ));
        true
    }

    /// Chooses an entry of the insert menu of slot `slot` of track row `row` without the pointer (1 bypass, 2 remove, 3 move up,
    /// 4 move down, 5 power): what a click on the menu does.
    pub fn choose_insert_menu(&mut self, row: usize, slot: usize, id: u32) {
        self.insert_menu_action(row, slot, id);
    }

    /// Sets parameter `param` (normalised 0..1) of insert `slot` of track row `row` as one undo step: what a finished knob
    /// drag does.
    pub fn set_insert_param(&mut self, row: usize, slot: usize, param: usize, v: f32) -> bool {
        if row >= self.studio.tracks.len() || slot >= self.studio.tracks[row].lane.inserts.len() {
            return false;
        }
        self.edit(|a| a.fx_knob_drag(row, slot, param, v))
    }

    pub(in crate::app) fn insert_menu_action(&mut self, row: usize, slot: usize, id: u32) {
        if row >= self.studio.tracks.len() || slot >= self.studio.tracks[row].lane.inserts.len() {
            return;
        }
        if id == 6 || id == 7 {
            let t = &self.studio.tracks[row];
            if let Some(h) = t.lane.hosted_at(slot) {
                let effect_id = h.effect_id;
                self.plugin_requests.push(if id == 6 {
                    super::PluginRequest::OpenEditor {
                        row,
                        effect_id,
                        title: format!("{} - {}", h.name, t.header.name),
                    }
                } else {
                    super::PluginRequest::Reactivate { row, effect_id }
                });
            }
            return;
        }
        if self.fx_menu_typed(row, slot, id) {
            return;
        }
        self.edit(move |a| {
            let l = &mut a.studio.tracks[row].lane;
            l.insert_off.resize(l.inserts.len(), false);
            l.insert_disabled.resize(l.inserts.len(), false);
            l.insert_sc.resize(l.inserts.len(), (-1, true));
            l.ensure_params();
            // a hosted instrument is the source of the chain: it stays first and no effect goes above it
            let is_inst = |i: usize| l.hosted_at(i).is_some_and(|h| h.instrument);
            let (here, above, below) = (
                is_inst(slot),
                slot > 0 && is_inst(slot - 1),
                is_inst(slot + 1),
            );
            match id {
                1 => l.insert_off[slot] = !l.insert_off[slot],
                2 => {
                    l.inserts.remove(slot);
                    l.insert_off.remove(slot);
                    l.insert_disabled.remove(slot);
                    l.insert_params.remove(slot);
                    l.insert_sc.remove(slot);
                    l.effect_lanes_remove(slot);
                    a.studio.plugin_sel =
                        a.studio.plugin_sel.min(l.inserts.len().saturating_sub(1));
                    a.studio.device_expanded.remove_row(slot);
                }
                3 if slot > 0 && !here && !above => {
                    l.inserts.swap(slot, slot - 1);
                    l.insert_off.swap(slot, slot - 1);
                    l.insert_disabled.swap(slot, slot - 1);
                    l.insert_params.swap(slot, slot - 1);
                    l.insert_sc.swap(slot, slot - 1);
                    l.effect_lanes_swap(slot, slot - 1);
                    a.studio.device_expanded.swap_rows(slot, slot - 1);
                }
                4 if slot + 1 < l.inserts.len() && !here && !below => {
                    l.inserts.swap(slot, slot + 1);
                    l.insert_off.swap(slot, slot + 1);
                    l.insert_disabled.swap(slot, slot + 1);
                    l.insert_params.swap(slot, slot + 1);
                    l.insert_sc.swap(slot, slot + 1);
                    l.effect_lanes_swap(slot, slot + 1);
                    a.studio.device_expanded.swap_rows(slot, slot + 1);
                }
                5 => l.insert_disabled[slot] = !l.insert_disabled[slot],
                _ => return false,
            }
            true
        });
    }
}

impl StudioApp {
    /// A Browser row dropped on chain position `slot` of the Studio Mixer strip of track `row`: a built-in effect is added
    /// there, a hosted plug-in is asked of the host (it loads the binary and the project records the effect). The Mixer
    /// channel is the one already on that strip: nothing here creates a channel, a track or a clip.
    pub(in crate::app) fn drop_fx_on_track(
        &mut self,
        it: &crate::browser::BrowserItem,
        row: usize,
        slot: usize,
    ) {
        if it.kind == "plugin" {
            let Some(r) = self
                .dashboard
                .plugins
                .rows
                .iter()
                .find(|r| r.key == it.key)
                .cloned()
            else {
                self.studio.status_message = "That plug-in is no longer installed.".into();
                return;
            };
            self.plugin_requests.push(super::super::PluginRequest::Add {
                row,
                key: r.key,
                name: r.name,
                vendor: r.vendor,
                instrument: r.instrument,
            });
            return;
        }
        let Some(tag) = insert_tag(it) else {
            self.studio.status_message =
                "Nebula Synth is the instrument of every MIDI track.".into();
            return;
        };
        // the slot says which strip (which Mixer channel) was pointed at; the effect joins the end of that strip's chain,
        // exactly as the slot menu's Add does, so one drop stays one typed command and one undo step. Reordering is its
        // own action (the slot menu's Move Up / Move Down).
        let _ = slot;
        self.add_insert_tag(tag, row);
    }

    /// A Browser row dropped on chain position `slot` of stand-alone Mixer Insert `insert`: the built-in effect
    /// joins that Insert's chain. The Insert is the one the strip already shows; no Insert is created by adding an effect.
    pub(in crate::app) fn drop_fx_on_insert(
        &mut self,
        it: &crate::browser::BrowserItem,
        insert: i64,
        slot: usize,
    ) {
        let _ = slot;
        if it.kind == "plugin" {
            let rows = &self.dashboard.plugins.rows;
            let Some(r) = rows.iter().find(|r| r.key == it.key) else {
                self.studio.status_message = "That plug-in is no longer installed.".into();
                return;
            };
            let request = PluginRequest::Add {
                row: 0,
                key: r.key.clone(),
                name: r.name.clone(),
                vendor: r.vendor.clone(),
                instrument: r.instrument,
            };
            self.ask_insert_plugin(insert, request);
            return;
        }
        let Some(tag) = insert_tag(it) else {
            self.studio.status_message =
                "Nebula Synth is the instrument of every MIDI track.".into();
            return;
        };
        self.insert_fx_add(insert, tag);
    }
}
