//! Stand-alone Insert Write-mode automation (JUCE `InsertStrip` fader / pan, with Automation Write on and the
//! transport running, writes the value at the playhead into the stand-alone Insert's own fader / pan lane:
//! `InsertUi::volume_auto` / `pan_auto`, saved as the channel record's `"automation"` / `"panAutomation"` raw keys).
//!
//! This is deliberately a separate, parallel mechanism from `automation_write.rs`'s per-Studio-track one: a
//! stand-alone Insert has no Studio track row to record onto, and an Insert that IS the strip of a track (`mapped`)
//! must stay untouched here - its fader is the track's, and moving it already goes through `edit_insert` into the
//! track header only (see `insert_strips.rs`), not through this file. The JUCE reference scenario this follows
//! (`phase6_3g_insert_strip_records_automation_in_write_mode_and_clear_is_one_undo_step`) explicitly checks that a
//! Studio-mapped Insert's track keeps no automation of its own from any of this.

use super::automation_write::to_lane;
use super::insert_strips::InsertDrag;
use super::*;
use crate::autorecord::{self, Take};
use crate::studio::AutoParam;

/// Which lane a stand-alone Insert's take records into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InsertAutoParam {
    Volume,
    Pan,
}

/// One control of one stand-alone Insert being recorded.
#[derive(Clone, Debug)]
pub(crate) struct InsertAutoTake {
    insert: i64,
    param: InsertAutoParam,
    take: Take,
}

impl StudioApp {
    /// A stand-alone Insert's fader (0..1.25) or pan (-1..1) was moved to `value`: records it when Automation Write
    /// is on and the transport runs; when Automation Read is on but Write is not, the move still applies but a
    /// status message says the control follows its own automation (`set_send_level`'s pattern). A mapped Insert
    /// (the strip of a track) is never touched here.
    pub(super) fn record_insert_automation(&mut self, n: i64, param: InsertAutoParam, value: f32) {
        if self.studio.inserts.mapped.contains_key(&n) {
            return;
        }
        let rec = self.studio.inserts.record(n);
        let auto = !match param {
            InsertAutoParam::Volume => rec.volume_auto.is_empty(),
            InsertAutoParam::Pan => rec.pan_auto.is_empty(),
        };
        if self.studio.header.auto_read && !self.studio.header.auto_write && auto {
            let label = match param {
                InsertAutoParam::Volume => "volume",
                InsertAutoParam::Pan => "pan",
            };
            self.studio.status_message = format!(
                "Insert {n} {label} follows its automation during playback (turn Automation Read off, or clear the automation, to use this control)."
            );
        }
        let st = &mut self.studio;
        if !st.header.auto_write || !st.header.playing {
            return;
        }
        let lane_value = to_lane(
            match param {
                InsertAutoParam::Volume => AutoParam::Volume,
                InsertAutoParam::Pan => AutoParam::Pan,
            },
            value,
        );
        let beat = st.view.playhead_beats;
        let at = match self
            .insert_auto_takes
            .iter()
            .position(|a| a.insert == n && a.param == param)
        {
            Some(k) => k,
            None => {
                self.insert_auto_takes.push(InsertAutoTake {
                    insert: n,
                    param,
                    take: Take::default(),
                });
                self.insert_auto_takes.len() - 1
            }
        };
        if self.insert_auto_takes[at].take.open {
            // the touch that started this take already made the undo step
            if let Some((_, pushed)) = self.gesture.as_mut() {
                *pushed = true;
            }
        }
        let take = &mut self.insert_auto_takes[at].take;
        self.studio.inserts.edit(n, |r| {
            let lane = match param {
                InsertAutoParam::Volume => &mut r.volume_auto,
                InsertAutoParam::Pan => &mut r.pan_auto,
            };
            autorecord::write(lane, take, beat, lane_value);
        });
    }

    /// Every tick: open takes follow the playhead and end by the mode's rule (mirrors `tick_automation`); when the
    /// transport has stopped, Write turned off, or the Insert became mapped mid-take, the take ends here.
    pub(super) fn tick_insert_automation(&mut self, dt: f64) {
        if self.insert_auto_takes.is_empty() {
            return;
        }
        if !self.studio.header.auto_write || !self.studio.header.playing {
            self.insert_auto_takes.clear();
            return;
        }
        let (mode, beat) = (
            self.studio.header.auto_mode,
            self.studio.view.playhead_beats,
        );
        let drag = self.drag.clone();
        let holds = |n: i64, param: InsertAutoParam| match (&drag, param) {
            (Some(Drag::Insert(InsertDrag::Fader(i, _))), InsertAutoParam::Volume) => *i == n,
            (Some(Drag::Insert(InsertDrag::Pan(i, ..))), InsertAutoParam::Pan) => *i == n,
            _ => false,
        };
        let inserts = &mut self.studio.inserts;
        self.insert_auto_takes.retain_mut(|a| {
            if inserts.mapped.contains_key(&a.insert) {
                return false; // became the strip of a track mid-take: not ours to continue
            }
            let is_held = holds(a.insert, a.param);
            let n = a.insert;
            inserts.edit(n, |r| {
                let lane = match a.param {
                    InsertAutoParam::Volume => &mut r.volume_auto,
                    InsertAutoParam::Pan => &mut r.pan_auto,
                };
                autorecord::hold(lane, &mut a.take, beat, dt, mode, is_held);
            });
            a.take.open
        });
    }
}
