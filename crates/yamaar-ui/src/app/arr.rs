//! Arrangement canvas input, following `ArrangementView::mouseDown/Drag/Up` of the original: clip select (Shift toggles),
//! move (whole selection, snapped), resize from either edge, Knife split, Lasso, Range, Marquee and the Time Stretch drag.

use super::*;
use crate::arrangement::{clip_rect, RowKind};
use crate::song::AUTOMATION;
use crate::studio::{arrangement_rows, SNAP_NAMES};

#[derive(Clone)]
pub(super) enum ArrDrag {
    /// Whole selection follows the pointer: anchor clip index, grab offset (beats), (index, start) at press, anchor row at press.
    Move {
        anchor: usize,
        grab: f64,
        origs: Vec<(usize, f64)>,
        row0: usize,
        moved: bool,
    },
    ResizeR {
        i: usize,
    },
    ResizeL {
        i: usize,
        start0: f64,
        len0: f64,
        trim0: f64,
        notes0: Vec<MidiNote>,
    },
    /// Time Stretch on the right edge of audio clips: indices, lengths at press, factor so far.
    Stretch {
        ids: Vec<usize>,
        len0: Vec<f64>,
        anchor: usize,
        factor: f64,
    },
    Marquee {
        x0: f32,
        y0: f32,
    },
    Lasso,
    Range {
        row: usize,
        start: f64,
    },
    /// Automation point being dragged: track row and point index.
    Auto {
        row: usize,
        idx: usize,
    },
}

/// Rubber-band, lasso and range shown over the arrangement while dragging (logical window coordinates).
#[derive(Default, Clone)]
pub struct Overlay {
    pub marquee: Option<Rect>,
    pub lasso: Vec<(f32, f32)>,
    pub range: Option<(usize, f64, f64)>,
    /// (clip index, factor) preview of a Time Stretch drag.
    pub stretch: Vec<(usize, f64)>,
}

impl StudioApp {
    pub(super) fn arr_area(&self) -> Rect {
        let g = nav_geometry();
        Rect::new(g.hbar.x, 144.0, g.arr_w, self.visible_rows_h())
    }

    pub(super) fn x_to_beat(&self, x: f32) -> f64 {
        (x - nav_geometry().hbar.x) as f64 / self.studio.view.ppb
            + self.studio.view.scroll_x / self.studio.view.ppb
    }

    pub(super) fn clip_abs_rect(&self, rows: &[crate::arrangement::ArrRow], i: usize) -> Rect {
        let a = self.arr_area();
        let r = clip_rect(
            &self.studio.view,
            &rows[self.studio.clips[i].row],
            &self.studio.clips[i],
        );
        Rect::new(a.x + r.x, a.y + r.y, r.w, r.h)
    }

    /// The window rectangle of clip `i` where the arrangement draws and hit-tests it (`None` for a clip with no row).
    pub fn clip_window_rect(&self, i: usize) -> Option<Rect> {
        let rows = arrangement_rows(&self.studio);
        (i < self.studio.clips.len() && self.studio.clips[i].row < rows.len())
            .then(|| self.clip_abs_rect(&rows, i))
    }

    pub(super) fn row_shown(&self, rows: &[crate::arrangement::ArrRow], clip: usize) -> bool {
        rows[self.studio.clips[clip].row].height > 0.0
    }

    /// The cursor to show while hovering the arrangement canvas, mirroring `ArrangementView::mouseMove`: the
    /// Knife tool, or the Pencil tool over legacy lanes, shows a crosshair everywhere; a clip's resize edge (or,
    /// with the Stretch tool, an audio clip's right edge) overrides that with the horizontal-resize cursor, exactly
    /// as in JUCE, where the edge check runs unconditionally after the tool check and so can override it. `None`
    /// means a plain arrow (JUCE's `NormalCursor`), not "don't ask".
    pub(super) fn arr_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        let a = self.arr_area();
        if x < a.x || x >= a.right() || y < a.y || y >= a.bottom() {
            return None;
        }
        let rows = arrangement_rows(&self.studio);
        let tool = self.studio.selected_tool;
        let mut cursor = (tool == 4).then_some(crate::input::Cursor::Crosshair);
        if let Some(i) = (0..self.studio.clips.len()).rev().find(|&i| {
            self.studio.clips[i].row < rows.len()
                && self.row_shown(&rows, i)
                && hit(self.clip_abs_rect(&rows, i), x, y)
        }) {
            let r = self.clip_abs_rect(&rows, i);
            if r.w > 14.0 && (x - r.x < 6.0 || r.right() - x < 6.0) {
                cursor = Some(crate::input::Cursor::ResizeH);
            }
            if tool == 3
                && self.studio.clips[i].notes.is_empty()
                && r.w > 14.0
                && r.right() - x < 10.0
            {
                cursor = Some(crate::input::Cursor::ResizeH);
            }
        }
        cursor
    }

    /// An automation point under `(x, y)` within 8 px (`hitAutomation`): (track row, point index).
    fn hit_auto(
        &self,
        rows: &[crate::arrangement::ArrRow],
        x: f32,
        y: f32,
    ) -> Option<(usize, usize)> {
        let a = self.arr_area();
        if !hit(a, x, y) {
            return None;
        }
        for (i, row) in rows.iter().enumerate() {
            if row.height <= row.base_h || self.studio.tracks[i].kind == RowKind::Master {
                continue;
            }
            for (k, pt) in self.studio.tracks[i].lane.points().iter().enumerate() {
                let (px, py) =
                    crate::arrangement::auto_pos(&self.studio.view, row, pt.beat, pt.value);
                let (dx, dy) = (a.x + px - x, a.y + py - y);
                if (dx * dx + dy * dy).sqrt() < 8.0 {
                    return Some((i, k));
                }
            }
        }
        None
    }

    /// The row whose automation lane contains `(x, y)`.
    fn lane_row_at(&self, rows: &[crate::arrangement::ArrRow], x: f32, y: f32) -> Option<usize> {
        let a = self.arr_area();
        if !hit(a, x, y) {
            return None;
        }
        rows.iter().enumerate().position(|(i, r)| {
            let y0 = a.y + r.y - self.studio.view.scroll_y.floor() + r.base_h;
            r.height > r.base_h
                && self.studio.tracks[i].kind != RowKind::Master
                && y >= y0
                && y < y0 + (r.height - r.base_h)
        })
    }

    fn describe_lane_value(&self, row: usize, value: f32) -> String {
        use crate::studio::AutoParam;
        let param = self.studio.tracks[row].lane.param;
        if matches!(param, AutoParam::Effect { .. }) {
            // `describeAutomationValue (Effect)`: the normalised value as a percentage (the per-parameter texts are NOT PORTED)
            return format!("{} %", (value * 100.0).round() as i32);
        }
        if param == AutoParam::Pan {
            let p = ((value * 2.0 - 1.0) * 100.0).round() as i32;
            if p == 0 {
                "C".into()
            } else if p < 0 {
                format!("L {}", -p)
            } else {
                format!("R {p}")
            }
        } else {
            let g = value * 1.25;
            if g <= 0.0001 {
                "-inf dB".into()
            } else {
                format!("{:.1} dB", 20.0 * g.log10())
            }
        }
    }

    /// Double-click (`ArrangementView::mouseDoubleClick`): in an automation lane it adds a point there, on a MIDI clip it
    /// opens the MIDI editor.
    pub fn double_click(&mut self, x: f32, y: f32) -> bool {
        if self.screen != Screen::Studio || self.popup.is_some() || self.prompt.is_some() {
            return false;
        }
        if self.marker_double_click(x, y) || self.tempo_double_click(x, y) {
            return true;
        }
        if self.strip_double_click(x, y) {
            return true;
        }
        if self.audio_double_click(x, y) {
            return true;
        }
        if self.plugin_double_click(x, y) {
            return true;
        }
        if self.rack_double_click(x, y) {
            return true;
        }
        let rows = arrangement_rows(&self.studio);
        if self.hit_auto(&rows, x, y).is_some() {
            return false;
        }
        if let Some(row) = self.lane_row_at(&rows, x, y) {
            let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
            let value = crate::arrangement::auto_value_at(
                &self.studio.view,
                &rows[row],
                y - self.arr_area().y,
            );
            let msg = format!(
                "Added {} point: {} at {}",
                self.studio.lane_title(row),
                self.describe_lane_value(row, value),
                crate::studio::fmt_time(beat, self.studio.view.sig_num, false)
            );
            self.edit(move |a| {
                let pts = a.studio.tracks[row].lane.points_mut();
                pts.push(crate::studio::AutoPoint { beat, value });
                pts.sort_by(|p, q| {
                    p.beat
                        .partial_cmp(&q.beat)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                a.studio.selected_auto = None;
                true
            });
            self.studio.status_message = msg;
            return true;
        }
        if let Some(row) = rows.iter().position(|r| {
            let y0 = self.arr_area().y + r.y;
            y >= y0 && y < y0 + r.height
        }) {
            let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
            if self.pattern_track_double_click(row, beat) {
                return true;
            }
        }
        self.clip_double_click(&rows, x, y)
    }

    /// A double click on a clip (JUCE `ArrangementView` double click on a clip, in the same order): a pattern clip opens
    /// the Beat Station on its pattern, a MIDI clip the MIDI Editor, an audio clip the Audio Editor. True when handled.
    pub(super) fn clip_double_click(
        &mut self,
        rows: &[crate::arrangement::ArrRow],
        x: f32,
        y: f32,
    ) -> bool {
        let found = (0..self.studio.clips.len()).rev().find(|&i| {
            self.studio.clips[i].row < rows.len()
                && self.row_shown(rows, i)
                && hit(self.clip_abs_rect(rows, i), x, y)
        });
        let Some(i) = found else {
            return false;
        };
        let pattern = self.studio.clips[i].pattern;
        if pattern > 0 {
            self.open_pattern_in_beat_station(pattern);
            return true;
        }
        if pattern == AUTOMATION {
            self.edit_automation_clip(i);
            return true;
        }
        let row = self.studio.clips[i].row;
        if self.row_is_midi(row) {
            // JUCE `onOpenClipInEditor`: the MIDI Editor on that clip
            self.open_editor_tab(2);
            self.studio.status_message = "Opened clip in the MIDI editor.".into();
            return true;
        }
        if self
            .studio
            .tracks
            .get(row)
            .is_some_and(|t| t.kind == RowKind::Audio)
        {
            // JUCE `onOpenAudioClipInEditor`: the Audio Editor edits the clip that was double-clicked
            for (k, c) in self.studio.clips.iter_mut().enumerate() {
                c.selected = k == i;
            }
            self.studio.audioed.sel = None;
            let name = self.studio.clips[i].name.clone();
            self.open_editor_tab(4);
            self.studio.status_message = format!("Opened \"{name}\" in the Audio Editor.");
            return true;
        }
        false
    }

    /// The Beat Station on a pattern (JUCE `onOpenPatternInRack`): the pattern is selected, the Beat Station opens.
    pub(super) fn open_pattern_in_beat_station(&mut self, pattern: i64) {
        self.studio.rack.selected_pattern = pattern;
        self.open_editor_tab(5);
        if let Some(name) = self
            .studio
            .rack
            .patterns
            .iter()
            .find(|p| p.id == pattern)
            .map(|p| p.name.clone())
        {
            self.studio.status_message = format!("Editing \"{name}\" in the Beat Station.");
        }
    }

    /// Delete / Backspace on a selected automation point.
    pub(super) fn delete_selected_auto(&mut self) -> bool {
        let Some((row, idx)) = self.studio.selected_auto else {
            return false;
        };
        self.edit(move |a| {
            let pts = a.studio.tracks[row].lane.points_mut();
            if idx < pts.len() {
                pts.remove(idx);
            }
            a.studio.selected_auto = None;
            true
        });
        true
    }

    fn select_only(&mut self, i: usize) {
        for (k, c) in self.studio.clips.iter_mut().enumerate() {
            c.selected = k == i;
        }
    }

    fn select_track_of(&mut self, row: usize) {
        for (k, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = k == row;
        }
        self.studio.selected_track_name = self.studio.tracks[row].header.name.clone();
    }

    pub(super) fn arrangement_click(&mut self, x: f32, y: f32) -> bool {
        let area = self.arr_area();
        if !hit(area, x, y) {
            return false;
        }
        let rows = arrangement_rows(&self.studio);
        if let Some((row, idx)) = self.hit_auto(&rows, x, y) {
            self.studio.selected_auto = Some((row, idx));
            self.drag = Some(Drag::Arr(ArrDrag::Auto { row, idx }));
            return true;
        }
        self.studio.selected_auto = None;
        if let Some(s) = self.studio.strip.as_mut() {
            s.selected = None; // Delete now means what is selected here
        }
        for c in &mut self.studio.parked_clips {
            c.selected = false;
        }
        let found = (0..self.studio.clips.len()).rev().find(|&i| {
            self.studio.clips[i].row < rows.len()
                && self.row_shown(&rows, i)
                && hit(self.clip_abs_rect(&rows, i), x, y)
        });
        let tool = self.studio.selected_tool;
        if let Some(i) = found {
            let r = self.clip_abs_rect(&rows, i);
            if tool == 4 {
                // Knife: split at the snapped click position
                let cut = self.studio.snap(self.x_to_beat(x));
                self.select_only(i);
                self.split_clip(i, cut);
                self.studio.refresh_clip_bar();
                return true;
            }
            if self.shift {
                self.studio.clips[i].selected = !self.studio.clips[i].selected;
                if !self.studio.clips[i].selected {
                    self.studio.refresh_clip_bar();
                    return true;
                }
            } else if !self.studio.clips[i].selected {
                self.select_only(i);
            }
            let row = self.studio.clips[i].row;
            self.select_track_of(row);
            let can_resize = r.w > 14.0;
            let near_l = x - r.x < 6.0;
            let near_r = r.right() - x < 6.0;
            let canvas_stretch = self.studio.clips[i].notes.is_empty();
            self.drag = Some(
                if tool == 3 && canvas_stretch && r.w > 14.0 && r.right() - x < 10.0 {
                    let ids: Vec<usize> = (0..self.studio.clips.len())
                        .filter(|&k| {
                            self.studio.clips[k].selected && self.studio.clips[k].notes.is_empty()
                        })
                        .collect();
                    let len0 = ids.iter().map(|&k| self.studio.clips[k].length).collect();
                    Drag::Arr(ArrDrag::Stretch {
                        ids,
                        len0,
                        anchor: i,
                        factor: 1.0,
                    })
                } else if can_resize && near_r {
                    Drag::Arr(ArrDrag::ResizeR { i })
                } else if can_resize && near_l {
                    let c = &self.studio.clips[i];
                    Drag::Arr(ArrDrag::ResizeL {
                        i,
                        start0: c.start,
                        len0: c.length,
                        trim0: c.trim_beats,
                        notes0: c.notes.clone(),
                    })
                } else {
                    let origs = (0..self.studio.clips.len())
                        .filter(|&k| self.studio.clips[k].selected)
                        .map(|k| (k, self.studio.clips[k].start))
                        .collect();
                    Drag::Arr(ArrDrag::Move {
                        anchor: i,
                        grab: self.x_to_beat(x) - self.studio.clips[i].start,
                        origs,
                        row0: row,
                        moved: false,
                    })
                },
            );
            self.studio.refresh_clip_bar();
            return true;
        }
        // empty space
        let row_hit = rows
            .iter()
            .position(|r| y - area.y >= r.y && y - area.y < r.y + r.height);
        if let Some(r) = row_hit {
            if !matches!(self.studio.tracks[r].kind, RowKind::Master) {
                self.select_track_of(r);
            }
        }
        match tool {
            1 => {
                self.drag = Some(Drag::Arr(ArrDrag::Lasso));
                self.overlay.lasso = vec![(x, y)];
            }
            2 => {
                let start = self.studio.snap(self.x_to_beat(x));
                if let Some(r) = row_hit {
                    self.drag = Some(Drag::Arr(ArrDrag::Range { row: r, start }));
                    self.overlay.range = Some((r, start, start));
                } else {
                    self.drag = Some(Drag::Arr(ArrDrag::Range {
                        row: usize::MAX,
                        start,
                    }));
                }
            }
            _ => {
                if !self.shift {
                    for c in &mut self.studio.clips {
                        c.selected = false;
                    }
                }
                self.drag = Some(Drag::Arr(ArrDrag::Marquee { x0: x, y0: y }));
                self.overlay.marquee = None;
            }
        }
        self.studio.refresh_clip_bar();
        true
    }

    pub(super) fn arr_drag(&mut self, d: &ArrDrag, x: f32, y: f32) -> bool {
        // the list the drag points into can still be replaced under it (a host update): then the drag is over
        let count = self.studio.clips.len();
        let stale = match d {
            ArrDrag::Move { anchor, origs, .. } => {
                *anchor >= count || origs.iter().any(|(i, _)| *i >= count)
            }
            ArrDrag::ResizeR { i } | ArrDrag::ResizeL { i, .. } => *i >= count,
            ArrDrag::Stretch { ids, anchor, .. } => {
                *anchor >= count || ids.iter().any(|i| *i >= count)
            }
            _ => false,
        };
        if stale {
            self.drag = None;
            return false;
        }
        if let ArrDrag::Auto { row, idx } = d {
            let rows = arrangement_rows(&self.studio);
            let (row, idx) = (*row, *idx);
            let n = self.studio.tracks[row].lane.points().len();
            if idx >= n {
                return false;
            }
            let (lo, hi) = {
                let pts = self.studio.tracks[row].lane.points();
                (
                    if idx > 0 {
                        pts[idx - 1].beat + 0.01
                    } else {
                        0.0
                    },
                    if idx + 1 < n {
                        pts[idx + 1].beat - 0.01
                    } else {
                        self.studio.view.extent_beats
                    },
                )
            };
            let beat = self.studio.snap(self.x_to_beat(x)).clamp(lo, hi.max(lo));
            let value = crate::arrangement::auto_value_at(
                &self.studio.view,
                &rows[row],
                y - self.arr_area().y,
            );
            {
                let p = &mut self.studio.tracks[row].lane.points_mut()[idx];
                p.beat = beat;
                p.value = value;
            }
            self.studio.status_message = format!(
                "{} {} at {}",
                self.studio.lane_title(row),
                self.describe_lane_value(row, value),
                crate::studio::fmt_time(beat, self.studio.view.sig_num, false)
            );
            return true;
        }
        let min_len = 0.125f64.max(self.studio.snap_beats());
        match d {
            ArrDrag::Auto { .. } => return false,
            ArrDrag::Move {
                anchor,
                grab,
                origs,
                row0,
                ..
            } => {
                let min_orig = origs.iter().map(|o| o.1).fold(1.0e9, f64::min);
                let anchor_orig = origs.iter().find(|o| o.0 == *anchor).map_or(0.0, |o| o.1);
                let new_start = self.studio.snap(self.x_to_beat(x) - grab);
                let delta = (new_start - anchor_orig).max(-min_orig);
                for (k, s0) in origs {
                    self.studio.clips[*k].start = s0 + delta;
                }
                if origs.len() == 1 {
                    let rows = arrangement_rows(&self.studio);
                    let ry = y - 144.0;
                    if let Some(t) = rows.iter().position(|r| ry >= r.y && ry < r.y + r.height) {
                        let kind = self.studio.tracks[t].kind;
                        let kind0 = self.studio.tracks[*row0].kind;
                        // an automation clip stands on a pattern track
                        let fits = self.studio.clips[*anchor].pattern != AUTOMATION
                            || self.studio.tracks[t].lane.is_pattern;
                        if kind == kind0
                            && fits
                            && matches!(kind, RowKind::Audio | RowKind::Midi)
                            && t != self.studio.clips[*anchor].row
                        {
                            self.studio.clips[*anchor].row = t;
                            self.select_track_of(t);
                        }
                    }
                }
                if let Some(Drag::Arr(ArrDrag::Move { moved, .. })) = self.drag.as_mut() {
                    *moved = true;
                }
            }
            ArrDrag::ResizeR { i } => {
                let end = self.studio.snap_beats();
                let snapped = if end <= 0.0 {
                    self.x_to_beat_raw(x)
                } else {
                    (self.x_to_beat_raw(x) / end).round() * end
                };
                let c = &mut self.studio.clips[*i];
                c.length = (snapped - c.start).max(min_len);
            }
            ArrDrag::ResizeL {
                i,
                start0,
                len0,
                trim0,
                notes0,
            } => {
                let orig_end = start0 + len0;
                let is_pattern = self.studio.clips[*i].pattern > 0;
                let pattern_beats = self.studio.pattern_beats(self.studio.clips[*i].pattern);
                let has_audio =
                    !is_pattern && self.studio.clips[*i].notes.is_empty() && notes0.is_empty();
                let lowest = if has_audio {
                    let c = &self.studio.clips[*i];
                    let synced = c.audio_edit.as_ref().is_some_and(|e| e.warp_active());
                    let into = self
                        .studio
                        .song_length(*start0, synced || c.pattern != 0, -trim0);
                    (start0 + into).max(0.0)
                } else {
                    0.0
                };
                let want = self.studio.snap(self.x_to_beat_raw(x));
                let new_start = want.clamp(lowest, lowest.max(orig_end - min_len));
                let d = new_start - start0;
                let hidden = {
                    let c = &self.studio.clips[*i];
                    self.studio.content_between(c, *start0, new_start)
                };
                let c = &mut self.studio.clips[*i];
                c.start = new_start;
                c.length = orig_end - new_start;
                c.trim_beats = if is_pattern {
                    super::pattern_place::wrap_pattern_offset(trim0 + d, pattern_beats)
                } else {
                    (trim0 + hidden).max(0.0)
                };
                if !notes0.is_empty() {
                    c.notes = notes0
                        .iter()
                        .filter(|n| n.start + n.length > d)
                        .map(|n| MidiNote {
                            start: n.start - d,
                            ..n.clone()
                        })
                        .map(|n| {
                            if n.start < 0.0 {
                                MidiNote {
                                    length: n.length + n.start,
                                    start: 0.0,
                                    ..n
                                }
                            } else {
                                n
                            }
                        })
                        .collect();
                }
            }
            ArrDrag::Stretch {
                ids, len0, anchor, ..
            } => {
                let a_len0 = ids
                    .iter()
                    .position(|k| k == anchor)
                    .map_or(1.0, |p| len0[p]);
                let new_end = self.studio.snap(self.x_to_beat_raw(x));
                let f = ((new_end - self.studio.clips[*anchor].start) / a_len0.max(1e-9))
                    .max(0.0625 / a_len0.max(0.0625));
                self.overlay.stretch = ids.iter().map(|k| (*k, f)).collect();
                if let Some(Drag::Arr(ArrDrag::Stretch { factor, .. })) = self.drag.as_mut() {
                    *factor = f;
                }
                self.studio.status_message =
                    format!("Time stretch x{f:.3} - release to apply (pitch is kept).");
            }
            ArrDrag::Marquee { x0, y0 } => {
                let r = Rect::new(x0.min(x), y0.min(y), (x - x0).abs(), (y - y0).abs());
                self.overlay.marquee = Some(r);
                let rows = arrangement_rows(&self.studio);
                for i in 0..self.studio.clips.len() {
                    let cr = self.clip_abs_rect(&rows, i);
                    self.studio.clips[i].selected = cr.w > 0.0
                        && cr.x < r.right()
                        && cr.right() > r.x
                        && cr.y < r.bottom()
                        && cr.bottom() > r.y;
                }
            }
            ArrDrag::Lasso => self.overlay.lasso.push((x, y)),
            ArrDrag::Range { row, start } => {
                if *row != usize::MAX {
                    self.overlay.range =
                        Some((*row, *start, self.studio.snap(self.x_to_beat_raw(x))));
                }
            }
        }
        self.studio.refresh_clip_bar();
        true
    }

    fn x_to_beat_raw(&self, x: f32) -> f64 {
        self.x_to_beat(x)
    }

    /// Button released: finish lasso / range / stretch gestures.
    pub(super) fn arr_release(&mut self, d: &ArrDrag) {
        match d {
            ArrDrag::Auto { .. } => {}
            ArrDrag::Lasso => {
                let pts = std::mem::take(&mut self.overlay.lasso);
                let rows = arrangement_rows(&self.studio);
                for i in 0..self.studio.clips.len() {
                    let r = self.clip_abs_rect(&rows, i);
                    let c = (r.x + r.w * 0.5, r.y + r.h * 0.5);
                    self.studio.clips[i].selected = r.w > 0.0 && point_in_polygon(c, &pts);
                }
            }
            ArrDrag::Range { .. } => {
                if let Some((_, a, b)) = self.overlay.range {
                    let (a, b) = (a.min(b), a.max(b));
                    let sig = self.studio.view.sig_num;
                    self.studio.status_message = format!(
                        "Range: {} to {} (UI mock selection)",
                        crate::studio::fmt_time(a, sig, false),
                        crate::studio::fmt_time(b, sig, false)
                    );
                }
            }
            ArrDrag::Stretch { .. } => {
                self.overlay.stretch.clear();
                // The clip-edit engine exists (the Audio Editor edits through it), but it has no stretch-ratio edit: dragging
                // the clip to stretch it changes nothing. Tempo Sync / warp markers in the Audio Editor are the way.
                self.studio.status_message =
                    "Dragging to time-stretch is not available: use Tempo Sync / warp markers in the Audio Editor. Nothing changed."
                        .into();
            }
            _ => {}
        }
        self.overlay.marquee = None;
        self.studio.refresh_clip_bar();
    }

    /// The audio clips the clip menu's Crossfade works on: the selected ones.
    fn crossfades(&self) -> Vec<(usize, usize, f64)> {
        let chosen: Vec<usize> = (0..self.studio.clips.len())
            .filter(|&i| self.studio.clips[i].selected)
            .collect();
        let mut pairs = crate::arrangement::crossfade_pairs(&self.studio.clips, &chosen);
        // an empty MIDI clip looks like an audio clip here; the project knows which it is
        pairs.retain(|&(a, b, _)| self.is_audio_clip(a) && self.is_audio_clip(b));
        pairs
    }

    fn is_audio_clip(&self, i: usize) -> bool {
        let id = self.studio.clips[i].id;
        self.manager
            .as_ref()
            .and_then(|m| m.project().clips.iter().find(|c| c.id == id))
            .is_some_and(|c| c.kind == yamaar_model::ClipKind::Audio)
    }

    /// Crossfades the selected clip with the clips it overlaps (or the selected clips with each other): the one that ends fades
    /// out over the overlap while the other fades in. Both keep their place and length.
    fn crossfade_selected(&mut self) -> bool {
        let pairs = self.crossfades();
        let bpm = crate::studio::project_bpm(&self.studio);
        let clock = self.studio.clock();
        for &(a, b, beats) in &pairs {
            let from = self.studio.clips[b].start;
            let seconds = clock.seconds(from + beats) - clock.seconds(from);
            for (i, fades_out) in [(a, true), (b, false)] {
                let mut flat = self.studio.clips[i].clone();
                let end = flat.start + flat.length;
                flat.length = self.studio.content_between(&flat, flat.start, end);
                let mut e = flat.tight_audio_edit(bpm);
                let c = &mut self.studio.clips[i];
                let curve = crate::arrangement::CROSSFADE_CURVE;
                if fades_out {
                    (e.fade_out, e.fade_out_curve) = (seconds, curve);
                } else {
                    (e.fade_in, e.fade_in_curve) = (seconds, curve);
                }
                c.audio_edit = Some(e);
                c.trim_beats = 0.0;
            }
        }
        !pairs.is_empty()
    }

    /// Splits clip `i` at `cut` beats (project time), like `MockProject::splitClipAt`. Returns true when it split.
    pub(super) fn split_clip(&mut self, i: usize, cut: f64) -> bool {
        let c = self.studio.clips[i].clone();
        if cut <= c.start + 1e-6 || cut >= c.start + c.length - 1e-6 {
            return false;
        }
        let rel = cut - c.start;
        let mut left = c.clone();
        left.length = rel;
        let mut right = c.clone();
        right.id = self.next_clip_id();
        right.origin = c.id;
        right.start = cut;
        right.length = c.length - rel;
        let hidden = self.studio.content_between(&c, c.start, cut);
        right.trim_beats = c.trim_beats + hidden;
        right.selected = false;
        if let Some(e) = c.audio_edit.as_ref().filter(|e| !e.locked) {
            // the pieces of an edited audio clip are divided where the cut falls (in seconds of playing time)
            let bpm = self
                .studio
                .header
                .bpm
                .parse::<f64>()
                .unwrap_or(120.0)
                .max(1.0);
            // (the clip may begin inside its edited audio: a left edge dragged inwards)
            let (a, b) = e.split_at((c.trim_beats.max(0.0) + hidden) * 60.0 / bpm);
            left.audio_edit = Some(a);
            right.audio_edit = Some(b);
            right.trim_beats = 0.0;
        }
        left.notes = c
            .notes
            .iter()
            .filter(|n| n.start < rel)
            .map(|n| MidiNote {
                length: n.length.min(rel - n.start),
                ..n.clone()
            })
            .collect();
        right.notes = c
            .notes
            .iter()
            .filter(|n| n.start >= rel)
            .map(|n| MidiNote {
                start: n.start - rel,
                ..n.clone()
            })
            .collect();
        // controller events: before the cut stay, from the cut on move to the new clip (`MockProject::splitClipAt`)
        left.controls = c
            .controls
            .iter()
            .filter(|e| e.beat < rel)
            .cloned()
            .collect();
        right.controls = c
            .controls
            .iter()
            .filter(|e| e.beat >= rel)
            .map(|e| crate::arrangement::ControlPoint {
                beat: e.beat - rel,
                ..e.clone()
            })
            .collect();
        self.studio.clips[i] = left;
        self.studio.clips.push(right);
        true
    }

    /// Splits every selected clip containing the playhead.
    pub(super) fn split_selected(&mut self) -> bool {
        let cut = self.studio.view.playhead_beats;
        let mut changed = false;
        for i in 0..self.studio.clips.len() {
            if self.studio.clips[i].selected {
                changed |= self.split_clip(i, cut);
            }
        }
        changed
    }

    // ---- popup menus (Snap / Insert length dropdowns and the right-click menus) ----

    pub(super) fn open_combo(&mut self, kind: PopupKind) {
        let (snap, ins) = crate::clipbar::combo_rects(Rect::new(
            crate::studio::side_w(),
            88.0,
            crate::studio::vw() - crate::studio::side_w(),
            32.0,
        ));
        let (anchor, names, current): (Rect, Vec<&str>, usize) = match kind {
            PopupKind::Snap => (snap, SNAP_NAMES.to_vec(), self.studio.snap_index),
            _ => (
                ins,
                crate::studio::LENGTH_NAMES.to_vec(),
                self.studio.insert_index,
            ),
        };
        let items = names
            .iter()
            .enumerate()
            .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
            .collect();
        self.popup = Some(Popup::new(
            kind,
            anchor.x,
            anchor.bottom() + 1.0,
            anchor.w.max(90.0),
            items,
            Some(current),
        ));
    }

    /// Open popup menu entries (text, enabled, rect) - for hosts' accessibility and for tests.
    pub fn menu_entries(&self) -> Vec<(String, bool, Rect)> {
        match &self.popup {
            Some(p) => p
                .items
                .iter()
                .zip(p.item_rects())
                .filter(|(i, _)| i.id != 0)
                .map(|(i, r)| (i.text.clone(), i.enabled, r))
                .collect(),
            None => Vec::new(),
        }
    }

    /// Text of the open rename prompt, if any.
    /// The title and the text of the open question or text prompt.
    pub fn prompt_question(&self) -> Option<(&str, &str)> {
        self.prompt
            .as_ref()
            .map(|p| (p.title.as_str(), p.label.as_str()))
    }

    /// Where the open prompt's OK and Cancel are.
    pub fn prompt_buttons(&self) -> Option<(Rect, Rect)> {
        self.prompt.as_ref().map(|p| (p.ok_rect(), p.cancel_rect()))
    }

    pub fn prompt_text(&self) -> Option<&str> {
        self.prompt.as_ref().map(|p| p.text.as_str())
    }

    fn row_is_midi(&self, row: usize) -> bool {
        self.studio
            .tracks
            .get(row)
            .map(|t| t.kind == RowKind::Midi)
            .unwrap_or(false)
    }

    /// Right button on the arrangement: the original's `showContextMenu` (Studio Mode entries).
    pub fn context_click(&mut self, x: f32, y: f32) -> bool {
        self.popup = None;
        if self.screen != Screen::Studio || self.prompt.is_some() {
            return false;
        }
        if self.sends_context_click(x, y) {
            return true;
        }
        if self.record_context_click(x, y) {
            return true;
        }
        if self.header_preset_context_click(x, y) {
            return true;
        }
        if self.automation_context_click(x, y) {
            return true;
        }
        if self.browser_context_click(x, y) {
            return true;
        }
        // (the strip lies over the headers and rows it covers)
        if self.strip_context_click(x, y) {
            return true;
        }
        if self.track_context_click(x, y) {
            return true;
        }
        if self.track_list_context_click(x, y) {
            return true;
        }
        if self.insert_context_click(x, y) {
            return true;
        }
        if self.insert_auto_context_click(x, y) {
            return true;
        }
        if self.insert_delete_context_click(x, y) {
            return true;
        }
        if self.control_context_click(x, y) {
            return true;
        }
        if self.insert_plugin_context_click(x, y) || self.hosted_panel_context_click(x, y) {
            return true;
        }
        if self.rack_context_click(x, y) {
            return true;
        }
        if self.ruler_context_click(x, y) {
            return true;
        }
        let area = self.arr_area();
        if !hit(area, x, y) {
            return false;
        }
        let rows = arrangement_rows(&self.studio);
        if let Some((row, idx)) = self.hit_auto(&rows, x, y) {
            self.studio.selected_auto = Some((row, idx));
            self.popup = Some(Popup::new(
                PopupKind::AutoPoint { row, idx },
                x,
                y,
                0.0,
                vec![MenuItem::new(1, "Delete point")],
                None,
            ));
            return true;
        }
        self.studio.selected_auto = None;
        let found = (0..self.studio.clips.len()).rev().find(|&i| {
            self.studio.clips[i].row < rows.len()
                && self.row_shown(&rows, i)
                && hit(self.clip_abs_rect(&rows, i), x, y)
        });
        if let Some(i) = found {
            if !self.studio.clips[i].selected {
                self.select_only(i);
                self.studio.refresh_clip_bar();
            }
            let midi = self.row_is_midi(self.studio.clips[i].row);
            let mut items = Vec::new();
            // JUCE: a pattern clip's first item (enabled while its pattern exists)
            let pattern = self.studio.clips[i].pattern;
            if pattern > 0 {
                let known = self.studio.rack.patterns.iter().any(|p| p.id == pattern);
                items.push(MenuItem::enabled(30, "Open in Beat Station", known));
            }
            let curve = pattern == AUTOMATION;
            if curve {
                items.push(MenuItem::new(40, "Edit curve"));
            }
            items.extend([
                MenuItem::enabled(1, "Open in MIDI editor", midi),
                MenuItem::new(2, "Split at playhead"),
                MenuItem::new(3, "Duplicate"),
            ]);
            // a pattern clip can share its pattern (Linked copy) or get its own (Make unique)
            if self.studio.clips[i].pattern > 0 {
                items.push(MenuItem::new(20, "Linked copy (same pattern)"));
                items.push(MenuItem::new(21, "Make unique (own pattern)"));
            }
            items.extend([
                MenuItem::new(10, "Copy"),
                MenuItem::new(11, "Cut"),
                MenuItem::enabled(4, "Reverse", !curve),
                MenuItem::new(5, "Rename..."),
                MenuItem::enabled(7, "Locate audio file...", false),
            ]);
            if !self.crossfades().is_empty() {
                items.push(MenuItem::new(12, "Crossfade overlap"));
            }
            if self.clip_takes(i).is_some() {
                items.push(MenuItem::new(41, "Show takes"));
            }
            // routing is a property of the clip: it is the same wherever it is set
            if !curve {
                items.extend(self.clip_insert_item(i));
            }
            let loose = self.picked_unassigned();
            if loose.contains(&self.studio.clips[i].id) {
                items.push(MenuItem::separator());
                items.extend(self.unassigned_menu_items(&loose, false));
            }
            items.extend([MenuItem::separator(), MenuItem::new(6, "Delete")]);
            self.popup = Some(Popup::new(PopupKind::Clip(i), x, y, 0.0, items, None));
        } else {
            let row = rows.iter().position(|r| {
                y >= area.y + r.y && y < area.y + r.y + r.height && r.kind != RowKind::Master
            });
            let audio = row
                .map(|r| self.studio.tracks[r].kind == RowKind::Audio)
                .unwrap_or(false);
            let midi = row.map(|r| self.row_is_midi(r)).unwrap_or(false);
            let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
            let mut items = vec![
                MenuItem::enabled(1, "Add audio clip here", audio),
                MenuItem::enabled(2, "Add MIDI clip here", midi),
                MenuItem::new(3, "Select all clips"),
                MenuItem::enabled(10, "Paste here", !self.clip_clipboard.is_empty()),
                MenuItem::separator(),
                MenuItem::enabled(4, "Import audio file here...", audio),
                MenuItem::separator(),
                match self.studio.rack.pattern() {
                    Some(p) => MenuItem::new(8, &format!("Place pattern \"{}\" here", p.name)),
                    None => MenuItem::enabled(
                        8,
                        "Place pattern here (create one in the Beat Station)",
                        false,
                    ),
                },
                MenuItem::new(9, "Add pattern track"),
            ];
            let loose = self.studio.song.unassigned.len();
            if loose > 0 {
                let text = format!("Show unassigned clips ({loose})");
                items.push(MenuItem::new(12, &text));
            }
            self.popup = Some(Popup::new(
                PopupKind::Empty { row, beat },
                x,
                y,
                0.0,
                items,
                None,
            ));
        }
        true
    }

    pub(super) fn popup_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let mut p = self.popup.take()?;
        // the sub menus (drawn on top, as deep as they are open) get the click first
        let item = p.item_at_deep(x, y).cloned();
        match item {
            Some(it) if it.enabled && it.id != 0 && it.sub.is_empty() => {
                match p.kind {
                    PopupKind::InsertPick(t) => self.insert_pick_action(t, it.id),
                    PopupKind::InsertFxAdd(n) => self.insert_fx_add_action(n, it.id),
                    PopupKind::InsertFxRow(n, slot) => self.insert_fx_row_action(n, slot, it.id),
                    PopupKind::InsertKey(n, slot) => self.insert_key_action(n, slot, it.id),
                    PopupKind::InsertDelete(n) => self.insert_delete_action(n, it.id),
                    PopupKind::InsertSendMenu(n) => self.insert_send_menu_action(n, it.id),
                    PopupKind::InsertAutoClear(n, param) => {
                        self.insert_auto_clear_action(n, param, it.id)
                    }
                    PopupKind::Snap => self.studio.snap_index = (it.id - 1) as usize,
                    PopupKind::Insert => self.studio.insert_index = (it.id - 1) as usize,
                    PopupKind::Clip(i) => self.clip_menu_action(i, it.id),
                    PopupKind::Empty { row, beat } => self.empty_menu_action(row, beat, it.id),
                    PopupKind::Track { row } => self.track_menu_action(row, it.id),
                    PopupKind::BrowserRow(k) => self.browser_menu_action(k, it.id),
                    PopupKind::InsertSlot(t, s) => self.insert_menu_action(t, s, it.id),
                    PopupKind::SendAdd(r) => self.send_add_action(r, it.id),
                    PopupKind::AddTrack => self.add_track_menu_action(it.id),
                    PopupKind::SendAuto(r, s) => self.send_auto_action(r, s, it.id),
                    PopupKind::DeviceAdd(t) => self.device_add_action(t, it.id),
                    PopupKind::RackChip(id) => self.chip_menu_action(id, it.id),
                    PopupKind::Ruler {
                        marker,
                        tempo,
                        beat,
                    } => {
                        if !self.tempo_menu_action(tempo, beat, it.id) {
                            self.ruler_menu_action(marker, beat, it.id)
                        }
                    }
                    PopupKind::Unassigned => {
                        let ids = self.picked_unassigned();
                        self.unassigned_action(&ids, it.id);
                    }
                    PopupKind::Strip { what, x, y } => self.strip_menu_action(what, (x, y), it.id),
                    PopupKind::Control(t) => {
                        self.control_action(t, it.id);
                    }
                    PopupKind::RackAdd | PopupKind::RackChannel(_) | PopupKind::RackRoute(_) => {
                        self.gesture = Some((self.mix_for_plugins(), false));
                        self.rack_menu_action(&p.kind, it.id);
                        self.finish_plugin_gesture();
                    }
                    PopupKind::TuneKey(..)
                    | PopupKind::TuneScale(..)
                    | PopupKind::TunePreset(..) => {
                        self.gesture = Some((self.mix_for_plugins(), false));
                        self.tune_menu_action(&p.kind, it.id);
                        self.finish_plugin_gesture();
                    }
                    PopupKind::Sidechain(t, s) => {
                        self.gesture = Some((self.mix_for_plugins(), false));
                        self.sidechain_menu_action(t, s, it.id);
                        self.finish_plugin_gesture();
                    }
                    PopupKind::AutoPoint { .. } => {
                        self.delete_selected_auto();
                    }
                    PopupKind::SettingsSection
                    | PopupKind::SettingsTheme
                    | PopupKind::SettingsKbLayout
                    | PopupKind::SettingsAudioOutput
                    | PopupKind::SettingsAudioInput
                    | PopupKind::SettingsAudioRate
                    | PopupKind::SettingsMidiChannel
                    | PopupKind::SettingsAutoSave
                    | PopupKind::SettingsLanguage
                    | PopupKind::SettingsAudioBuffer => self.settings_menu_action(&p.kind, it.id),
                    PopupKind::BrowserSort | PopupKind::BrowserCategory => {
                        self.browser_filter_action(&p.kind, it.id)
                    }
                    PopupKind::RenderChoice(ctl) => self.render_menu_action(ctl, it.id),
                    PopupKind::TrackInput(row) => self.track_input_action(row, it.id),
                    PopupKind::TrackOutput(row) => self.track_output_action(row, it.id),
                    PopupKind::RecordMenu => self.record_menu_action(it.id),
                    PopupKind::BpmPresets => self.bpm_preset_action(it.id),
                    PopupKind::SigPresets => self.sig_preset_action(it.id),
                    PopupKind::AutomationMode => self.automation_mode_action(it.id),
                    PopupKind::PianoLane => self.piano_lane_action(it.id),
                    PopupKind::PianoGrid => self.piano_grid_action(it.id),
                    PopupKind::PianoKey => self.piano_key_action(it.id),
                    PopupKind::PianoGhost => self.piano_ghost_action(it.id),
                    PopupKind::PianoInsert => self.piano_insert_action(it.id),
                    PopupKind::PianoMenu => self.piano_menu_action(it.id),
                    PopupKind::Menu(_) => self.menu_command(it.id),
                }
                self.studio.refresh_clip_bar();
            }
            Some(it) if it.enabled && !it.sub.is_empty() => {
                // a click on a sub menu item opens it and keeps the menu
                p.open_sub_at(x, y);
                self.popup = Some(p);
            }
            Some(_) => self.popup = Some(p), // disabled item or separator: JUCE keeps the menu open
            None if p.contains_deep(x, y) => self.popup = Some(p),
            None => {}
        }
        Some(true) // the click is consumed either way: JUCE popup menus swallow the click that dismisses them
    }

    fn clip_menu_action(&mut self, i: usize, id: u32) {
        match id {
            super::unassigned::FIRST_ID..=super::unassigned::LAST_ID => {
                let ids = self.picked_unassigned();
                self.unassigned_action(&ids, id);
            }
            n if n >= super::insert_strips::CLIP_INSERT_BASE => {
                self.route_selected_clips(i64::from(n - super::insert_strips::CLIP_INSERT_BASE));
            }
            1 => {
                // JUCE: "Open in MIDI editor" -> onOpenClip, the same as a double click on a MIDI clip
                self.open_editor_tab(2);
                self.studio.status_message = "Opened clip in the MIDI editor.".into();
            }
            30 => {
                // JUCE: "Open in Beat Station" -> onOpenPattern
                let pattern = self.studio.clips[i].pattern;
                if pattern > 0 {
                    self.open_pattern_in_beat_station(pattern);
                }
            }
            40 => self.edit_automation_clip(i),
            41 => {
                if let Some(id) = self.clip_takes(i) {
                    self.studio.strip = None;
                    self.open_strip(crate::strip::Shows::Takes(id));
                }
            }
            2 => {
                self.edit(|a| {
                    let cut = a.studio.view.playhead_beats;
                    a.split_clip_selected_at(cut)
                });
            }
            3 => {
                self.edit(Self::duplicate_selected);
            }
            20 => {
                self.edit(Self::linked_copy_selected);
            }
            21 => {
                self.edit(Self::make_unique_selected);
            }
            10 => {
                self.copy_selected_clips(false);
            }
            11 => {
                self.copy_selected_clips(true);
            }
            4 => {
                self.edit(Self::reverse_selected);
            }
            12 => {
                self.edit(Self::crossfade_selected);
            }
            5 => {
                if let Some(c) = self.studio.clips.get(i) {
                    self.prompt = Some(Prompt {
                        title: "Rename clip".into(),
                        label: "New clip name:".into(),
                        text: c.name.clone(),
                        target: PromptTarget::RenameClip(i),
                    });
                }
            }
            6 => {
                self.edit(|a| {
                    a.studio.clips.retain(|c| !c.selected);
                    true
                });
            }
            _ => {}
        }
    }

    fn empty_menu_action(&mut self, row: Option<usize>, beat: f64, id: u32) {
        match id {
            12 => self.show_unassigned(),
            1 | 2 => {
                let Some(r) = row else { return };
                let len = crate::studio::LENGTH_VALUES[self.studio.insert_index.min(6)];
                let midi = id == 2;
                self.edit(move |a| {
                    for c in &mut a.studio.clips {
                        c.selected = false;
                    }
                    let nid = a.next_clip_id();
                    a.studio.clips.push(crate::arrangement::ArrClip {
                        id: nid,
                        origin: 0,
                        trim_beats: 0.0,
                        row: r,
                        start: beat,
                        length: len,
                        name: if midi {
                            "MIDI Clip".into()
                        } else {
                            "Audio Clip".into()
                        },
                        wave_seed: (nid % 97) as i32,
                        selected: true,
                        notes: Vec::new(),
                        source: None,
                        pattern: 0,
                        controls: Vec::new(),
                        audio_edit: None,
                    });
                    true
                });
            }
            3 => {
                for c in &mut self.studio.clips {
                    c.selected = true;
                }
            }
            4 => {
                if let Some(row) = row {
                    self.request_audio_import(Some((row, beat)))
                }
            }
            8 => self.place_selected_pattern_here(row, beat),
            9 => self.add_pattern_track(),
            10 => {
                self.paste_clips_at(beat);
            }
            _ => {}
        }
    }

    /// Splits every selected clip containing `cut` (project beats) as one undo step.
    pub fn split_selected_at(&mut self, cut: f64) -> bool {
        self.edit(|a| a.split_clip_selected_at(cut))
    }

    /// Splits every selected clip containing `cut`.
    pub(super) fn split_clip_selected_at(&mut self, cut: f64) -> bool {
        let mut changed = false;
        for i in 0..self.studio.clips.len() {
            if self.studio.clips[i].selected {
                changed |= self.split_clip(i, cut);
            }
        }
        changed
    }

    /// Opens the curve of automation clip `i` in the strip.
    fn edit_automation_clip(&mut self, i: usize) {
        let id = self.studio.clips[i].id;
        self.select_only(i);
        self.studio.strip = None;
        self.open_strip(crate::strip::Shows::Clip(id));
    }

    /// The take group clip `i` belongs to.
    fn clip_takes(&self, i: usize) -> Option<i64> {
        let p = self.manager.as_ref()?.project();
        let id = self.studio.clips[i].id;
        Some(self.studio.song.group_of_clip(p, id)?.id)
    }

    /// Reverses the notes of selected MIDI clips (audio is reversed in the Audio Editor).
    pub(super) fn reverse_selected(&mut self) -> bool {
        let mut changed = false;
        let mut audio_seen = false;
        let mut audio_pending = false;
        for k in 0..self.studio.clips.len() {
            if !self.studio.clips[k].selected {
                continue;
            }
            if self.studio.clips[k].pattern != 0 {
                continue; // a pattern or a curve has no audio to reverse
            }
            if !self.row_is_midi(self.studio.clips[k].row) {
                audio_seen = true;
                // the real, non-destructive segment reversal `commit_audio_reverse` applies (the same one the Audio
                // Editor's own Reverse button uses) — not just a metadata flag; it needs the clip's real duration,
                // which `effective_audio_edit` only has once the file has been decoded at least once.
                if crate::studio::effective_audio_edit(&self.studio, &self.studio.clips[k])
                    .is_some()
                {
                    changed |= self.commit_audio_reverse(k);
                } else if !audio_pending {
                    // ask the host to decode it now (`audio_wave_wanted`/`set_audio_wave` apply the reverse once it
                    // arrives); one clip at a time, matching the single-slot waveform cache this shares with the
                    // Audio Editor.
                    audio_pending = true;
                    self.studio.audioed.pending_reverse = Some(self.studio.clips[k].id);
                }
                continue;
            }
            let c = &mut self.studio.clips[k];
            let len = c.length;
            for n in &mut c.notes {
                n.start = (len - (n.start + n.length)).max(0.0);
            }
            c.notes.sort_by(|a, b| {
                a.start
                    .partial_cmp(&b.start)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            changed = true;
        }
        if !changed {
            self.studio.status_message = if audio_pending {
                "Reading the audio file…".into()
            } else if audio_seen {
                // already reversed via `commit_audio_reverse` above in the common case; this is reached only when
                // every selected audio clip somehow failed to change (e.g. an empty clip with no playable pieces)
                "This clip has no audio to reverse.".into()
            } else {
                "Select a clip to reverse.".into()
            };
        }
        changed
    }

    // ---- clip bar: inline Start / End / Length editors (`ClipPropertiesBar::applyStart/End/Length`) ----

    fn clip_bar_rect() -> Rect {
        Rect::new(
            crate::studio::side_w(),
            88.0,
            crate::studio::vw() - crate::studio::side_w(),
            32.0,
        )
    }

    /// The clip bar's EDITOR button (JUCE `ClipPropertiesBar::editorBtn` -> `onToggleEditor`): the Hide / Show of the
    /// Editor Bar panel.
    pub(super) fn clip_editor_click(&mut self, x: f32, y: f32) -> bool {
        if hit(
            crate::clipbar::editor_button_rect(Self::clip_bar_rect()),
            x,
            y,
        ) {
            self.set_editor_hidden(!self.studio.panel.hidden);
            return true;
        }
        false
    }

    /// A click on the EDITOR button, or on a Start / End / Length box, which opens its text editor (Start needs at
    /// least one selected clip, End and Length exactly one). Returns true if hit.
    pub(super) fn clip_field_click(&mut self, x: f32, y: f32) -> bool {
        if self.clip_editor_click(x, y) {
            return true;
        }
        let n = self.studio.clip_bar.selected_clips;
        let rects = crate::clipbar::field_rects(Self::clip_bar_rect());
        for (i, r) in rects.iter().enumerate() {
            if !hit(*r, x, y) {
                continue;
            }
            let enabled = if i == 0 { n > 0 } else { n == 1 };
            if !enabled {
                return true; // disabled: the click is absorbed
            }
            let text = [
                &self.studio.clip_bar.start,
                &self.studio.clip_bar.end,
                &self.studio.clip_bar.length,
            ][i]
                .clone();
            self.studio.clip_bar.editing = Some(crate::clipbar::FieldEdit {
                field: i,
                text,
                fresh: true,
            });
            return true;
        }
        false
    }

    /// Ends the open editor. A changed text is applied as one undo step (focus loss commits, Escape cancels).
    pub(super) fn finish_clip_edit(&mut self, commit: bool) -> bool {
        let Some(e) = self.studio.clip_bar.editing.take() else {
            return false;
        };
        let current = [
            &self.studio.clip_bar.start,
            &self.studio.clip_bar.end,
            &self.studio.clip_bar.length,
        ][e.field];
        if !commit || e.text == *current {
            return true;
        }
        let sig = self.studio.view.sig_num.max(1);
        let (field, text) = (e.field, e.text);
        self.edit(move |a| a.apply_clip_field(field, &text, sig));
        self.studio.refresh_clip_bar();
        true
    }

    fn apply_clip_field(&mut self, field: usize, text: &str, sig: i32) -> bool {
        let sel: Vec<usize> = (0..self.studio.clips.len())
            .filter(|&i| self.studio.clips[i].selected)
            .collect();
        if sel.is_empty() {
            return false;
        }
        match field {
            0 => {
                let min_start = sel
                    .iter()
                    .map(|&i| self.studio.clips[i].start)
                    .fold(f64::MAX, f64::min);
                let target = crate::studio::parse_time(text, sig, false, min_start).max(0.0);
                let delta = target - min_start;
                for &i in &sel {
                    let c = &mut self.studio.clips[i];
                    c.start = (c.start + delta).max(0.0);
                }
            }
            1 | 2 if sel.len() == 1 => {
                let c = &mut self.studio.clips[sel[0]];
                let len = if field == 1 {
                    crate::studio::parse_time(text, sig, false, c.start + c.length) - c.start
                } else {
                    crate::studio::parse_time(text, sig, true, c.length)
                };
                c.length = len.max(0.125);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn clip_edit_key(&mut self, k: AppKey) -> bool {
        match k {
            AppKey::Enter => {
                self.finish_clip_edit(true);
            }
            AppKey::Escape => {
                self.finish_clip_edit(false);
            }
            AppKey::Backspace => {
                if let Some(e) = self.studio.clip_bar.editing.as_mut() {
                    if e.fresh {
                        e.text.clear();
                        e.fresh = false;
                    } else {
                        e.text.pop();
                    }
                }
            }
            _ => {} // text arrives through `text_input`; shortcuts are not active while a field is edited
        }
        true
    }

    // ---- rename prompt ----

    pub(super) fn prompt_key(&mut self, k: AppKey) -> bool {
        match k {
            AppKey::Backspace => {
                if let Some(p) = self.prompt.as_mut() {
                    p.text.pop();
                }
            }
            AppKey::Escape => self.prompt = None,
            AppKey::Enter => {
                if let Some(p) = self.prompt.take() {
                    self.prompt_commit(p);
                }
            }
            _ => {} // printable characters (including Space) arrive through `text_input`
        }
        true
    }

    /// Typed text (the host passes `Text` events here).
    pub fn text_input(&mut self, ch: char) -> bool {
        if self.render_modal() {
            return self.render_window_text(ch);
        }
        if self.screen == Screen::Dashboard && self.dashboard.sample_search_focus {
            if !ch.is_control() && self.dashboard.sample_search.chars().count() < 40 {
                self.dashboard.sample_search.push(ch);
                self.dashboard.sample_scroll = 0;
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.template_name_focus {
            if !ch.is_control() && self.dashboard.template_name.chars().count() < 40 {
                self.dashboard.template_name.push(ch);
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.theme_name_focus {
            if !ch.is_control() && self.dashboard.theme_name.chars().count() < 40 {
                self.dashboard.theme_name.push(ch);
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.picker_hex_focus {
            if ch.is_ascii_hexdigit() && self.dashboard.picker_hex.chars().count() < 8 {
                self.dashboard.picker_hex.push(ch.to_ascii_uppercase());
            }
            return true;
        }
        if self.screen == Screen::Dashboard && self.dashboard.search_focus {
            if !ch.is_control() && self.dashboard.search.chars().count() < 40 {
                self.dashboard.search.push(ch);
            }
            return true;
        }
        if self.plugin_settings_open() && self.dashboard.plugins.type_char(ch) {
            self.sync_plugins_view();
            return true;
        }
        if self.screen == Screen::Dashboard
            && self.dashboard.page == crate::pluginmgr::PAGE
            && self.dashboard.plugins.type_char(ch)
        {
            return true;
        }
        if self.render_text(ch) {
            return true;
        }
        if self.browser_text(ch) {
            return true;
        }
        if let Some(e) = self.studio.clip_bar.editing.as_mut() {
            if !ch.is_control() && e.text.chars().count() < 24 {
                if e.fresh {
                    e.text.clear();
                    e.fresh = false;
                }
                e.text.push(ch);
            }
            return true;
        }
        if self.insert_edit_text(ch) {
            return true;
        }
        if self.audio_field_text(ch) || self.piano_field_text(ch) {
            return true;
        }
        if let Some(p) = self.prompt.as_mut() {
            if !ch.is_control() && p.text.chars().count() < 60 {
                p.text.push(ch);
            }
            return true;
        }
        false
    }

    pub(super) fn prompt_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let p = self.prompt.as_ref()?;
        let (ok, cancel) = (p.ok_rect(), p.cancel_rect());
        if hit(ok, x, y) {
            let p = self.prompt.take().unwrap();
            self.prompt_commit(p);
        } else if hit(cancel, x, y) {
            self.prompt = None;
        }
        Some(true) // modal: every click is consumed
    }

    fn prompt_commit(&mut self, p: Prompt) {
        match p.target {
            PromptTarget::RenameTrack(row) => {
                let text = p.text.trim().to_string();
                if text.is_empty() {
                    return;
                }
                self.rename_track_typed_or_view(row, text);
            }
            PromptTarget::Tempo(beat) => self.tempo_typed(beat, &p.text),
            PromptTarget::RenameTake { group, take } => {
                self.strip_command(yamaar_edit::manager::ProjectCommand::RenameTake {
                    group,
                    take,
                    name: p.text,
                })
            }
            t @ (PromptTarget::AddMarker(_) | PromptTarget::RenameMarker(_)) => {
                self.marker_named(t, &p.text)
            }
            PromptTarget::ConfirmDiscard(what) => self.do_discard(what),
            PromptTarget::ConfirmReorder(m) => self.confirmed_move(m),
            PromptTarget::ConfirmDeletePattern(id) => {
                self.edit(move |a| a.delete_pattern_with_clips(id));
            }
            PromptTarget::RenamePattern => {
                let text = p.text;
                self.edit(move |a| a.rename_selected_pattern(&text));
            }
            PromptTarget::RenameClip(idx) => {
                let text = p.text.trim().to_string();
                if text.is_empty() {
                    return; // the original keeps the old name for an empty answer
                }
                self.edit(move |a| {
                    if let Some(c) = a.studio.clips.get_mut(idx) {
                        c.name = text;
                    }
                    true
                });
            }
            PromptTarget::RenameProject(path, old_name) => {
                self.commit_rename_project(&path, p.text.trim(), &old_name);
            }
            PromptTarget::DuplicateProject(path, old_name) => {
                self.commit_duplicate_project(&path, p.text.trim(), &old_name);
            }
            PromptTarget::ConfirmDeleteProject(path, name) => {
                self.commit_delete_project(&path, &name);
            }
        }
    }

    /// Pointer moved without a button: hover in an open popup (opens / closes sub menus). Returns true when a repaint is needed.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        // the painter layer (header / toolbar / editor bar / mixer / tracklist / sidebar, ...) has no other way to
        // learn the pointer's position at paint time: it is not part of any widget tree it can get `MouseEnter`
        // events from, so it reads this back out of `StudioState` on every frame (see `StudioState::hover_pos`).
        let moved = self.studio.hover_pos != Some((x, y));
        self.studio.hover_pos = Some((x, y));
        if self.screen == Screen::Dashboard {
            let (sc, ox, oy) = dashboard_surface();
            // under an open question or list nothing of the page lights up
            let covered = self.prompt.is_some() || self.popup.is_some();
            self.dashboard.hover = (!covered).then_some((x / sc - ox, y / sc - oy));
        }
        let was_shown = self.tip_shown;
        let hover = self.audio_hover(x, y) | self.piano_hover(x, y) | moved;
        self.tip_moved(x, y);
        let now_shown = self.tooltip_shown().is_some();
        self.tip_shown = now_shown;
        // repaint when a tip was or is on screen (it may have appeared, gone or been replaced)
        let tip_went = was_shown || now_shown;
        let Some(p) = self.popup.as_mut() else {
            return hover || tip_went;
        };
        let before = p.open_state();
        p.hover_at(x, y);
        before != p.open_state() || tip_went || hover
    }

    /// Open popup menus, parents first (test / accessibility view of `menu_entries` for the sub menu).
    pub fn submenu_entries(&self) -> Vec<(String, bool, Rect)> {
        // the deepest open sub menu
        let mut open = self.popup.as_ref().and_then(|p| p.child.as_deref());
        while let Some(c) = open.and_then(|c| c.child.as_deref()) {
            open = Some(c);
        }
        match open {
            Some(c) => c
                .items
                .iter()
                .zip(c.item_rects())
                .filter(|(i, _)| i.id != 0)
                .map(|(i, r)| (i.text.clone(), i.enabled, r))
                .collect(),
            None => Vec::new(),
        }
    }
}

fn point_in_polygon(pt: (f32, f32), poly: &[(f32, f32)]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > pt.1) != (yj > pt.1) && pt.0 < (xj - xi) * (pt.1 - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub(super) const POPUP_ITEM_H: f32 = 24.0;
const POPUP_SEP_H: f32 = 9.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum PopupKind {
    /// The strip under the tracks: the point or take under the press (-1 / 0 = none) and where the press was.
    Strip {
        what: i64,
        x: f32,
        y: f32,
    },
    /// The strip under the tracks when it lists the clips without a track: for the selected ones.
    Unassigned,
    /// A knob, fader or plug-in parameter (`controls.rs`).
    Control(yamaar_model::fx::AutoTarget),
    /// The header BPM field's right-click menu (`BpmField::showPresets`): 60, 80, 100, 120, 140, 160.
    BpmPresets,
    /// The header SIGNATURE field's right-click menu (`SigField::showPresets`).
    SigPresets,
    /// The menu of an Insert selector (`Target` = the clip or rack channel it sets).
    InsertPick(crate::insert_selector::Target),
    /// "Add effect" menu for an empty slot of a stand-alone Insert `n`.
    InsertFxAdd(i64),
    /// Context menu (Bypass / Remove) of an existing effect of stand-alone Insert `n`, chain position `slot`.
    InsertFxRow(i64, usize),
    /// The side-chain source menu of the effect at position `slot` of Insert `n`.
    InsertKey(i64, usize),
    /// Right-click menu of an Insert strip header (Insert number).
    InsertDelete(i64),
    /// "+ Sends" menu of a stand-alone Insert `n`: add a Return or remove an existing send.
    InsertSendMenu(i64),
    /// Right click on a stand-alone Insert `n`'s fader or pan (Inserts view): "Clear ... automation".
    InsertAutoClear(i64, super::insert_automation::InsertAutoParam),
    Snap,
    Insert,
    /// Context menu of the clip with this index.
    Clip(usize),
    /// Context menu on empty arrangement space: row (if any) and snapped beat.
    Empty {
        row: Option<usize>,
        beat: f64,
    },
    /// Context menu of the track header at this row index.
    Track {
        row: usize,
    },
    /// Context menu of the ruler: the marker under the pointer and the snapped beat.
    Ruler {
        marker: Option<i64>,
        tempo: Option<f64>,
        beat: f64,
    },
    /// Context menu of an automation point.
    AutoPoint {
        row: usize,
        idx: usize,
    },
    /// Context menu of a Browser row.
    BrowserRow(usize),
    /// Insert slot of a Mixer strip: (track row, slot).
    InsertSlot(usize, usize),
    /// "+ Add send" menu of the Sends editor (track row) and a send level's automation menu (track row, send id).
    SendAdd(usize),
    /// The track list's "Add ... track" menu.
    AddTrack,
    SendAuto(usize, i64),
    /// "+ Add Effect" menu of the Device tab: track row.
    DeviceAdd(usize),
    /// Beat Station: "add channel" menu, a channel's context menu and its routing menu.
    RackAdd,
    RackChannel(i64),
    RackRoute(i64),
    /// A pattern chip's context menu (pattern id).
    RackChip(i64),
    /// YamAar Tune menus: key, scale, preset (track row, slot).
    TuneKey(usize, usize),
    TuneScale(usize, usize),
    TunePreset(usize, usize),
    /// Compressor sidechain source menu (track row, slot).
    Sidechain(usize, usize),
    /// Settings page menus: section, theme, computer-keyboard layout.
    SettingsSection,
    SettingsTheme,
    /// The sort and category menus of the Instruments, Effects and Samples pages.
    BrowserSort,
    BrowserCategory,
    SettingsKbLayout,
    SettingsAudioOutput,
    SettingsAudioInput,
    /// The IN selector of a mixer strip (track row).
    TrackInput(usize),
    /// The OUT box of a mixer strip (track row).
    TrackOutput(usize),
    SettingsAudioRate,
    SettingsAudioBuffer,
    SettingsMidiChannel,
    SettingsAutoSave,
    SettingsLanguage,
    /// A combo box of the Render page.
    RenderChoice(crate::render_page::RCtl),
    /// A menu of the in-window menu bar (index into `appmenu::NAMES`).
    Menu(usize),
    /// Right-click menu of the Record button (pre-roll, count-in).
    RecordMenu,
    /// Right-click menu of the Automation Write button (Write / Touch / Latch).
    AutomationMode,
    /// "+ Lane" menu of the MIDI Editor's lane header.
    PianoLane,
    PianoGrid,
    /// Key / scale menu of the MIDI Editor's toolbar.
    PianoKey,
    /// Ghost notes menu.
    PianoGhost,
    /// Insert length menu of the properties row.
    PianoInsert,
    /// Velocity / Chords / Tools / View menu of the MIDI Editor's toolbar.
    PianoMenu,
}

#[derive(Clone)]
pub(super) struct MenuItem {
    /// 0 = separator.
    pub id: u32,
    pub text: String,
    pub enabled: bool,
    /// Ticked item (`ticked` argument of `addItem`).
    pub ticked: bool,
    /// Text colour of a coloured item (`addColouredItem`).
    pub colour: Option<yamaar_gfx::Color>,
    /// Non-empty = a sub menu opening to the right.
    pub sub: Vec<MenuItem>,
    /// The key shown right-aligned beside the text (`shortcutKeyDescription`).
    pub shortcut: String,
}

impl MenuItem {
    pub fn new(id: u32, text: &str) -> MenuItem {
        MenuItem {
            id,
            text: text.into(),
            enabled: true,
            ticked: false,
            colour: None,
            sub: Vec::new(),
            shortcut: String::new(),
        }
    }
    pub fn enabled(id: u32, text: &str, enabled: bool) -> MenuItem {
        MenuItem {
            enabled,
            ..MenuItem::new(id, text)
        }
    }
    pub fn ticked(id: u32, text: &str, enabled: bool, ticked: bool) -> MenuItem {
        MenuItem {
            enabled,
            ticked,
            ..MenuItem::new(id, text)
        }
    }
    pub fn separator() -> MenuItem {
        MenuItem {
            enabled: false,
            ..MenuItem::new(0, "")
        }
    }
    pub fn submenu(text: &str, sub: Vec<MenuItem>) -> MenuItem {
        MenuItem {
            sub,
            ..MenuItem::new(u32::MAX, text)
        }
    }
}

#[derive(Clone)]
pub(super) struct Popup {
    pub kind: PopupKind,
    pub rect: Rect,
    pub items: Vec<MenuItem>,
    pub hover: Option<usize>,
    /// The open sub menu (of the item at `hover`).
    pub child: Option<Box<Popup>>,
    pub child_of: Option<usize>,
}

impl Popup {
    /// `min_w` 0 = size to the longest text (about 7 px per character + padding; no font metrics here).
    pub fn new(
        kind: PopupKind,
        x: f32,
        y: f32,
        min_w: f32,
        items: Vec<MenuItem>,
        hover: Option<usize>,
    ) -> Popup {
        let chars = items
            .iter()
            .map(|i| {
                let key = i.shortcut.chars().count();
                i.text.chars().count() + if key > 0 { key + 3 } else { 0 }
            })
            .max()
            .unwrap_or(0) as f32;
        let w = min_w.max(chars * 7.0 + 40.0);
        let h: f32 = items
            .iter()
            .map(|i| if i.id == 0 { POPUP_SEP_H } else { POPUP_ITEM_H })
            .sum::<f32>()
            + 8.0;
        let x = x.min(crate::studio::vw() - w).max(0.0);
        let y = y.min(crate::studio::vh() - h).max(0.0);
        Popup {
            kind,
            rect: Rect::new(x, y, w, h),
            items,
            hover,
            child: None,
            child_of: None,
        }
    }

    /// Item rectangles in window coordinates.
    pub fn item_rects(&self) -> Vec<Rect> {
        let mut y = self.rect.y + 4.0;
        self.items
            .iter()
            .map(|i| {
                let h = if i.id == 0 { POPUP_SEP_H } else { POPUP_ITEM_H };
                let r = Rect::new(self.rect.x, y, self.rect.w, h);
                y += h;
                r
            })
            .collect()
    }

    pub fn index_at(&self, x: f32, y: f32) -> Option<usize> {
        self.item_rects().iter().position(|r| hit(*r, x, y))
    }

    /// Opens (or closes) the sub menu of the item at index `i` to the right of the item.
    pub fn sync_child(&mut self, i: Option<usize>) {
        self.hover = i;
        let want = i.filter(|&k| self.items[k].enabled && !self.items[k].sub.is_empty());
        match want {
            Some(k) => {
                if self.child.is_none() || self.child_of != Some(k) {
                    let r = self.item_rects()[k];
                    let mut c = Popup::new(
                        self.kind,
                        r.right() - 2.0,
                        r.y - 4.0,
                        0.0,
                        self.items[k].sub.clone(),
                        None,
                    );
                    // flip to the left when it would leave the window
                    if r.right() - 2.0 + c.rect.w > crate::studio::vw() {
                        c = Popup::new(
                            self.kind,
                            r.x - c.rect.w + 2.0,
                            r.y - 4.0,
                            0.0,
                            self.items[k].sub.clone(),
                            None,
                        );
                    }
                    self.child = Some(Box::new(c));
                    self.child_of = Some(k);
                }
            }
            None => {
                self.child = None;
                self.child_of = None;
            }
        }
    }

    pub fn item_at(&self, x: f32, y: f32) -> Option<&MenuItem> {
        self.index_at(x, y).map(|i| &self.items[i])
    }

    /// The point is inside this menu or any sub menu open below it.
    pub fn contains_deep(&self, x: f32, y: f32) -> bool {
        hit(self.rect, x, y) || self.child.as_ref().is_some_and(|c| c.contains_deep(x, y))
    }

    /// The item under the point, the deepest open sub menu first (they are drawn on top).
    pub fn item_at_deep(&self, x: f32, y: f32) -> Option<&MenuItem> {
        match self.child.as_ref().filter(|c| c.contains_deep(x, y)) {
            Some(c) => c.item_at_deep(x, y),
            None => self.item_at(x, y),
        }
    }

    /// A click on an item that has a sub menu opens it (in the menu the click is in).
    pub fn open_sub_at(&mut self, x: f32, y: f32) {
        match self.child.as_mut().filter(|c| c.contains_deep(x, y)) {
            Some(c) => c.open_sub_at(x, y),
            None => {
                let k = self.index_at(x, y);
                self.sync_child(k);
            }
        }
    }

    /// Pointer move: hover in the menu under the pointer; opens and closes sub menus.
    pub fn hover_at(&mut self, x: f32, y: f32) {
        if let Some(c) = self.child.as_mut().filter(|c| c.contains_deep(x, y)) {
            c.hover_at(x, y);
            return;
        }
        let h = self
            .index_at(x, y)
            .filter(|&i| self.items[i].enabled && self.items[i].id != 0);
        if h.is_some() || hit(self.rect, x, y) {
            self.sync_child(h);
        }
        if let Some(c) = self.child.as_mut() {
            c.hover = None;
            if let Some(g) = c.child.as_mut() {
                g.hover = None;
            }
        }
    }

    /// Hover and open-sub-menu state of every level (to tell whether a move needs a repaint).
    pub fn open_state(&self) -> Vec<(Option<usize>, Option<usize>)> {
        let mut out = vec![(self.hover, self.child_of)];
        if let Some(c) = &self.child {
            out.extend(c.open_state());
        }
        out
    }
}

#[derive(Clone)]
pub(super) enum PromptTarget {
    /// Index into the clip list (clip ids are 0 for clips that have no project clip yet).
    RenameClip(usize),
    /// Row index of the track.
    RenameTrack(usize),
    RenamePattern,
    /// A new arrangement marker at this beat, and the marker (id) being renamed.
    AddMarker(f64),
    /// The tempo from this beat on.
    Tempo(f64),
    RenameTake {
        group: i64,
        take: i64,
    },
    RenameMarker(i64),
    /// A yes / no question (no text field): delete the pattern with this id and its clips.
    ConfirmDeletePattern(i64),
    /// Unsaved changes would be lost: OK carries on with this.
    ConfirmDiscard(Discard),
    /// The Projects page's "Rename Project..." (the path of the saved project being renamed, then its current name).
    RenameProject(String, String),
    /// The Projects page's "Duplicate Project..." (the path of the saved project being copied, then its name).
    DuplicateProject(String, String),
    /// A yes / no question (no text field): the Projects page's "Delete Project..." (the path to delete, then its name).
    ConfirmDeleteProject(String, String),
    /// A yes / no question: move a plug-in while the song plays, which will be heard.
    ConfirmReorder(super::reorder_ui::Move),
}

/// What a "discard the unsaved changes?" question is guarding.
#[derive(Clone, Debug, PartialEq)]
pub enum Discard {
    /// A new project from the named template (from the menu or the Dashboard).
    NewProject(String, bool),
    /// Open the named project file (from the Dashboard's recent list or Continue).
    OpenFile(String),
    /// A new project from a template with the Dashboard template page's settings.
    NewFromTemplate(crate::browser::TemplateSettings),
    Quit,
}

/// A small modal text prompt (the original's `promptText`).
#[derive(Clone)]
pub(super) struct Prompt {
    pub title: String,
    pub label: String,
    pub text: String,
    pub target: PromptTarget,
}

impl Prompt {
    /// A question that is answered with OK / Cancel and has no text field.
    pub fn is_confirm(&self) -> bool {
        matches!(
            self.target,
            PromptTarget::ConfirmDeletePattern(_)
                | PromptTarget::ConfirmDiscard(_)
                | PromptTarget::ConfirmDeleteProject(_, _)
                | PromptTarget::ConfirmReorder(_)
        )
    }
    pub fn rect(&self) -> Rect {
        Rect::new(
            (crate::studio::vw() - 400.0) * 0.5,
            (crate::studio::vh() - 170.0) * 0.5 - 40.0,
            400.0,
            170.0,
        )
    }
    pub fn field_rect(&self) -> Rect {
        let r = self.rect();
        Rect::new(r.x + 20.0, r.y + 78.0, r.w - 40.0, 28.0)
    }
    pub fn ok_rect(&self) -> Rect {
        let r = self.rect();
        Rect::new(
            r.right() - 20.0 - 90.0 - 8.0 - 90.0,
            r.bottom() - 20.0 - 30.0,
            90.0,
            30.0,
        )
    }
    pub fn cancel_rect(&self) -> Rect {
        let r = self.rect();
        Rect::new(
            r.right() - 20.0 - 90.0,
            r.bottom() - 20.0 - 30.0,
            90.0,
            30.0,
        )
    }
}

/// Paints a popup menu (and its open sub menu) in window coordinates.
pub(super) fn draw_popup(
    c: &mut yamaar_gfx::Canvas,
    p: &crate::palette::Palette,
    f: &crate::lcd::UiFonts,
    pop: &Popup,
) {
    use crate::lcd::{draw_text, Justify};
    c.save();
    c.translate(pop.rect.x, pop.rect.y);
    crate::lookandfeel::draw_popup_menu_background(c, p, pop.rect.w, pop.rect.h);
    c.restore();
    for (i, (r, it)) in pop.item_rects().into_iter().zip(&pop.items).enumerate() {
        if it.id == 0 {
            c.fill_rect(
                Rect::new(r.x + 8.0, (r.y + r.h * 0.5).floor(), r.w - 16.0, 1.0),
                p.line(),
            );
            continue;
        }
        let hovered = pop.hover == Some(i);
        match it.colour {
            Some(col) => {
                if hovered {
                    let row = Rect::new(r.x + 4.0, r.y + 1.0, r.w - 8.0, r.h - 2.0);
                    c.fill_rounded_rect(
                        row,
                        crate::palette::radius::CONTROL,
                        p.accent.with_alpha_f(0.24),
                    );
                }
                draw_text(
                    c,
                    &f.regular,
                    &it.text,
                    Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h),
                    13.0,
                    Justify::Left,
                    if it.enabled {
                        col
                    } else {
                        col.with_alpha_f(0.5)
                    },
                );
            }
            None => {
                crate::lookandfeel::draw_popup_menu_item(c, p, f, r, &it.text, hovered, it.enabled)
            }
        }
        let ink = if it.enabled { p.text } else { p.text_dim };
        if it.ticked {
            let mut path = yamaar_gfx::Path::new();
            path.move_to(r.x + 3.5, r.y + r.h * 0.5);
            path.line_to(r.x + 6.0, r.y + r.h * 0.5 + 3.0);
            path.line_to(r.x + 10.5, r.y + r.h * 0.5 - 3.5);
            c.stroke_path(&path, 1.5, ink);
        }
        if !it.shortcut.is_empty() {
            draw_text(
                c,
                &f.regular,
                &it.shortcut,
                Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h),
                12.0,
                Justify::Right,
                p.text_dim,
            );
        }
        if !it.sub.is_empty() {
            let mut path = yamaar_gfx::Path::new();
            let (ax, ay) = (r.right() - 12.0, r.y + r.h * 0.5);
            path.move_to(ax, ay - 4.0);
            path.line_to(ax + 4.0, ay);
            path.line_to(ax, ay + 4.0);
            c.stroke_path(&path, 1.4, ink);
        }
    }
    if let Some(ch) = &pop.child {
        draw_popup(c, p, f, ch);
    }
}
