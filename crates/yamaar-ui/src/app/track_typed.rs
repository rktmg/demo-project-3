//! Studio track controls (fader, pan, Mute, Solo, Record arm) as typed project commands (ADR-0007): the project validates and
//! applies them and the row then shows what the project holds. Used while a project is open; the demo state edits the view.

use super::*;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_edit::Command;

impl StudioApp {
    /// Applies `make(track id)` to the track of Studio row `row` inside the open gesture. True when it was applied (or refused
    /// with a message): the caller then does not touch the row itself. False when the row is not backed by a project track
    /// (the demo, legacy lane rows), so the caller edits the view as before.
    pub(super) fn typed_track(&mut self, row: usize, make: impl FnOnce(i64) -> Command) -> bool {
        if !self.is_backed() || row >= self.studio.tracks.len() {
            return false;
        }
        let id = self.studio.tracks[row].id;
        let known = self
            .manager
            .as_ref()
            .is_some_and(|m| m.project().track(id).is_some());
        if !known {
            return false;
        }
        match self.typed_in_gesture(C::Track(make(id))) {
            Ok(()) => self.show_track_from_model(row),
            Err(e) => self.studio.status_message = e.to_string(),
        }
        true
    }

    /// Makes row `row` show its track's fader, pan, Mute, Solo and arm as the project holds them.
    fn show_track_from_model(&mut self, row: usize) {
        let id = self.studio.tracks[row].id;
        let Some(t) = self.manager.as_ref().and_then(|m| m.project().track(id)) else {
            return;
        };
        let (volume, pan, mute, solo, armed) =
            (t.volume as f32, t.pan as f32, t.mute, t.solo, t.armed);
        let h = &mut self.studio.tracks[row].header;
        h.volume = volume.clamp(0.0, 1.25);
        h.pan = pan.clamp(-1.0, 1.0);
        h.mute = mute;
        h.solo = solo;
        h.armed = armed;
    }

    /// Applies a project-level or track-level typed command (tempo, metronome, count-in, routing, name, colour) as ONE undo step.
    /// True when a project is open, so the command decided (applied, or refused with a message); false with no project open, so
    /// the caller edits the view as before.
    pub(super) fn typed_setting(&mut self, c: C) -> bool {
        if !self.is_backed() {
            return false;
        }
        if let Err(e) = self.apply_command(c) {
            self.studio.status_message = e.to_string();
        }
        true
    }

    /// `typed_setting` for the track of Studio row `row` (one undo step of its own). False when the row is not a project track
    /// (the demo, legacy lane rows) or no project is open: the caller then edits the view as before.
    pub(super) fn typed_setting_row(&mut self, row: usize, make: impl FnOnce(i64) -> C) -> bool {
        if !self.is_backed() || row >= self.studio.tracks.len() {
            return false;
        }
        let id = self.studio.tracks[row].id;
        if !self
            .manager
            .as_ref()
            .is_some_and(|m| m.project().track(id).is_some())
        {
            return false;
        }
        self.typed_setting(make(id))
    }

    /// Renames the track of Studio row `row`: a typed project command (one undo step) for a project track, the view otherwise.
    pub(super) fn rename_track_typed_or_view(&mut self, row: usize, name: String) {
        let selected = self
            .studio
            .tracks
            .get(row)
            .is_some_and(|t| t.header.selected);
        let n = name.clone();
        if self.typed_setting_row(row, |track| C::RenameTrack {
            track: yamaar_model::ids::TrackId::new(track),
            name: n,
        }) {
            if selected {
                if let Some(t) = self.studio.tracks.get(row) {
                    self.studio.selected_track_name = t.header.name.clone();
                }
            }
            return;
        }
        self.edit(move |a| {
            if let Some(t) = a.studio.tracks.get_mut(row) {
                t.header.name = name.clone();
                if t.header.selected {
                    a.studio.selected_track_name = name;
                }
            }
            true
        });
    }
}
