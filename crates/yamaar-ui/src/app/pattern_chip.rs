//! The Beat Station pattern chip's right-click menu (`ChannelRackView::showChipMenu`): rename, duplicate, move, place and
//! delete a pattern. Every action that changes the project is one undo step. A pattern's clips on the arrangement follow
//! its name and go away with it (`MockProject::renamePattern` / `removePattern`).
//! "Delete..." asks first (OK / Cancel, Enter / Escape); Undo also brings the pattern back.

use super::arr::{MenuItem, Prompt, PromptTarget};
use super::*;

const RENAME: u32 = 1;
const DUPLICATE: u32 = 2;
const MOVE_EARLIER: u32 = 3;
const MOVE_LATER: u32 = 4;
const PLACE_AT_PLAYHEAD: u32 = 5;
const DELETE: u32 = 6;
const PLACE_ON_NEW_TRACK: u32 = 7;
/// "Swing": the item's id is this + the percentage.
const SWING_BASE: u32 = 100;
/// The offered swing amounts in percent of the most (every second step half a step late).
const SWINGS: [u32; 7] = [0, 15, 25, 33, 50, 67, 100];

impl StudioApp {
    /// The menu of the chip at list position `idx`.
    pub(super) fn chip_menu_items(&self, idx: usize) -> Vec<MenuItem> {
        let n = self.studio.rack.patterns.len();
        let now = self.pattern_swing(self.studio.rack.patterns.get(idx).map_or(0, |p| p.id));
        let mut swing = MenuItem::enabled(u32::MAX, "Swing", self.is_backed());
        swing.sub = SWINGS
            .iter()
            .map(|s| {
                let text = match s {
                    0 => "Off (straight)".to_string(),
                    s => format!("{s} %"),
                };
                MenuItem::ticked(SWING_BASE + s, &text, true, *s == now)
            })
            .collect();
        vec![
            MenuItem::new(RENAME, "Rename..."),
            MenuItem::new(DUPLICATE, "Duplicate (independent copy)"),
            MenuItem::enabled(MOVE_EARLIER, "Move earlier", idx > 0),
            MenuItem::enabled(MOVE_LATER, "Move later", idx + 1 < n),
            MenuItem::separator(),
            MenuItem::new(PLACE_AT_PLAYHEAD, "Place at the playhead"),
            MenuItem::new(PLACE_ON_NEW_TRACK, "Place on a new pattern track"),
            MenuItem::separator(),
            MenuItem::new(DELETE, "Delete..."),
            MenuItem::separator(),
            swing,
        ]
    }

    /// The swing of pattern `id` in percent, as the project holds it.
    fn pattern_swing(&self, id: i64) -> u32 {
        self.manager
            .as_ref()
            .and_then(|m| yamaar_model::rack::Rack::read(&m.project().raw))
            .and_then(|r| r.patterns.into_iter().find(|p| p.id.get() == id))
            .map_or(0, |p| (p.swing() * 100.0).round() as u32)
    }

    pub(super) fn chip_menu_action(&mut self, id: i64, item: u32) {
        if !self.studio.rack.patterns.iter().any(|p| p.id == id) {
            return;
        }
        let at = self.studio.snap(self.studio.view.playhead_beats);
        match item {
            s if s >= SWING_BASE => {
                let c = yamaar_edit::manager::ProjectCommand::SetPatternSwing {
                    pattern: yamaar_model::ids::PatternId::new(id),
                    swing: f64::from(s - SWING_BASE) / 100.0,
                };
                if let Err(e) = self.apply_command(c) {
                    self.studio.status_message = e.to_string();
                }
            }
            RENAME => {
                self.studio.rack.selected_pattern = id;
                self.open_rename_pattern();
            }
            DUPLICATE => {
                let done = self.edit(move |a| {
                    a.studio.rack.selected_pattern = id;
                    a.studio.rack.duplicate_pattern().is_some()
                });
                if !done && self.studio.rack.patterns.len() >= crate::rack::MAX_PATTERNS {
                    self.studio.status_message = "A project keeps at most 64 patterns.".into();
                }
            }
            MOVE_EARLIER | MOVE_LATER => {
                let d = if item == MOVE_EARLIER { -1 } else { 1 };
                self.edit(move |a| a.studio.rack.move_pattern(id, d));
            }
            PLACE_AT_PLAYHEAD => {
                self.studio.rack.selected_pattern = id;
                self.rack_place();
            }
            PLACE_ON_NEW_TRACK => {
                self.edit(move |a| a.place_pattern(id, None, at, true));
            }
            DELETE if self.studio.rack.patterns.len() < 2 => {
                // the last pattern cannot go: no question, just the explanation
                self.edit(move |a| a.delete_pattern_with_clips(id));
            }
            DELETE => {
                let name = self
                    .studio
                    .rack
                    .patterns
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.prompt = Some(Prompt {
                    title: "Delete pattern".into(),
                    label: format!("Delete \"{name}\" and its clips on the arrangement?"),
                    text: String::new(),
                    target: PromptTarget::ConfirmDeletePattern(id),
                });
            }
            _ => {}
        }
    }

    /// The rename prompt for the selected pattern (the chip menu, the Rename button and a double click on a chip).
    pub(super) fn open_rename_pattern(&mut self) {
        if let Some(p) = self.studio.rack.pattern() {
            self.prompt = Some(Prompt {
                title: "Rename pattern".into(),
                label: "New pattern name (its clips on the arrangement follow):".into(),
                text: p.name.clone(),
                target: PromptTarget::RenamePattern,
            });
        }
    }

    /// Renames the selected pattern and the clips that play it.
    pub(super) fn rename_selected_pattern(&mut self, name: &str) -> bool {
        let Some(id) = self.studio.rack.pattern().map(|p| p.id) else {
            return false;
        };
        if let Some(ok) = self.rack_pattern_rename(id, name) {
            return ok;
        }
        if !self.studio.rack.rename_pattern(name) {
            return false;
        }
        let new = name.trim().to_string();
        for c in self.studio.clips.iter_mut().filter(|c| c.pattern == id) {
            c.name = new.clone();
        }
        true
    }

    /// `removePattern`: the pattern and every clip that plays it (the last pattern stays).
    pub(super) fn delete_pattern_with_clips(&mut self, id: i64) -> bool {
        let Some(name) = self
            .studio
            .rack
            .patterns
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
        else {
            return false;
        };
        if self.studio.rack.patterns.len() <= 1 {
            self.studio.status_message = "The last pattern cannot be deleted.".into();
            return false;
        }
        self.studio.rack.selected_pattern = id;
        if !self.studio.rack.delete_pattern() {
            return false;
        }
        let before = self.studio.clips.len();
        self.studio.clips.retain(|c| c.pattern != id);
        let n = before - self.studio.clips.len();
        self.studio.status_message =
            format!("Deleted \"{name}\" and its {n} clip(s) (Undo brings it back).");
        true
    }
}

impl StudioApp {
    /// The pointer moved with a chip pressed: after 6 px the ghost follows the pointer (`getDistanceFromDragStart() < 6`).
    pub(super) fn pattern_chip_drag(&mut self, id: i64, x0: f32, y0: f32, x: f32, y: f32) -> bool {
        if self.pattern_ghost.is_none() && ((x - x0).powi(2) + (y - y0).powi(2)).sqrt() < 6.0 {
            return false;
        }
        let Some(p) = self.studio.rack.patterns.iter().find(|p| p.id == id) else {
            return false;
        };
        self.pattern_ghost = Some((p.name.clone(), p.colour, x, y));
        true
    }

    /// The chip was dropped at `(x, y)`: on the arrangement it is placed there (one undo step); elsewhere nothing happens.
    pub(super) fn pattern_chip_drop(&mut self, id: i64, x: f32, y: f32) {
        if self.screen != Screen::Studio || !hit(self.arr_area(), x, y) {
            return;
        }
        let rows = crate::studio::arrangement_rows(&self.studio);
        let ry = y - 144.0;
        let row = rows
            .iter()
            .position(|r| r.height > 0.0 && ry >= r.y && ry < r.y + r.height)
            .filter(|r| self.studio.tracks[*r].lane.is_pattern);
        let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
        self.edit(move |a| a.place_pattern(id, row, beat, false));
    }
}
