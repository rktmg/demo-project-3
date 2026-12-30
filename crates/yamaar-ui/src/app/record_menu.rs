//! The Record button's right-click menu (`HeaderBar::showRecordMenu`). Item ids as in the original: 1 punch, 2 pre-roll,
//! 3 show the recordings folder, 10 / 11 / 12 count-in none / 1 bar / 2 bars, 20 / 21 MIDI overdub / replace
//! (saved with the project as `midiReplace`).
//! Count-in bars are saved with the project (via the header state); pre-roll is not (the original does not save it).

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;

const PUNCH: u32 = 1;
const PREROLL: u32 = 2;
const COUNT_IN: u32 = 10;
const SHOW_FOLDER: u32 = 3;
const MIDI_OVERDUB: u32 = 20;
const MIDI_REPLACE: u32 = 21;
const LOOP_TAKES: u32 = 30;

impl StudioApp {
    /// Right button on the header's Record button: opens its menu.
    pub(super) fn record_context_click(&mut self, x: f32, y: f32) -> bool {
        if !hit(Rect::new(518.0, 9.0, 34.0, 34.0), x, y) {
            return false;
        }
        let h = &self.studio.header;
        let items = vec![
            MenuItem::ticked(PUNCH, "Punch in / out at the loop range", true, h.punch_on),
            MenuItem::ticked(
                PREROLL,
                "Pre-roll one bar before the playhead",
                true,
                h.preroll_on,
            ),
            MenuItem::separator(),
            MenuItem::ticked(COUNT_IN, "Count-in: none", true, h.count_in_bars == 0),
            MenuItem::ticked(
                COUNT_IN + 1,
                "Count-in: 1 bar (with the metronome on)",
                true,
                h.count_in_bars == 1,
            ),
            MenuItem::ticked(
                COUNT_IN + 2,
                "Count-in: 2 bars (with the metronome on)",
                true,
                h.count_in_bars == 2,
            ),
            MenuItem::separator(),
            MenuItem::ticked(
                MIDI_OVERDUB,
                "MIDI recording: overdub (add to the clip)",
                true,
                !h.midi_replace,
            ),
            MenuItem::ticked(
                MIDI_REPLACE,
                "MIDI recording: replace (remove the notes in the recorded range)",
                true,
                h.midi_replace,
            ),
            MenuItem::separator(),
            MenuItem::new(SHOW_FOLDER, "Show the recordings folder"),
            MenuItem::separator(),
            MenuItem::ticked(
                LOOP_TAKES,
                "Loop recording: every round of the loop is a take",
                true,
                h.loop_takes,
            ),
        ];
        self.popup = Some(Popup::new(PopupKind::RecordMenu, x, y, 0.0, items, None));
        true
    }

    /// Punch In / Out (Record menu and Options menu): the status text is the original's.
    pub(super) fn toggle_punch(&mut self) {
        let h = &mut self.studio.header;
        h.punch_on = !h.punch_on;
        self.studio.status_message = if h.punch_on {
            "Punch on: only the loop range is recorded (set it with the loop markers).".into()
        } else {
            "Punch off.".into()
        };
    }

    pub(super) fn record_menu_action(&mut self, id: u32) {
        let h = &mut self.studio.header;
        match id {
            PUNCH => self.toggle_punch(),
            PREROLL => h.preroll_on = !h.preroll_on,
            MIDI_OVERDUB | MIDI_REPLACE => {
                let on = id == MIDI_REPLACE;
                if !self.typed_setting(yamaar_edit::manager::ProjectCommand::SetMidiReplace { on })
                {
                    self.studio.header.midi_replace = on;
                }
                self.studio.status_message = if on {
                    "MIDI recording replaces the notes in the recorded range.".into()
                } else {
                    "MIDI recording adds to the clip (overdub).".into()
                };
            }
            LOOP_TAKES => {
                h.loop_takes = !h.loop_takes;
                self.studio.status_message = if h.loop_takes {
                    "Audio recording goes round the loop now; every round is kept as a take.".into()
                } else {
                    "Audio recording runs straight on past the loop end.".into()
                };
            }
            SHOW_FOLDER => self.requests.push(TransportRequest::ShowRecordings),
            COUNT_IN..=12 => {
                let bars = i64::from(id - COUNT_IN);
                if !self.typed_setting(yamaar_edit::manager::ProjectCommand::SetCountIn { bars }) {
                    self.studio.header.count_in_bars = bars;
                }
                let metronome = self.studio.header.metronome_on;
                self.studio.status_message = if bars == 0 {
                    "No count-in.".into()
                } else {
                    format!(
                        "Count-in: {bars} {}{}",
                        if bars == 1 { "bar" } else { "bars" },
                        if metronome {
                            " of clicks before recording starts."
                        } else {
                            " (turn the metronome on to hear it)."
                        }
                    )
                };
            }
            _ => {}
        }
    }
}
