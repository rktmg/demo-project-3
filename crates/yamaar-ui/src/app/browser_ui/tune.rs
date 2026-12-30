//! The built-in effect tuning panel and the sidechain source menu.

use super::*;
use crate::tips;
use crate::tooltip::TipTarget;

impl StudioApp {
    /// YamAar Tune's editor: header buttons, the two gain knobs, key / scale, the three mode pills, the note keyboard,
    /// the Retune Speed dial and its presets, the seven correction knobs and Formant Preserve (the rectangles of
    /// `tune_click`). `x, y` are window coordinates, `lx, ly` the same point zone-local, `er` the zone-local editor rect.
    pub(in crate::app) fn tune_tip(
        &self,
        ti: usize,
        slot: usize,
        x: f32,
        y: f32,
        lx: f32,
        ly: f32,
        er: Rect,
    ) -> Option<TipTarget> {
        use crate::tuneeditor::{key_at, tune_layout};
        use tips::tune as t;
        use yamaar_fxparams::tune as tp;
        let (zx, zy) = (x - lx, y - ly);
        let local = |tg: TipTarget| Some(tg.offset(zx, zy));
        let lay = tune_layout(er);
        let params = self.studio.tracks[ti].lane.params_of(slot);
        if hit(lay.low_latency, lx, ly) {
            let on = params[tp::LOW_LATENCY] >= 0.5;
            let text = if on {
                t::LOW_LATENCY_ON
            } else {
                t::LOW_LATENCY_OFF
            };
            return local(TipTarget::new("tune.low_latency", lay.low_latency, text));
        }
        if hit(lay.reset, lx, ly) {
            return local(TipTarget::new("tune.reset", lay.reset, t::RESET));
        }
        if hit(lay.preset, lx, ly) {
            return local(TipTarget::new("tune.preset", lay.preset, t::PRESET));
        }
        let key = tp::param_value(tp::KEY, params[tp::KEY]) as usize;
        let scale = tp::param_value(tp::SCALE, params[tp::SCALE]) as usize;
        if hit(lay.key, lx, ly) {
            let name = tp::pitch_class_name(key as i32, tp::key_uses_flats(key, scale));
            return local(TipTarget::new("tune.key", lay.key, t::key_name(name)));
        }
        if hit(lay.scale, lx, ly) {
            let name = tp::scale_name(scale);
            return local(TipTarget::new("tune.scale", lay.scale, t::scale_name(name)));
        }
        for (m, r) in lay.modes.iter().enumerate() {
            if hit(*r, lx, ly) {
                return local(TipTarget::indexed("tune.mode", m, *r, t::MODES[m]));
            }
        }
        for (c, r) in lay.chips.iter().enumerate() {
            if hit(*r, lx, ly) {
                return local(TipTarget::indexed("tune.chip", c, *r, t::CHIPS[c]));
            }
        }
        if hit(lay.preserve, lx, ly) {
            let on = params[tp::FORMANT_PRESERVE] >= 0.5;
            let text = if on { t::PRESERVE_ON } else { t::PRESERVE_OFF };
            return local(TipTarget::new("tune.preserve", lay.preserve, text));
        }
        if hit(lay.keyboard, lx, ly) {
            if let Some(pc) = key_at(lay.keyboard, lx, ly) {
                return local(TipTarget::indexed(
                    "tune.key_note",
                    pc as usize,
                    lay.keyboard,
                    t::KEYBOARD,
                ));
            }
        }
        let gain_knobs = [
            (lay.in_gain, "tune.in_gain", t::IN_GAIN),
            (lay.out_gain, "tune.out_gain", t::OUT_GAIN),
            (lay.dial, "tune.dial", t::DIAL),
        ];
        for (r, id, text) in gain_knobs {
            if hit(r, lx, ly) {
                return local(TipTarget::new(id, r, text));
            }
        }
        for (i, r) in lay.knobs.iter().enumerate() {
            if hit(*r, lx, ly) {
                return local(TipTarget::indexed("tune.knob", i, *r, t::KNOBS[i]));
            }
        }
        None
    }

    pub(super) fn tune_params(&mut self, ti: usize, slot: usize) -> &mut Vec<f32> {
        let l = &mut self.studio.tracks[ti].lane;
        l.ensure_params();
        let n = yamaar_fxparams::tune::COUNT;
        if l.insert_params[slot].len() < n {
            l.insert_params[slot] = yamaar_fxparams::tune::default_params();
        }
        &mut l.insert_params[slot]
    }

    /// Clicks inside the YamAar Tune editor (mouse_down already opened an undo gesture).
    pub(super) fn tune_click(
        &mut self,
        ti: usize,
        slot: usize,
        x: f32,
        y: f32,
        lx: f32,
        ly: f32,
        er: Rect,
    ) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        use crate::tuneeditor::{key_at, tune_layout, KNOBS, SPEED_CHIPS};
        use yamaar_fxparams::tune as t;
        let lay = tune_layout(er);
        let params = self.tune_params(ti, slot).clone();
        let key = t::param_value(t::KEY, params[t::KEY]) as usize;
        let scale = t::param_value(t::SCALE, params[t::SCALE]) as usize;
        if hit(lay.low_latency, lx, ly) {
            let v = if params[t::LOW_LATENCY] >= 0.5 {
                0.0
            } else {
                1.0
            };
            self.set_fx_param(ti, slot, t::LOW_LATENCY, v);
        } else if hit(lay.reset, lx, ly) {
            // back to defaults, keeping key, scale and the two gains
            let d = t::default_params();
            let keep = [t::KEY, t::SCALE, t::INPUT_GAIN, t::OUTPUT_GAIN];
            let p = self.tune_params(ti, slot);
            for i in 0..t::COUNT {
                if !keep.contains(&i) {
                    p[i] = d[i];
                }
            }
        } else if hit(lay.preset, lx, ly) {
            let items = t::built_in_presets()
                .iter()
                .enumerate()
                .map(|(i, p)| MenuItem::new(i as u32 + 1, &p.name))
                .collect();
            self.popup = Some(Popup::new(
                PopupKind::TunePreset(ti, slot),
                x,
                y,
                0.0,
                items,
                None,
            ));
        } else if hit(lay.key, lx, ly) {
            let items = (0..12)
                .map(|k| {
                    MenuItem::ticked(
                        k as u32 + 1,
                        t::pitch_class_name(k, t::key_uses_flats(k as usize, scale)),
                        true,
                        k as usize == key,
                    )
                })
                .collect();
            self.popup = Some(Popup::new(
                PopupKind::TuneKey(ti, slot),
                x,
                y,
                0.0,
                items,
                None,
            ));
        } else if hit(lay.scale, lx, ly) {
            let items = (0..t::SCALES.len())
                .map(|i| MenuItem::ticked(i as u32 + 1, t::scale_name(i), true, i == scale))
                .collect();
            self.popup = Some(Popup::new(
                PopupKind::TuneScale(ti, slot),
                x,
                y,
                0.0,
                items,
                None,
            ));
        } else if let Some(m) = lay.modes.iter().position(|r| hit(*r, lx, ly)) {
            t::apply_mode(self.tune_params(ti, slot), m);
        } else if let Some(c) = lay.chips.iter().position(|r| hit(*r, lx, ly)) {
            let n = t::param_normalised(t::SPEED, SPEED_CHIPS[c].1);
            self.set_fx_param(ti, slot, t::SPEED, n);
        } else if hit(lay.preserve, lx, ly) {
            let v = if params[t::FORMANT_PRESERVE] >= 0.5 {
                0.0
            } else {
                1.0
            };
            self.set_fx_param(ti, slot, t::FORMANT_PRESERVE, v);
        } else if let Some(pc) = key_at(lay.keyboard, lx, ly) {
            // a key switches that note off / on for correction (4096-step mask → 12 bits)
            let mask = t::param_value(t::NOTE_BYPASS, params[t::NOTE_BYPASS]) as u32 ^ (1 << pc);
            let n = t::param_normalised(t::NOTE_BYPASS, mask as f64);
            self.set_fx_param(ti, slot, t::NOTE_BYPASS, n);
        } else {
            let knobs = [
                (lay.in_gain, t::INPUT_GAIN),
                (lay.out_gain, t::OUTPUT_GAIN),
                (lay.dial, t::SPEED),
            ]
            .into_iter()
            .chain(lay.knobs.iter().copied().zip(KNOBS));
            for (r, p) in knobs {
                if hit(r, lx, ly) {
                    self.drag = Some(Drag::FxKnob(ti, slot, p, x, y, params[p]));
                    return true;
                }
            }
        }
        true
    }

    pub(super) fn tune_double_click(
        &mut self,
        ti: usize,
        slot: usize,
        lx: f32,
        ly: f32,
        er: Rect,
    ) -> bool {
        use crate::tuneeditor::{tune_layout, KNOBS};
        use yamaar_fxparams::tune as t;
        let lay = tune_layout(er);
        let knobs = [
            (lay.in_gain, t::INPUT_GAIN),
            (lay.out_gain, t::OUTPUT_GAIN),
            (lay.dial, t::SPEED),
        ]
        .into_iter()
        .chain(lay.knobs.iter().copied().zip(KNOBS));
        for (r, p) in knobs {
            if hit(r, lx, ly) {
                self.gesture = Some((self.mix_for_plugins(), false));
                self.set_fx_param(ti, slot, p, t::param_default(p));
                self.finish_plugin_gesture();
                return true;
            }
        }
        false
    }

    pub(in crate::app) fn tune_menu_action(&mut self, kind: &super::arr::PopupKind, id: u32) {
        use super::arr::PopupKind;
        use yamaar_fxparams::tune as t;
        let i = (id as usize).saturating_sub(1);
        match *kind {
            PopupKind::TuneKey(ti, slot) if i < 12 => {
                self.set_fx_param(ti, slot, t::KEY, t::param_normalised(t::KEY, i as f64))
            }
            PopupKind::TuneScale(ti, slot) if i < t::SCALES.len() => {
                self.set_fx_param(ti, slot, t::SCALE, t::param_normalised(t::SCALE, i as f64))
            }
            PopupKind::TunePreset(ti, slot) => {
                if let Some(pr) = t::built_in_presets().get(i) {
                    let p = self.tune_params(ti, slot);
                    // a preset keeps the song's key and scale and the gains
                    let keep = [t::KEY, t::SCALE, t::INPUT_GAIN, t::OUTPUT_GAIN];
                    for k in 0..t::COUNT.min(pr.values.len()) {
                        if !keep.contains(&k) {
                            p[k] = pr.values[k];
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl StudioApp {
    /// True when `src` (transitively) listens to `ti` through a compressor sidechain, so `ti` listening to `src` would loop.
    pub(super) fn sidechain_loop(&self, ti: usize, src: usize) -> bool {
        let mut seen = vec![src];
        let mut todo = vec![src];
        while let Some(x) = todo.pop() {
            for (k, _) in self.studio.tracks[x]
                .lane
                .inserts
                .iter()
                .enumerate()
                .filter(|(_, t)| *t == "compressor")
            {
                let (id, on) = self.studio.tracks[x].lane.sc_of(k);
                if !on {
                    continue;
                }
                if let Some(next) = self.studio.tracks.iter().position(|t| t.id == id) {
                    if next == ti {
                        return true;
                    }
                    if !seen.contains(&next) {
                        seen.push(next);
                        todo.push(next);
                    }
                }
            }
        }
        false
    }

    /// The compressor's "SC: ..." button: pick the track whose signal drives the detector, or switch the sidechain on / off.
    pub(super) fn open_sidechain_menu(&mut self, ti: usize, slot: usize, x: f32, y: f32) {
        use super::arr::{MenuItem, Popup, PopupKind};
        let (cur, on) = self.studio.tracks[ti].lane.sc_of(slot);
        let mut items = vec![
            MenuItem::ticked(1, "None (detect own input)", true, cur < 0),
            MenuItem::ticked(2, "Sidechain on", cur >= 0, cur >= 0 && on),
            MenuItem::separator(),
        ];
        for (k, t) in self.studio.tracks.iter().enumerate() {
            if k == ti || !matches!(t.kind, RowKind::Audio | RowKind::Midi) {
                continue;
            }
            let looped = self.sidechain_loop(ti, k);
            let name = if looped {
                format!("{}  (would form a loop)", t.header.name)
            } else {
                t.header.name.clone()
            };
            items.push(MenuItem::ticked(
                100 + k as u32,
                &name,
                !looped,
                t.id == cur,
            ));
        }
        self.popup = Some(Popup::new(
            PopupKind::Sidechain(ti, slot),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    /// The sidechain choice as a typed project command: the project checks the source and refuses a loop (the view test above
    /// is only the early hint). True when the project handled it (applied or refused with a message); false when the row is not
    /// backed by project effects, so the view path below runs.
    fn sidechain_typed(&mut self, ti: usize, slot: usize, id: u32) -> bool {
        use yamaar_edit::manager::ProjectCommand as C;
        use yamaar_model::ids::TrackId;
        let n = self.studio.tracks.len();
        if !self.is_backed() || ti >= n {
            return false;
        }
        let tid = self.studio.tracks[ti].id;
        let Some(effect) = self.manager.as_ref().and_then(|m| {
            let t = m.project().track(tid)?;
            (t.effects.len() == self.studio.tracks[ti].lane.inserts.len())
                .then(|| t.effects.get(slot).map(|e| e.id))
                .flatten()
        }) else {
            return false;
        };
        let source = match id {
            1 => None,
            k if k >= 100 && ((k - 100) as usize) < n => {
                Some(TrackId::new(self.studio.tracks[(k - 100) as usize].id))
            }
            _ => return false, // "Sidechain on" toggle keeps its view path
        };
        let cmd = C::SetSidechain {
            channel: TrackId::new(tid).into(),
            effect,
            source,
        };
        if let Err(e) = self.apply_command(cmd) {
            self.studio.status_message = e.to_string();
        }
        true
    }

    pub(in crate::app) fn sidechain_menu_action(&mut self, ti: usize, slot: usize, id: u32) {
        if self.sidechain_typed(ti, slot, id) {
            return;
        }
        let n = self.studio.tracks.len();
        let l = &mut self.studio.tracks[ti].lane;
        l.insert_sc.resize(l.inserts.len(), (-1, true));
        match id {
            1 => l.insert_sc[slot] = (-1, true),
            2 if l.insert_sc[slot].0 >= 0 => l.insert_sc[slot].1 = !l.insert_sc[slot].1,
            k if k >= 100 && ((k - 100) as usize) < n => {
                let src = (k - 100) as usize;
                let sid = self.studio.tracks[src].id;
                self.studio.tracks[ti].lane.insert_sc[slot] = (sid, true);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod sidechain_loop_tests {
    use super::*;

    /// Tracks 0, 1, 2 with a compressor each; `sc[i]` = the track id slot 0 of track i listens to (-1 = none), on.
    fn app(sc: [i64; 3]) -> StudioApp {
        let mut a = StudioApp::new();
        for (i, s) in sc.iter().enumerate() {
            a.studio.tracks[i].id = 101 + i as i64; // distinct ids, whatever the demo uses
            a.studio.tracks[i].kind = RowKind::Audio;
            let l = &mut a.studio.tracks[i].lane;
            l.inserts = vec!["compressor".into()];
            l.insert_sc = vec![(*s, true)];
        }
        a
    }

    #[test]
    fn a_direct_and_a_transitive_sidechain_loop_are_detected_before_they_are_made() {
        let ids: Vec<i64> = vec![101, 102, 103];
        // 0 listens to 1: 1 listening to 0 would loop
        let a = app([ids[1], -1, -1]);
        assert!(a.sidechain_loop(1, 0));
        assert!(
            !a.sidechain_loop(0, 1),
            "0 -> 1 is the existing direction, not a loop"
        );
        // 0 listens to 1, 1 listens to 2: 2 listening to 0 would close a ring of three
        let b = app([ids[1], ids[2], -1]);
        assert!(b.sidechain_loop(2, 0));
        assert!(!b.sidechain_loop(0, 2));
        // a switched-off sidechain feeds nothing, so it can not loop
        let mut c = app([ids[1], -1, -1]);
        c.studio.tracks[0].lane.insert_sc = vec![(ids[1], false)];
        assert!(!c.sidechain_loop(1, 0));
    }

    #[test]
    fn the_menu_disables_a_source_that_would_loop_and_says_why() {
        let ids: Vec<i64> = vec![101, 102, 103];
        let mut a = app([ids[1], -1, -1]);
        a.open_sidechain_menu(1, 0, 10.0, 10.0);
        let p = a.popup.as_ref().expect("the menu is open");
        let item = p
            .items
            .iter()
            .find(|i| i.text.contains("would form a loop"))
            .expect("track 0 is listed as a loop");
        assert!(!item.enabled, "and it cannot be chosen");
    }
}
