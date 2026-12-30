//! Adding tracks (`SongEditor::addAudioBtn / addMidiBtn / addFolderBtn`, `TrackList::mouseDown` menu,
//! `MockProject::addTrack / addReturnTrack / minimizeAll`) and the track menu's "Sends" submenu (`TrackHeader::showMenu`).
//! "Add pattern track" (`MockProject::addPatternTrack`) makes the empty pattern track; placing pattern clips on it is
//! NOT PORTED (the Rust arrangement has no pattern clips).

use super::arr::{MenuItem, Popup, PopupKind};
use super::tracks::{normalise, Node};
use super::*;
use crate::arrangement::RowKind;
use crate::glyphs::Glyph;
use crate::palette::TRACK_COLOURS;
use crate::studio::{StudioTrack, TrackView};
use crate::tracklist::{TrackHeaderState, HEADER_W};
use yamaar_gfx::Color;

const ADD_AUDIO: u32 = 1;
const ADD_MIDI: u32 = 2;
const ADD_FOLDER: u32 = 3;
const ADD_RETURN: u32 = 4;
const ADD_PATTERN: u32 = 5;
/// The colour of a new pattern track (violet, as the original gives it).
const PATTERN_TRACK_COLOUR: u32 = 0xff8a6cff;

/// The sub menu ids of the track menu's "Sends" entry (the Rust ids; the original's are 590 / 599 / 600+).
pub(super) const SENDS_EDIT: u32 = 590;
pub(super) const SENDS_INCOMING: u32 = 591;
pub(super) const SENDS_NEW_RETURN: u32 = 599;
pub(super) const SENDS_TO: u32 = 4000;

/// What a new track is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum NewTrack {
    Audio,
    Midi,
    Folder,
    Return,
    Pattern,
}

/// The Studio row `add_track` makes for `kind`: `returns` / `patterns` are how many Return / Pattern tracks exist (they number the names).
pub(super) fn new_studio_track(
    kind: NewTrack,
    id: i64,
    returns: usize,
    patterns: usize,
) -> StudioTrack {
    let (name, row_kind, glyph) = match kind {
        NewTrack::Audio => ("Audio Track".to_string(), RowKind::Audio, Glyph::Audio),
        NewTrack::Midi => ("MIDI Track".to_string(), RowKind::Midi, Glyph::Midi),
        NewTrack::Folder => ("Folder".to_string(), RowKind::Folder, Glyph::Folder),
        NewTrack::Return => (
            format!("Return {}", (b'A' + (returns % 26) as u8) as char),
            RowKind::Audio,
            Glyph::Audio,
        ),
        NewTrack::Pattern => {
            let n = patterns;
            let name = if n > 0 {
                format!("Pattern Track {}", n + 1)
            } else {
                "Pattern Track".to_string()
            };
            (name, RowKind::Audio, Glyph::Audio)
        }
    };
    // the original lets only audio and MIDI tracks be armed; a pattern track and a folder have no fader / pan knobs
    let plain = matches!(kind, NewTrack::Audio | NewTrack::Midi);
    let header = TrackHeaderState {
        name,
        colour: if kind == NewTrack::Pattern {
            Color::argb(PATTERN_TRACK_COLOUR)
        } else {
            TRACK_COLOURS[(id as usize) % TRACK_COLOURS.len()]
        },
        parent_colour: None,
        selected: true,
        armed: false,
        mute: false,
        solo: false,
        show_arm: plain,
        show_solo: kind != NewTrack::Pattern,
        volume: 1.0,
        pan: 0.0,
        show_knobs: row_kind != RowKind::Folder && kind != NewTrack::Pattern,
        icon: Some(glyph),
    };
    let lane = TrackView {
        is_return: kind == NewTrack::Return,
        is_pattern: kind == NewTrack::Pattern,
        no_sends: kind == NewTrack::Pattern,
        ..TrackView::default()
    };
    StudioTrack {
        id,
        origin: 0,
        studio_hidden: false,
        header,
        lane,
        kind: row_kind,
        parent: None,
        height: if kind == NewTrack::Return { 56.0 } else { 72.0 },
    }
}

impl StudioApp {}

impl StudioApp {
    /// `MockProject::addTrackNoUndo`: a track just before the Master, selected. Returns its row.
    pub(super) fn add_track(&mut self, kind: NewTrack) -> usize {
        let id = self.next_track_id();
        self.track_id_floor = id;
        let returns = self
            .studio
            .tracks
            .iter()
            .filter(|t| t.lane.is_return)
            .count();
        let patterns = self
            .studio
            .tracks
            .iter()
            .filter(|t| t.lane.is_pattern)
            .count();
        let new = new_studio_track(kind, id, returns, patterns);
        let mut nodes = self.track_nodes();
        for n in &mut nodes {
            n.t.header.selected = false;
        }
        let key = nodes.len();
        let at = match nodes.last() {
            Some(n) if n.t.kind == RowKind::Master => nodes.len() - 1,
            _ => nodes.len(),
        };
        nodes.insert(
            at,
            Node {
                t: new,
                key,
                parent: None,
            },
        );
        let pos = self.install_nodes(normalise(nodes));
        let row = pos[&key];
        self.studio.selected_track_name = self.studio.tracks[row].header.name.clone();
        if kind == NewTrack::Return {
            self.studio.status_message = "Added return track. Send tracks to it from their Sends (mixer) or the track menu; put effects on it in the Plugins tab.".into();
        }
        row
    }

    /// The toolbar's add-track, Minimize and Expand buttons (the first five of the row).
    pub(super) fn add_toolbar_click(&mut self, x: f32, y: f32) -> bool {
        for (g, bx) in crate::toolbar::ADD_BUTTONS {
            if !hit(
                Rect::new(crate::toolbar::button_x(bx), 56.0, 30.0, 28.0),
                x,
                y,
            ) {
                continue;
            }
            match g {
                Glyph::AddAudio => {
                    self.edit(|a| a.add_track(NewTrack::Audio) < usize::MAX);
                }
                Glyph::AddMidi => {
                    self.edit(|a| a.add_track(NewTrack::Midi) < usize::MAX);
                }
                Glyph::AddFolder => {
                    self.edit(|a| a.add_track(NewTrack::Folder) < usize::MAX);
                }
                Glyph::Minimize => {
                    self.edit(|a| a.minimize_all(true));
                }
                _ => {
                    self.edit(|a| a.minimize_all(false));
                }
            }
            return true;
        }
        false
    }

    /// `MockProject::addPatternTrack` as one undo step ("Add pattern track" of the lane menu and the track list menu).
    pub(super) fn add_pattern_track(&mut self) {
        self.edit(|a| a.add_track(NewTrack::Pattern) < usize::MAX);
    }

    /// `MockProject::minimizeAll`.
    fn minimize_all(&mut self, minimize: bool) -> bool {
        for t in &mut self.studio.tracks {
            t.lane.minimized = minimize && t.kind != RowKind::Master;
            if !minimize {
                t.lane.collapsed = false;
            }
        }
        true
    }

    /// Right button on the track list where there is no track: `TrackList::mouseDown`'s menu.
    pub(super) fn track_list_context_click(&mut self, x: f32, y: f32) -> bool {
        if !((crate::studio::side_w()..crate::studio::side_w() + HEADER_W).contains(&x)
            && y >= 144.0
            && y < crate::studio::mixer_y())
            || self.track_at(x, y).is_some()
        {
            return false;
        }
        let items = vec![
            MenuItem::new(ADD_AUDIO, "Add audio track"),
            MenuItem::new(ADD_MIDI, "Add MIDI track"),
            MenuItem::new(ADD_FOLDER, "Add folder track"),
            MenuItem::new(ADD_RETURN, "Add return track (for sends)"),
            MenuItem::new(ADD_PATTERN, "Add pattern track (Beat Station patterns)"),
        ];
        self.popup = Some(Popup::new(PopupKind::AddTrack, x, y, 0.0, items, None));
        true
    }

    pub(super) fn add_track_menu_action(&mut self, id: u32) {
        let kind = match id {
            ADD_AUDIO => NewTrack::Audio,
            ADD_MIDI => NewTrack::Midi,
            ADD_FOLDER => NewTrack::Folder,
            ADD_RETURN => NewTrack::Return,
            ADD_PATTERN => NewTrack::Pattern,
            _ => return,
        };
        self.edit(move |a| a.add_track(kind) < usize::MAX);
    }

    /// The "Sends" sub menu (or "Incoming sends..." for a return) of the track menu of `row`.
    pub(super) fn sends_menu_items(&self, row: usize) -> Vec<MenuItem> {
        let t = &self.studio.tracks[row];
        if t.lane.is_return {
            return vec![MenuItem::new(SENDS_INCOMING, "Incoming sends...")];
        }
        if t.lane.no_sends || t.kind == RowKind::Folder || t.kind == RowKind::Master {
            return Vec::new();
        }
        let mut sub = vec![
            MenuItem::new(SENDS_EDIT, "Edit sends..."),
            MenuItem::separator(),
        ];
        for (k, r) in self
            .studio
            .tracks
            .iter()
            .filter(|r| r.lane.is_return)
            .enumerate()
        {
            sub.push(MenuItem::enabled(
                SENDS_TO + k as u32,
                &format!("Send to {}", r.header.name),
                self.check_send_route(row, r.id).is_empty(),
            ));
        }
        sub.push(MenuItem::new(SENDS_NEW_RETURN, "New return track + send"));
        vec![MenuItem::submenu("Sends", sub)]
    }

    /// The track menu's Sends entries.
    pub(super) fn sends_menu_action(&mut self, row: usize, id: u32) {
        match id {
            SENDS_EDIT | SENDS_INCOMING => {
                let (sx, sw) = self.strip_span(row);
                self.open_sends(row, sx, sw);
            }
            SENDS_NEW_RETURN => self.new_return_and_send(row),
            SENDS_TO.. => self.send_add_action(row, id - SENDS_TO + 1),
            _ => {}
        }
    }

    /// "New return track + send": a return, then a send to it (two undo steps, as in the original).
    pub(super) fn new_return_and_send(&mut self, row: usize) {
        let from = self.studio.tracks[row].id;
        self.edit(|a| a.add_track(NewTrack::Return) < usize::MAX);
        let from_row = self
            .studio
            .tracks
            .iter()
            .position(|t| t.id == from)
            .unwrap_or(row);
        let ret = self
            .studio
            .tracks
            .iter()
            .filter(|t| t.lane.is_return)
            .count();
        for (k, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = k == from_row; // `proj.selectedTrackId = id`
        }
        self.send_add_action(from_row, ret as u32);
    }

    /// Where strip `row` stands in the mixer: (x, width).
    fn strip_span(&self, row: usize) -> (f32, f32) {
        use crate::mixer::{MASTER_W, STRIP_W};
        if self.studio.tracks[row].kind == RowKind::Master {
            (crate::studio::vw() - MASTER_W, MASTER_W)
        } else {
            let slot = self
                .studio
                .strip_rows()
                .iter()
                .position(|r| *r == row)
                .unwrap_or(row);
            (crate::studio::side_w() + slot as f32 * STRIP_W, STRIP_W)
        }
    }
}
