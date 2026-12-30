//! The MIDI part of the track menu (`TrackHeader::showMenu`, Phase 12): the channel of the events a MIDI track sends, the
//! input device and input channel it listens to, and the MIDI output device its events go to (`MockProject::setMidiRouting`).
//! "Play the MIDI input without arming (monitor)" (id 890, `monitorInput` of a MIDI track) lets a track that is not armed hear
//! its MIDI input; several such tracks hear it at once.
//! Item ids as in the original: 801..816 channel, 820 all inputs, 821 no input, 830 + n input n, 850 all channels,
//! 850 + ch input channel ch, 870 no output, 871 + n output n.

use super::arr::MenuItem;
use super::*;
use crate::arrangement::RowKind;

const CHANNEL: u32 = 800;
const ALL_INPUTS: u32 = 820;
const NO_INPUT: u32 = 821;
const INPUT: u32 = 830;
const INPUT_CHANNEL: u32 = 850; // 850 = all channels
pub(super) const NO_OUTPUT: u32 = 870;
pub(super) const OUTPUT: u32 = 871;
const MONITOR: u32 = 890;
pub(super) const NOT_FOUND: u32 = 899; // not 0: id 0 is a separator

impl StudioApp {
    /// "MIDI channel (n)" and "MIDI output" submenus of a MIDI track.
    pub(super) fn midi_menu_items(&self, row: usize) -> Vec<MenuItem> {
        let m = &self.studio.tracks[row].lane.midi;
        let channels = (1..=16)
            .map(|ch| {
                MenuItem::ticked(
                    CHANNEL + ch as u32,
                    &format!("Channel {ch}"),
                    true,
                    m.channel == ch,
                )
            })
            .collect();
        let mut ins = vec![
            MenuItem::ticked(
                ALL_INPUTS,
                "All enabled inputs",
                true,
                m.input.is_empty() || m.input == "all",
            ),
            MenuItem::ticked(NO_INPUT, "No input", true, m.input == "none"),
        ];
        if !self.studio.midi_inputs.is_empty() {
            ins.push(MenuItem::separator());
        }
        for (k, d) in self.studio.midi_inputs.iter().enumerate().take(20) {
            let mut text = d.name.clone();
            if !d.present {
                text.push_str(" (not connected)");
            }
            if !d.enabled {
                text.push_str(" (switched off)");
            }
            ins.push(MenuItem::ticked(
                INPUT + k as u32,
                &text,
                true,
                m.input == d.id,
            ));
        }
        if self.studio.midi_inputs.is_empty() {
            ins.push(MenuItem::enabled(
                NOT_FOUND,
                "(no MIDI input device found)",
                false,
            ));
        }
        let mut in_channels = vec![MenuItem::ticked(
            INPUT_CHANNEL,
            "All channels",
            true,
            m.input_channel == 0,
        )];
        for ch in 1..=16 {
            in_channels.push(MenuItem::ticked(
                INPUT_CHANNEL + ch as u32,
                &format!("Channel {ch}"),
                true,
                m.input_channel == ch,
            ));
        }
        let mut outs = vec![MenuItem::ticked(
            NO_OUTPUT,
            "None",
            true,
            m.output.is_empty(),
        )];
        for (k, d) in self.studio.midi_outputs.iter().enumerate().take(26) {
            let text = if d.present {
                d.name.clone()
            } else {
                format!("{} (not connected)", d.name)
            };
            outs.push(MenuItem::ticked(
                OUTPUT + k as u32,
                &text,
                true,
                m.output == d.id,
            ));
        }
        if self.studio.midi_outputs.is_empty() {
            outs.push(MenuItem::enabled(
                NOT_FOUND,
                "(no MIDI output device found)",
                false,
            ));
        }
        vec![
            MenuItem::submenu(&format!("MIDI channel ({})", m.channel), channels),
            MenuItem::submenu("MIDI input", ins),
            MenuItem::submenu("MIDI input channel", in_channels),
            MenuItem::submenu("MIDI output", outs),
            MenuItem::ticked(
                MONITOR,
                "Play the MIDI input without arming (monitor)",
                true,
                self.studio.tracks[row].lane.input.monitor,
            ),
        ]
    }

    /// `MockProject::setMidiRouting` for a channel or output choice: one undo step and the original's status text.
    pub(super) fn midi_routing_action(&mut self, row: usize, id: u32) {
        if self.studio.tracks.get(row).map(|t| t.kind) != Some(RowKind::Midi) {
            return;
        }
        if id == MONITOR {
            let on = !self.studio.tracks[row].lane.input.monitor;
            let m = self.studio.tracks[row].lane.midi.clone();
            let name = self.studio.tracks[row].header.name.clone();
            if !self.typed_setting_row(row, |t| routing_command(t, &m, on)) {
                self.studio.tracks[row].lane.input.monitor = on;
            }
            self.studio.status_message = if on {
                format!("\"{name}\" plays its MIDI input.")
            } else {
                format!("\"{name}\" plays its MIDI input only while armed.")
            };
            return;
        }
        let (channel, input, input_channel, output) = {
            let m = &self.studio.tracks[row].lane.midi;
            let keep = (
                m.channel,
                m.input.clone(),
                m.input_channel,
                m.output.clone(),
            );
            match id {
                c if (CHANNEL + 1..=CHANNEL + 16).contains(&c) => {
                    (i64::from(c - CHANNEL), keep.1, keep.2, keep.3)
                }
                ALL_INPUTS => (keep.0, "all".into(), keep.2, keep.3),
                NO_INPUT => (keep.0, "none".into(), keep.2, keep.3),
                i if (INPUT..INPUT + 20).contains(&i) => {
                    match self.studio.midi_inputs.get((i - INPUT) as usize) {
                        Some(d) => (keep.0, d.id.clone(), keep.2, keep.3),
                        None => return,
                    }
                }
                c if (INPUT_CHANNEL..=INPUT_CHANNEL + 16).contains(&c) => {
                    (keep.0, keep.1, i64::from(c - INPUT_CHANNEL), keep.3)
                }
                NO_OUTPUT => (keep.0, keep.1, keep.2, String::new()),
                o if (OUTPUT..OUTPUT + 26).contains(&o) => {
                    match self.studio.midi_outputs.get((o - OUTPUT) as usize) {
                        Some(d) => (keep.0, keep.1, keep.2, d.id.clone()),
                        None => return,
                    }
                }
                _ => return,
            }
        };
        let channel = channel.clamp(1, 16);
        let input = if input.is_empty() {
            "all".into()
        } else {
            input
        };
        let input_channel = input_channel.clamp(0, 16);
        let monitor = self.studio.tracks[row].lane.input.monitor;
        let chosen = crate::studio::MidiRouting {
            channel,
            input: input.clone(),
            input_channel,
            output: output.clone(),
        };
        if !self.typed_setting_row(row, |t| routing_command(t, &chosen, monitor)) {
            self.edit(move |a| {
                let m = &mut a.studio.tracks[row].lane.midi;
                m.channel = channel;
                m.input = input;
                m.input_channel = input_channel;
                m.output = output;
                true
            });
        }
        let t = &self.studio.tracks[row];
        self.studio.status_message = format!(
            "\"{}\": MIDI channel {}{}",
            t.header.name,
            t.lane.midi.channel,
            if t.lane.midi.output.is_empty() {
                "."
            } else {
                ", sent to a MIDI output too."
            }
        );
    }
}

/// The typed command that sets a MIDI track's routing to `m` with input monitoring `monitor`.
fn routing_command(
    track: i64,
    m: &crate::studio::MidiRouting,
    monitor: bool,
) -> yamaar_edit::manager::ProjectCommand {
    yamaar_edit::manager::ProjectCommand::SetTrackMidiRouting {
        track: yamaar_model::ids::TrackId::new(track),
        channel: m.channel,
        input: m.input.clone(),
        input_channel: m.input_channel,
        output: m.output.clone(),
        monitor,
    }
}
