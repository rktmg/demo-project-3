//! Playlist (arrangement) clip clipboard: Copy, Cut and Paste of the selected clips.
//!
//! Paste puts the group at the playhead, keeping the clips' distances from each other. When a track row is selected the
//! group's top clip goes onto that row and the others keep their row distance, but only when every clip lands on a row of
//! the same kind it came from (audio -> audio, MIDI -> MIDI); otherwise the clips stay on their own rows. A pasted clip is a
//! new clip that carries its source in `origin` (the host clones notes, audio and pattern data from it, also after a Cut,
//! because the host keeps removed clips for undo). One Copy / Cut / Paste is one undo step (Copy changes nothing).

use super::*;
use crate::arrangement::RowKind;

impl StudioApp {
    /// Copies the selected clips to the clipboard; with `cut` they are also removed. Returns whether anything was copied.
    pub(super) fn copy_selected_clips(&mut self, cut: bool) -> bool {
        let sel: Vec<_> = self
            .studio
            .clips
            .iter()
            .filter(|c| c.selected)
            .cloned()
            .collect();
        if sel.is_empty() {
            return false;
        }
        let n = sel.len();
        self.clip_clipboard = sel;
        if cut {
            self.edit(|a| {
                a.studio.clips.retain(|c| !c.selected);
                true
            });
        }
        self.studio.status_message = format!(
            "{} {n} clip{}.",
            if cut { "Cut" } else { "Copied" },
            if n == 1 { "" } else { "s" }
        );
        true
    }

    /// Pastes the clipboard at the playhead as one undo step. Returns whether anything was pasted.
    pub(super) fn paste_clips(&mut self) -> bool {
        if self.clip_clipboard.is_empty() {
            self.studio.status_message = "There are no copied clips to paste.".into();
            return false;
        }
        let at = self.studio.view.playhead_beats.max(0.0);
        self.paste_clips_at(at)
    }

    /// Pastes the clipboard so that its earliest clip starts at `at` beats.
    pub(super) fn paste_clips_at(&mut self, at: f64) -> bool {
        let src = self.clip_clipboard.clone();
        if src.is_empty() {
            return false;
        }
        let first = src.iter().map(|c| c.start).fold(f64::INFINITY, f64::min);
        let top = src.iter().map(|c| c.row).min().unwrap_or(0);
        let rows = &self.studio.tracks;
        let kind_of = |r: usize| rows.get(r).map(|t| t.kind);
        let target = rows
            .iter()
            .position(|t| t.header.selected && matches!(t.kind, RowKind::Audio | RowKind::Midi));
        // moving the group onto the selected row is allowed only when every clip keeps a row of its own kind
        let delta: i64 = match target {
            Some(t) => {
                let d = t as i64 - top as i64;
                let ok = src.iter().all(|c| {
                    let nr = c.row as i64 + d;
                    nr >= 0
                        && kind_of(nr as usize).is_some()
                        && kind_of(nr as usize) == kind_of(c.row)
                        && matches!(kind_of(c.row), Some(RowKind::Audio | RowKind::Midi))
                });
                if ok {
                    d
                } else {
                    0
                }
            }
            None => 0,
        };
        // a clip whose row no longer exists (the track was deleted after the copy) is not pasted
        let src: Vec<_> = src
            .into_iter()
            .filter(|c| {
                (c.row as i64 + delta) >= 0 && ((c.row as i64 + delta) as usize) < rows.len()
            })
            .collect();
        if src.is_empty() {
            self.studio.status_message = "The copied clips' tracks no longer exist.".into();
            return false;
        }
        self.edit(move |a| {
            for c in &mut a.studio.clips {
                c.selected = false;
            }
            for c in src {
                let mut d = c.clone();
                d.id = a.next_clip_id();
                d.origin = if c.id != 0 { c.id } else { c.origin };
                d.row = (c.row as i64 + delta) as usize;
                d.start = at + (c.start - first);
                d.selected = true;
                a.studio.clips.push(d);
            }
            true
        })
    }
}
