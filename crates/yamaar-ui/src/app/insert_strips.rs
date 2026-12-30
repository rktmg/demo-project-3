//! Inserts view: the Insert strips (the original's `InsertStrip`). Every control writes the Insert model of the Studio state
//! (`InsertMixer` for a stand-alone Insert, the track row for an Insert that is the strip of a track); the host writes that into
//! the project and the engine follows. One press-and-drag is one undo step (`commit_gesture`).

use super::arr::{MenuItem, Popup, PopupKind};
use super::insert_automation::InsertAutoParam;
use super::*;
use crate::insert_mixer::{visible_count, InsertMixer};
use crate::insert_selector::{self as sel, Target, TextEdit};
use crate::mixer::{fader_value_at, strip_geometry, MASTER_GAP, MASTER_W, SCROLL_H, STRIP_W};

/// The selector menu's "Type a number..." item.
const TYPE_ITEM: u32 = u32::MAX;

/// Clip menu, "Mixer Insert": the item's id is this + the Insert number (0 = no Insert).
pub(super) const CLIP_INSERT_BASE: u32 = 2_000_000_000;

/// What a pointer press on an Insert strip meant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum InsertDrag {
    Fader(i64, Rect),
    /// Insert, pointer x / y and pan at press.
    Pan(i64, f32, f32, f32),
    /// The scroll thumb: the pointer's offset inside the thumb.
    Scroll(f32),
    /// An Insert selector (clip or channel): pointer y and value at press.
    Selector(Target, f32, i64),
}

/// The four values an Insert strip edits.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct InsertFields {
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
}

impl StudioApp {
    /// The Mixer zone of the Studio screen (the strips, the scroll bar and the Master).
    fn mixer_area() -> Rect {
        Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        )
    }

    /// The Insert strip under the point: (Insert number, strip x, its state, the Mixer area). Mixer page only. The area always
    /// ends [`SCROLL_H`] below the strips, also in Studio Mode when no scroll bar is shown there.
    pub(super) fn insert_strip_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(i64, f32, crate::mixer::StripState, Rect)> {
        let mut area = Self::mixer_area();
        if self.studio.open_page != 0 || !hit(area, x, y) {
            return None;
        }
        let vis = visible_count(area.w);
        if !self.studio.all_inserts && self.studio.strip_count() <= vis as usize {
            area.h += SCROLL_H;
        }
        if y >= area.y + area.h - SCROLL_H || x >= area.x + area.w - MASTER_W - MASTER_GAP {
            return None;
        }
        let k = ((x - area.x) / STRIP_W) as i64;
        if !(0..vis).contains(&k) {
            return None;
        }
        let n = if self.studio.all_inserts {
            self.studio.inserts.first.max(1) + k
        } else {
            let at = self.studio.mixer_scroll_clamped(vis as usize) + k as usize;
            let at = at.checked_sub(self.studio.strip_rows().len())?;
            *self.studio.studio_inserts().get(at)?
        };
        if n > yamaar_model::inserts::MAX_INSERT {
            return None;
        }
        Some((
            n,
            area.x + k as f32 * STRIP_W,
            crate::studio::insert_strip(&self.studio, n),
            area,
        ))
    }

    /// Edits what Insert `n` shows (fader, pan, Mute, Solo): its track row when a track carries the number, else the stand-alone
    /// record.
    fn edit_insert(&mut self, n: i64, f: impl FnOnce(&mut InsertFields)) {
        if self.is_backed() {
            self.edit_insert_typed(n, f);
            return;
        }
        if let Some(id) = self.studio.inserts.mapped.get(&n).copied() {
            if let Some(t) = self.studio.tracks.iter_mut().find(|t| t.id == id) {
                let h = &mut t.header;
                let mut v = InsertFields {
                    volume: h.volume,
                    pan: h.pan,
                    mute: h.mute,
                    solo: h.solo,
                };
                f(&mut v);
                (h.volume, h.pan, h.mute, h.solo) = (v.volume, v.pan, v.mute, v.solo);
            }
            return;
        }
        self.studio.inserts.edit(n, |r| {
            let mut v = InsertFields {
                volume: r.volume,
                pan: r.pan,
                mute: r.mute,
                solo: r.solo,
            };
            f(&mut v);
            (r.volume, r.pan, r.mute, r.solo) = (v.volume, v.pan, v.mute, v.solo);
        });
    }

    /// What Insert `n` shows now (fader, pan, Mute, Solo): its track row when a track carries the number, else the record.
    fn insert_fields(&self, n: i64) -> InsertFields {
        if let Some(id) = self.studio.inserts.mapped.get(&n).copied() {
            if let Some(t) = self.studio.tracks.iter().find(|t| t.id == id) {
                let h = &t.header;
                return InsertFields {
                    volume: h.volume,
                    pan: h.pan,
                    mute: h.mute,
                    solo: h.solo,
                };
            }
        }
        let r = self.studio.inserts.record(n);
        InsertFields {
            volume: r.volume,
            pan: r.pan,
            mute: r.mute,
            solo: r.solo,
        }
    }

    /// Insert settings through the project (`ProjectCommand::SetInsertSettings`): validated and clamped by the model, atomic,
    /// part of the gesture's ONE undo step. The strip then shows the value the project holds.
    fn edit_insert_typed(&mut self, n: i64, f: impl FnOnce(&mut InsertFields)) {
        use yamaar_edit::manager::ProjectCommand as C;
        let cur = self.insert_fields(n);
        let mut v = cur;
        f(&mut v);
        if v == cur {
            return;
        }
        let Some(insert) = yamaar_model::ids::InsertNo::new(n) else {
            self.studio.status_message = "That Insert number is out of range.".into();
            return;
        };
        let settings = yamaar_model::inserts::InsertSettings {
            volume: f64::from(v.volume),
            pan: f64::from(v.pan),
            mute: v.mute,
            solo: v.solo,
        };
        match self.typed_in_gesture(C::SetInsertSettings { insert, settings }) {
            Ok(()) => self.show_insert_from_model(n),
            Err(e) => self.studio.status_message = e.to_string(),
        }
    }

    /// Makes Insert `n`'s strip show what the project holds (the view is read from the project, never the other way).
    fn show_insert_from_model(&mut self, n: i64) {
        let Some(p) = self.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        let s = yamaar_model::inserts::insert_settings(p, n);
        let (volume, pan) = (s.volume as f32, s.pan as f32);
        if let Some(id) = self.studio.inserts.mapped.get(&n).copied() {
            if let Some(t) = self.studio.tracks.iter_mut().find(|t| t.id == id) {
                t.header.volume = volume;
                t.header.pan = pan;
                t.header.mute = s.mute;
                t.header.solo = s.solo;
            }
            return;
        }
        self.studio.inserts.edit(n, |r| {
            r.volume = volume;
            r.pan = pan;
            r.mute = s.mute;
            r.solo = s.solo;
        });
    }

    /// The wheel over the Inserts view: over the effect rows of a longer chain it scrolls the rows; elsewhere on the strips
    /// (or with a horizontal wheel) it scrolls the strip row. True if the wheel was used.
    pub(super) fn insert_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let area = Self::mixer_area();
        if self.studio.open_page != 0 || !hit(area, x, y) {
            return false;
        }
        if x >= area.x + area.w - MASTER_W - MASTER_GAP {
            return false;
        }
        if dx == 0.0 {
            if let Some((n, _, s, area)) = self.insert_strip_at(x, y) {
                if s.insert_count > crate::mixer::SLOT_COUNT
                    && crate::mixer::on_insert_rows(y - area.y)
                {
                    let cur = self.studio.insert_first(-n, s.insert_count);
                    let next = if dy > 0.0 {
                        (cur + 1).min(crate::mixer::max_insert_first(s.insert_count))
                    } else {
                        cur.saturating_sub(1)
                    };
                    self.studio.insert_scroll.insert(-n, next);
                    return true;
                }
            }
        }
        if !self.studio.all_inserts {
            return false; // the Studio Mixer scrolls its own strips (`mixer_wheel`)
        }
        // a vertical wheel over the strips scrolls the row sideways too (the strips have no vertical scroll)
        let step = if dx != 0.0 { dx } else { dy };
        if step == 0.0 {
            return false;
        }
        let vis = visible_count(area.w);
        let first = self.studio.inserts.first + if step > 0.0 { 1 } else { -1 };
        self.studio.inserts.scroll_to(first, vis);
        true
    }

    /// The Inserts view: a press on an Insert strip or on its scroll bar. True if the press was used.
    pub(super) fn insert_click(&mut self, x: f32, y: f32) -> bool {
        let area = Self::mixer_area();
        let vis = visible_count(area.w);
        // the scroll bar under the strips
        if self.studio.all_inserts && self.studio.open_page == 0 && hit(area, x, y) {
            let bar_y = area.y + area.h - SCROLL_H;
            let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
            if y >= bar_y && x < area.x + track_w + 2.0 {
                let (tx, tw) = self.studio.inserts.thumb(track_w, vis);
                let thumb_x = area.x + 1.0 + tx;
                if x >= thumb_x && x < thumb_x + tw {
                    self.drag = Some(Drag::Insert(InsertDrag::Scroll(x - thumb_x)));
                } else {
                    // a press on the bar outside the thumb moves the view one page toward it
                    let page = (vis - 1).max(1);
                    let first = self.studio.inserts.first + if x < thumb_x { -page } else { page };
                    self.studio.inserts.scroll_to(first, vis);
                }
                return true;
            }
        }
        let Some((n, sx, s, area)) = self.insert_strip_at(x, y) else {
            return false;
        };
        let g = strip_geometry(STRIP_W, area.h - SCROLL_H, &s);
        let (lx, ly) = (x - sx, y - area.y);
        // a press selects the Insert (the model's selection is view state; no undo step)
        self.studio.inserts.selected = n;
        // the Plugins tab shows the Insert until a track is selected again
        for t in &mut self.studio.tracks {
            t.header.selected = false;
        }
        // the chain bypass B in the header
        if hit(Rect::new(STRIP_W - 21.0, 6.0, 15.0, 15.0), lx, ly) {
            if s.bypass_disabled {
                self.studio.status_message = format!(
                    "Chain bypass is not available: Insert {n} is a Studio track strip - bypass its effects on the track."
                );
            } else {
                self.studio
                    .inserts
                    .edit(n, |r| r.chain_bypass = !r.chain_bypass);
            }
            return true;
        }
        // the effect rows: a stand-alone Insert's chain is edited here (Add / Bypass / Remove); a mapped Insert is
        // the strip of a Studio track and is edited there, like before.
        if crate::mixer::on_insert_rows(ly) {
            if self.studio.inserts.mapped.contains_key(&n) {
                self.studio.status_message = format!(
                    "Insert {n} is the strip of a Studio track: edit its effects and sends on that track in Studio Mode."
                );
                return true;
            }
            if let Some(slot) = crate::mixer::insert_slot_at(STRIP_W, lx, ly) {
                self.open_insert_fx_menu(n, s.insert_first + slot, x, y);
            }
            return true;
        }
        // the sends row
        if (crate::mixer::EFFECTS_BOTTOM..crate::mixer::EFFECTS_BOTTOM + crate::mixer::SENDS_H)
            .contains(&ly)
        {
            if self.studio.inserts.mapped.contains_key(&n) {
                self.studio.status_message = format!(
                    "Insert {n} is the strip of a Studio track: edit its effects and sends on that track in Studio Mode."
                );
            } else {
                self.open_insert_send_menu(n, x, y);
            }
            return true;
        }
        if let Some(r) = g.arm {
            if hit(r, lx, ly) {
                if s.arm_disabled {
                    self.studio.status_message = format!(
                        "Record arm: nothing plays into Insert {n} yet (route a track or clip here first)."
                    );
                } else {
                    let on = !s.armed;
                    let ids = self
                        .studio
                        .inserts
                        .feeders
                        .get(&n)
                        .cloned()
                        .unwrap_or_default();
                    for t in self.studio.tracks.iter_mut() {
                        if ids.contains(&t.id) {
                            t.header.armed = on;
                        }
                    }
                }
                return true;
            }
        }
        if hit(g.mute, lx, ly) {
            self.edit_insert(n, |h| h.mute = !h.mute);
            return true;
        }
        if hit(g.solo, lx, ly) {
            self.edit_insert(n, |h| h.solo = !h.solo);
            return true;
        }
        let fader_abs = Rect::new(sx + g.fader.x, area.y + g.fader.y, g.fader.w, g.fader.h);
        if hit(fader_abs, x, y) {
            let v = fader_value_at(fader_abs, y);
            self.edit_insert(n, |h| h.volume = v);
            self.record_insert_automation(n, InsertAutoParam::Volume, v);
            self.drag = Some(Drag::Insert(InsertDrag::Fader(n, fader_abs)));
            return true;
        }
        if hit(g.pan, lx, ly) {
            self.drag = Some(Drag::Insert(InsertDrag::Pan(n, x, y, s.pan)));
            return true;
        }
        true
    }

    /// A drag that began on an Insert strip or the strip row's scroll bar. True if something changed.
    pub(super) fn insert_drag_move(&mut self, d: InsertDrag, x: f32, y: f32) -> bool {
        match d {
            InsertDrag::Fader(n, fader) => {
                let v = fader_value_at(fader, y);
                self.edit_insert(n, |h| h.volume = v);
                self.record_insert_automation(n, InsertAutoParam::Volume, v);
            }
            InsertDrag::Pan(n, x0, y0, p0) => {
                let p = (p0 + ((x - x0) - (y - y0)) / 100.0).clamp(-1.0, 1.0);
                self.edit_insert(n, |h| h.pan = p);
                self.record_insert_automation(n, InsertAutoParam::Pan, p);
            }
            InsertDrag::Selector(t, y0, v0) => {
                let v = sel::dragged(v0, y - y0);
                // (the pointer usually stays on one number for several movements: routing again would rebuild the view)
                if v != self.selector_value(t) {
                    self.set_selector(t, v);
                }
            }
            InsertDrag::Scroll(grab) => {
                let area = Self::mixer_area();
                let vis = visible_count(area.w);
                let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
                let first =
                    self.studio
                        .inserts
                        .first_for_thumb(x - area.x - 1.0 - grab, track_w, vis);
                self.studio.inserts.scroll_to(first, vis);
            }
        }
        true
    }

    /// The Insert the selector of `t` shows now (0 = none).
    pub(super) fn selector_value(&self, t: Target) -> i64 {
        match t {
            Target::Clip(id) => self
                .studio
                .inserts
                .clip_insert
                .get(&id)
                .copied()
                .unwrap_or(0),
            Target::Channel(id) => self
                .studio
                .rack
                .channels
                .iter()
                .find(|c| c.id == id)
                .map_or(0, |c| c.insert),
        }
    }

    /// Sets the Insert of a clip or a channel. A number out of range is refused (the old value stays) and says why; the model
    /// may still refuse a routing when the project is written (then the Studio shows the project's value again and says why).
    pub(super) fn set_selector(&mut self, t: Target, v: i64) -> bool {
        if !(0..=sel::MAX_INSERT).contains(&v) {
            self.studio.status_message = "That Insert number is out of range.".into();
            return false;
        }
        if let (Target::Clip(id), true) = (t, self.is_backed()) {
            // routing goes through the project (`AssignClipInsert` / `ClearClipInsert`): the model validates it and the strips
            // then show what it did (a clip's own track may become the strip, a stand-alone Insert may be created)
            use yamaar_edit::manager::ProjectCommand as C;
            let clip = yamaar_model::ids::ClipId::new(id);
            let cmd = match yamaar_model::ids::InsertNo::new(v) {
                Some(insert) => C::AssignClipInsert { clip, insert },
                None => C::ClearClipInsert { clip },
            };
            if let Err(e) = self.typed_in_drag(cmd) {
                self.studio.status_message = e.to_string();
                return false;
            }
            self.show_model();
        } else if let Some(done) = match t {
            Target::Channel(id) => self.rack_insert_set(id, v),
            Target::Clip(_) => None,
        } {
            if !done {
                return false;
            }
        } else {
            match t {
                Target::Clip(id) => {
                    if v == 0 {
                        self.studio.inserts.clip_insert.remove(&id);
                    } else {
                        self.studio.inserts.clip_insert.insert(id, v);
                    }
                }
                Target::Channel(id) => {
                    match self.studio.rack.channels.iter_mut().find(|c| c.id == id) {
                        Some(c) => c.insert = v,
                        None => return false,
                    }
                }
            }
        }
        let vis = visible_count(Self::mixer_area().w);
        if v > 0 && self.studio.all_inserts {
            // the strip the signal now goes through is the selected one
            self.studio.inserts.selected = v;
            self.studio.inserts.used = self.studio.inserts.used.max(v);
            self.studio.inserts.reveal(v, vis);
        }
        true
    }

    /// A press on a selector: a drag changes the number, a press that never changed it types one.
    pub(super) fn selector_press(&mut self, t: Target, y: f32) {
        let v = self.selector_value(t);
        self.drag = Some(Drag::Insert(InsertDrag::Selector(t, y, v)));
    }

    /// The open Insert selector menu, if any: each item's id, text and rectangle in window coordinates (for tests and
    /// for the pointer).
    pub fn insert_menu_items(&self) -> Option<Vec<(u32, String, Rect)>> {
        let p = self.popup.as_ref()?;
        if !matches!(
            p.kind,
            PopupKind::InsertPick(_)
                | PopupKind::InsertFxAdd(_)
                | PopupKind::InsertFxRow(..)
                | PopupKind::InsertKey(..)
                | PopupKind::InsertDelete(_)
                | PopupKind::InsertSendMenu(_)
                | PopupKind::InsertAutoClear(..)
                | PopupKind::RackRoute(_)
                | PopupKind::Clip(_)
        ) {
            return None;
        }
        let rects = p.item_rects();
        Some(
            p.items
                .iter()
                .zip(rects)
                .map(|(i, r)| (i.id, i.text.clone(), r))
                .collect(),
        )
    }

    /// The button went up after a press on a selector. Without a drag the selector opens its menu at the pointer (the
    /// original's `InsertSelector::mouseUp` -> `showMenu`); a drag already set the number in `insert_drag_move`.
    pub(super) fn insert_release(&mut self, d: InsertDrag, at: Option<(f32, f32)>) {
        if let InsertDrag::Selector(t, _, v0) = d {
            if self.selector_value(t) == v0 {
                if let Some((x, y)) = at {
                    self.open_selector_menu(t, x, y);
                }
            }
        }
    }

    /// The numbers the selector menu lists besides the current one: every used number, the first free one and the two
    /// neighbours of the current value, sorted, at most 60 (the original's `showMenu`).
    fn insert_menu_numbers(&self, t: Target) -> Vec<i64> {
        let m = &self.studio.inserts;
        let mut used: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
        // the original's `usedInserts`: clips, Channel Rack channels and the Mixer Inserts
        used.extend(m.clip_insert.values().copied().filter(|n| *n > 0));
        used.extend(
            self.studio
                .rack
                .channels
                .iter()
                .map(|c| c.insert)
                .filter(|n| *n > 0),
        );
        used.extend(m.records.keys().copied());
        let value = self.selector_value(t);
        let mut free = 1;
        while used.contains(&free) && free < sel::MAX_INSERT {
            free += 1;
        }
        used.insert(free);
        for d in -2..=2 {
            let n = value + d;
            if (1..=sel::MAX_INSERT).contains(&n) {
                used.insert(n);
            }
        }
        used.into_iter().take(60).collect()
    }

    /// The clip menu's "Mixer Insert" entry for audio clip `i`: the Inserts in use, the next free one and "No insert".
    pub(super) fn clip_insert_item(&self, i: usize) -> Option<MenuItem> {
        let c = &self.studio.clips[i];
        // notes play through their instrument (the rack channel or the MIDI track is routed): only audio is routed by the clip
        let audio = match self.manager.as_ref() {
            Some(m) => m
                .project()
                .clips
                .iter()
                .any(|k| k.id == c.id && k.kind == yamaar_model::ClipKind::Audio),
            None => c.source.is_some(),
        };
        if !audio {
            return None;
        }
        let t = Target::Clip(c.id);
        let value = self.selector_value(t);
        let numbers = std::iter::once(0).chain(self.insert_menu_numbers(t));
        let mut item = MenuItem::new(u32::MAX, "Mixer Insert");
        item.sub = numbers
            .map(|n| {
                let text = if n == 0 {
                    "No insert (the track's own strip)".to_string()
                } else {
                    format!("Insert {n}")
                };
                MenuItem::ticked(CLIP_INSERT_BASE + n as u32, &text, true, n == value)
            })
            .collect();
        Some(item)
    }

    /// Routes every selected audio clip to Insert `n` (0 = none), one undo step.
    pub(super) fn route_selected_clips(&mut self, n: i64) {
        let ids: Vec<i64> = (0..self.studio.clips.len())
            .filter(|i| self.studio.clips[*i].selected && self.clip_insert_item(*i).is_some())
            .map(|i| self.studio.clips[i].id)
            .collect();
        self.as_one_undo_step(|a| {
            for id in ids {
                a.set_selector(Target::Clip(id), n);
            }
        });
    }

    fn open_selector_menu(&mut self, t: Target, x: f32, y: f32) {
        let value = self.selector_value(t);
        let mut items = vec![MenuItem::new(1, "No insert (the normal route)")];
        items[0].ticked = value == 0;
        items.push(MenuItem::separator());
        for n in self.insert_menu_numbers(t) {
            // the item id is the number + 2 (1 = no insert, `TYPE_ITEM` = type a number)
            let mut it = MenuItem::new((n + 2) as u32, &format!("Insert {n}"));
            it.ticked = n == value;
            items.push(it);
        }
        items.push(MenuItem::separator());
        items.push(MenuItem::new(TYPE_ITEM, "Type a number..."));
        self.popup = Some(Popup::new(PopupKind::InsertPick(t), x, y, 0.0, items, None));
    }

    /// Opens the selector's "type a number" text box directly for `t` (the menu's "Type a number..." item, and a
    /// double click on the selector, both land here). Any open popup or in-progress drag on the selector is cleared
    /// first, so a double click's own mouse-up does not reopen the click menu over the text box.
    pub(super) fn start_insert_type(&mut self, t: Target) {
        self.popup = None;
        self.drag = None;
        let v = self.selector_value(t);
        self.studio.inserts.edit = Some(TextEdit {
            target: t,
            text: if v > 0 { v.to_string() } else { String::new() },
            fresh: true,
        });
    }

    /// A pick in the selector menu sets the number (one undo step) or starts typing it.
    pub(super) fn insert_pick_action(&mut self, t: Target, id: u32) {
        match id {
            1 => self.as_one_undo_step(|a| {
                a.set_selector(t, 0);
            }),
            TYPE_ITEM => self.start_insert_type(t),
            n if n >= 2 => {
                let v = i64::from(n) - 2;
                self.as_one_undo_step(|a| {
                    a.set_selector(t, v);
                });
            }
            _ => {}
        }
    }

    /// The wheel over a selector steps the number by one (up = higher). True if it was over `t`'s selector.
    pub(super) fn selector_wheel(&mut self, t: Target, dy: f32) -> bool {
        let v = self.selector_value(t);
        let next = if dy < 0.0 { v.saturating_add(1) } else { v - 1 };
        self.as_one_undo_step(|a| {
            a.set_selector(t, next.clamp(0, sel::MAX_INSERT));
        });
        true
    }

    /// Runs an edit that is not a mouse gesture (a typed number, the wheel) and makes it one undo step when it changed anything.
    pub(super) fn as_one_undo_step(&mut self, f: impl FnOnce(&mut Self)) {
        let backed = self.is_backed();
        if backed {
            self.sync_to_model();
            if let Some(m) = self.manager.as_mut() {
                m.drop_step();
                m.begin_step();
            }
        }
        let before = self.mix();
        f(self);
        if before.sig() != self.mix().sig() {
            if backed {
                self.committed += 1;
                self.sync_to_model();
            } else {
                self.push_undo(before);
                self.redo.clear();
            }
            self.mark_dirty();
            self.refresh_history_flags();
        }
    }

    /// Ends the number being typed: `commit` applies it, a text that is not accepted keeps the old value and says why.
    pub(super) fn insert_edit_finish(&mut self, commit: bool) -> bool {
        let Some(e) = self.studio.inserts.edit.take() else {
            return false;
        };
        if commit {
            match sel::parse_text(&e.text) {
                Some(v) => {
                    self.as_one_undo_step(|a| {
                        a.set_selector(e.target, v);
                    });
                }
                None => {
                    self.studio.status_message =
                        "Type a whole number from 0 to 1000000000; the Insert was not changed."
                            .into();
                }
            }
        }
        true
    }

    pub(super) fn insert_edit_key(&mut self, k: AppKey) -> bool {
        match k {
            AppKey::Enter => {
                self.insert_edit_finish(true);
            }
            AppKey::Escape => {
                self.insert_edit_finish(false);
            }
            AppKey::Backspace => {
                if let Some(e) = self.studio.inserts.edit.as_mut() {
                    if e.fresh {
                        e.text.clear();
                        e.fresh = false;
                    } else {
                        e.text.pop();
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Typed text for the open selector.
    pub(super) fn insert_edit_text(&mut self, ch: char) -> bool {
        let Some(e) = self.studio.inserts.edit.as_mut() else {
            return false;
        };
        if !ch.is_control() && e.text.chars().count() < 12 {
            if e.fresh {
                e.text.clear();
                e.fresh = false;
            }
            e.text.push(ch);
        }
        true
    }

    /// Makes Insert `n` the selected one and brings its strip into view.
    pub fn select_insert(&mut self, n: i64) {
        let vis = visible_count(Self::mixer_area().w);
        self.studio.inserts.selected = n;
        self.studio.inserts.reveal(n, vis);
    }

    /// The Mixer state of the Inserts (for the host and tests).
    pub fn insert_mixer(&self) -> &InsertMixer {
        &self.studio.inserts
    }

    /// The effect rows of an Insert strip: an effect's menu, or "Add effect" on the first empty row.
    fn open_insert_fx_menu(&mut self, n: i64, slot: usize, x: f32, y: f32) {
        let u = self.studio.inserts.record(n);
        if slot > u.effect_tags.len() {
            return;
        }
        if slot == u.effect_tags.len() {
            self.open_insert_add_menu(n, x, y);
            return;
        }
        self.studio.plugin_sel = slot;
        let mut items = vec![
            MenuItem::new(
                1,
                if u.effect_off[slot] {
                    "Un-bypass"
                } else {
                    "Bypass"
                },
            ),
            MenuItem::new(2, "Remove"),
            MenuItem::enabled(3, "Move earlier", slot > 0),
            MenuItem::enabled(4, "Move later", slot + 1 < u.effect_tags.len()),
            MenuItem::separator(),
            MenuItem::new(6, "Edit in the Plugins tab"),
        ];
        if let Some(h) = self.studio.inserts.plugin_of(n, &u.effect_tags[slot]) {
            let bad = !h.problem.is_empty();
            items.push(MenuItem::enabled(7, "Open plug-in editor", !bad));
            items.push(MenuItem::enabled(8, "Reactivate plug-in", bad));
        }
        let kind = PopupKind::InsertFxRow(n, slot);
        self.popup = Some(Popup::new(kind, x, y, 0.0, items, None));
    }

    pub(super) fn open_insert_add_menu(&mut self, n: i64, x: f32, y: f32) {
        let mut items = vec![
            MenuItem::new(1, "Parametric EQ"),
            MenuItem::new(2, "Compressor"),
            MenuItem::new(3, "Reverb"),
            MenuItem::new(4, "Delay"),
            MenuItem::new(5, "YamAar Tune (automatic pitch correction)"),
            super::insert_fx::kit_menu(true),
        ];
        // an Insert has no notes: only effects are offered
        items.extend(self.installed_plugins_menu(false, true));
        let kind = PopupKind::InsertFxAdd(n);
        self.popup = Some(Popup::new(kind, x, y, 0.0, items, None));
    }

    /// "Add effect" was picked for Insert `n`.
    pub(super) fn insert_fx_add_action(&mut self, n: i64, id: u32) {
        let tag = match id {
            1 => "eq",
            2 => "compressor",
            3 => "reverb",
            4 => "delay",
            5 => "tune",
            _ => match super::insert_fx::kit_tag(id) {
                Some(tag) => tag,
                None => {
                    if let Some(request) = self.installed_plugin_request(id, 0) {
                        self.ask_insert_plugin(n, request);
                    }
                    return;
                }
            },
        };
        self.insert_fx_add(n, tag);
    }

    /// An item of an effect's menu was picked.
    pub(super) fn insert_fx_row_action(&mut self, n: i64, slot: usize, id: u32) {
        if id == 6 {
            self.studio.plugin_sel = slot;
            self.studio.open_page = 3;
        } else if id == 7 || id == 8 {
            self.insert_plugin_window(n, slot, id == 8);
        } else {
            self.insert_fx_action(n, slot, id);
        }
    }

    /// The "+ Sends" row of a stand-alone Insert: existing sends (click to remove), then every Return track not already
    /// receiving one (click to add). Level, pre/post and send automation are not editable here yet (see
    /// `KNOWN_LIMITATIONS.md`); a new send starts at unity, post-fader, enabled.
    fn open_insert_send_menu(&mut self, n: i64, x: f32, y: f32) {
        let u = self.studio.inserts.record(n);
        let rows = &self.studio.tracks;
        let mut items = Vec::new();
        for (k, id) in u.send_returns.iter().enumerate() {
            let name = rows
                .iter()
                .find(|t| t.id == *id)
                .map_or_else(|| "Return".to_string(), |t| t.header.name.clone());
            items.push(MenuItem::new(
                k as u32 + 1,
                &format!("Remove send to {name}"),
            ));
        }
        let returns: Vec<_> = rows.iter().filter(|t| t.lane.is_return).collect();
        if !u.send_returns.is_empty() && !returns.is_empty() {
            items.push(MenuItem::separator());
        }
        for (k, t) in returns.iter().enumerate() {
            let already = u.send_returns.contains(&t.id);
            items.push(MenuItem::enabled(
                1000 + k as u32,
                &format!(
                    "Send to {}{}",
                    t.header.name,
                    if already { "   (already sending)" } else { "" }
                ),
                !already,
            ));
        }
        if items.is_empty() {
            items.push(MenuItem::new(
                0,
                "No Return tracks yet - add one in Studio Mode",
            ));
        }
        self.popup = Some(Popup::new(
            PopupKind::InsertSendMenu(n),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    /// A pick in the "+ Sends" menu of stand-alone Insert `n`: add or remove a send, one undo step.
    pub(super) fn insert_send_menu_action(&mut self, n: i64, id: u32) {
        if id == 0 {
            return;
        }
        if id >= 1000 {
            let k = (id - 1000) as usize;
            let Some(ret_id) = self
                .studio
                .tracks
                .iter()
                .filter(|t| t.lane.is_return)
                .nth(k)
                .map(|t| t.id)
            else {
                return;
            };
            self.insert_send_edit(n, ret_id, true);
        } else {
            let sends = self.studio.inserts.record(n).send_returns;
            if let Some(ret) = sends.get((id - 1) as usize) {
                self.insert_send_edit(n, *ret, false);
            }
        }
    }

    /// Right click on a stand-alone Insert's fader or pan (Inserts view): "Clear fader / pan automation" (enabled
    /// only when that lane has points). A mapped Insert's fader and pan are the track's, edited in Studio Mode like
    /// before; this menu does not appear over them.
    pub(super) fn insert_auto_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some((n, sx, s, area)) = self.insert_strip_at(x, y) else {
            return false;
        };
        if self.studio.inserts.mapped.contains_key(&n) {
            return false;
        }
        let g = strip_geometry(STRIP_W, area.h - SCROLL_H, &s);
        let (lx, ly) = (x - sx, y - area.y);
        let rec = self.studio.inserts.record(n);
        let fader_abs = Rect::new(sx + g.fader.x, area.y + g.fader.y, g.fader.w, g.fader.h);
        if hit(fader_abs, x, y) {
            let items = vec![MenuItem::enabled(
                1,
                "Clear fader automation",
                !rec.volume_auto.is_empty(),
            )];
            let items = self.with_control_menu(items, n, InsertAutoParam::Volume);
            self.popup = Some(Popup::new(
                PopupKind::InsertAutoClear(n, InsertAutoParam::Volume),
                x,
                y,
                0.0,
                items,
                None,
            ));
            return true;
        }
        if hit(g.pan, lx, ly) {
            let items = vec![MenuItem::enabled(
                1,
                "Clear pan automation",
                !rec.pan_auto.is_empty(),
            )];
            let items = self.with_control_menu(items, n, InsertAutoParam::Pan);
            self.popup = Some(Popup::new(
                PopupKind::InsertAutoClear(n, InsertAutoParam::Pan),
                x,
                y,
                0.0,
                items,
                None,
            ));
            return true;
        }
        false
    }

    /// The menu of a fader or pan with the entries every control has (lane, automation clip, MIDI learn) after its own.
    fn with_control_menu(
        &self,
        mut items: Vec<MenuItem>,
        n: i64,
        param: InsertAutoParam,
    ) -> Vec<MenuItem> {
        if self.is_backed() {
            let ch = yamaar_model::routing::ChannelRef::Insert(n);
            let t = match param {
                InsertAutoParam::Volume => yamaar_model::fx::AutoTarget::Volume(ch),
                InsertAutoParam::Pan => yamaar_model::fx::AutoTarget::Pan(ch),
            };
            items.push(MenuItem::separator());
            items.extend(self.control_menu(t));
            items.retain(|i| i.text != "Clear automation lane"); // the menu's own first entry does that
        }
        items
    }

    /// Right-click on the header of a Insert strip: "Delete Insert N". Content is never deleted: the clips and Channel Rack
    /// channels routed to the Insert keep everything and play into no Insert; the Insert's own fader, pan, effects and sends go.
    pub(super) fn insert_delete_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some((n, sx, _, area)) = self.insert_strip_at(x, y) else {
            return false;
        };
        let (lx, ly) = (x - sx, y - area.y);
        if !(0.0..STRIP_W).contains(&lx) || !(0.0..28.0).contains(&ly) {
            return false;
        }
        let mapped = self.studio.inserts.mapped.contains_key(&n);
        let text = if mapped {
            format!("Delete Insert {n} (it is a Studio track's strip)")
        } else {
            format!("Delete Insert {n}")
        };
        let items = vec![MenuItem::enabled(1, &text, !mapped)];
        self.popup = Some(Popup::new(
            PopupKind::InsertDelete(n),
            x,
            y,
            0.0,
            items,
            None,
        ));
        true
    }

    /// "Delete Insert N" was picked (stand-alone Insert): one undo step.
    pub(super) fn insert_delete_action(&mut self, n: i64, id: u32) {
        if id != 1 || self.studio.inserts.mapped.contains_key(&n) {
            return;
        }
        let kept = self
            .studio
            .inserts
            .clip_insert
            .values()
            .filter(|v| **v == n)
            .count();
        let chans = self
            .studio
            .rack
            .channels
            .iter()
            .filter(|c| c.insert == n)
            .count();
        let had_record = self.studio.inserts.records.contains_key(&n);
        if kept == 0 && chans == 0 && !had_record {
            self.studio.status_message = format!("Insert {n} is empty: nothing to delete.");
            return;
        }
        if self.is_backed() {
            // the project deletes it (ProjectManager::DeleteInsert): records, routing, Rack channels, one undo step
            let Some(insert) = yamaar_model::ids::InsertNo::new(n) else {
                return;
            };
            match self.apply_command(yamaar_edit::manager::ProjectCommand::DeleteInsert { insert })
            {
                Ok(()) => {
                    if self.studio.inserts.selected == n {
                        self.studio.inserts.selected = 0;
                    }
                    self.studio.status_message = format!(
                        "Deleted Insert {n}. {kept} clip(s) and {chans} channel(s) were kept and now play into no Insert. Undo restores it."
                    );
                }
                Err(e) => self.studio.status_message = e.to_string(),
            }
            return;
        }
        self.as_one_undo_step(|a| {
            a.studio.inserts.records.remove(&n);
            a.studio.inserts.clip_insert.retain(|_, v| *v != n);
            for c in a.studio.rack.channels.iter_mut().filter(|c| c.insert == n) {
                c.insert = 0;
            }
            if a.studio.inserts.selected == n {
                a.studio.inserts.selected = 0;
            }
        });
        self.studio.status_message = format!(
            "Deleted Insert {n}. {kept} clip(s) and {chans} channel(s) were kept and now play into no Insert. Undo restores it."
        );
    }

    /// A pick of the fader / pan automation clear menu: one undo step, same as clearing a track's (`tracks.rs`).
    pub(super) fn insert_auto_clear_action(&mut self, n: i64, param: InsertAutoParam, id: u32) {
        let ch = yamaar_model::routing::ChannelRef::Insert(n);
        let t = match param {
            InsertAutoParam::Volume => yamaar_model::fx::AutoTarget::Volume(ch),
            InsertAutoParam::Pan => yamaar_model::fx::AutoTarget::Pan(ch),
        };
        if self.control_action(t, id) || id != 1 {
            return;
        }
        self.as_one_undo_step(|a| {
            a.studio.inserts.edit(n, |u| match param {
                InsertAutoParam::Volume => u.volume_auto.clear(),
                InsertAutoParam::Pan => u.pan_auto.clear(),
            });
        });
        let label = match param {
            InsertAutoParam::Volume => "Fader",
            InsertAutoParam::Pan => "Pan",
        };
        self.studio.status_message = format!("Insert {n} {label} automation cleared.");
    }
}
