//! Insert effects (add, remove, move, power, bypass, parameters) as typed project commands (ADR-0007, family 5): the project
//! validates and applies them, the strip then shows what the project holds. Used while a project is open and the row's inserts
//! are exactly the project's effects (the instrument aside); otherwise the view path runs as before (the demo).

use super::*;
use crate::studio::ExpandedRows;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::TrackId;
use yamaar_model::{EffectKind, TrackKind};

impl StudioApp {
    /// Project ids of the effects shown as inserts of `row`, in slot order; None when the row is not a project track or the
    /// inserts and the project's effects disagree (a hosted plug-in added in the view and not yet synced).
    pub(super) fn fx_ids(&self, row: usize) -> Option<(TrackId, Vec<i64>)> {
        if !self.is_backed() || row >= self.studio.tracks.len() {
            return None;
        }
        let tr = &self.studio.tracks[row];
        let t = self.manager.as_ref()?.project().track(tr.id)?;
        if t.kind == TrackKind::Folder {
            return None;
        }
        let ids: Vec<i64> = t
            .effects
            .iter()
            .filter(|e| e.kind != EffectKind::Synth)
            .map(|e| e.id)
            .collect();
        (ids.len() == tr.lane.inserts.len()).then(|| (TrackId::new(tr.id), ids))
    }

    fn fx_say(&mut self, e: impl std::fmt::Display) {
        self.studio.status_message = e.to_string();
    }

    /// A built-in effect added to track `row` as ONE undo step. False: the view path must add it.
    pub(super) fn fx_add_typed(&mut self, row: usize, tag: &str) -> bool {
        self.sync_to_model();
        let Some((track, _)) = self.fx_ids(row) else {
            return false;
        };
        let params: Vec<f64> = crate::fxmath::default_params(tag)
            .unwrap_or_default()
            .into_iter()
            .map(f64::from)
            .collect();
        let c = C::AddEffect {
            channel: track.into(),
            kind: EffectKind::from_tag(tag),
            params,
        };
        match self.apply_command(c) {
            Ok(()) => {
                let n = self.studio.tracks[row].lane.inserts.len();
                self.studio.plugin_sel = n.saturating_sub(1);
                self.reveal_selected_insert();
                let tn = self.studio.tracks[row].header.name.clone();
                self.fx_say(format!(
                    "Added {} to {tn}.",
                    crate::studio::insert_name(tag)
                ));
            }
            Err(e) => self.fx_say(e),
        }
        true
    }

    /// The insert menu: 1 bypass, 2 remove, 3 up, 4 down, 5 power. True when the project handled it.
    pub(super) fn fx_menu_typed(&mut self, row: usize, slot: usize, id: u32) -> bool {
        self.sync_to_model();
        let Some((track, ids)) = self.fx_ids(row) else {
            return false;
        };
        let Some(&effect) = ids.get(slot) else {
            return false;
        };
        let Some(cur) = self
            .manager
            .as_ref()
            .and_then(|m| m.project().track(track.get()))
            .and_then(|t| t.effects.iter().find(|e| e.id == effect).cloned())
        else {
            return false;
        };
        let full = |m: &yamaar_edit::manager::ProjectManager, other: i64| {
            m.project()
                .track(track.get())
                .and_then(|t| t.effects.iter().position(|e| e.id == other))
        };
        let cmd = match id {
            1 => C::SetEffect {
                channel: track.into(),
                effect,
                enabled: cur.enabled,
                bypassed: !cur.bypassed,
                params: None,
            },
            5 => C::SetEffect {
                channel: track.into(),
                effect,
                enabled: !cur.enabled,
                bypassed: cur.bypassed,
                params: None,
            },
            2 => C::RemoveEffect {
                channel: track.into(),
                effect,
            },
            3 | 4 => {
                let nb = if id == 3 {
                    slot.checked_sub(1)
                } else {
                    Some(slot + 1)
                }
                .and_then(|s| ids.get(s).copied());
                let Some(nb) = nb else { return true };
                let Some(to) = self.manager.as_ref().and_then(|m| full(m, nb)) else {
                    return false;
                };
                let chain = self
                    .manager
                    .as_ref()
                    .and_then(|m| m.project().track(track.get()))
                    .map(|t| t.effects.clone())
                    .unwrap_or_default();
                let what = super::reorder_ui::Move {
                    insert: None,
                    row,
                    slot,
                    id,
                };
                let Some(from) = chain.iter().position(|e| e.id == effect) else {
                    return false;
                };
                if self.ask_before_move(track.get(), &chain, (from, to), what) {
                    return true;
                }
                C::MoveEffect {
                    channel: track.into(),
                    effect,
                    to,
                }
            }
            _ => return false,
        };
        match self.apply_command(cmd) {
            Ok(()) => {
                let n = self.studio.tracks[row].lane.inserts.len();
                match id {
                    2 => {
                        self.studio.plugin_sel = self.studio.plugin_sel.min(n.saturating_sub(1));
                        self.studio.device_expanded.remove_row(slot);
                    }
                    3 => self.studio.device_expanded.swap_rows(slot, slot - 1),
                    4 => self.studio.device_expanded.swap_rows(slot, slot + 1),
                    _ => {}
                }
                self.reveal_selected_insert();
            }
            Err(e) => self.fx_say(e),
        }
        true
    }

    /// A parameter of insert `slot` set inside the open gesture (knob, EQ graph, chips). True when the project took it (or
    /// refused it with a message); false: the view path sets it.
    pub(super) fn fx_param_typed(&mut self, row: usize, slot: usize, param: usize, v: f32) -> bool {
        if self.gesture.is_none() {
            return false;
        }
        let Some((track, ids)) = self.fx_ids(row) else {
            return false;
        };
        let Some(&effect) = ids.get(slot) else {
            return false;
        };
        let Some(cur) = self
            .manager
            .as_ref()
            .and_then(|m| m.project().track(track.get()))
            .and_then(|t| t.effects.iter().find(|e| e.id == effect))
        else {
            return false;
        };
        if cur.kind == EffectKind::Plugin || param >= cur.params.len() {
            return false;
        }
        let mut params = cur.params.clone();
        params[param] = f64::from(v);
        let c = C::SetEffect {
            channel: track.into(),
            effect,
            enabled: cur.enabled,
            bypassed: cur.bypassed,
            params: Some(params),
        };
        match self.typed_in_gesture(c) {
            Ok(()) => {
                let l = &mut self.studio.tracks[row].lane;
                l.ensure_params();
                if let Some(p) = l.insert_params[slot].get_mut(param) {
                    *p = v;
                }
            }
            Err(e) => self.fx_say(e),
        }
        true
    }

    /// A hosted plug-in added to track `row` as the typed `AddHostedEffect` (ONE undo step). `make` builds the project effect for
    /// the id the project offers (the host applies its scan-list gate there). `None`: the rows are not backed by the project, the
    /// view path adds it.
    pub fn add_hosted_typed(
        &mut self,
        row: usize,
        instrument: bool,
        make: impl FnOnce(i64) -> Result<yamaar_model::Effect, String>,
    ) -> Option<Result<i64, String>> {
        self.sync_to_model();
        let (track, _) = self.fx_ids(row)?;
        let id = yamaar_model::fx::next_effect_id(self.manager.as_ref()?.project());
        let effect = match make(id) {
            Ok(e) => e,
            Err(e) => return Some(Err(e)),
        };
        let name = effect.name.clone();
        if let Err(e) = self.apply_command(C::AddHostedEffect {
            channel: track.into(),
            effect,
        }) {
            return Some(Err(e.to_string()));
        }
        let at = self
            .manager
            .as_ref()
            .and_then(|m| m.project().track(track.get()))
            .and_then(|t| {
                t.effects
                    .iter()
                    .filter(|e| e.kind != EffectKind::Synth)
                    .position(|e| e.id == id)
            })
            .unwrap_or(0);
        if instrument {
            self.studio.device_expanded.insert_front();
        }
        self.studio.plugin_sel = at;
        self.reveal_selected_insert();
        let tn = self.studio.tracks[row].header.name.clone();
        self.fx_say(format!("Added {name} to {tn}."));
        Some(Ok(id))
    }
}
