//! Placing a Beat Station pattern on the arrangement (`MockProject::placePattern`, the Channel Rack's "Place" button, the lane
//! menu's "Place pattern ... here", a double click on a pattern track). A pattern clip lives on a PATTERN track only; with no
//! track given the first pattern track takes it, and a new one is made when there is none. The clip refers to the pattern by
//! id (nothing is copied) and is as long as the pattern (`steps / 4` beats).
//! (Dragging a pattern chip onto the arrangement lives in `pattern_chip.rs`.)

use super::add_track::NewTrack;
use super::*;

/// The height `placePattern` gives the pattern track it makes (`addPatternTrack` leaves the default).
const MADE_BY_PLACE_H: f32 = 56.0;

/// A pattern clip's start offset after a left trim: the pattern repeats, so it wraps; "on the boundary" is 0
/// (`ArrangementView` `Drag::TrimLeft`).
pub(super) fn wrap_pattern_offset(beats: f64, pattern_beats: f64) -> f64 {
    if !(pattern_beats > 0.0) {
        return 0.0;
    }
    let off = beats.rem_euclid(pattern_beats);
    if off < 1.0e-9 || pattern_beats - off < 1.0e-9 {
        0.0
    } else {
        off
    }
}

impl StudioApp {
    /// `placePattern`: pattern `pattern` as a clip at `start` on the pattern track at `row`; `None` = the first pattern track
    /// (a new one when there is none); `new_track` = always a new one. The caller wraps it in one undo step. False = refused.
    pub(super) fn place_pattern(
        &mut self,
        pattern: i64,
        row: Option<usize>,
        start: f64,
        new_track: bool,
    ) -> bool {
        let Some((name, beats)) = self
            .studio
            .rack
            .patterns
            .iter()
            .find(|p| p.id == pattern)
            .map(|p| (p.name.clone(), p.steps as f64 / 4.0))
        else {
            return false;
        };
        let start = if start.is_finite() {
            start.max(0.0)
        } else {
            0.0
        };
        let mut target = None;
        if !new_track {
            match row {
                Some(r) if !self.studio.tracks.get(r).is_some_and(|t| t.lane.is_pattern) => {
                    self.studio.status_message = "Patterns go on a pattern track.".into();
                    return false;
                }
                Some(r) => target = Some(r),
                None => target = self.studio.tracks.iter().position(|t| t.lane.is_pattern),
            }
        }
        let row = match target {
            Some(r) => r,
            None => {
                let r = self.add_track(NewTrack::Pattern);
                self.studio.tracks[r].height = MADE_BY_PLACE_H;
                r
            }
        };
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        for (i, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = i == row;
        }
        self.studio.selected_track_name = self.studio.tracks[row].header.name.clone();
        let nid = self.next_clip_id();
        self.studio.clips.push(crate::arrangement::ArrClip {
            id: nid,
            origin: 0,
            trim_beats: 0.0,
            row,
            start,
            length: beats,
            name: name.clone(),
            wave_seed: (nid % 97) as i32,
            selected: true,
            notes: Vec::new(),
            source: None,
            pattern,
            controls: Vec::new(),
            audio_edit: None,
        });
        let bar = (start / f64::from(self.studio.view.sig_num.max(1))).floor() as i64 + 1;
        self.studio.status_message = format!("Placed \"{name}\" at bar {bar}.");
        true
    }

    /// The Channel Rack's "Place" button (`placeSelectedPatternAtPlayhead`).
    pub(super) fn rack_place(&mut self) {
        let Some(id) = self.studio.rack.pattern().map(|p| p.id) else {
            self.studio.status_message = "Create a pattern first.".into();
            return;
        };
        let at = self.studio.snap(self.studio.view.playhead_beats);
        self.edit(move |a| a.place_pattern(id, None, at, false));
    }

    /// The lane menu's "Place pattern ... here": on the clicked pattern track, else on the first one.
    pub(super) fn place_selected_pattern_here(&mut self, row: Option<usize>, beat: f64) {
        let Some(id) = self.studio.rack.pattern().map(|p| p.id) else {
            return;
        };
        let row = row.filter(|r| {
            self.studio
                .tracks
                .get(*r)
                .is_some_and(|t| t.lane.is_pattern)
        });
        self.edit(move |a| a.place_pattern(id, row, beat, false));
    }

    /// A double click on a pattern track places the selected pattern (true = the click was used).
    pub(super) fn pattern_track_double_click(&mut self, row: usize, beat: f64) -> bool {
        if !self
            .studio
            .tracks
            .get(row)
            .is_some_and(|t| t.lane.is_pattern)
        {
            return false;
        }
        let Some(id) = self.studio.rack.pattern().map(|p| p.id) else {
            self.studio.status_message = "Create a pattern in the Beat Station first.".into();
            return true;
        };
        self.edit(move |a| a.place_pattern(id, Some(row), beat, false));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::wrap_pattern_offset as wrap;

    #[test]
    fn a_left_trim_wraps_inside_the_pattern_and_the_boundary_is_zero() {
        assert_eq!(wrap(1.5, 4.0), 1.5);
        assert_eq!(wrap(5.5, 4.0), 1.5);
        assert_eq!(wrap(-1.0, 4.0), 3.0);
        assert_eq!(wrap(4.0, 4.0), 0.0);
        assert_eq!(wrap(8.0, 4.0), 0.0);
        assert_eq!(wrap(3.0, 0.0), 0.0);
    }
}
