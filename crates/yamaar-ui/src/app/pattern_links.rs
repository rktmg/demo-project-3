//! Linked Copy and Make Unique of pattern clips (Master Architecture section 7). The same rules as `yamaar_model::patterns`
//! (the project manager's commands); `tests/pattern_links_shell.rs` holds the two against each other.

use super::*;

impl StudioApp {
    /// The centre of clip `id` on the arrangement in window coordinates, when it is drawn (tests and the pointer).
    pub fn clip_screen_center(&self, id: i64) -> Option<(f32, f32)> {
        let rows = crate::studio::arrangement_rows(&self.studio);
        let i = self.studio.clips.iter().position(|c| c.id == id)?;
        if self.studio.clips[i].row >= rows.len() || !self.row_shown(&rows, i) {
            return None;
        }
        let r = self.clip_abs_rect(&rows, i);
        Some((r.x + r.w * 0.5, r.y + r.h * 0.5))
    }

    /// Linked Copy: each selected pattern clip gets a new clip right after it that plays the same pattern (edit the pattern, both
    /// change). Returns true when something was added.
    pub(super) fn linked_copy_selected(&mut self) -> bool {
        let sel: Vec<_> = self
            .studio
            .clips
            .iter()
            .filter(|c| c.selected && c.pattern > 0)
            .cloned()
            .collect();
        if sel.is_empty() {
            self.studio.status_message = "Select a pattern clip to make a linked copy.".into();
            return false;
        }
        if self.is_backed() {
            use yamaar_edit::manager::ProjectCommand as C;
            let known: std::collections::HashSet<i64> =
                self.studio.clips.iter().map(|c| c.id).collect();
            let cmds = sel
                .iter()
                .map(|c| C::LinkedCopy {
                    clip: yamaar_model::ids::ClipId::new(c.id),
                })
                .collect();
            if let Err(e) = self.apply_command(C::Batch(cmds)) {
                self.studio.status_message = e.to_string();
                return false;
            }
            for c in &mut self.studio.clips {
                c.selected = !known.contains(&c.id);
            }
            self.studio.status_message =
                "Linked copy: it plays the same pattern as the original.".into();
            return true;
        }
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        for c in sel {
            let mut d = c.clone();
            d.id = self.next_clip_id();
            d.origin = c.id;
            d.start = c.start + c.length;
            d.selected = true;
            self.studio.clips.push(d);
        }
        self.studio.status_message =
            "Linked copy: it plays the same pattern as the original.".into();
        true
    }

    /// Make Unique: each selected pattern clip gets its own clone of its pattern; no other clip changes. Returns true when
    /// something changed.
    pub(super) fn make_unique_selected(&mut self) -> bool {
        let ids: Vec<i64> = self
            .studio
            .clips
            .iter()
            .filter(|c| c.selected && c.pattern > 0)
            .map(|c| c.id)
            .collect();
        if ids.is_empty() {
            self.studio.status_message = "Select a pattern clip to make it unique.".into();
            return false;
        }
        if self.is_backed() {
            use yamaar_edit::manager::ProjectCommand as C;
            let cmds = ids
                .iter()
                .map(|id| C::MakeUnique {
                    clip: yamaar_model::ids::ClipId::new(*id),
                })
                .collect();
            return match self.apply_command(C::Batch(cmds)) {
                Ok(()) => {
                    self.studio.status_message = format!(
                        "Made {} clip(s) unique: each has its own copy of the pattern.",
                        ids.len()
                    );
                    true
                }
                Err(e) => {
                    self.studio.status_message = e.to_string();
                    false
                }
            };
        }
        let mut made = 0;
        for id in ids {
            let Some(old) = self
                .studio
                .clips
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.pattern)
            else {
                continue;
            };
            let Some(new) = self.studio.rack.clone_pattern_unique(old) else {
                self.studio.status_message =
                    "A project keeps at most 64 patterns, or the pattern does not exist.".into();
                break;
            };
            let name = self
                .studio
                .rack
                .patterns
                .iter()
                .find(|p| p.id == new)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            if let Some(c) = self.studio.clips.iter_mut().find(|c| c.id == id) {
                c.pattern = new;
                c.name = name;
            }
            made += 1;
        }
        if made > 0 {
            self.studio.status_message =
                format!("Made {made} clip(s) unique: each has its own copy of the pattern.");
        }
        made > 0
    }
}
