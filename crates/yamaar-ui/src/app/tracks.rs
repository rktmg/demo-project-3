//! Track header context menu (`TrackHeader::showMenu`) and its operations: rename, duplicate, move up / down (with the
//! original's folder rules), colour, delete, and the legacy lane variant (Mute / Solo / Reset name).

use super::arr::{MenuItem, Popup, PopupKind, Prompt, PromptTarget};
use super::*;
use crate::arrangement::RowKind;
use crate::glyphs::{draw as draw_glyph, Glyph, Look};
use crate::lcd::{draw_text, Justify};
use crate::palette::radius;
use crate::palette::TRACK_COLOURS;
use crate::studio::{AutoParam, StudioTrack};

/// A track while the list is being rearranged; `key` is its index before the operation, `parent` a key.
pub(super) struct Node {
    pub(super) t: StudioTrack,
    pub(super) key: usize,
    pub(super) parent: Option<usize>,
}

/// `MockProject::normaliseOrder`: top-level tracks in order, each folder followed by its children, Master last.
pub(super) fn normalise(nodes: Vec<Node>) -> Vec<Node> {
    let keys: Vec<usize> = nodes.iter().map(|n| n.key).collect();
    let mut nodes = nodes;
    for n in &mut nodes {
        if let Some(p) = n.parent {
            if !keys.contains(&p) {
                n.parent = None;
            }
        }
    }
    let mut out: Vec<Node> = Vec::new();
    let mut slots: Vec<Option<Node>> = nodes.into_iter().map(Some).collect();
    for i in 0..slots.len() {
        let Some(top) = slots[i].as_ref() else {
            continue;
        };
        if top.parent.is_some() || top.t.kind == RowKind::Master {
            continue;
        }
        let (key, folder) = (top.key, top.t.kind == RowKind::Folder);
        out.push(slots[i].take().unwrap());
        if folder {
            for j in 0..slots.len() {
                if slots[j].as_ref().is_some_and(|c| c.parent == Some(key)) {
                    out.push(slots[j].take().unwrap());
                }
            }
        }
    }
    out.extend(slots.into_iter().flatten());
    out
}

/// `MockProject::moveTrackBy` for one step in direction `dir` (-1 up, +1 down).
fn move_node(v: &mut Vec<Node>, key: usize, dir: i32) {
    let Some(i) = v.iter().position(|n| n.key == key) else {
        return;
    };
    if v[i].t.kind == RowKind::Master {
        return;
    }
    let count = v.len();
    if v[i].t.kind == RowKind::Folder {
        let mut end = i + 1;
        while end < count && v[end].parent == Some(key) {
            end += 1;
        }
        if dir < 0 {
            if i == 0 {
                return;
            }
            let mut begin = i - 1;
            if let Some(pk) = v[begin].parent {
                begin = v.iter().position(|n| n.key == pk).unwrap_or(begin);
            }
            v[begin..end].rotate_left(i - begin);
        } else {
            if end >= count || v[end].t.kind == RowKind::Master {
                return;
            }
            let mut nend = end + 1;
            if v[end].t.kind == RowKind::Folder {
                let fk = v[end].key;
                while nend < count && v[nend].parent == Some(fk) {
                    nend += 1;
                }
            }
            v[i..nend].rotate_left(end - i);
        }
    } else {
        let j = i as i64 + dir as i64;
        if j < 0 || j as usize >= count || v[j as usize].t.kind == RowKind::Master {
            return;
        }
        let j = j as usize;
        v.swap(i, j);
        let parent = if j == 0 {
            None
        } else {
            let prev = &v[j - 1];
            if prev.t.kind == RowKind::Folder {
                Some(prev.key)
            } else {
                prev.parent
            }
        };
        v[j].parent = parent;
    }
    let taken = std::mem::take(v);
    *v = normalise(taken);
}

impl StudioApp {
    pub(super) fn track_nodes(&self) -> Vec<Node> {
        self.studio
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| Node {
                t: t.clone(),
                key: i,
                parent: t.parent,
            })
            .collect()
    }

    /// Installs `nodes` as the track list: clip rows follow their tracks (clips of vanished tracks are dropped),
    /// parent indices and the indent colours are rebuilt. Returns the new index of each old key.
    pub(super) fn install_nodes(
        &mut self,
        nodes: Vec<Node>,
    ) -> std::collections::HashMap<usize, usize> {
        self.sends_panel = None; // rows move: the editor's row index would point at another track
        let pos: std::collections::HashMap<usize, usize> =
            nodes.iter().enumerate().map(|(i, n)| (n.key, i)).collect();
        self.studio.clips.retain(|c| pos.contains_key(&c.row));
        for c in &mut self.studio.clips {
            c.row = pos[&c.row];
        }
        let parents: Vec<Option<usize>> = nodes
            .iter()
            .map(|n| n.parent.and_then(|k| pos.get(&k).copied()))
            .collect();
        let before: Vec<i64> = self.studio.tracks.iter().map(|t| t.id).collect();
        self.studio.tracks = nodes.into_iter().map(|n| n.t).collect();
        self.studio.note_track_change(&before);
        let cols: Vec<_> = self.studio.tracks.iter().map(|t| t.header.colour).collect();
        for (i, t) in self.studio.tracks.iter_mut().enumerate() {
            t.parent = parents[i];
            t.header.parent_colour = parents[i].map(|p| cols[p]);
        }
        pos
    }

    pub(super) fn next_track_id(&self) -> i64 {
        self.studio
            .tracks
            .iter()
            .map(|t| t.id.max(t.origin))
            .max()
            .unwrap_or(0)
            .max(self.track_id_floor)
            + 1
    }

    /// The track header row under `(x, y)` and the window y of its top (scrolling rows and the pinned Master).
    pub(super) fn track_at_top(&self, x: f32, y: f32) -> Option<(usize, f32)> {
        if !((crate::studio::side_w()..crate::studio::side_w() + HEADER_W).contains(&x)
            && y >= 144.0)
        {
            return None;
        }
        let n = self.studio.tracks.len();
        let has_master = matches!(
            self.studio.tracks.last().map(|t| t.kind),
            Some(RowKind::Master)
        );
        let scrolling = if has_master { n - 1 } else { n };
        let list_h = self.visible_rows_h();
        let rows = crate::studio::arrangement_rows(&self.studio);
        let mut ty = 144.0 - self.studio.nav.scroll_y.floor();
        for i in 0..scrolling {
            let h = rows.get(i).map_or(0.0, |r| r.height);
            if h > 0.0 && y >= ty && y < ty + h && y < 144.0 + list_h {
                return Some((i, ty));
            }
            ty += h;
        }
        if has_master && y >= 144.0 + list_h && y < 144.0 + list_h + crate::studio::MASTER_H {
            return Some((n - 1, 144.0 + list_h));
        }
        None
    }

    pub(super) fn track_at(&self, x: f32, y: f32) -> Option<usize> {
        self.track_at_top(x, y).map(|t| t.0)
    }

    /// True over a track header's bottom resize edge: the same 4 px zone `track_click` uses to start the
    /// `Drag::HeaderEdge` drag (JUCE's `TrackHeader` resize edge, `UpDownResizeCursor`).
    pub(super) fn track_resize_hover(&self, x: f32, y: f32) -> bool {
        let Some((i, top)) = self.track_at_top(x, y) else {
            return false;
        };
        let tr = &self.studio.tracks[i];
        let ly = y - top;
        tr.kind != RowKind::Master
            && !tr.lane.minimized
            && ly >= tr.base_h() - 4.0
            && ly <= tr.base_h()
    }

    /// Right button on a track header: selects the track and opens its menu.
    pub(super) fn track_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some(row) = self.track_at(x, y) else {
            return false;
        };
        for (k, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = k == row;
        }
        self.studio.selected_track_name = self.studio.tracks[row].header.name.clone();
        self.open_track_menu(row, x, y);
        true
    }

    /// Builds and opens the track menu for `row` at `(x, y)`.
    pub(super) fn open_track_menu(&mut self, row: usize, x: f32, y: f32) {
        let t = &self.studio.tracks[row];
        let master = t.kind == RowKind::Master;
        let colours = TRACK_COLOURS
            .iter()
            .enumerate()
            .map(|(k, col)| MenuItem {
                colour: Some(*col),
                ticked: t.header.colour == *col,
                ..MenuItem::new(100 + k as u32, &format!("Colour {}", k + 1))
            })
            .collect();
        let mut items = vec![MenuItem::new(1, "Rename")];
        items.push(MenuItem::enabled(2, "Duplicate track", !master));
        items.push(MenuItem::separator());
        items.push(MenuItem::enabled(3, "Move up", !master));
        items.push(MenuItem::enabled(4, "Move down", !master));
        items.push(MenuItem::separator());
        if !master {
            if !t.lane.is_pattern {
                // a pattern track has no strip, so no volume / pan lane
                items.push(MenuItem::ticked(
                    5,
                    "Show automation lane",
                    true,
                    t.lane.show_automation,
                ));
            }
            let (txt, on) = if t.kind == RowKind::Folder {
                ("Collapse folder", t.lane.collapsed)
            } else {
                ("Minimize track", t.lane.minimized)
            };
            items.push(MenuItem::ticked(6, txt, true, on));
            let shown = |p: AutoParam| t.lane.show_automation && t.lane.param == p;
            // `TrackHeader::showMenu`: "Show / Create <name> Automation" and "Clear <name> Automation" for Volume, then Pan
            let verb = |has: bool| if has { "Show" } else { "Create" };
            let auto = vec![
                MenuItem::ticked(
                    30,
                    &format!("{} Volume Automation", verb(!t.lane.volume.is_empty())),
                    true,
                    shown(AutoParam::Volume),
                ),
                MenuItem::enabled(31, "Clear Volume Automation", !t.lane.volume.is_empty()),
                MenuItem::ticked(
                    40,
                    &format!("{} Pan Automation", verb(!t.lane.pan.is_empty())),
                    true,
                    shown(AutoParam::Pan),
                ),
                MenuItem::enabled(41, "Clear Pan Automation", !t.lane.pan.is_empty()),
            ];
            let mut auto = auto;
            auto.extend(self.lane_menu_items(row));
            if !t.lane.is_pattern {
                // a pattern track has no strip, so no lanes
                items.push(MenuItem::submenu("Automation", auto));
            }
            items.extend(self.sends_menu_items(row));
        } else {
            items.push(MenuItem::enabled(5, "Show automation lane", false));
            items.push(MenuItem::enabled(6, "Minimize track", false));
        }
        items.push(MenuItem::submenu("Colour", colours));
        items.push(MenuItem::enabled(70, "Choose Track Icon...", true));
        if t.kind == RowKind::Audio {
            items.push(MenuItem::separator());
            items.push(MenuItem::submenu("Record input", self.input_choices(row)));
            items.push(MenuItem::ticked(
                601,
                "Input monitoring (while armed)",
                true,
                t.lane.input.monitor,
            ));
        }
        if t.kind == RowKind::Midi {
            items.push(MenuItem::separator());
            items.extend(self.midi_menu_items(row));
        }
        if matches!(t.kind, RowKind::Audio | RowKind::Midi) {
            items.push(MenuItem::separator());
            let frozen = t.lane.frozen.is_some();
            items.push(MenuItem::enabled(
                90,
                if frozen {
                    "Unfreeze track"
                } else {
                    "Freeze track"
                },
                true,
            ));
            items.push(MenuItem::enabled(
                91,
                "Bounce in place (new track)",
                !frozen,
            ));
            items.push(MenuItem::enabled(
                92,
                "Bounce in place (replace clips)",
                !frozen,
            ));
            items.push(MenuItem::enabled(93, "Cancel render", true));
        }
        items.push(MenuItem::separator());
        items.push(MenuItem::enabled(20, "Delete track", !master));
        // ADR-0004: the clips normally stay as Unassigned content; this separate, explicit entry deletes them with the track
        // (only for a project track that has clips; one undo step brings everything back)
        let has_clips = self.is_backed()
            && self.studio.tracks.get(row).is_some_and(|t| {
                self.manager
                    .as_ref()
                    .is_some_and(|m| m.project().clips.iter().any(|c| c.track_id == t.id))
            });
        if has_clips {
            items.push(MenuItem::enabled(21, "Delete track and its clips", !master));
        }
        self.popup = Some(Popup::new(PopupKind::Track { row }, x, y, 0.0, items, None));
    }

    pub(super) fn track_menu_action(&mut self, row: usize, id: u32) {
        if row >= self.studio.tracks.len() {
            return;
        }
        match id {
            1 => {
                let name = self.studio.tracks[row].header.name.clone();
                self.prompt = Some(Prompt {
                    title: "Rename track".into(),
                    label: "New track name:".into(),
                    text: name,
                    target: PromptTarget::RenameTrack(row),
                });
            }
            801..=899 => self.midi_routing_action(row, id),
            i if super::lane_menu::is_lane_id(i) => self.lane_menu_action(row, id),
            590 | 591 | 599 | 4000.. => self.sends_menu_action(row, id),
            600..=999 => self.track_input_action(row, id),
            90..=93 => {
                use super::TrackRenderRequest as R;
                let (track, frozen) = (
                    self.studio.tracks[row].id,
                    self.studio.tracks[row].lane.frozen.is_some(),
                );
                self.track_render_requests.push(match id {
                    90 if frozen => R::Unfreeze(track),
                    90 => R::Freeze(track),
                    91 => R::Bounce {
                        track,
                        replace: false,
                    },
                    92 => R::Bounce {
                        track,
                        replace: true,
                    },
                    _ => R::Cancel,
                });
            }
            2 => {
                if self.studio.tracks[row].lane.frozen.is_some() {
                    let n = self.studio.tracks[row].header.name.clone();
                    self.studio.status_message = super::frozen_message(&n);
                    return;
                }
                self.edit(move |a| a.duplicate_track(row));
            }
            3 => {
                self.edit(move |a| a.move_track(row, -1));
            }
            4 => {
                self.edit(move |a| a.move_track(row, 1));
            }
            5 => {
                self.edit(move |a| {
                    let l = &mut a.studio.tracks[row].lane;
                    l.show_automation = !l.show_automation;
                    a.studio.selected_auto = None;
                    true
                });
            }
            6 => {
                self.edit(move |a| {
                    let folder = a.studio.tracks[row].kind == RowKind::Folder;
                    let l = &mut a.studio.tracks[row].lane;
                    if folder {
                        l.collapsed = !l.collapsed;
                    } else {
                        l.minimized = !l.minimized;
                    }
                    a.studio.selected_auto = None;
                    true
                });
            }
            30 | 40 => {
                let param = if id == 30 {
                    AutoParam::Volume
                } else {
                    AutoParam::Pan
                };
                // `MockProject::createAutomation`: show the lane, start it with one point at beat 0 when it is empty, select the track
                self.edit(move |a| {
                    let h = &a.studio.tracks[row].header;
                    let start = super::automation_write::to_lane(
                        param,
                        if param == AutoParam::Volume {
                            h.volume
                        } else {
                            h.pan
                        },
                    );
                    let l = &mut a.studio.tracks[row].lane;
                    l.param = param;
                    l.show_automation = true;
                    l.minimized = false;
                    let created = l.points().is_empty();
                    if created {
                        l.points_mut().push(crate::studio::AutoPoint {
                            beat: 0.0,
                            value: start,
                        });
                    }
                    for (k, t) in a.studio.tracks.iter_mut().enumerate() {
                        t.header.selected = k == row;
                    }
                    a.studio.selected_track_name = a.studio.tracks[row].header.name.clone();
                    a.studio.selected_auto = None;
                    let (name, low) = if param == AutoParam::Volume {
                        ("Volume", "volume")
                    } else {
                        ("Pan", "pan")
                    };
                    let track = a.studio.tracks[row].header.name.clone();
                    a.studio.status_message = if created {
                        format!("{name} automation created for '{track}'. Double-click the lane to add points.")
                    } else {
                        format!("Showing the {low} automation of '{track}'.")
                    };
                    true
                });
            }
            31 | 41 => {
                let param = if id == 31 {
                    AutoParam::Volume
                } else {
                    AutoParam::Pan
                };
                self.edit(move |a| {
                    let l = &mut a.studio.tracks[row].lane;
                    match param {
                        AutoParam::Volume => l.volume.clear(),
                        AutoParam::Pan => l.pan.clear(),
                        AutoParam::Send(_) | AutoParam::Effect { .. } => {} // their own menu items
                    }
                    a.studio.selected_auto = None;
                    let (name, control) = if param == AutoParam::Volume {
                        ("Volume", "volume")
                    } else {
                        ("Pan", "pan")
                    };
                    a.studio.status_message = format!(
                        "{name} automation of '{}' removed. The {control} control applies again.",
                        a.studio.tracks[row].header.name
                    );
                    true
                });
            }
            70 => {
                self.icon_panel = Some(IconPanel { row });
            }
            20 => {
                if !self.delete_track_typed(row) {
                    self.edit(move |a| a.delete_track(row));
                }
            }
            21 => {
                self.delete_track_and_clips_typed(row);
            }
            100..=107 => {
                let col = TRACK_COLOURS[(id - 100) as usize];
                let argb = (u32::from(col.a) << 24)
                    | (u32::from(col.r) << 16)
                    | (u32::from(col.g) << 8)
                    | u32::from(col.b);
                if self.typed_setting_row(row, |track| {
                    yamaar_edit::manager::ProjectCommand::SetTrackColour {
                        track: yamaar_model::ids::TrackId::new(track),
                        colour: argb,
                    }
                }) {
                    self.refresh_parent_colours();
                } else {
                    self.edit(move |a| {
                        a.studio.tracks[row].header.colour = col;
                        a.refresh_parent_colours();
                        true
                    });
                }
            }
            _ => {}
        }
        self.studio.selected_track_name = self
            .studio
            .tracks
            .iter()
            .find(|t| t.header.selected)
            .map(|t| t.header.name.clone())
            .unwrap_or_default();
    }

    fn refresh_parent_colours(&mut self) {
        let cols: Vec<_> = self.studio.tracks.iter().map(|t| t.header.colour).collect();
        for t in &mut self.studio.tracks {
            t.header.parent_colour = t.parent.map(|p| cols[p]);
        }
    }

    /// `MockProject::duplicateTrack`: the copy ("<name> Copy", same parent) goes right after its source with a copy of its clips.
    fn duplicate_track(&mut self, row: usize) -> bool {
        if self.studio.tracks[row].kind == RowKind::Master {
            return false;
        }
        let new_id = self.next_track_id();
        self.track_id_floor = new_id;
        let mut nodes = self.track_nodes();
        let mut copy = nodes[row].t.clone();
        copy.origin = if copy.id != 0 { copy.id } else { 0 };
        copy.id = new_id;
        copy.header.name = format!("{} Copy", copy.header.name);
        copy.header.selected = true;
        let parent = nodes[row].parent;
        let copy_key = nodes.len();
        for n in &mut nodes {
            n.t.header.selected = false;
        }
        nodes.insert(
            row + 1,
            Node {
                t: copy,
                key: copy_key,
                parent,
            },
        );
        let nodes = normalise(nodes);
        let pos = self.install_nodes(nodes);
        let new_row = pos[&copy_key];
        let src_row = pos[&row];
        let copies: Vec<_> = self
            .studio
            .clips
            .iter()
            .filter(|c| c.row == src_row)
            .cloned()
            .collect();
        for mut c in copies {
            c.origin = c.id;
            c.id = self.next_clip_id();
            c.row = new_row;
            c.selected = false;
            self.studio.clips.push(c);
        }
        true
    }

    /// Adds one MIDI track (before the Master) per part, each with a clip from beat 0 spanning whole bars; the first track is
    /// selected. One undo step. Returns the number of tracks added.
    /// An empty MIDI clip on track `row`, from `start` for `length` beats, selected alone (JUCE's Create MIDI).
    pub(super) fn add_empty_midi_clip(&mut self, row: usize, start: f64, length: f64, name: &str) {
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        let id = self.next_clip_id();
        self.studio.clips.push(crate::arrangement::ArrClip {
            id,
            origin: 0,
            trim_beats: 0.0,
            row,
            start,
            length,
            name: name.to_string(),
            wave_seed: (id % 97) as i32,
            selected: true,
            notes: Vec::new(),
            source: None,
            pattern: 0,
            controls: Vec::new(),
            audio_edit: None,
        });
        self.studio.selected_track_name = self.studio.tracks[row].header.name.clone();
    }

    pub(super) fn add_midi_parts(
        &mut self,
        file_stem: &str,
        parts: &[crate::browser::MidiPart],
    ) -> usize {
        let bar = self.studio.view.sig_num.max(1) as f64;
        let template = self
            .studio
            .tracks
            .iter()
            .find(|t| t.kind == RowKind::Midi)
            .or_else(|| {
                self.studio
                    .tracks
                    .iter()
                    .find(|t| t.kind != RowKind::Master)
            })
            .cloned();
        let Some(template) = template else { return 0 };
        let mut added = 0;
        let mut first: Option<usize> = None;
        let mut nodes = self.track_nodes();
        for n in &mut nodes {
            n.t.header.selected = false;
        }
        let mut new_keys = Vec::new();
        let mut floor = self.next_track_id();
        for (k, part) in parts.iter().enumerate() {
            let mut t = template.clone();
            t.id = floor;
            floor += 1;
            t.origin = 0;
            t.kind = RowKind::Midi;
            t.parent = None;
            t.lane = Default::default();
            t.height = 72.0;
            t.header.name = if part.name.is_empty() {
                if parts.len() > 1 {
                    format!("{file_stem} {}", k + 1)
                } else {
                    file_stem.to_string()
                }
            } else {
                part.name.chars().take(80).collect()
            };
            t.header.colour = TRACK_COLOURS[(t.id.rem_euclid(8)) as usize];
            t.header.parent_colour = None;
            t.header.selected = k == 0;
            t.header.mute = false;
            t.header.solo = false;
            t.header.armed = false;
            t.header.volume = 1.0;
            t.header.pan = 0.0;
            t.header.icon = Some(Glyph::Midi);
            t.header.show_arm = true;
            t.header.show_knobs = true;
            let key = nodes.len() + k + 1000;
            new_keys.push(key);
            let at = nodes
                .iter()
                .position(|n| n.t.kind == RowKind::Master)
                .unwrap_or(nodes.len());
            nodes.insert(
                at,
                Node {
                    t,
                    key,
                    parent: None,
                },
            );
        }
        self.track_id_floor = floor;
        let pos = self.install_nodes(nodes);
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        for (k, part) in parts.iter().enumerate() {
            let row = pos[&new_keys[k]];
            if first.is_none() {
                first = Some(row);
            }
            let id = self.next_clip_id();
            let len = bar.max(((part.end / bar) - 1.0e-9).ceil() * bar);
            let name = self.studio.tracks[row].header.name.clone();
            self.studio.clips.push(crate::arrangement::ArrClip {
                id,
                origin: 0,
                trim_beats: 0.0,
                row,
                start: 0.0,
                length: len,
                name,
                wave_seed: (id % 97) as i32,
                selected: k == 0,
                notes: part
                    .notes
                    .iter()
                    .map(|n| crate::arrangement::MidiNote {
                        pitch: n.0,
                        velocity: n.1,
                        start: n.2,
                        length: n.3,
                    })
                    .collect(),
                source: None,
                pattern: 0,
                controls: Vec::new(),
                audio_edit: None,
            });
            added += 1;
        }
        if let Some(r) = first {
            self.studio.selected_track_name = self.studio.tracks[r].header.name.clone();
        }
        added
    }

    fn move_track(&mut self, row: usize, dir: i32) -> bool {
        self.move_track_idx(row, dir).is_some()
    }

    /// One step of `moveTrackBy`; returns the moved track's new row, `None` when nothing changed.
    fn move_track_idx(&mut self, row: usize, dir: i32) -> Option<usize> {
        let before: Vec<usize> = (0..self.studio.tracks.len()).collect();
        let mut nodes = self.track_nodes();
        move_node(&mut nodes, row, dir);
        let order: Vec<usize> = nodes.iter().map(|n| n.key).collect();
        let parents_changed = nodes
            .iter()
            .any(|n| self.studio.tracks[n.key].parent != n.parent);
        if order == before && !parents_changed {
            return None;
        }
        let new_row = order.iter().position(|k| *k == row).unwrap_or(row);
        self.install_nodes(nodes);
        Some(new_row)
    }

    /// Delete as the typed `DeleteTrack` of the ProjectManager (ADR-0004 / ADR-0007): one undo step, the clips kept as Unassigned
    /// content. False when the row is not backed by a project track (the demo): the caller edits the view.
    fn delete_track_typed(&mut self, row: usize) -> bool {
        if !self.is_backed() || row >= self.studio.tracks.len() {
            return false;
        }
        let id = self.studio.tracks[row].id;
        let Some(m) = self.manager.as_ref() else {
            return false;
        };
        if self.studio.tracks[row].kind == RowKind::Master || m.project().track(id).is_none() {
            return false;
        }
        self.sync_to_model();
        let Some(p) = self.manager.as_ref().map(|m| m.project()) else {
            return false;
        };
        let keyed = p
            .tracks
            .iter()
            .flat_map(|t| &t.effects)
            .filter(|e| e.sidechain_source() == Some(id))
            .count();
        let cmd = yamaar_edit::manager::ProjectCommand::DeleteTrack {
            track: yamaar_model::ids::TrackId::new(id),
        };
        match self.apply_command(cmd) {
            Ok(()) => {
                let all = self.studio.song.unassigned.iter();
                let on = all.filter(|u| u.from.as_ref().is_some_and(|f| f.track == id));
                let (mut kept, mut notes) = (0, false);
                for u in on {
                    kept += 1;
                    notes |= u.silent;
                }
                if keyed > 0 {
                    self.studio.status_message = format!(
                        "Removed the track. {keyed} compressor sidechain(s) listening to it were removed (Undo brings them back)."
                    );
                } else if kept > 0 {
                    let sound = if notes {
                        "MIDI clips are silent until they have a track"
                    } else {
                        "they still play to the Master"
                    };
                    self.studio.status_message = format!(
                        "Removed the track. Its {kept} clip(s) were kept as Unassigned content, listed under the tracks: {sound} (Undo brings the track back)."
                    );
                }
                if kept > 0 {
                    self.show_unassigned();
                }
            }
            Err(e) => self.studio.status_message = e.to_string(),
        }
        true
    }

    /// The explicit `DeleteTrackAndClips` of ADR-0004: the track, the clips that play on it and the assets only they used, as ONE
    /// undo step. Nothing else changes. With no project track behind the row it does nothing.
    fn delete_track_and_clips_typed(&mut self, row: usize) {
        if !self.is_backed() || row >= self.studio.tracks.len() {
            return;
        }
        let id = self.studio.tracks[row].id;
        self.sync_to_model();
        let Some(n) = self.manager.as_ref().and_then(|m| {
            m.project().track(id)?;
            Some(
                m.project()
                    .clips
                    .iter()
                    .filter(|c| c.track_id == id)
                    .count(),
            )
        }) else {
            return;
        };
        let cmd = yamaar_edit::manager::ProjectCommand::DeleteTrackAndClips {
            track: yamaar_model::ids::TrackId::new(id),
        };
        match self.apply_command(cmd) {
            Ok(()) => {
                self.studio.status_message = format!(
                    "Removed the track and its {n} clip(s). Undo brings the track and its clips back."
                );
            }
            Err(e) => self.studio.status_message = e.to_string(),
        }
    }

    /// `MockProject::removeTrack`: its clips go with it; the children of a deleted folder become top-level tracks.
    fn delete_track(&mut self, row: usize) -> bool {
        if self.studio.tracks[row].kind == RowKind::Master {
            return false;
        }
        let gone = self.studio.tracks[row].id;
        // ADR-0004: the track's clips are kept (Unassigned content); only the track goes
        // the clips of the row stay (parked, with no Studio row); the host writes them as Unassigned content
        let mut kept_clips = 0usize;
        let mut rest = Vec::new();
        for mut c in std::mem::take(&mut self.studio.clips) {
            if c.row == row {
                self.studio.unassigned_meta.insert(
                    c.id,
                    crate::studio::UnassignedMeta {
                        file: c.source.clone(),
                        missing: false,
                    },
                );
                c.row = usize::MAX;
                kept_clips += 1;
                self.studio.parked_clips.push(c);
            } else {
                rest.push(c);
            }
        }
        self.studio.clips = rest;
        let keyed = self.remove_sidechains_to(row, gone);
        if self.studio.tracks[row].lane.is_return {
            // `MockProject::removeSendsTo`: the sends into a deleted return go with it
            for t in &mut self.studio.tracks {
                t.lane.sends.retain(|s| s.return_id != gone);
            }
        }
        let nodes: Vec<Node> = self
            .track_nodes()
            .into_iter()
            .filter(|n| n.key != row)
            .map(|mut n| {
                if n.parent == Some(row) {
                    n.parent = None;
                }
                n
            })
            .collect();
        let nodes = normalise(nodes);
        self.install_nodes(nodes);
        if keyed > 0 {
            self.studio.status_message = format!(
                "Removed the track. {keyed} compressor sidechain(s) listening to it were removed (Undo brings them back)."
            );
        } else if kept_clips > 0 {
            self.studio.status_message = format!(
                "Removed the track. Its {kept_clips} clip(s) were kept as Unassigned content and still play to the Master (Undo brings the track back)."
            );
        }
        true
    }

    /// `MockProject::removeTrack`, Phase 11: compressors of the OTHER tracks that listen to the deleted track lose their
    /// sidechain (they react to their own input again). Returns how many were removed. The enclosing `edit` makes it one
    /// undo step together with the deletion.
    fn remove_sidechains_to(&mut self, row: usize, gone_id: i64) -> usize {
        if gone_id < 0 {
            return 0;
        }
        let mut n = 0;
        for (i, t) in self.studio.tracks.iter_mut().enumerate() {
            if i == row {
                continue;
            }
            for sc in &mut t.lane.insert_sc {
                if sc.0 == gone_id {
                    *sc = (-1, true);
                    n += 1;
                }
            }
        }
        n
    }
}

/// The "Choose Track Icon..." panel: a grid of the track glyphs plus Default.
pub(super) struct IconPanel {
    pub row: usize,
}

const ICONS: [(Glyph, &str); 6] = [
    (Glyph::Audio, "Audio"),
    (Glyph::Midi, "MIDI"),
    (Glyph::Instruments, "Instrument"),
    (Glyph::Samples, "Sample"),
    (Glyph::Effects, "Effects"),
    (Glyph::Master, "Master"),
];

fn panel_rect() -> Rect {
    Rect::new(
        (crate::studio::vw() - 360.0) * 0.5,
        (crate::studio::vh() - 250.0) * 0.5 - 40.0,
        360.0,
        250.0,
    )
}

/// Cell `k` of the grid (0..6 glyphs, 6 = Default), three per row.
fn cell_rect(k: usize) -> Rect {
    let r = panel_rect();
    let (cx, cy) = ((k % 3) as f32, (k / 3) as f32);
    Rect::new(r.x + 20.0 + cx * 108.0, r.y + 54.0 + cy * 74.0, 96.0, 64.0)
}

fn default_cell() -> Rect {
    let r = panel_rect();
    Rect::new(
        r.x + 20.0 + 2.0 * 108.0,
        r.y + 54.0 + 2.0 * 74.0 - 10.0,
        96.0,
        36.0,
    )
}

impl StudioApp {
    /// Modal: a click on a cell sets the icon, anywhere else closes the panel.
    pub(super) fn icon_panel_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let row = self.icon_panel.as_ref()?.row;
        let mut chosen: Option<Option<Glyph>> = None;
        for (k, (g, _)) in ICONS.iter().enumerate() {
            if cell_rect(k).contains(yamaar_gfx::Point::new(x, y)) {
                chosen = Some(Some(*g));
            }
        }
        if default_cell().contains(yamaar_gfx::Point::new(x, y)) {
            let t = &self.studio.tracks[row];
            chosen = Some(Some(default_glyph(t.kind)));
        }
        self.icon_panel = None;
        if let Some(icon) = chosen {
            if row < self.studio.tracks.len() {
                self.edit(move |a| {
                    a.studio.tracks[row].header.icon = icon;
                    true
                });
            }
        }
        Some(true)
    }

    /// Opens the "Choose Track Icon..." panel for `row`, as if its context menu's item 70 had been chosen. Test
    /// support: that menu item is otherwise reached only through a popup click.
    #[doc(hidden)]
    pub fn open_icon_panel_for_test(&mut self, row: usize) {
        self.icon_panel = Some(IconPanel { row });
    }

    /// The cell rectangles of the open "Choose Track Icon..." panel (the six glyph cells, then the Default cell),
    /// or `None` while it is closed. Test support.
    #[doc(hidden)]
    pub fn icon_panel_cells_for_test(&self) -> Option<Vec<Rect>> {
        self.icon_panel.as_ref()?;
        Some(
            (0..ICONS.len())
                .map(cell_rect)
                .chain(std::iter::once(default_cell()))
                .collect(),
        )
    }

    /// The cursor to show while the "Choose Track Icon..." panel is open, mirroring `TrackIconCell`'s
    /// constructor-time `setMouseCursor(PointingHandCursor)`: a hand over any of the six glyph cells or the
    /// Default cell, nothing special over the rest of the panel (JUCE sets no cursor there either). `None` (not
    /// just "no cell") whenever the panel is closed, so this never masks another cursor.
    pub(super) fn icon_panel_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        self.icon_panel.as_ref()?;
        let p = yamaar_gfx::Point::new(x, y);
        ((0..ICONS.len()).any(|k| cell_rect(k).contains(p)) || default_cell().contains(p))
            .then_some(crate::input::Cursor::Hand)
    }

    pub(super) fn draw_icon_panel(
        &self,
        c: &mut yamaar_gfx::Canvas,
        p: &crate::palette::Palette,
        f: &crate::lcd::UiFonts,
    ) {
        let Some(panel) = &self.icon_panel else {
            return;
        };
        c.fill_rect(
            Rect::new(0.0, 0.0, crate::studio::vw(), crate::studio::vh()),
            yamaar_gfx::Color::BLACK.with_alpha_f(0.45),
        );
        let r = panel_rect();
        c.fill_rounded_rect(r, radius::for_rect(r), p.overlay());
        c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
        draw_text(
            c,
            &f.bold,
            "Choose Track Icon",
            Rect::new(r.x + 20.0, r.y + 14.0, r.w - 40.0, 22.0),
            15.0,
            Justify::Left,
            p.text,
        );
        let cur = self
            .studio
            .tracks
            .get(panel.row)
            .and_then(|t| t.header.icon);
        let colour = self
            .studio
            .tracks
            .get(panel.row)
            .map_or(p.accent, |t| t.header.colour);
        for (k, (g, name)) in ICONS.iter().enumerate() {
            let cr = cell_rect(k);
            c.fill_rounded_rect(cr, radius::for_rect(cr), p.panel_sunken);
            c.stroke_rounded_rect(
                cr,
                radius::for_rect(cr),
                if cur == Some(*g) { 2.0 } else { 1.0 },
                if cur == Some(*g) { p.accent } else { p.border },
            );
            draw_glyph(
                c,
                p,
                *g,
                Rect::new(cr.x + cr.w * 0.5 - 14.0, cr.y + 8.0, 28.0, 28.0),
                Look {
                    hue: Some(colour.brighter(0.3)),
                    ..Look::default()
                },
            );
            draw_text(
                c,
                &f.regular,
                name,
                Rect::new(cr.x, cr.y + 40.0, cr.w, 18.0),
                12.0,
                Justify::Centre,
                p.text_dim,
            );
        }
        let dr = default_cell();
        c.fill_rounded_rect(dr, radius::for_rect(dr), p.panel_sunken);
        c.stroke_rounded_rect(dr, radius::for_rect(dr), 1.0, p.border);
        draw_text(c, &f.regular, "Default", dr, 13.0, Justify::Centre, p.text);
    }
}

fn default_glyph(k: RowKind) -> Glyph {
    match k {
        RowKind::Midi => Glyph::Midi,
        RowKind::Folder => Glyph::Folder,
        RowKind::Master => Glyph::Master,
        _ => Glyph::Audio,
    }
}
