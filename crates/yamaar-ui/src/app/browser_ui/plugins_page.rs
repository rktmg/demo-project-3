//! Clicks on the Plugins page and on a hosted plug-in's panel.

use super::*;
use crate::tips;
use crate::tooltip::TipTarget;

impl StudioApp {
    /// The Plugins tab: "+ Add Plugin", the chain cards and their buttons, and the selected effect's editor (the
    /// rectangles of `plugins_click`). A hosted plug-in's generic panel is `hosted_panel_tip`; YamAar Tune is
    /// `tune_tip` in `app/browser_ui/tune.rs`.
    pub(in crate::app) fn plugins_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::fxeditor::editor_layout;
        use crate::plugins::{add_button, editor_rect};
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 3 || !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let local = |tg: TipTarget| Some(tg.offset(zone.x, zone.y));
        let ti = self.studio.tracks.iter().position(|t| t.header.selected)?;
        if hit(add_button(), lx, ly) {
            return local(TipTarget::new(
                "plugins.add",
                add_button(),
                tips::plugins::ADD,
            ));
        }
        let n = self.studio.tracks[ti].lane.inserts.len();
        let scroll = self.studio.chain_scroll_for(zone.h, n);
        for (slot, g) in crate::plugins::card_rects_at(n, scroll).iter().enumerate() {
            if ly < crate::plugins::LIST_TOP || lx >= crate::plugins::LIST_W {
                break; // past the scrolled cards: the editor card is handled below
            }
            use tips::plugins as t;
            let found = [
                ("plugins.power", g.power, t::POWER),
                ("plugins.bypass", g.bypass, t::BYPASS),
                ("plugins.up", g.up, t::UP),
                ("plugins.down", g.down, t::DOWN),
                ("plugins.remove", g.remove, t::REMOVE),
            ]
            .into_iter()
            .find(|(_, r, _)| hit(*r, lx, ly));
            if let Some((id, r, text)) = found {
                return local(TipTarget::indexed(id, slot, r, text));
            }
            if hit(g.card, lx, ly) {
                return local(TipTarget::indexed("plugins.card", slot, g.card, t::CARD));
            }
        }
        let (ti, slot, tag) = self.plugin_target()?;
        let er = editor_rect(zone.w, zone.h);
        if let Some(effect_id) = crate::studio::hosted_id(&tag) {
            return self.hosted_panel_tip(ti, effect_id, lx, ly).and_then(local);
        }
        if tag == "tune" {
            return self.tune_tip(ti, slot, x, y, lx, ly, er);
        }
        use tips::plugins as t;
        let lay = editor_layout(er, &tag, self.studio.eq_band);
        if tag == "compressor" && hit(lay.sync_button, lx, ly) {
            return local(TipTarget::new("plugins.sync", lay.sync_button, t::SYNC));
        }
        if tag == "eq" {
            for (b, r) in lay.band_buttons.iter().enumerate() {
                if hit(*r, lx, ly) {
                    return local(TipTarget::indexed("plugins.eq_band", b, *r, t::EQ_BAND));
                }
            }
            if hit(lay.graph, lx, ly) {
                let r = Rect::new(
                    zone.x + lay.graph.x,
                    zone.y + lay.graph.y,
                    lay.graph.w,
                    lay.graph.h,
                );
                return Some(TipTarget::new("plugins.eq_graph", r, t::EQ_GRAPH));
            }
        }
        if tag == "delay" && hit(lay.sync_button, lx, ly) {
            return local(TipTarget::new(
                "plugins.delay_sync",
                lay.sync_button,
                t::DELAY_SYNC,
            ));
        }
        for (p, r) in &lay.knobs {
            if hit(*r, lx, ly) {
                return local(TipTarget::indexed(
                    "plugins.knob",
                    *p,
                    *r,
                    t::knob(&tag, *p),
                ));
            }
        }
        if hit(lay.meters, lx, ly) {
            return local(TipTarget::new("plugins.meters", lay.meters, t::METERS));
        }
        None
    }

    /// The generic parameter panel of a hosted plug-in: the side-chain button, each parameter row's label, slider and
    /// program selector (the rectangles of `hosted_panel_click`). `lx, ly` are zone-local.
    fn hosted_panel_tip(&self, ti: usize, effect_id: i64, lx: f32, ly: f32) -> Option<TipTarget> {
        use crate::hostparams::{key_button, row_at, selector_hit, SelectorHit};
        use tips::plugins as t;
        let (er, n) = self.hosted_panel(effect_id, ti)?;
        let has_key = self.studio.tracks[ti]
            .lane
            .hosted
            .iter()
            .any(|h| h.effect_id == effect_id && h.has_key);
        if has_key && hit(key_button(er), lx, ly) {
            return Some(TipTarget::new(
                "plugins.hosted_key",
                key_button(er),
                t::HOSTED_KEY,
            ));
        }
        let r = row_at(er, self.studio.hosted_scroll, n, lx, ly)?;
        if lx < r.track.x - 4.0 {
            return Some(TipTarget::indexed(
                "plugins.hosted_label",
                r.index,
                r.label,
                t::HOSTED_LABEL,
            ));
        }
        let track = r.track;
        let is_selector = self.studio.tracks[ti]
            .lane
            .hosted
            .iter()
            .find(|h| h.effect_id == effect_id)
            .and_then(|h| h.params.get(r.index))
            .is_some_and(|p| p.is_selector());
        if is_selector {
            let text = match selector_hit(r.track, lx) {
                SelectorHit::Previous => t::HOSTED_SELECTOR_PREV,
                SelectorHit::Next => t::HOSTED_SELECTOR_NEXT,
                SelectorHit::Label => t::HOSTED_SELECTOR_LABEL,
            };
            return Some(TipTarget::indexed(
                "plugins.hosted_selector",
                r.index,
                track,
                text,
            ));
        }
        Some(TipTarget::indexed(
            "plugins.hosted_slider",
            r.index,
            track,
            t::HOSTED_SLIDER,
        ))
    }
}

impl StudioApp {
    pub(in crate::app) fn plugin_target(&self) -> Option<(usize, usize, String)> {
        if self.studio.open_page != 3 {
            return None;
        }
        let ti = self.studio.tracks.iter().position(|t| t.header.selected)?;
        let l = &self.studio.tracks[ti].lane;
        if l.inserts.is_empty() {
            return None;
        }
        let sel = self.studio.plugin_sel.min(l.inserts.len() - 1);
        Some((ti, sel, l.inserts[sel].clone()))
    }

    /// Clicks in the Plugins tab: "+ Add Plugin", chain cards and their buttons, band buttons, Sync, knobs, EQ nodes.
    pub(in crate::app) fn plugins_click(&mut self, x: f32, y: f32) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        use crate::fxeditor::{editor_layout, eq_band_at};
        use crate::plugins::{add_button, editor_rect};
        if self.insert_page_click(x, y) {
            return true;
        }
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 3 || !hit(zone, x, y) {
            return false;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let Some(ti) = self.studio.tracks.iter().position(|t| t.header.selected) else {
            return true;
        };
        if hit(add_button(), lx, ly) {
            let full = self.studio.tracks[ti].kind == RowKind::Folder;
            let mut items = vec![
                MenuItem::enabled(2, "Parametric EQ", !full),
                MenuItem::enabled(3, "Compressor", !full),
                MenuItem::enabled(4, "Reverb", !full),
                MenuItem::enabled(5, "Delay", !full),
                MenuItem::enabled(7, "YamAar Tune (automatic pitch correction)", !full),
                super::insert_fx::kit_menu(!full),
            ];
            let midi = self.studio.tracks[ti].kind == RowKind::Midi;
            items.extend(self.installed_plugins_menu(midi, !full));
            self.popup = Some(Popup::new(PopupKind::DeviceAdd(ti), x, y, 0.0, items, None));
            return true;
        }
        let n = self.studio.tracks[ti].lane.inserts.len();
        let scroll = self.studio.chain_scroll_for(zone.h, n);
        for (slot, g) in crate::plugins::card_rects_at(n, scroll).iter().enumerate() {
            if ly < crate::plugins::LIST_TOP || lx >= crate::plugins::LIST_W {
                break; // the cards scroll under the title row; the editor card is to the right
            }
            let id = if hit(g.power, lx, ly) {
                5
            } else if hit(g.bypass, lx, ly) {
                1
            } else if hit(g.up, lx, ly) && slot > 0 {
                3
            } else if hit(g.down, lx, ly) && slot + 1 < n {
                4
            } else if hit(g.remove, lx, ly) {
                2
            } else if hit(g.card, lx, ly) {
                self.studio.plugin_sel = slot;
                self.studio.hosted_scroll = 0;
                return true;
            } else {
                continue;
            };
            self.insert_menu_action(ti, slot, id);
            return true;
        }
        let Some((ti, slot, tag)) = self.plugin_target() else {
            return true;
        };
        let er = editor_rect(zone.w, zone.h);
        if let Some(effect_id) = crate::studio::hosted_id(&tag) {
            return self.hosted_panel_click(ti, slot, effect_id, lx, ly, x, y);
        }
        if tag == "tune" {
            return self.tune_click(ti, slot, x, y, lx, ly, er);
        }
        let lay = editor_layout(er, &tag, self.studio.eq_band);
        let params = self.studio.tracks[ti].lane.params_of(slot);
        if tag == "compressor" && hit(lay.sync_button, lx, ly) {
            self.open_sidechain_menu(ti, slot, x, y);
            return true;
        }
        if tag == "eq" {
            for (b, r) in lay.band_buttons.iter().enumerate() {
                if hit(*r, lx, ly) {
                    self.studio.eq_band = b;
                    return true;
                }
            }
            let graph = Rect::new(
                zone.x + lay.graph.x,
                zone.y + lay.graph.y,
                lay.graph.w,
                lay.graph.h,
            );
            if let Some(b) = eq_band_at(graph, &params, x, y) {
                self.studio.eq_band = b;
                self.drag = Some(Drag::EqNode(ti, slot, b, graph));
                return true;
            }
        }
        if tag == "delay" && hit(lay.sync_button, lx, ly) {
            let v = if params[crate::fxmath::DELAY_SYNC] >= 0.5 {
                0.0
            } else {
                1.0
            };
            self.set_fx_param(ti, slot, crate::fxmath::DELAY_SYNC, v);
            return true;
        }
        for (p, r) in &lay.knobs {
            if hit(*r, lx, ly) {
                self.drag = Some(Drag::FxKnob(ti, slot, *p, x, y, params[*p]));
                return true;
            }
        }
        true
    }

    /// The generic parameter panel of the selected hosted insert: card rectangle (zone-local) and its parameters.
    pub(super) fn hosted_panel(&self, effect_id: i64, ti: usize) -> Option<(Rect, usize)> {
        let zone = crate::studio::lower_zone_rect();
        let h = self.studio.tracks[ti]
            .lane
            .hosted
            .iter()
            .find(|h| h.effect_id == effect_id)?;
        Some((crate::plugins::editor_rect(zone.w, zone.h), h.params.len()))
    }

    pub(super) fn hosted_panel_click(
        &mut self,
        ti: usize,
        slot: usize,
        effect_id: i64,
        lx: f32,
        ly: f32,
        x: f32,
        y: f32,
    ) -> bool {
        use crate::hostparams::{key_button, row_at, value_at};
        let Some((er, n)) = self.hosted_panel(effect_id, ti) else {
            return true;
        };
        let has_key = self.studio.tracks[ti]
            .lane
            .hosted
            .iter()
            .any(|h| h.effect_id == effect_id && h.has_key);
        if has_key && hit(key_button(er), lx, ly) {
            self.open_sidechain_menu(ti, slot, x, y);
            return true;
        }
        if let Some(r) = row_at(er, self.studio.hosted_scroll, n, lx, ly) {
            if lx < r.track.x - 4.0 {
                // the parameter's name: make / show its automation lane
                let id = self.studio.tracks[ti]
                    .lane
                    .hosted
                    .iter()
                    .find(|h| h.effect_id == effect_id)
                    .map(|h| h.params[r.index].id);
                if let Some(id) = id {
                    self.show_hosted_lane(ti, effect_id, id);
                }
                return true;
            }
            // the track is in zone-local coordinates; the pointer x is window-wide
            let zone = crate::studio::lower_zone_rect();
            let track = Rect::new(zone.x + r.track.x, r.track.y, r.track.w, r.track.h);
            // a program selector: the arrows step through the plug-in's programs, the label does nothing
            let sel = self.studio.tracks[ti]
                .lane
                .hosted
                .iter()
                .find(|h| h.effect_id == effect_id)
                .and_then(|h| h.params.get(r.index))
                .filter(|p| p.is_selector())
                .map(|p| (p.selected(), p.steps as usize));
            if let Some((cur, last)) = sel {
                use crate::hostparams::{selector_hit, SelectorHit};
                let to = match selector_hit(track, x) {
                    SelectorHit::Previous if cur > 0 => Some(cur - 1),
                    SelectorHit::Next if cur < last => Some(cur + 1),
                    _ => None,
                };
                if let Some(i) = to {
                    let v = self.studio.tracks[ti]
                        .lane
                        .hosted
                        .iter()
                        .find(|h| h.effect_id == effect_id)
                        .map(|h| h.params[r.index].value_of_program(i));
                    if let Some(v) = v {
                        self.hosted_param_set(ti, effect_id, r.index, v);
                    }
                }
                return true;
            }
            self.hosted_param_set(ti, effect_id, r.index, value_at(track, x));
            self.drag = Some(Drag::HostedParam(ti, effect_id, r.index, track));
        }
        true
    }

    /// Sets parameter `idx` of the hosted insert `effect_id` on row `ti` (normalised) and asks the host to send it on.
    pub(in crate::app) fn hosted_param_set(
        &mut self,
        ti: usize,
        effect_id: i64,
        idx: usize,
        v: f32,
    ) -> bool {
        use super::PluginRequest;
        let Some(h) = self.studio.tracks[ti]
            .lane
            .hosted
            .iter_mut()
            .find(|h| h.effect_id == effect_id)
        else {
            return false;
        };
        let Some(p) = h.params.get_mut(idx) else {
            return false;
        };
        let v = v.clamp(0.0, 1.0);
        if (p.value - v).abs() < 1e-6 {
            return false;
        }
        p.value = v;
        let id = p.id;
        if let Some(slot) = self.studio.tracks[ti].lane.slot_of_hosted(effect_id) {
            self.record_hosted_param(ti, slot, id, v);
        }
        let req = PluginRequest::SetParam {
            row: ti,
            effect_id,
            id,
            value: v as f64,
        };
        // a drag makes many requests for one parameter: only the last one matters
        match self.plugin_requests.last_mut() {
            Some(PluginRequest::SetParam {
                row,
                effect_id: e,
                id: i,
                ..
            }) if *row == ti && *e == effect_id && *i == id => {
                *self.plugin_requests.last_mut().unwrap() = req
            }
            _ => self.plugin_requests.push(req),
        }
        true
    }

    /// Right-click in the generic panel: back to the plug-in's default value.
    pub(in crate::app) fn hosted_panel_context_click(&mut self, x: f32, y: f32) -> bool {
        let zone = crate::studio::lower_zone_rect();
        let Some((ti, _slot, tag)) = self.plugin_target() else {
            return false;
        };
        let Some(effect_id) = crate::studio::hosted_id(&tag) else {
            return false;
        };
        if !hit(zone, x, y) {
            return false;
        }
        let Some((er, n)) = self.hosted_panel(effect_id, ti) else {
            return false;
        };
        let Some(r) =
            crate::hostparams::row_at(er, self.studio.hosted_scroll, n, x - zone.x, y - zone.y)
        else {
            return false;
        };
        let d = self.studio.tracks[ti]
            .lane
            .hosted
            .iter()
            .find(|h| h.effect_id == effect_id)
            .map_or(0.0, |h| h.params[r.index].default);
        self.hosted_param_set(ti, effect_id, r.index, d);
        true
    }

    pub(super) fn set_fx_param(&mut self, ti: usize, slot: usize, param: usize, v: f32) {
        let l = &mut self.studio.tracks[ti].lane;
        l.ensure_params();
        let tag = l.inserts[slot].clone();
        let v = v.clamp(0.0, 1.0);
        let steps = crate::fxeditor::param_steps(&tag, param);
        let v = if steps > 1 {
            (v * (steps - 1) as f32).round() / (steps - 1) as f32
        } else {
            v
        };
        if self.fx_param_typed(ti, slot, param, v) {
            return;
        }
        let l = &mut self.studio.tracks[ti].lane;
        if let Some(slot_p) = l.insert_params[slot].get_mut(param) {
            *slot_p = v;
        }
    }

    pub(in crate::app) fn fx_knob_drag(
        &mut self,
        ti: usize,
        slot: usize,
        param: usize,
        v: f32,
    ) -> bool {
        self.set_fx_param(ti, slot, param, v);
        self.record_effect_param(ti, slot, param);
        true
    }

    pub(in crate::app) fn fx_eq_drag(
        &mut self,
        ti: usize,
        slot: usize,
        band: usize,
        graph: Rect,
        x: f32,
        y: f32,
    ) -> bool {
        use crate::fxeditor::{param_normalised, x_to_freq, y_to_db};
        self.set_fx_param(
            ti,
            slot,
            band * 3,
            param_normalised("eq", band * 3, x_to_freq(x, graph)),
        );
        self.set_fx_param(
            ti,
            slot,
            band * 3 + 1,
            param_normalised("eq", band * 3 + 1, y_to_db(y, graph)),
        );
        self.record_effect_param(ti, slot, band * 3);
        self.record_effect_param(ti, slot, band * 3 + 1);
        true
    }

    /// Double click on a chain card of a hosted plug-in: select it and ask for its editor window (the parameter panel
    /// of page 3 is the fallback the host shows when the plug-in has no usable editor). The buttons on the card keep
    /// their own meaning; a faulted or missing plug-in only gets selected (the card shows its problem).
    pub(super) fn hosted_card_double_click(&mut self, ti: usize, lx: f32, ly: f32) -> bool {
        let n = self.studio.tracks[ti].lane.inserts.len();
        let zone = crate::studio::lower_zone_rect();
        let scroll = self.studio.chain_scroll_for(zone.h, n);
        if ly < crate::plugins::LIST_TOP {
            return false;
        }
        for (slot, g) in crate::plugins::card_rects_at(n, scroll).iter().enumerate() {
            if !hit(g.card, lx, ly) {
                continue;
            }
            if [g.power, g.bypass, g.up, g.down, g.remove]
                .iter()
                .any(|b| hit(*b, lx, ly))
            {
                return false;
            }
            let Some(h) = self.studio.tracks[ti].lane.hosted_slot(slot) else {
                return false;
            };
            self.studio.plugin_sel = slot;
            self.studio.hosted_scroll = 0;
            if h.problem.is_empty() {
                let req = PluginRequest::OpenEditor {
                    row: ti,
                    effect_id: h.effect_id,
                    title: format!("{} - {}", h.name, self.studio.tracks[ti].header.name),
                };
                self.plugin_requests.push(req);
            }
            return true;
        }
        false
    }

    /// Double click on a knob or an EQ node resets it to its default.
    pub(in crate::app) fn plugin_double_click(&mut self, x: f32, y: f32) -> bool {
        use crate::fxeditor::{editor_layout, eq_band_at};
        if self.insert_fx_double_click(x, y) {
            return true;
        }
        let Some((ti, slot, tag)) = self.plugin_target() else {
            return false;
        };
        let zone = crate::studio::lower_zone_rect();
        if !hit(zone, x, y) {
            return false;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        if self.hosted_card_double_click(ti, lx, ly) {
            return true;
        }
        if tag == "tune" {
            return self.tune_double_click(
                ti,
                slot,
                lx,
                ly,
                crate::plugins::editor_rect(zone.w, zone.h),
            );
        }
        let lay = editor_layout(
            crate::plugins::editor_rect(zone.w, zone.h),
            &tag,
            self.studio.eq_band,
        );
        let params = self.studio.tracks[ti].lane.params_of(slot);
        self.gesture = Some((self.mix_for_plugins(), false));
        if tag == "eq" {
            let graph = Rect::new(
                zone.x + lay.graph.x,
                zone.y + lay.graph.y,
                lay.graph.w,
                lay.graph.h,
            );
            if let Some(b) = eq_band_at(graph, &params, x, y) {
                self.set_fx_param(ti, slot, b * 3 + 1, 0.5);
                self.finish_plugin_gesture();
                return true;
            }
        }
        for (p, r) in &lay.knobs {
            if hit(*r, lx, ly) {
                self.set_fx_param(ti, slot, *p, crate::fxeditor::default_param(&tag, *p));
                self.finish_plugin_gesture();
                return true;
            }
        }
        self.gesture = None;
        false
    }

    /// Mouse wheel over the EQ graph changes the Q of the selected band.
    /// The wheel over the Device tab's rows or the Plugins tab's chain list scrolls them. True if it was used.
    pub(in crate::app) fn chain_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if self.insert_fx_wheel(x, y, dy) {
            return true;
        }
        let zone = crate::studio::lower_zone_rect();
        if !hit(zone, x, y) {
            return false;
        }
        let Some(ti) = self.studio.tracks.iter().position(|t| t.header.selected) else {
            return false;
        };
        let n = self.studio.tracks[ti].lane.inserts.len();
        let (lx, ly) = (x - zone.x, y - zone.y);
        let step = 48.0 * dy.signum();
        match self.studio.open_page {
            1 => {
                let flags: Vec<bool> = (0..n)
                    .map(|i| self.studio.device_expanded.expanded(i))
                    .collect();
                let (vtop, vbottom) = crate::device::viewport(zone.h);
                if ly < vtop || ly >= vbottom || crate::device::max_scroll(zone.h, &flags) <= 0.0 {
                    return false;
                }
                let cur = self.studio.device_scroll_for(zone.h, &flags);
                self.studio.device_scroll =
                    (cur + step).clamp(0.0, crate::device::max_scroll(zone.h, &flags));
                true
            }
            3 => {
                if lx >= crate::plugins::LIST_W
                    || ly < crate::plugins::LIST_TOP
                    || crate::plugins::max_chain_scroll(zone.h, n) <= 0.0
                {
                    return false;
                }
                let cur = self.studio.chain_scroll_for(zone.h, n);
                self.studio.chain_scroll =
                    (cur + step).clamp(0.0, crate::plugins::max_chain_scroll(zone.h, n));
                true
            }
            _ => false,
        }
    }

    /// After an edit that moved the selected insert or changed the chain length: shows that insert in its mixer strip, in
    /// the Device tab and in the Plugins tab list (a scrolled view that already shows it is left alone).
    pub(in crate::app) fn reveal_selected_insert(&mut self) {
        let Some(ti) = self.studio.tracks.iter().position(|t| t.header.selected) else {
            return;
        };
        let t = &self.studio.tracks[ti];
        let n = t.lane.inserts.len();
        if n == 0 {
            self.studio.reveal_key = None;
            return;
        }
        let sel = self.studio.plugin_sel.min(n - 1);
        let key = (t.id, sel, n);
        if self.studio.reveal_key == Some(key) {
            return;
        }
        self.studio.reveal_key = Some(key);
        let id = t.id;
        let first = self.studio.insert_first(id, n);
        let rows = crate::mixer::SLOT_COUNT;
        let first = if sel < first {
            sel
        } else if sel >= first + rows {
            sel + 1 - rows
        } else {
            first
        };
        self.studio.insert_scroll.insert(id, first);
        let zone = crate::studio::lower_zone_rect();
        let flags: Vec<bool> = (0..n)
            .map(|i| self.studio.device_expanded.expanded(i))
            .collect();
        let cur = self.studio.device_scroll_for(zone.h, &flags);
        self.studio.device_scroll = crate::device::reveal(zone.h, &flags, sel, cur);
        let cur = self.studio.chain_scroll_for(zone.h, n);
        self.studio.chain_scroll = crate::plugins::reveal_card(zone.h, n, sel, cur);
    }

    pub(in crate::app) fn plugin_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        use crate::fxeditor::{editor_layout, param_normalised, param_value};
        let Some((ti, slot, tag)) = self.plugin_target() else {
            return false;
        };
        if let Some(effect_id) = crate::studio::hosted_id(&tag) {
            let zone = crate::studio::lower_zone_rect();
            if !hit(zone, x, y) {
                return false;
            }
            let Some((er, n)) = self.hosted_panel(effect_id, ti) else {
                return false;
            };
            let max = crate::hostparams::max_first(er, n);
            let cur = self.studio.hosted_scroll.min(max);
            let next = if dy > 0.0 {
                (cur + 3).min(max)
            } else {
                cur.saturating_sub(3)
            };
            self.studio.hosted_scroll = next;
            return next != cur;
        }
        if tag != "eq" {
            return false;
        }
        let zone = crate::studio::lower_zone_rect();
        let lay = editor_layout(
            crate::plugins::editor_rect(zone.w, zone.h),
            &tag,
            self.studio.eq_band,
        );
        if !hit(
            Rect::new(
                zone.x + lay.display.x,
                zone.y + lay.display.y,
                lay.display.w,
                lay.display.h,
            ),
            x,
            y,
        ) {
            return false;
        }
        let param = self.studio.eq_band * 3 + 2;
        let params = self.studio.tracks[ti].lane.params_of(slot);
        let q = param_value("eq", param, params[param]) * (-(dy as f64) * 0.15).exp();
        self.gesture = Some((self.mix_for_plugins(), false));
        self.set_fx_param(ti, slot, param, param_normalised("eq", param, q));
        self.finish_plugin_gesture();
        true
    }
}
