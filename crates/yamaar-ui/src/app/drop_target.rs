//! Where a Browser row dropped at a point would land, and the feedback the interface draws for it.
//!
//! One place works out the target for every dragged row kind (audio sample, MIDI file, built-in effect, hosted plug-in),
//! so the preview the user sees while dragging and what the drop actually does cannot disagree: `browser_drop` asks the
//! same [`StudioApp::drop_target_at`] that painted the hint.
//!
//! Shared architecture: a drop on a Mixer insert slot never creates a Mixer Insert or a Studio Track. It adds the effect
//! to the chain of the channel that is already there, which both workspaces show (ADR-0018 keeps one Mixer collection).

use super::*;
use crate::arrangement::RowKind;

/// What a dragged Browser row would do if it were released here.
#[derive(Clone, Debug, PartialEq)]
pub enum DropTarget {
    /// An audio or MIDI file on an arrangement row, at a snapped beat.
    Timeline {
        row: usize,
        beat: f64,
        /// False: the row cannot take this kind of clip (the drop is refused and says why).
        ok: bool,
    },
    /// An effect or plug-in on the insert chain of a Studio Mixer strip, at this chain position.
    TrackFx {
        row: usize,
        slot: usize,
        ok: bool,
        /// Why it is refused, for the status line and the hint.
        why: &'static str,
    },
    /// An effect on the chain of a stand-alone Mixer Insert, at this chain position.
    InsertFx {
        insert: i64,
        slot: usize,
        ok: bool,
        why: &'static str,
    },
}

impl DropTarget {
    pub fn ok(&self) -> bool {
        match self {
            DropTarget::Timeline { ok, .. }
            | DropTarget::TrackFx { ok, .. }
            | DropTarget::InsertFx { ok, .. } => *ok,
        }
    }
    /// The reason a refused target gives, or an empty string.
    pub fn why(&self) -> &'static str {
        match self {
            DropTarget::Timeline { .. } => "",
            DropTarget::TrackFx { why, .. } | DropTarget::InsertFx { why, .. } => why,
        }
    }
}

/// What a row can be dropped on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DragKind {
    /// An audio file: the timeline.
    Audio,
    /// A MIDI file: the timeline.
    Midi,
    /// A built-in effect: any insert chain.
    Effect,
    /// A hosted plug-in effect: a Studio track's chain (a stand-alone Insert hosts no plug-in yet).
    PluginEffect,
    /// A hosted instrument plug-in: a MIDI track's chain.
    PluginInstrument,
    /// Nothing that can be dropped.
    None,
}

impl StudioApp {
    /// What kind of drop the row is, including whether a plug-in row is an instrument (the Plugin Manager knows).
    pub(super) fn drag_kind(&self, it: &crate::browser::BrowserItem) -> DragKind {
        if it.is_audio() {
            return DragKind::Audio;
        }
        match it.kind.as_str() {
            "file" => DragKind::Midi,
            "builtin" => {
                if super::browser_ui::inserts::insert_tag(it).is_some() {
                    DragKind::Effect
                } else {
                    DragKind::None
                }
            }
            "plugin" => {
                let inst = self
                    .dashboard
                    .plugins
                    .rows
                    .iter()
                    .find(|r| r.key == it.key)
                    .is_some_and(|r| r.instrument);
                if inst {
                    DragKind::PluginInstrument
                } else {
                    DragKind::PluginEffect
                }
            }
            _ => DragKind::None,
        }
    }

    /// Where `it` would land if released at `(x, y)`, or `None` when nothing there takes it.
    pub(super) fn drop_target_at(
        &self,
        it: &crate::browser::BrowserItem,
        x: f32,
        y: f32,
    ) -> Option<DropTarget> {
        let kind = self.drag_kind(it);
        if kind == DragKind::None || self.screen != Screen::Studio {
            return None;
        }
        // the Mixer strips come first: they sit below the arrangement and a drop there is an insert, not a clip
        if matches!(
            kind,
            DragKind::Effect | DragKind::PluginEffect | DragKind::PluginInstrument
        ) {
            if let Some((row, slot)) = self.studio_mixer_slot_at(x, y) {
                let t = &self.studio.tracks[row];
                let (ok, why) = match kind {
                    DragKind::PluginInstrument if t.kind != RowKind::Midi => (
                        false,
                        "An instrument plug-in plays MIDI notes: drop it on a MIDI track.",
                    ),
                    DragKind::PluginInstrument if t.lane.hosted.iter().any(|h| h.instrument) => (
                        false,
                        "This track already has an instrument plug-in; remove it first.",
                    ),
                    _ if t.kind == RowKind::Folder => (false, "A folder has no inserts."),
                    _ => (true, ""),
                };
                return Some(DropTarget::TrackFx { row, slot, ok, why });
            }
            if let Some((insert, sx, _, area)) = self.insert_strip_at(x, y) {
                let slot_row =
                    crate::mixer::insert_slot_at(crate::mixer::STRIP_W, x - sx, y - area.y);
                if let Some(sr) = slot_row {
                    let chain = self.studio.inserts.record(insert).effect_tags.len();
                    let (ok, why) = match kind {
                        DragKind::Effect => (true, ""),
                        _ => (
                            false,
                            "A Mixer Insert takes the built-in effects; plug-ins go on a track.",
                        ),
                    };
                    return Some(DropTarget::InsertFx {
                        insert,
                        slot: sr.min(chain),
                        ok,
                        why,
                    });
                }
            }
        }
        // a plug-in or effect dropped on a track row (its header or its arrangement lane) joins that track's chain
        if matches!(
            kind,
            DragKind::Effect | DragKind::PluginEffect | DragKind::PluginInstrument
        ) {
            let row = self.track_at_top(x, y).map(|(r, _)| r).or_else(|| {
                if !hit(self.arr_area(), x, y) {
                    return None;
                }
                let rows = crate::studio::arrangement_rows(&self.studio);
                let ry = y - 144.0;
                rows.iter()
                    .position(|r| r.height > 0.0 && ry >= r.y && ry < r.y + r.height)
            });
            if let Some(row) = row {
                let t = &self.studio.tracks[row];
                let (ok, why) = match kind {
                    DragKind::PluginInstrument if t.kind != RowKind::Midi => (
                        false,
                        "An instrument plug-in plays MIDI notes: drop it on a MIDI track.",
                    ),
                    DragKind::PluginInstrument if t.lane.hosted.iter().any(|h| h.instrument) => (
                        false,
                        "This track already has an instrument plug-in; remove it first.",
                    ),
                    _ if t.kind == RowKind::Folder => (false, "A folder has no inserts."),
                    _ => (true, ""),
                };
                return Some(DropTarget::TrackFx {
                    row,
                    slot: t.lane.inserts.len(),
                    ok,
                    why,
                });
            }
        }
        if matches!(kind, DragKind::Audio | DragKind::Midi) && hit(self.arr_area(), x, y) {
            let rows = crate::studio::arrangement_rows(&self.studio);
            let ry = y - 144.0;
            let row = rows
                .iter()
                .position(|r| r.height > 0.0 && ry >= r.y && ry < r.y + r.height)?;
            let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
            // an audio row only takes audio
            let ok = kind == DragKind::Midi || self.studio.tracks[row].kind == RowKind::Audio;
            return Some(DropTarget::Timeline { row, beat, ok });
        }
        None
    }
}

impl StudioApp {
    /// Window rectangle of chain position `slot` on the Studio Mixer strip of track `row`, when that strip is on screen.
    pub(super) fn studio_slot_rect(&self, row: usize, slot: usize) -> Option<Rect> {
        use crate::mixer::{HEADER_H, MASTER_GAP, MASTER_W, SLOT_COUNT, SLOT_PITCH, STRIP_W};
        let area = Self::studio_mixer_area();
        let t = self.studio.tracks.get(row)?;
        let first = self.studio.insert_first(t.id, t.lane.inserts.len());
        let i = slot.checked_sub(first)?;
        if i >= SLOT_COUNT {
            return None;
        }
        let master = t.kind == RowKind::Master;
        let (sx, sw) = if master {
            (area.x + area.w - MASTER_W, MASTER_W)
        } else {
            let k = self.studio.strip_rows().iter().position(|r| *r == row)?;
            let x = area.x + k as f32 * STRIP_W;
            if x + STRIP_W > area.x + area.w - MASTER_W - MASTER_GAP {
                return None;
            }
            (x, STRIP_W)
        };
        Some(Rect::new(
            sx + 5.0,
            area.y + HEADER_H + i as f32 * SLOT_PITCH,
            sw - 11.0,
            15.0,
        ))
    }

    /// Window rectangle of chain position `slot` on the strip of Mixer Insert `n`, when it is on screen.
    pub(super) fn insert_slot_rect(&self, n: i64, slot: usize) -> Option<Rect> {
        use crate::mixer::{HEADER_H, SLOT_COUNT, SLOT_PITCH, STRIP_W};
        if slot >= SLOT_COUNT {
            return None;
        }
        let first = self.studio.inserts.first.max(1);
        let k = n.checked_sub(first)?;
        if k < 0 {
            return None;
        }
        let area = Self::studio_mixer_area();
        if !self.studio.all_inserts || self.studio.open_page != 0 {
            return None;
        }
        Some(Rect::new(
            area.x + k as f32 * STRIP_W + 5.0,
            area.y + HEADER_H + slot as f32 * SLOT_PITCH,
            STRIP_W - 11.0,
            15.0,
        ))
    }
}

impl StudioApp {
    /// Test support: the placement indicator now shown, as (accepted, what kind of target, which row or Insert, which
    /// beat or chain position). Lets a test read exactly what the user sees before releasing.
    #[doc(hidden)]
    pub fn drop_hint_for_test(&self) -> Option<(bool, String, i64, i64)> {
        self.drop_hint.as_ref().map(|h| match *h {
            DropTarget::Timeline { row, beat, ok } => {
                (ok, "timeline".to_string(), row as i64, beat.round() as i64)
            }
            DropTarget::TrackFx { row, slot, ok, .. } => {
                (ok, "trackfx".to_string(), row as i64, slot as i64)
            }
            DropTarget::InsertFx {
                insert, slot, ok, ..
            } => (ok, "insertfx".to_string(), insert, slot as i64),
        })
    }
}
