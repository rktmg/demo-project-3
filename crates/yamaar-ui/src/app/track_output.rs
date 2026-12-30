//! The OUT box of a mixer strip (`ChannelStrip::buildOutMenu`): where the strip's signal goes. A MIDI track lists its MIDI
//! output (the same choice as the track menu's "MIDI output"), an audio-like track says "Output: Master" (or its
//! folder), the Master says which audio device plays it, and a track that can send has "Sends (n)...".
//! An audio or MIDI track already routed to a Return track also lists "Output to ..." so it can be changed.
//! NOT PORTED: the number of output channels in the Master's line (not known here).

use super::arr::{MenuItem, Popup, PopupKind};
use super::midi_routing::{NOT_FOUND, NO_OUTPUT, OUTPUT};
use super::*;
use crate::arrangement::RowKind;

const SENDS: u32 = 880;
/// Base id for "Output to Return track" items in the OUT menu (one item per Return track).
/// Item id = OUT_INSERT_BASE + index-in-returns-list.
const OUT_INSERT_BASE: u32 = 1000;
/// Item id for "Output to Master" in the OUT menu (clears any Insert routing).
const OUT_INSERT_MASTER: u32 = 999;

impl StudioApp {
    /// The OUT box of strip `row` was clicked.
    pub(super) fn open_output_menu(&mut self, row: usize, x: f32, y: f32) {
        let items = self.output_items(row);
        self.popup = Some(Popup::new(
            PopupKind::TrackOutput(row),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    /// Disabled information line (an id other than 0, which is a separator).
    fn info_line(text: &str) -> MenuItem {
        MenuItem::enabled(NOT_FOUND, text, false)
    }

    pub(super) fn output_items(&self, row: usize) -> Vec<MenuItem> {
        let st = &self.studio;
        let t = &st.tracks[row];
        let parent = t.parent.and_then(|p| st.tracks.get(p));
        let mut items = vec![];
        match t.kind {
            RowKind::Master => {
                let a = &st.settings.audio;
                let line = match (a.available, a.output.and_then(|i| a.outputs.get(i))) {
                    (true, Some(name)) => format!("Audio device: {name}"),
                    _ => "Audio device: none".into(),
                };
                items.push(Self::info_line(&line));
                return items;
            }
            RowKind::Midi => {
                let dest = parent.map_or("Master", |p| p.header.name.as_str());
                items.push(Self::info_line(&format!("Sound: instrument -> {dest}")));
                items.push(MenuItem::separator());
                let m = &t.lane.midi;
                items.push(MenuItem::ticked(
                    NO_OUTPUT,
                    "No MIDI output",
                    true,
                    m.output.is_empty(),
                ));
                for (k, d) in st.midi_outputs.iter().enumerate().take(26) {
                    let text = if d.present {
                        d.name.clone()
                    } else {
                        format!("{} (not connected)", d.name)
                    };
                    items.push(MenuItem::ticked(
                        OUTPUT + k as u32,
                        &text,
                        true,
                        m.output == d.id,
                    ));
                }
                if st.midi_outputs.is_empty() {
                    items.push(Self::info_line("(no MIDI output device found)"));
                }
            }
            _ => {
                let routed = st.inserts.track_out_insert.get(&t.id).map(|r| {
                    let name = st.tracks.iter().find(|x| x.id == *r);
                    name.map_or(format!("Insert {r}"), |x| x.header.name.clone())
                });
                let dest = match (parent, routed) {
                    (Some(p), _) => format!("Folder '{}' > Master", p.header.name),
                    (None, Some(r)) => r,
                    (None, None) => "Master".to_string(),
                };
                items.push(Self::info_line(&format!("Output: {dest}")));
            }
        }
        // An audio / MIDI track whose output was sent to a Return track shows where it can go instead (new routings are
        // made in the Mixer Graph; an older project may bring one, which must stay visible and changeable here).
        // Return tracks are the available Insert destinations; each track has at most one.
        let is_routeable = matches!(t.kind, RowKind::Audio | RowKind::Midi)
            && t.parent.is_none()
            && st.inserts.track_out_insert.contains_key(&t.id);
        if is_routeable {
            // collect Return tracks the project exposes as routing destinations (lane.is_return marks them)
            let returns: Vec<(usize, &crate::studio::StudioTrack)> = st
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, r)| r.lane.is_return)
                .collect();
            if !returns.is_empty() {
                items.push(MenuItem::separator());
                let current_dest = st
                    .inserts
                    .track_out_insert
                    .get(&t.id)
                    .copied()
                    .unwrap_or(-1);
                items.push(MenuItem::ticked(
                    OUT_INSERT_MASTER,
                    "Output to Master",
                    true,
                    current_dest < 0,
                ));
                for (k, (_, ret)) in returns.iter().enumerate().take(32) {
                    let name = &ret.header.name;
                    let ret_id = ret.id;
                    items.push(MenuItem::ticked(
                        OUT_INSERT_BASE + k as u32,
                        &format!("Output to {name}"),
                        true,
                        current_dest == ret_id,
                    ));
                }
            }
        }
        if !t.lane.no_sends && t.kind != RowKind::Folder {
            items.push(MenuItem::separator());
            items.push(MenuItem::new(
                SENDS,
                &format!("Sends ({})...", t.lane.sends.len()),
            ));
        }
        items
    }

    pub(super) fn track_output_action(&mut self, row: usize, id: u32) {
        if row >= self.studio.tracks.len() {
            return;
        }
        if id == SENDS {
            let slot = self
                .studio
                .strip_rows()
                .iter()
                .position(|r| *r == row)
                .unwrap_or(0);
            let sx = crate::studio::side_w() + slot as f32 * crate::mixer::STRIP_W;
            self.open_sends(row, sx, crate::mixer::STRIP_W);
            return;
        }
        // "Output to" routing: OUT_INSERT_MASTER clears; OUT_INSERT_BASE + k picks a Return track.
        if self.is_backed() && (id == OUT_INSERT_MASTER || id >= OUT_INSERT_BASE) {
            // the project routes it (`SetTrackOutput`): validated, cycle-checked, atomic, one undo step; a refusal says why
            let track_id = self.studio.tracks[row].id;
            let to = if id == OUT_INSERT_MASTER {
                None
            } else {
                let k = (id - OUT_INSERT_BASE) as usize;
                match self
                    .studio
                    .tracks
                    .iter()
                    .filter(|r| r.lane.is_return)
                    .nth(k)
                    .map(|r| r.id)
                {
                    Some(r) => Some(yamaar_model::ids::TrackId::new(r)),
                    None => return,
                }
            };
            let cmd = yamaar_edit::manager::ProjectCommand::SetTrackOutput {
                track: yamaar_model::ids::TrackId::new(track_id),
                to,
            };
            if let Err(e) = self.apply_command(cmd) {
                self.studio.status_message = e.to_string();
            }
            return;
        }
        if id == OUT_INSERT_MASTER {
            let track_id = self.studio.tracks[row].id;
            self.as_one_undo_step(|a| {
                a.studio.inserts.track_out_insert.remove(&track_id);
            });
            return;
        }
        if id >= OUT_INSERT_BASE {
            let k = (id - OUT_INSERT_BASE) as usize;
            // find the k-th Return track id
            let ret_id = self
                .studio
                .tracks
                .iter()
                .filter(|r| r.lane.is_return)
                .nth(k)
                .map(|r| r.id);
            if let Some(ret_id) = ret_id {
                let track_id = self.studio.tracks[row].id;
                self.as_one_undo_step(|a| {
                    a.studio.inserts.track_out_insert.insert(track_id, ret_id);
                });
            }
            return;
        }
        self.midi_routing_action(row, id);
    }
}
