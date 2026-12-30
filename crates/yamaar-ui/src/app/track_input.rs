//! The input an audio track records from (`ChannelStrip::buildInMenu`, `TrackHeader` "Record input" submenu,
//! `MockProject::setTrackInput / setTrackMonitor`): a menu on the mixer's IN box and in the track menu.
//! Item ids: 600 open the audio input, 601 input monitoring, 700 + n mono input n, 900 + n stereo pair starting at n.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::arrangement::RowKind;
use crate::settings::SettingsRequest;

const OPEN_INPUT: u32 = 600;
pub(super) const MONITOR: u32 = 601;
const NOT_ON_DEVICE: u32 = 599;
const MONO: u32 = 700;
const STEREO: u32 = 900;

impl StudioApp {
    /// The open popup menu's entries as (text, ticked, enabled, centre x, centre y); empty without a popup. For tests
    /// that drive the menu with the mouse.
    pub fn popup_entries(&self) -> Vec<(String, bool, bool, f32, f32)> {
        let Some(p) = &self.popup else {
            return Vec::new();
        };
        p.items
            .iter()
            .zip(p.item_rects())
            .filter(|(i, _)| i.id != 0)
            .map(|(i, r)| {
                (
                    i.text.clone(),
                    i.ticked,
                    i.enabled,
                    r.x + r.w / 2.0,
                    r.y + r.h / 2.0,
                )
            })
            .collect()
    }

    /// The IN box of a strip was clicked.
    pub(super) fn open_input_menu(&mut self, row: usize, x: f32, y: f32) {
        let items = self.input_choices(row);
        self.popup = Some(Popup::new(
            PopupKind::TrackInput(row),
            x,
            y,
            0.0,
            items,
            None,
        ));
    }

    /// Open input, then Input n (mono) for every channel, a separator, then Inputs n + n+1 (stereo) for every pair.
    /// Channels the device does not have are not listed; a saved choice that is not on this device is shown ticked and
    /// disabled so the user can see why it will not record.
    pub(super) fn input_choices(&self, row: usize) -> Vec<MenuItem> {
        let n = self.studio.input_channels;
        let cur = self.studio.tracks[row].lane.input;
        let mut items = Vec::new();
        if n == 0 {
            items.push(MenuItem::new(OPEN_INPUT, "Open audio input"));
        }
        for ch in 0..n {
            items.push(MenuItem::ticked(
                MONO + ch as u32,
                &self.mono_label(ch),
                true,
                !cur.stereo && cur.channel == ch as i64,
            ));
        }
        if n > 1 {
            items.push(MenuItem::separator());
        }
        for ch in (0..n.saturating_sub(1)).step_by(2) {
            items.push(MenuItem::ticked(
                STEREO + ch as u32,
                &format!("Inputs {} + {} (stereo)", ch + 1, ch + 2),
                true,
                cur.stereo && cur.channel == ch as i64,
            ));
        }
        let last = cur.channel + i64::from(cur.stereo);
        if n > 0 && last >= n as i64 {
            let which = if cur.stereo {
                format!("{} + {}", cur.channel + 1, cur.channel + 2)
            } else {
                format!("{}", cur.channel + 1)
            };
            items.push(MenuItem::ticked(
                NOT_ON_DEVICE, // not 0: id 0 is a separator
                &format!("Input {which} (not on this device)"),
                false,
                true,
            ));
        }
        items
    }

    /// "Input 3" or, when the device names its channels, "Input 3 (channel 3)" (the original's text).
    fn mono_label(&self, ch: usize) -> String {
        match self.studio.input_channel_names.get(ch) {
            Some(name) if !name.is_empty() => format!("Input {} ({name})", ch + 1),
            _ => format!("Input {}", ch + 1),
        }
    }

    pub(super) fn track_input_action(&mut self, row: usize, id: u32) {
        if row >= self.studio.tracks.len() || self.studio.tracks[row].kind != RowKind::Audio {
            return;
        }
        match id {
            OPEN_INPUT => {
                // the host opens the first capture device (the original: the default input)
                let i = self.studio.settings.audio.input_default.unwrap_or(0);
                self.studio
                    .settings
                    .requests
                    .push(SettingsRequest::SetInput(Some(i)));
            }
            MONITOR => {
                let on = !self.studio.tracks[row].lane.input.monitor;
                let i = self.studio.tracks[row].lane.input;
                if !self.typed_setting_row(row, |t| input_command(t, i.channel, i.stereo, on)) {
                    self.edit(move |a| {
                        a.studio.tracks[row].lane.input.monitor = on;
                        true
                    });
                }
                if on {
                    self.studio.status_message = format!(
                        "Input monitoring on for \"{}\" (heard while the track is armed). Use headphones to avoid feedback.",
                        self.studio.tracks[row].header.name
                    );
                }
            }
            MONO..=899 | STEREO..=999 => {
                let (stereo, ch) = if id >= STEREO {
                    (true, id - STEREO)
                } else {
                    (false, id - MONO)
                };
                let channel = i64::from(ch).clamp(0, 255);
                let monitor = self.studio.tracks[row].lane.input.monitor;
                if !self.typed_setting_row(row, |t| input_command(t, channel, stereo, monitor)) {
                    self.edit(move |a| {
                        let i = &mut a.studio.tracks[row].lane.input;
                        i.channel = channel;
                        i.stereo = stereo;
                        true
                    });
                }
            }
            _ => {}
        }
    }
}

/// The typed command that sets an audio track's input.
fn input_command(
    track: i64,
    channel: i64,
    stereo: bool,
    monitor: bool,
) -> yamaar_edit::manager::ProjectCommand {
    yamaar_edit::manager::ProjectCommand::SetTrackAudioInput {
        track: yamaar_model::ids::TrackId::new(track),
        channel,
        stereo,
        monitor,
    }
}
