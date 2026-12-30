//! The tempo track (ADR-0026) on the ruler: a tag stands where the tempo changes.
//! Drag it, double-click it to type another tempo; the ruler's right-click menu adds and deletes. The header shows the tempo at the
//! playhead and edits that piece of the song.

use super::arr::{MenuItem, Prompt, PromptTarget};
use super::*;
use crate::timeline::tempo_tags;
use yamaar_edit::manager::ProjectCommand as C;

/// Items of the ruler's menu.
const ADD: u32 = 30;
const EDIT: u32 = 31;
const DELETE: u32 = 32;

impl StudioApp {
    /// The beat of the tempo change whose tag is at a point.
    pub(super) fn tempo_at(&self, x: f32, y: f32) -> Option<f64> {
        let st = &self.studio;
        let changes = st.tempo_changes();
        let tags = tempo_tags(Self::ruler_rect(), &st.view, &st.markers, &changes);
        let k = tags.iter().rposition(|r| hit(*r, x, y))?;
        Some(changes[k].beat)
    }

    pub(super) fn tempo_press(&mut self, x: f32, y: f32) -> bool {
        let Some(beat) = self.tempo_at(x, y).filter(|_| self.ruler_is_live()) else {
            return false;
        };
        self.drag = Some(Drag::Tempo {
            from: beat,
            to: beat,
            x0: x,
            moved: false,
        });
        true
    }

    pub(super) fn tempo_drag(&mut self, x: f32) -> bool {
        let ppb = self.studio.view.ppb;
        let Some(Drag::Tempo {
            from, x0, moved, ..
        }) = self.drag
        else {
            return false;
        };
        if !moved && (x - x0).abs() <= 4.0 {
            return false;
        }
        let to = self.studio.snap(from + f64::from(x - x0) / ppb).max(0.0);
        self.drag = Some(Drag::Tempo {
            from,
            to,
            x0,
            moved: true,
        });
        self.studio.tempo_ghost = Some((from, to));
        let sig = self.studio.view.sig_num;
        let at = crate::studio::fmt_time(to, sig, false);
        self.studio.status_message = format!("Tempo change at {at}");
        true
    }

    pub(super) fn tempo_release(&mut self, from: f64, to: f64, moved: bool) {
        self.studio.tempo_ghost = None;
        if !moved {
            self.go_to_beat(from);
        } else if from != to {
            self.tempo_command(C::MoveTempoChange { from, to });
        }
    }

    fn tempo_command(&mut self, c: C) {
        if let Err(e) = self.apply_command(c) {
            self.studio.status_message = e.to_string();
        }
        self.studio.refresh_position();
    }

    pub(super) fn tempo_double_click(&mut self, x: f32, y: f32) -> bool {
        match self.tempo_at(x, y).filter(|_| self.ruler_is_live()) {
            Some(beat) => {
                self.drag = None;
                self.studio.tempo_ghost = None;
                self.ask_tempo(beat);
                true
            }
            None => false,
        }
    }

    /// Asks for the tempo from `beat` on.
    pub(super) fn ask_tempo(&mut self, beat: f64) {
        let sig = self.studio.view.sig_num;
        let now = self.studio.clock().bpm_at(beat);
        self.prompt = Some(Prompt {
            title: "Tempo".into(),
            label: format!(
                "Tempo from {} on (20 to 300 BPM):",
                crate::studio::fmt_time(beat, sig, false)
            ),
            text: format!("{now:.2}"),
            target: PromptTarget::Tempo(beat),
        });
    }

    pub(super) fn tempo_typed(&mut self, beat: f64, text: &str) {
        match text.trim().replace(',', ".").parse::<f64>() {
            Ok(bpm) => self.set_tempo_from(beat, bpm),
            Err(_) => self.studio.status_message = "A tempo is a number, for example 128.".into(),
        }
    }

    /// The tempo of the piece of the song that starts at `beat`.
    fn set_tempo_from(&mut self, beat: f64, bpm: f64) {
        let c = if beat > 0.0 {
            C::SetTempoChange { beat, bpm }
        } else {
            C::SetTempo { bpm }
        };
        self.studio.status_message = format!("Tempo {bpm:.2} BPM.");
        self.tempo_command(c);
    }

    /// Where the tempo that is in force at the playhead begins; `None` when the song has one tempo.
    pub(super) fn tempo_piece(&self) -> Option<f64> {
        let clock = self.studio.clock();
        let at = self.studio.view.playhead_beats + 1e-9;
        let piece = clock.points().iter().rev().find(|t| t.beat <= at);
        piece.map(|t| t.beat)
    }

    /// The command that gives the tempo at the playhead (the header's number) another value.
    pub(super) fn header_tempo_command(&self, bpm: f64) -> C {
        match self.tempo_piece() {
            Some(beat) if beat > 0.0 => C::SetTempoChange { beat, bpm },
            _ => C::SetTempo { bpm },
        }
    }

    pub(super) fn tempo_menu(&self, on: Option<f64>) -> Vec<MenuItem> {
        match on {
            Some(_) => vec![
                MenuItem::new(EDIT, "Change tempo..."),
                MenuItem::separator(),
                MenuItem::new(DELETE, "Delete tempo change"),
            ],
            None => vec![
                MenuItem::separator(),
                MenuItem::enabled(ADD, "Tempo change here...", self.is_backed()),
            ],
        }
    }

    pub(super) fn tempo_menu_action(&mut self, on: Option<f64>, beat: f64, item: u32) -> bool {
        match (item, on) {
            (ADD, _) => self.ask_tempo(beat),
            (EDIT, Some(at)) => self.ask_tempo(at),
            (DELETE, Some(at)) => self.tempo_command(C::DeleteTempoChange { beat: at }),
            _ => return false,
        }
        true
    }
}
