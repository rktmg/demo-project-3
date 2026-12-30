//! Arrangement markers on the ruler (ADR-0023): click a marker to go there,
//! drag it, double-click to rename it; the ruler's right-click menu adds, loops and deletes.

use super::arr::MenuItem;
use super::arr::{Popup, PopupKind, Prompt, PromptTarget};
use super::*;
use crate::timeline::marker_tags;
use yamaar_edit::manager::ProjectCommand as C;

const RENAME: u32 = 1;
const LOOP: u32 = 2;
const PREVIOUS: u32 = 3;
const NEXT: u32 = 4;
const DELETE: u32 = 5;
const OTHER_NAME: u32 = 6;
/// The names offered at once; the item id is this base plus the position.
const NAME_BASE: u32 = 10;
const NAMES: [&str; 8] = [
    "Intro",
    "Verse",
    "Pre-Chorus",
    "Chorus",
    "Bridge",
    "Drop",
    "Break",
    "Outro",
];

impl StudioApp {
    pub(super) fn marker_at(&self, x: f32, y: f32) -> Option<i64> {
        let st = &self.studio;
        let tags = marker_tags(
            Self::ruler_rect(),
            st.view.ppb,
            st.view.scroll_x,
            st.view.sig_num,
            &st.markers,
        );
        // the last one drawn lies on top
        let k = tags.iter().rposition(|r| hit(*r, x, y))?;
        Some(st.markers[k].id)
    }

    /// The ruler takes no press while PAT plays one pattern: the song position is not shown then.
    pub(super) fn ruler_is_live(&self) -> bool {
        !self.studio.pattern_mode
    }

    /// A press on a marker: a click goes to it, a drag moves it.
    pub(super) fn marker_press(&mut self, x: f32, y: f32) -> bool {
        let Some(id) = self.marker_at(x, y).filter(|_| self.ruler_is_live()) else {
            return false;
        };
        let Some(beat0) = self.marker_beat(id) else {
            return false;
        };
        self.drag = Some(Drag::Marker {
            id,
            x0: x,
            beat0,
            moved: false,
        });
        true
    }

    fn marker_beat(&self, id: i64) -> Option<f64> {
        let m = self.studio.markers.iter().find(|m| m.id == id)?;
        Some(m.beat)
    }

    pub(super) fn marker_drag(&mut self, x: f32) -> bool {
        let Some(Drag::Marker {
            id,
            x0,
            beat0,
            moved,
        }) = self.drag.as_mut()
        else {
            return false;
        };
        *moved |= (x - *x0).abs() > 4.0;
        if !*moved {
            return false;
        }
        let (id, to) = (*id, *beat0 + f64::from(x - *x0) / self.studio.view.ppb);
        let to = self.studio.snap(to).max(0.0);
        match self.studio.markers.iter_mut().find(|m| m.id == id) {
            Some(m) if m.beat != to => {
                m.beat = to;
                true
            }
            _ => false,
        }
    }

    /// The button went up: one undo step for a move, the playhead for a click.
    pub(super) fn marker_release(&mut self, id: i64, beat0: f64, moved: bool) {
        let Some(beat) = self.marker_beat(id) else {
            return;
        };
        if !moved {
            self.go_to_beat(beat0);
            return;
        }
        // the project says where markers are; the view goes back first so that a refused move leaves nothing behind
        if let Some(m) = self.studio.markers.iter_mut().find(|m| m.id == id) {
            m.beat = beat0;
        }
        if beat != beat0 {
            self.marker_command(C::MoveMarker { id, beat });
        }
    }

    fn marker_command(&mut self, c: C) {
        if let Err(e) = self.apply_command(c) {
            self.studio.status_message = e.to_string();
        }
    }

    pub(super) fn go_to_beat(&mut self, beat: f64) {
        if self.studio.pattern_mode {
            return;
        }
        self.studio.view.playhead_beats = beat;
        self.studio.refresh_position();
        self.requests.push(TransportRequest::Seek(beat));
    }

    pub(super) fn marker_double_click(&mut self, x: f32, y: f32) -> bool {
        match self.marker_at(x, y).filter(|_| self.ruler_is_live()) {
            Some(id) => {
                self.drag = None; // its second press took hold of the marker
                self.open_marker_rename(id);
                true
            }
            None => false,
        }
    }

    fn open_marker_rename(&mut self, id: i64) {
        if let Some(m) = self.studio.markers.iter().find(|m| m.id == id) {
            self.prompt = Some(Prompt {
                title: "Rename marker".into(),
                label: "New marker name:".into(),
                text: m.name.clone(),
                target: PromptTarget::RenameMarker(id),
            });
        }
    }

    pub(super) fn ruler_context_click(&mut self, x: f32, y: f32) -> bool {
        if !hit(Self::ruler_rect(), x, y) || !self.ruler_is_live() {
            return false;
        }
        let on = self.marker_at(x, y);
        let beat = self.studio.snap(self.ruler_beat(x)).max(0.0);
        if let Some(at) = self.tempo_at(x, y) {
            let kind = PopupKind::Ruler {
                marker: None,
                tempo: Some(at),
                beat,
            };
            let items = self.tempo_menu(Some(at));
            self.popup = Some(Popup::new(kind, x, y, 0.0, items, None));
            return true;
        }
        let any = !self.studio.markers.is_empty();
        let mut items = match on {
            Some(_) => vec![
                MenuItem::new(RENAME, "Rename..."),
                MenuItem::new(LOOP, "Loop this section"),
            ],
            None => {
                let mut add = MenuItem::enabled(u32::MAX, "Add marker here", self.is_backed());
                add.sub = NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| MenuItem::new(NAME_BASE + i as u32, n))
                    .collect();
                add.sub.push(MenuItem::separator());
                add.sub.push(MenuItem::new(OTHER_NAME, "Other name..."));
                vec![add]
            }
        };
        items.extend([
            MenuItem::separator(),
            MenuItem::enabled(PREVIOUS, "Go to the previous marker", any),
            MenuItem::enabled(NEXT, "Go to the next marker", any),
        ]);
        if on.is_some() {
            items.extend([
                MenuItem::separator(),
                MenuItem::new(DELETE, "Delete marker"),
            ]);
        }
        if on.is_none() {
            items.extend(self.tempo_menu(None));
        }
        let kind = PopupKind::Ruler {
            marker: on,
            tempo: None,
            beat,
        };
        self.popup = Some(Popup::new(kind, x, y, 0.0, items, None));
        true
    }

    pub(super) fn ruler_menu_action(&mut self, marker: Option<i64>, beat: f64, item: u32) {
        let here = self.studio.view.playhead_beats;
        let mut beats = self.studio.markers.iter().map(|m| m.beat);
        match (item, marker) {
            (RENAME, Some(id)) => self.open_marker_rename(id),
            (LOOP, Some(id)) => self.loop_section(id),
            (DELETE, Some(id)) => self.marker_command(C::DeleteMarker { id }),
            (PREVIOUS, _) => {
                if let Some(b) = beats.rfind(|b| *b < here - 1e-6) {
                    self.go_to_beat(b);
                }
            }
            (NEXT, _) => {
                if let Some(b) = beats.find(|b| *b > here + 1e-6) {
                    self.go_to_beat(b);
                }
            }
            (OTHER_NAME, _) => {
                self.prompt = Some(Prompt {
                    title: "Add marker".into(),
                    label: "Marker name:".into(),
                    text: String::new(),
                    target: PromptTarget::AddMarker(beat),
                });
            }
            (n, _) => {
                if let Some(name) = n.checked_sub(NAME_BASE).and_then(|k| NAMES.get(k as usize)) {
                    self.marker_command(C::AddMarker {
                        beat,
                        name: name.to_string(),
                    });
                }
            }
        }
    }

    pub(super) fn marker_named(&mut self, target: PromptTarget, text: &str) {
        let name = text.trim().to_string();
        if name.is_empty() {
            return;
        }
        match target {
            PromptTarget::AddMarker(beat) => self.marker_command(C::AddMarker { beat, name }),
            PromptTarget::RenameMarker(id) => self.marker_command(C::RenameMarker { id, name }),
            _ => {}
        }
    }

    /// Every entry of the open menu and of its open sub menus, outermost first, with its rectangle (for tests).
    pub fn open_menu_levels(&self) -> Vec<(String, Rect)> {
        let mut out = Vec::new();
        let mut level = self.popup.as_ref();
        while let Some(p) = level {
            let texts = p.items.iter().map(|i| i.text.clone());
            out.extend(texts.zip(p.item_rects()));
            level = p.child.as_deref();
        }
        out
    }

    /// Loops from marker `id` to the next one; the last section ends with the last clip (or after four bars).
    fn loop_section(&mut self, id: i64) {
        let Some(start) = self.marker_beat(id) else {
            return;
        };
        let st = &mut self.studio;
        let next = st.markers.iter().map(|m| m.beat).find(|b| *b > start);
        let song_end = st.clips.iter().map(|c| c.start + c.length);
        let song_end = song_end.fold(0.0, f64::max);
        let end = next.unwrap_or(if song_end > start {
            song_end
        } else {
            start + 4.0 * f64::from(st.view.sig_num.max(1))
        });
        st.header.loop_on = true;
        st.view.loop_on = true;
        (st.view.loop_start, st.view.loop_end) = (start, end);
        self.requests.push(TransportRequest::Loop {
            on: true,
            start,
            end,
        });
    }
}
