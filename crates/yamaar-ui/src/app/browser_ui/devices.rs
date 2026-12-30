//! Clicks in the Device tab (the selected track's effect rack).

use super::arr::MenuItem;
use super::*;

impl StudioApp {
    /// Clicks in the Device tab: row buttons, "+ Add Effect", the quick-open buttons.
    pub(in crate::app) fn device_click(&mut self, x: f32, y: f32) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        use crate::device::{add_button, quick_buttons};
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 1 || !hit(zone, x, y) {
            return false;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let d = crate::studio::device_state(&self.studio);
        for (i, r) in quick_buttons(zone.h).iter().enumerate() {
            if hit(*r, lx, ly) {
                self.studio.open_page = i + 2;
                return true;
            }
        }
        let Some(track) = d.track else { return true };
        if hit(add_button(zone.w), lx, ly) {
            let full = self.studio.tracks[track].kind == RowKind::Folder;
            let items = vec![
                MenuItem::enabled(
                    1,
                    "Nebula Synth (the instrument of every MIDI track)",
                    false,
                ),
                MenuItem::enabled(2, "Parametric EQ", !full),
                MenuItem::enabled(3, "Compressor", !full),
                MenuItem::enabled(4, "Reverb", !full),
                MenuItem::enabled(5, "Delay", !full),
                MenuItem::enabled(7, "YamAar Tune (automatic pitch correction)", !full),
                super::insert_fx::kit_menu(!full),
                MenuItem::new(9, "VST3 / AU plugins and instruments... (Plugins tab)"),
            ];
            let mut items = items;
            let is_midi = self.studio.tracks[track].kind == RowKind::Midi;
            items.extend(self.installed_plugins_menu(is_midi, !full));
            self.popup = Some(Popup::new(
                PopupKind::DeviceAdd(track),
                x,
                y,
                0.0,
                items,
                None,
            ));
            return true;
        }
        let flags: Vec<bool> = d.rows.iter().map(|r| r.expanded).collect();
        let (vtop, vbottom) = crate::device::viewport(zone.h);
        if ly < vtop || ly >= vbottom {
            return true; // the rows scroll under the header and the quick-open buttons: those are not row clicks
        }
        let scroll = self.studio.device_scroll_for(zone.h, &flags);
        for (slot, g) in crate::device::row_rects_at(zone.w, &flags, scroll)
            .iter()
            .enumerate()
        {
            let id = if hit(g.power, lx, ly) {
                5
            } else if hit(g.bypass, lx, ly) {
                1
            } else if hit(g.up, lx, ly) && d.rows[slot].can_up {
                3
            } else if hit(g.down, lx, ly) && d.rows[slot].can_down {
                4
            } else if hit(g.remove, lx, ly) {
                2
            } else if hit(g.expand, lx, ly) {
                let on = self.studio.device_expanded.expanded(slot);
                self.studio.device_expanded.set_expanded(slot, !on);
                return true;
            } else if hit(g.edit, lx, ly) {
                // a hosted plug-in's Edit also opens the plug-in's own editor window
                if let Some(h) = self.studio.tracks[track].lane.hosted_slot(slot) {
                    if h.problem.is_empty() {
                        let req = PluginRequest::OpenEditor {
                            row: track,
                            effect_id: h.effect_id,
                            title: format!(
                                "{} - {}",
                                h.name, self.studio.tracks[track].header.name
                            ),
                        };
                        self.plugin_requests.push(req);
                    }
                }
                self.studio.open_page = 3;
                return true;
            } else {
                continue;
            };
            self.insert_menu_action(track, slot, id);
            return true;
        }
        true
    }

    /// A separator and the "Installed plug-ins" sub menu of an "Add effect" menu; nothing when none is installed.
    pub(in crate::app) fn installed_plugins_menu(
        &self,
        instruments: bool,
        effects: bool,
    ) -> Vec<MenuItem> {
        let rows = self.dashboard.plugins.rows.iter().enumerate();
        let listed: Vec<MenuItem> = rows
            .filter(|(_, r)| r.enabled && r.usable && (!r.instrument || instruments))
            .take(DEVICE_PLUGIN_MENU_MAX)
            .map(|(i, r)| {
                let kind = if r.instrument { "instrument" } else { "effect" };
                MenuItem::enabled(
                    DEVICE_PLUGIN_BASE + i as u32,
                    &format!("{} ({}, {kind})", r.name, r.vendor),
                    effects || r.instrument,
                )
            })
            .collect();
        if listed.is_empty() {
            return Vec::new();
        }
        vec![
            MenuItem::separator(),
            MenuItem::submenu("Installed plug-ins", listed),
        ]
    }

    /// The "Instrument plug-ins" sub menu of the Beat Station's "add channel" menu; `None` when no instrument is installed.
    pub(in crate::app) fn installed_instruments_menu(&self) -> Option<MenuItem> {
        let rows = self.dashboard.plugins.rows.iter().enumerate();
        let listed: Vec<MenuItem> = rows
            .filter(|(_, r)| r.enabled && r.usable && r.instrument)
            .take(DEVICE_PLUGIN_MENU_MAX)
            .map(|(i, r)| {
                let text = format!("{} ({})", r.name, r.vendor);
                MenuItem::new(DEVICE_PLUGIN_BASE + i as u32, &text)
            })
            .collect();
        (!listed.is_empty()).then(|| MenuItem::submenu("Instrument plug-ins", listed))
    }

    /// The request that puts the plug-in of menu item `id` on track row `row`.
    pub(in crate::app) fn installed_plugin_request(
        &self,
        id: u32,
        row: usize,
    ) -> Option<PluginRequest> {
        let at = id.checked_sub(DEVICE_PLUGIN_BASE)? as usize;
        let r = self.dashboard.plugins.rows.get(at)?;
        Some(PluginRequest::Add {
            row,
            key: r.key.clone(),
            name: r.name.clone(),
            vendor: r.vendor.clone(),
            instrument: r.instrument,
        })
    }

    pub(in crate::app) fn device_add_action(&mut self, track: usize, id: u32) {
        let tag = match id {
            2 => "eq",
            3 => "compressor",
            4 => "reverb",
            5 => "delay",
            7 => "tune",
            9 => {
                self.studio.open_page = 3;
                return;
            }
            n if n >= DEVICE_PLUGIN_BASE => {
                let request = self.installed_plugin_request(n, track);
                self.plugin_requests.extend(request);
                return;
            }
            _ => match super::insert_fx::kit_tag(id) {
                Some(tag) => tag,
                None => return,
            },
        };
        self.add_insert_tag(tag, track);
    }
}
