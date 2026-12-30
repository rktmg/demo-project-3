//! The lanes of sends and insert parameters under a track: the track menu's "Automation" entries ("Create / Show Send to X
//! Automation", one sub menu per insert with its parameters, "Clear ... Automation") and what they do
//! (`MockProject::createSendAutomation / clearSendAutomation / createEffectAutomation / clearEffectAutomation`,
//! `TrackHeader::showMenu`). The lane itself is drawn, edited and played like the volume and pan lanes.
//! Item ids are packed (see the constants below): a tag for the kind of item and the send / insert / parameter numbers in
//! the low bits.
//! NOT PORTED: hosted-plugin parameter lanes (the Rust application hosts no third-party plug-ins), the per-parameter value
//! texts ("1.2 kHz" ...: the lane says "n %"), the lane view being saved with the project (`automationLane`).

use super::arr::MenuItem;
use super::automation_write::to_lane;
use super::*;
use crate::studio::{AutoParam, AutoPoint};

// Campaign 9: item ids are PACKED (3 tag bits + a 29-bit payload) instead of fixed ranges, so a track may have any number of
// sends and inserts and every one gets its menu entries (the old ranges stopped at 16 sends, 30 inserts, 16 hosted slots).
const TAG_MASK: u32 = 0xE000_0000;
const PAYLOAD_MASK: u32 = 0x1FFF_FFFF;
pub(super) const SEND_LANE: u32 = 0x2000_0000;
pub(super) const SEND_CLEAR: u32 = 0x4000_0000;
pub(super) const FX_LANE: u32 = 0x6000_0000;
pub(super) const FX_CLEAR: u32 = 0x8000_0000;
/// Hosted plug-in lanes: tag | slot << 12 | n (n = the n-th automated lane of the insert; a plug-in has at most 4096 parameters).
pub(super) const HOST_LANE: u32 = 0xA000_0000;
pub(super) const HOST_CLEAR: u32 = 0xC000_0000;
const HOST_LANE_BITS: u32 = 12;
const HOST_LANES_PER_INSERT: u32 = 1 << HOST_LANE_BITS;
/// A built-in effect's parameter number fits in 8 bits (the largest has fewer than 16).
const PARAM_BITS: u32 = 8;
const PARAMS_PER_INSERT: u32 = 1 << PARAM_BITS;

/// True for the ids this module handles.
pub(super) fn is_lane_id(id: u32) -> bool {
    matches!(
        id & TAG_MASK,
        SEND_LANE | SEND_CLEAR | FX_LANE | FX_CLEAR | HOST_LANE | HOST_CLEAR
    )
}

impl StudioApp {
    /// The send and insert entries appended to the "Automation" sub menu of the track at `row`.
    pub(super) fn lane_menu_items(&self, row: usize) -> Vec<MenuItem> {
        let t = &self.studio.tracks[row];
        let l = &t.lane;
        let shown = |p: AutoParam| l.show_automation && l.param == p;
        let mut out = Vec::new();
        for (slot, tag) in l.inserts.iter().enumerate() {
            if l.hosted_at(slot).is_some() {
                // a hosted plug-in has too many parameters for a menu: it lists the ones that already have a lane; new lanes
                // are made from the parameter panel (click the parameter's name)
                let lanes: Vec<usize> = l
                    .effect_lanes
                    .iter()
                    .filter(|e| e.slot == slot && !e.points.is_empty())
                    .map(|e| e.param)
                    .collect();
                let mut items = Vec::new();
                for (n, p) in lanes.iter().enumerate() {
                    items.push(MenuItem::ticked(
                        HOST_LANE | ((slot as u32) << HOST_LANE_BITS) | n as u32,
                        &format!("{}  (automated)", l.effect_param_name(slot, *p)),
                        true,
                        shown(AutoParam::Effect { slot, param: *p }),
                    ));
                }
                if !lanes.is_empty() {
                    items.push(MenuItem::separator());
                }
                for (n, p) in lanes.iter().enumerate() {
                    items.push(MenuItem::new(
                        HOST_CLEAR | ((slot as u32) << HOST_LANE_BITS) | n as u32,
                        &format!("Clear {} Automation", l.effect_param_name(slot, *p)),
                    ));
                }
                if lanes.is_empty() {
                    items.push(MenuItem::enabled(
                        HOST_LANE | ((slot as u32) << HOST_LANE_BITS) | (HOST_LANES_PER_INSERT - 1),
                        "No automation yet: click a parameter's name in the Plugins tab",
                        false,
                    ));
                }
                out.push(MenuItem::separator());
                out.push(MenuItem::submenu(&l.insert_label(slot), items));
                continue;
            }
            let mut params = Vec::new();
            let mut automated = Vec::new();
            for k in 0..crate::fxeditor::param_count(tag).min(PARAMS_PER_INSERT as usize - 1) {
                let has = l
                    .effect_lanes
                    .iter()
                    .any(|e| e.slot == slot && e.param == k && !e.points.is_empty());
                if has {
                    automated.push(k);
                }
                params.push(MenuItem::ticked(
                    FX_LANE | ((slot as u32) << PARAM_BITS) | k as u32,
                    &format!(
                        "{}{}",
                        crate::fxeditor::param_name(tag, k),
                        if has { "  (automated)" } else { "" }
                    ),
                    true,
                    shown(AutoParam::Effect { slot, param: k }),
                ));
            }
            if params.is_empty() {
                continue;
            }
            if !automated.is_empty() {
                params.push(MenuItem::separator());
                for k in automated {
                    params.push(MenuItem::new(
                        FX_CLEAR | ((slot as u32) << PARAM_BITS) | k as u32,
                        &format!("Clear {} Automation", crate::fxeditor::param_name(tag, k)),
                    ));
                }
            }
            out.push(MenuItem::separator());
            out.push(MenuItem::submenu(crate::studio::insert_name(tag), params));
        }
        if !l.no_sends && !l.sends.is_empty() {
            out.push(MenuItem::separator());
            for (k, s) in l.sends.iter().enumerate() {
                let to = self.studio.return_name(s.return_id);
                out.push(MenuItem::ticked(
                    SEND_LANE | k as u32,
                    &format!(
                        "{} Send to {to} Automation",
                        if s.automation.is_empty() {
                            "Create"
                        } else {
                            "Show"
                        }
                    ),
                    true,
                    shown(AutoParam::Send(s.id)),
                ));
                if !s.automation.is_empty() {
                    out.push(MenuItem::new(
                        SEND_CLEAR | k as u32,
                        &format!("Clear Send to {to} Automation"),
                    ));
                }
            }
        }
        out
    }

    pub(super) fn lane_menu_action(&mut self, row: usize, id: u32) {
        let Some(t) = self.studio.tracks.get(row) else {
            return;
        };
        let n = id & PAYLOAD_MASK;
        let send_at = || t.lane.sends.get(n as usize).map(|s| s.id);
        match id & TAG_MASK {
            SEND_LANE => {
                if let Some(s) = send_at() {
                    self.show_send_lane(row, s);
                }
            }
            SEND_CLEAR => {
                if let Some(s) = send_at() {
                    self.clear_send_lane(row, s);
                }
            }
            HOST_CLEAR => {
                if let Some(p) = self.nth_hosted_lane(row, n) {
                    self.clear_effect_lane(row, p.0, p.1);
                }
            }
            HOST_LANE => {
                if let Some(p) = self.nth_hosted_lane(row, n) {
                    self.show_effect_lane(row, p.0, p.1);
                }
            }
            FX_CLEAR => self.clear_effect_lane(
                row,
                (n >> PARAM_BITS) as usize,
                (n & (PARAMS_PER_INSERT - 1)) as usize,
            ),
            FX_LANE => self.show_effect_lane(
                row,
                (n >> PARAM_BITS) as usize,
                (n & (PARAMS_PER_INSERT - 1)) as usize,
            ),
            _ => {}
        }
    }

    /// (slot, parameter id) of the n-th lane of a hosted insert, `n` being slot << 12 | index as the menu ids encode it.
    fn nth_hosted_lane(&self, row: usize, n: u32) -> Option<(usize, usize)> {
        let (slot, k) = (
            (n >> HOST_LANE_BITS) as usize,
            (n & (HOST_LANES_PER_INSERT - 1)) as usize,
        );
        self.studio.tracks[row]
            .lane
            .effect_lanes
            .iter()
            .filter(|e| e.slot == slot && !e.points.is_empty())
            .nth(k)
            .map(|e| (slot, e.param))
    }

    /// Makes (or shows) the lane of a hosted plug-in's parameter `id`, from the parameter panel.
    pub(super) fn show_hosted_lane(&mut self, row: usize, effect_id: i64, id: u32) {
        if let Some(slot) = self.studio.tracks[row].lane.slot_of_hosted(effect_id) {
            self.show_effect_lane(row, slot, id as usize);
        }
    }

    /// `createSendAutomation`: shows the lane of the send (made with one point at the send's level when it has none).
    pub(super) fn show_send_lane(&mut self, row: usize, send: i64) {
        let Some(s) = self.studio.tracks[row]
            .lane
            .sends
            .iter()
            .find(|s| s.id == send)
        else {
            return;
        };
        let (created, start) = (
            s.automation.is_empty(),
            to_lane(AutoParam::Send(send), s.level),
        );
        self.edit(move |a| {
            let l = &mut a.studio.tracks[row].lane;
            if created {
                if let Some(s) = l.sends.iter_mut().find(|s| s.id == send) {
                    s.automation.push(AutoPoint {
                        beat: 0.0,
                        value: start,
                    });
                }
            }
            l.show_automation = true;
            l.minimized = false;
            l.param = AutoParam::Send(send);
            a.studio.selected_auto = None;
            true
        });
        self.say_lane(row, created);
    }

    pub(super) fn clear_send_lane(&mut self, row: usize, send: i64) {
        if !self.studio.tracks[row]
            .lane
            .sends
            .iter()
            .any(|s| s.id == send && !s.automation.is_empty())
        {
            return;
        }
        self.edit(move |a| {
            if let Some(s) = a.studio.tracks[row]
                .lane
                .sends
                .iter_mut()
                .find(|s| s.id == send)
            {
                s.automation.clear();
            }
            a.studio.selected_auto = None;
            true
        });
    }

    /// `createEffectAutomation`: shows the lane of parameter `param` of insert `slot` (made with one point at the knob's value).
    pub(super) fn show_effect_lane(&mut self, row: usize, slot: usize, param: usize) {
        let l = &self.studio.tracks[row].lane;
        let Some(tag) = l.inserts.get(slot) else {
            return;
        };
        let hosted = l.hosted_at(slot).is_some();
        if !hosted && param >= crate::fxeditor::param_count(tag) {
            return;
        }
        let created = !l
            .effect_lanes
            .iter()
            .any(|e| e.slot == slot && e.param == param && !e.points.is_empty());
        let start = match l.hosted_at(slot) {
            Some(h) => h
                .params
                .iter()
                .find(|p| p.id as usize == param)
                .map_or(0.5, |p| p.value),
            None => l
                .insert_params
                .get(slot)
                .and_then(|p| p.get(param))
                .copied()
                .unwrap_or(0.5),
        }
        .clamp(0.0, 1.0);
        self.edit(move |a| {
            let tr = &mut a.studio.tracks[row];
            if created {
                tr.lane.effect_lane_mut(slot, param).push(AutoPoint {
                    beat: 0.0,
                    value: start,
                });
            }
            tr.lane.show_automation = true;
            tr.lane.minimized = false;
            tr.lane.param = AutoParam::Effect { slot, param };
            for (i, t) in a.studio.tracks.iter_mut().enumerate() {
                t.header.selected = i == row;
            }
            a.studio.selected_track_name = a.studio.tracks[row].header.name.clone();
            a.studio.selected_auto = None;
            true
        });
        self.say_lane(row, created);
    }

    pub(super) fn clear_effect_lane(&mut self, row: usize, slot: usize, param: usize) {
        let l = &self.studio.tracks[row].lane;
        let Some(tag) = l.inserts.get(slot) else {
            return;
        };
        if !l
            .effect_lanes
            .iter()
            .any(|e| e.slot == slot && e.param == param && !e.points.is_empty())
        {
            return;
        }
        let _ = tag;
        let name = format!(
            "{} - {}",
            l.insert_label(slot),
            l.effect_param_name(slot, param)
        );
        self.edit(move |a| {
            let l = &mut a.studio.tracks[row].lane;
            l.effect_lanes
                .retain(|e| !(e.slot == slot && e.param == param));
            a.studio.selected_auto = None;
            true
        });
        self.studio.status_message = format!("{name} automation removed. The knob applies again.");
    }

    /// The status text of a created / shown lane.
    fn say_lane(&mut self, row: usize, created: bool) {
        let title = self.studio.lane_title(row);
        let name = self.studio.tracks[row].header.name.clone();
        self.studio.status_message = if created {
            format!("{title} automation created on '{name}'. Double-click the lane to add points.")
        } else {
            format!("Showing the {title} automation of '{name}'.")
        };
    }
}
