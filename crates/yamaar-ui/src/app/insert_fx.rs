//! The effect chain of a fixed Mixer Insert on the Plugins tab: the same cards, knobs, EQ graph and side-chain button a Studio
//! track has. Every edit is a typed project command on the Insert's channel (`ChannelRef::Insert`, ADR-0020), so every view
//! edits one record. Without an open project (the demo) the edit goes to the view's own record.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::fxeditor::{
    default_param, editor_layout, eq_band_at, param_normalised, param_steps, param_value,
    x_to_freq, y_to_db,
};
use crate::insert_mixer::InsertUi;
use crate::plugins::{add_button, card_rects_at, editor_rect, LIST_TOP, LIST_W};
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::TrackId;
use yamaar_model::routing::ChannelRef;
use yamaar_model::{strip, Effect, EffectKind};

/// Item ids of the effects of the shared table (`yamaar_fxparams::kit`) in every "Add effect" menu: this + their position.
const KIT_BASE: u32 = 40;

/// The "More effects" entry of the "Add effect" menus.
pub(super) fn kit_menu(enabled: bool) -> MenuItem {
    let mut item = MenuItem::enabled(u32::MAX, "More effects", enabled);
    item.sub = yamaar_fxparams::kit::KITS
        .iter()
        .enumerate()
        .map(|(i, k)| {
            MenuItem::enabled(
                KIT_BASE + i as u32,
                &format!("{} ({})", k.name, k.kind),
                enabled,
            )
        })
        .collect();
    item
}

/// The effect tag of a `kit_menu` item.
pub(super) fn kit_tag(id: u32) -> Option<&'static str> {
    let at = id.checked_sub(KIT_BASE)? as usize;
    yamaar_fxparams::kit::KITS.get(at).map(|k| k.tag)
}

/// A control of an Insert's effect editor held by the mouse: Insert, chain position and what is dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum InsertFxDrag {
    /// Parameter, pointer x / y and value at press.
    Knob(i64, usize, usize, f32, f32, f32),
    /// EQ band and the graph's rectangle in window coordinates.
    EqNode(i64, usize, usize, Rect),
    /// A parameter row of a hosted plug-in: Insert, effect id, parameter position and the slider in window coordinates.
    Hosted(i64, i64, usize, Rect),
}

impl StudioApp {
    /// The project's effect at chain position `slot` of Insert `n`.
    fn insert_effect(&self, n: i64, slot: usize) -> Option<Effect> {
        let p = self.manager.as_ref()?.project();
        let t = strip::strip(p, ChannelRef::Insert(n))?;
        t.effects
            .iter()
            .filter(|e| e.kind != EffectKind::Synth)
            .nth(slot)
            .cloned()
    }

    fn insert_say(&mut self, e: impl std::fmt::Display) {
        self.studio.status_message = e.to_string();
    }

    /// Asks the host for something about a plug-in of Insert `n`.
    pub(super) fn ask_insert_plugin(&mut self, n: i64, request: PluginRequest) {
        self.plugin_requests.push(PluginRequest::OnInsert {
            insert: n,
            request: Box::new(request),
        });
    }

    /// Opens the window of the plug-in at chain position `slot` of Insert `n`, or puts it back into the signal path.
    pub(super) fn insert_plugin_window(&mut self, n: i64, slot: usize, reactivate: bool) {
        let u = self.studio.inserts.record(n);
        let tag = u.effect_tags.get(slot).map_or("", String::as_str);
        let Some(h) = self.studio.inserts.plugin_of(n, tag) else {
            return;
        };
        let effect_id = h.effect_id;
        let request = if reactivate {
            PluginRequest::Reactivate { row: 0, effect_id }
        } else {
            PluginRequest::OpenEditor {
                row: 0,
                effect_id,
                title: format!("{} - Insert {n}", h.name),
            }
        };
        self.ask_insert_plugin(n, request);
    }

    /// Puts a hosted plug-in at the end of Insert `n`'s chain, one undo step; `make` builds its effect for the id the project
    /// offers. Returns the effect id or why it cannot be done.
    pub fn add_plugin_to_insert(
        &mut self,
        n: i64,
        make: impl FnOnce(i64) -> Result<Effect, String>,
    ) -> Result<i64, String> {
        self.sync_to_model();
        let m = self.manager.as_ref().ok_or("no project is open")?;
        let id = yamaar_model::fx::next_effect_id(m.project());
        let effect = make(id)?;
        let c = C::AddHostedEffect {
            channel: ChannelRef::Insert(n),
            effect,
        };
        self.apply_command(c).map_err(|e| e.to_string())?;
        let len = self.studio.inserts.record(n).effect_tags.len();
        self.studio.plugin_sel = len.saturating_sub(1);
        Ok(id)
    }

    /// Sets parameter `at` of a hosted plug-in on Insert `n` (0..1) and asks the host to send it on.
    fn insert_plugin_param(&mut self, n: i64, effect_id: i64, at: usize, v: f32) -> bool {
        let Some(p) = self
            .studio
            .inserts
            .plugin_mut(n, effect_id)
            .and_then(|h| h.params.get_mut(at))
        else {
            return false;
        };
        let v = v.clamp(0.0, 1.0);
        if (p.value - v).abs() < 1e-6 {
            return false;
        }
        p.value = v;
        let id = p.id;
        // a drag makes many requests for one parameter: only the last one matters
        let same = |r: &PluginRequest| {
            matches!(r, PluginRequest::OnInsert { insert, request } if *insert == n
                && matches!(**request, PluginRequest::SetParam { effect_id: e, id: i, .. } if (e, i) == (effect_id, id)))
        };
        if self.plugin_requests.last().is_some_and(same) {
            self.plugin_requests.pop();
        }
        let request = PluginRequest::SetParam {
            row: 0,
            effect_id,
            id,
            value: f64::from(v),
        };
        self.ask_insert_plugin(n, request);
        true
    }

    /// The parameter row of the hosted plug-in shown for an Insert under a point of the zone.
    fn insert_plugin_row(
        &self,
        n: i64,
        effect_id: i64,
        zone: Rect,
        (lx, ly): (f32, f32),
    ) -> Option<crate::hostparams::Row> {
        let h = self.studio.inserts.plugin(n, effect_id)?;
        let card = editor_rect(zone.w, zone.h);
        crate::hostparams::row_at(card, self.studio.hosted_scroll, h.params.len(), lx, ly)
    }

    /// A press on the parameter panel of a hosted plug-in of an Insert.
    fn insert_plugin_press(
        &mut self,
        n: i64,
        slot: usize,
        effect_id: i64,
        zone: Rect,
        x: f32,
        y: f32,
    ) {
        use crate::hostparams::{key_button, selector_hit, value_at, SelectorHit};
        let (lx, ly) = (x - zone.x, y - zone.y);
        let Some(h) = self.studio.inserts.plugin(n, effect_id) else {
            return;
        };
        if h.has_key && hit(key_button(editor_rect(zone.w, zone.h)), lx, ly) {
            return self.open_insert_key_menu(n, slot, x, y);
        }
        let Some(r) = self.insert_plugin_row(n, effect_id, zone, (lx, ly)) else {
            return;
        };
        if lx < r.track.x - 4.0 {
            return; // the parameter's name
        }
        let track = Rect::new(zone.x + r.track.x, r.track.y, r.track.w, r.track.h);
        let p = &h.params[r.index];
        if p.is_selector() {
            let (now, last) = (p.selected(), p.steps as usize);
            let to = match selector_hit(track, x) {
                SelectorHit::Previous if now > 0 => now - 1,
                SelectorHit::Next if now < last => now + 1,
                _ => return,
            };
            let v = p.value_of_program(to);
            self.insert_plugin_param(n, effect_id, r.index, v);
            return;
        }
        self.insert_plugin_param(n, effect_id, r.index, value_at(track, x));
        let drag = InsertFxDrag::Hosted(n, effect_id, r.index, track);
        self.drag = Some(Drag::InsertFx(drag));
    }

    /// Right-click on a parameter of a hosted plug-in of an Insert: back to the plug-in's default value.
    pub(super) fn insert_plugin_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some((n, u, sel, zone)) = self.insert_page(x, y) else {
            return false;
        };
        let id = u
            .effect_tags
            .get(sel)
            .and_then(|t| crate::studio::hosted_id(t));
        let at = (x - zone.x, y - zone.y);
        let Some((id, r)) = id.and_then(|id| Some((id, self.insert_plugin_row(n, id, zone, at)?)))
        else {
            return false;
        };
        let to = self
            .studio
            .inserts
            .plugin(n, id)
            .map_or(0.0, |h| h.params[r.index].default);
        self.insert_plugin_param(n, id, r.index, to);
        true
    }

    /// Adds a built-in effect at the end of Insert `n`'s chain, one undo step, and selects it.
    pub(super) fn insert_fx_add(&mut self, n: i64, tag: &str) {
        let params = crate::fxmath::default_params(tag).unwrap_or_default();
        if self.is_backed() {
            let c = C::AddEffect {
                channel: ChannelRef::Insert(n),
                kind: EffectKind::from_tag(tag),
                params: params.into_iter().map(f64::from).collect(),
            };
            if let Err(e) = self.apply_command(c) {
                return self.insert_say(e);
            }
        } else {
            self.as_one_undo_step(|a| a.studio.inserts.edit(n, |u| u.push_effect(tag, params)));
        }
        let len = self.studio.inserts.record(n).effect_tags.len();
        self.studio.plugin_sel = len.saturating_sub(1);
        self.insert_say(format!(
            "Added {} to Insert {n}.",
            crate::studio::insert_name(tag)
        ));
    }

    /// The chain actions the Studio's insert menu has: 1 bypass, 2 remove, 3 up, 4 down, 5 power. One undo step.
    pub(super) fn insert_fx_action(&mut self, n: i64, slot: usize, id: u32) {
        let len = self.studio.inserts.record(n).effect_tags.len();
        let to = match id {
            3 => slot.checked_sub(1),
            4 => Some(slot + 1).filter(|t| *t < len),
            _ => Some(slot),
        };
        let (true, Some(to)) = (slot < len, to) else {
            return;
        };
        if let (3 | 4, Some(p)) = (id, self.manager.as_ref()) {
            let channel = ChannelRef::Insert(n);
            let chain = yamaar_model::strip::strip(p.project(), channel).map(|t| t.effects.clone());
            let strip = self.studio.inserts.virtual_base + n;
            let what = super::reorder_ui::Move {
                insert: Some(n),
                row: 0,
                slot,
                id,
            };
            if chain.is_some_and(|c| self.ask_before_move(strip, &c, (slot, to), what)) {
                return;
            }
        }
        if let Some(e) = self.insert_effect(n, slot) {
            let (channel, effect) = (ChannelRef::Insert(n), e.id);
            let set = |enabled, bypassed| C::SetEffect {
                channel,
                effect,
                enabled,
                bypassed,
                params: None,
            };
            let c = match id {
                1 => set(e.enabled, !e.bypassed),
                5 => set(!e.enabled, e.bypassed),
                2 => C::RemoveEffect { channel, effect },
                3 | 4 => C::MoveEffect {
                    channel,
                    effect,
                    to,
                },
                _ => return,
            };
            if let Err(e) = self.apply_command(c) {
                return self.insert_say(e);
            }
        } else {
            self.as_one_undo_step(|a| {
                a.studio.inserts.edit(n, |u| match id {
                    1 => u.effect_off[slot] = !u.effect_off[slot],
                    5 => u.effect_disabled[slot] = !u.effect_disabled[slot],
                    2 => u.remove_effect(slot),
                    3 | 4 => u.swap_effects(slot, to),
                    _ => {}
                });
            });
        }
        let len = self.studio.inserts.record(n).effect_tags.len();
        self.studio.plugin_sel = match id {
            2 => self.studio.plugin_sel.min(len.saturating_sub(1)),
            _ => to,
        };
    }

    /// Sets a parameter inside the open gesture; a stepped parameter snaps to its steps.
    fn insert_fx_param(&mut self, n: i64, slot: usize, param: usize, v: f32) {
        let u = self.studio.inserts.record(n);
        let Some(tag) = u.effect_tags.get(slot) else {
            return;
        };
        let steps = param_steps(tag, param);
        let mut v = v.clamp(0.0, 1.0);
        if steps > 1 {
            v = (v * (steps - 1) as f32).round() / (steps - 1) as f32;
        }
        if let Some(e) = self.insert_effect(n, slot) {
            if param >= e.params.len() {
                return;
            }
            let mut params = e.params.clone();
            params[param] = f64::from(v);
            let c = C::SetEffect {
                channel: ChannelRef::Insert(n),
                effect: e.id,
                enabled: e.enabled,
                bypassed: e.bypassed,
                params: Some(params),
            };
            if let Err(e) = self.typed_in_gesture(c) {
                return self.insert_say(e);
            }
            let t = yamaar_model::fx::AutoTarget::Effect {
                channel: ChannelRef::Insert(n),
                effect: e.id,
                param: param as i64,
            };
            self.record_control(t, f64::from(v));
        }
        self.studio.inserts.edit(n, |u| {
            if let Some(p) = u.effect_params.get_mut(slot).and_then(|p| p.get_mut(param)) {
                *p = v;
            }
        });
    }

    /// The Insert the Plugins tab shows, its record, the selected chain position and the zone.
    fn insert_page(&self, x: f32, y: f32) -> Option<(i64, InsertUi, usize, Rect)> {
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 3 || !hit(zone, x, y) {
            return None;
        }
        let n = self.studio.fx_insert()?;
        let u = self.studio.inserts.record(n);
        let sel = self
            .studio
            .plugin_sel
            .min(u.effect_tags.len().saturating_sub(1));
        Some((n, u, sel, zone))
    }

    fn graph_in_window(zone: Rect, g: Rect) -> Rect {
        Rect::new(zone.x + g.x, zone.y + g.y, g.w, g.h)
    }

    /// A press on the Plugins tab while it shows an Insert's chain. True when the press was used.
    pub(super) fn insert_page_click(&mut self, x: f32, y: f32) -> bool {
        let Some((n, u, sel, zone)) = self.insert_page(x, y) else {
            return false;
        };
        let (lx, ly) = (x - zone.x, y - zone.y);
        if hit(add_button(), lx, ly) {
            self.open_insert_add_menu(n, x, y);
            return true;
        }
        let len = u.effect_tags.len();
        if ly >= LIST_TOP && lx < LIST_W {
            let scroll = self.studio.chain_scroll_for(zone.h, len);
            for (slot, g) in card_rects_at(len, scroll).iter().enumerate() {
                let buttons = [
                    (g.power, 5),
                    (g.bypass, 1),
                    (g.up, 3),
                    (g.down, 4),
                    (g.remove, 2),
                ];
                if let Some((_, id)) = buttons.into_iter().find(|(r, _)| hit(*r, lx, ly)) {
                    self.insert_fx_action(n, slot, id);
                    return true;
                }
                if hit(g.card, lx, ly) {
                    self.studio.plugin_sel = slot;
                    self.studio.hosted_scroll = 0;
                    return true;
                }
            }
        }
        let Some(tag) = u.effect_tags.get(sel) else {
            return true;
        };
        if let Some(id) = crate::studio::hosted_id(tag) {
            self.insert_plugin_press(n, sel, id, zone, x, y);
            return true;
        }
        let params = u.params_of(sel);
        let lay = editor_layout(editor_rect(zone.w, zone.h), tag, self.studio.eq_band);
        match tag.as_str() {
            "compressor" if hit(lay.sync_button, lx, ly) => {
                self.open_insert_key_menu(n, sel, x, y);
                return true;
            }
            "delay" if hit(lay.sync_button, lx, ly) => {
                let p = crate::fxmath::DELAY_SYNC;
                let v = if params[p] >= 0.5 { 0.0 } else { 1.0 };
                self.insert_fx_param(n, sel, p, v);
                return true;
            }
            "eq" => {
                if let Some(b) = lay.band_buttons.iter().position(|r| hit(*r, lx, ly)) {
                    self.studio.eq_band = b;
                    return true;
                }
                let graph = Self::graph_in_window(zone, lay.graph);
                if let Some(b) = eq_band_at(graph, &params, x, y) {
                    self.studio.eq_band = b;
                    self.drag = Some(Drag::InsertFx(InsertFxDrag::EqNode(n, sel, b, graph)));
                    return true;
                }
            }
            _ => {}
        }
        if let Some((p, _)) = lay.knobs.iter().find(|(_, r)| hit(*r, lx, ly)) {
            let v = params.get(*p).copied().unwrap_or(0.0);
            self.drag = Some(Drag::InsertFx(InsertFxDrag::Knob(n, sel, *p, x, y, v)));
        }
        true
    }

    pub(super) fn insert_fx_drag(&mut self, d: InsertFxDrag, x: f32, y: f32) -> bool {
        match d {
            InsertFxDrag::Knob(n, s, p, x0, y0, v0) => {
                self.insert_fx_param(n, s, p, v0 + ((x - x0) - (y - y0)) / 220.0);
            }
            InsertFxDrag::EqNode(n, s, b, g) => {
                let (f, db) = (b * 3, b * 3 + 1);
                self.insert_fx_param(n, s, f, param_normalised("eq", f, x_to_freq(x, g)));
                self.insert_fx_param(n, s, db, param_normalised("eq", db, y_to_db(y, g)));
            }
            InsertFxDrag::Hosted(n, id, at, track) => {
                return self.insert_plugin_param(n, id, at, crate::hostparams::value_at(track, x));
            }
        }
        true
    }

    /// Double click on a knob or an EQ node: back to its default, one undo step.
    pub(super) fn insert_fx_double_click(&mut self, x: f32, y: f32) -> bool {
        let Some((n, u, sel, zone)) = self.insert_page(x, y) else {
            return false;
        };
        let (lx, ly) = (x - zone.x, y - zone.y);
        if lx < LIST_W && ly >= LIST_TOP {
            // a card of a hosted plug-in opens its window; the buttons on it keep their own meaning
            let len = u.effect_tags.len();
            let cards = card_rects_at(len, self.studio.chain_scroll_for(zone.h, len));
            let on = cards.iter().position(|g| {
                let buttons = [g.power, g.bypass, g.up, g.down, g.remove];
                hit(g.card, lx, ly) && !buttons.iter().any(|b| hit(*b, lx, ly))
            });
            let plugin = |slot: usize| self.studio.inserts.plugin_of(n, &u.effect_tags[slot]);
            let Some(slot) = on.filter(|s| plugin(*s).is_some_and(|h| h.problem.is_empty())) else {
                return false;
            };
            self.insert_plugin_window(n, slot, false);
            return true;
        }
        let Some(tag) = u.effect_tags.get(sel) else {
            return false;
        };
        let lay = editor_layout(editor_rect(zone.w, zone.h), tag, self.studio.eq_band);
        let node = (tag == "eq")
            .then(|| {
                let g = Self::graph_in_window(zone, lay.graph);
                eq_band_at(g, &u.params_of(sel), x, y)
            })
            .flatten();
        let (param, v) = match node {
            Some(b) => (b * 3 + 1, 0.5),
            None => {
                let (lx, ly) = (x - zone.x, y - zone.y);
                match lay.knobs.iter().find(|(_, r)| hit(*r, lx, ly)) {
                    Some((p, _)) => (*p, default_param(tag, *p)),
                    None => return false,
                }
            }
        };
        self.insert_fx_step(n, sel, param, v);
        true
    }

    /// One parameter change that is not a drag, as one undo step.
    fn insert_fx_step(&mut self, n: i64, slot: usize, param: usize, v: f32) {
        self.gesture = Some((self.mix_for_plugins(), false));
        self.insert_fx_param(n, slot, param, v);
        self.finish_plugin_gesture();
    }

    /// The wheel over the chain list scrolls it; over the EQ graph it changes the Q of the selected band.
    pub(super) fn insert_fx_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let Some((n, u, sel, zone)) = self.insert_page(x, y) else {
            return false;
        };
        let (lx, ly) = (x - zone.x, y - zone.y);
        let len = u.effect_tags.len();
        if lx < LIST_W {
            let max = crate::plugins::max_chain_scroll(zone.h, len);
            if ly < LIST_TOP || max <= 0.0 {
                return false;
            }
            let cur = self.studio.chain_scroll_for(zone.h, len);
            self.studio.chain_scroll = (cur + 48.0 * dy.signum()).clamp(0.0, max);
            return true;
        }
        let tag = u.effect_tags.get(sel).map_or("", String::as_str);
        if let Some(h) = self.studio.inserts.plugin_of(n, tag) {
            let max = crate::hostparams::max_first(editor_rect(zone.w, zone.h), h.params.len());
            let cur = self.studio.hosted_scroll.min(max);
            self.studio.hosted_scroll = if dy > 0.0 {
                (cur + 3).min(max)
            } else {
                cur.saturating_sub(3)
            };
            return self.studio.hosted_scroll != cur;
        }
        if tag != "eq" {
            return false;
        }
        let lay = editor_layout(editor_rect(zone.w, zone.h), "eq", self.studio.eq_band);
        if !hit(lay.display, lx, ly) {
            return false;
        }
        let p = self.studio.eq_band * 3 + 2;
        let q = param_value("eq", p, u.params_of(sel)[p]) * (-f64::from(dy) * 0.15).exp();
        self.insert_fx_step(n, sel, p, param_normalised("eq", p, q));
        true
    }

    /// The compressor's "SC: ..." button on an Insert: which Studio track drives the detector.
    fn open_insert_key_menu(&mut self, n: i64, slot: usize, x: f32, y: f32) {
        let u = self.studio.inserts.record(n);
        let cur = u.effect_keys.get(slot).copied().unwrap_or(-1);
        let mut items = vec![
            MenuItem::ticked(1, "None (detect own input)", true, cur < 0),
            MenuItem::separator(),
        ];
        let p = self.manager.as_ref().map(|m| m.project());
        for (k, t) in self.studio.tracks.iter().enumerate() {
            if !matches!(t.kind, RowKind::Audio | RowKind::Midi) {
                continue;
            }
            let looped = p.is_some_and(|p| {
                yamaar_model::routing::would_cycle(p, t.id, ChannelRef::Insert(n).node())
            });
            let mut name = t.header.name.clone();
            if looped {
                name.push_str("  (would form a loop)");
            }
            items.push(MenuItem::ticked(
                100 + k as u32,
                &name,
                !looped,
                t.id == cur,
            ));
        }
        self.popup = Some(Popup::new(
            PopupKind::InsertKey(n, slot),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    pub(super) fn insert_key_action(&mut self, n: i64, slot: usize, id: u32) {
        let source = match id {
            1 => None,
            k if k >= 100 => {
                let row = (k - 100) as usize;
                match self.studio.tracks.get(row) {
                    Some(t) => Some(TrackId::new(t.id)),
                    None => return,
                }
            }
            _ => return,
        };
        let Some(e) = self.insert_effect(n, slot) else {
            return;
        };
        let c = C::SetSidechain {
            channel: ChannelRef::Insert(n),
            effect: e.id,
            source,
        };
        if let Err(e) = self.apply_command(c) {
            self.insert_say(e);
        }
    }

    /// Adds or removes a send of Insert `n` through the project; the demo edits its own record.
    pub(super) fn insert_send_edit(&mut self, n: i64, ret: i64, add: bool) {
        if !self.is_backed() {
            return self.as_one_undo_step(|a| {
                a.studio.inserts.edit(n, |u| {
                    u.send_returns.retain(|r| *r != ret);
                    if add {
                        u.send_returns.push(ret);
                    }
                });
            });
        }
        let channel = ChannelRef::Insert(n);
        let c = if add {
            C::AddSend {
                channel,
                to: TrackId::new(ret),
            }
        } else {
            let send = self.manager.as_ref().and_then(|m| {
                let t = strip::strip(m.project(), channel)?;
                t.sends.iter().find(|s| s.return_id == ret).map(|s| s.id)
            });
            match send {
                Some(send) => C::RemoveSend { channel, send },
                None => return,
            }
        };
        if let Err(e) = self.apply_command(c) {
            self.insert_say(e);
        }
    }
}
