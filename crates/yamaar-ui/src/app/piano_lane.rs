//! The MIDI Editor's lane chips (`PianoRollView::LaneHeader`): a click picks the lane; "+ Lane" opens the menu of the other
//! controllers. A press in a controller lane (not the Velocity lane) adds an event or picks one, a drag moves it (beat snapped
//! to the grid, value from the height), Delete removes the picked one. Each gesture is one undo step.

use super::arr::{MenuItem, Popup, PopupKind};
use super::piano_edit::PianoDrag;
use super::*;
use crate::arrangement::ControlPoint;
use crate::lcd::UiFonts;
use crate::pianoroll::EditTarget;
use crate::pianoroll_lane as pl;

const VOLUME: u32 = 1;
const PAN: u32 = 2;
const PRESSURE: u32 = 3;
const POLY: u32 = 4;
/// "Other CC" entries are `CC_BASE + number`.
const CC_BASE: u32 = 100;

impl StudioApp {
    /// A press on the lane header while the MIDI Editor tab is open. Needs the fonts (chip widths follow the text).
    pub fn piano_lane_down(&mut self, x: f32, y: f32, f: &UiFonts) -> bool {
        if self.screen != Screen::Studio
            || matches!(
                crate::studio::editor_target(&self.studio),
                Some(crate::pianoroll::EditTarget::Pattern { .. })
            )
            || self.studio.open_page != 2
            || self.popup.is_some()
            || self.prompt.is_some()
        {
            return false;
        }
        let zone = crate::studio::lower_zone_rect();
        let header = crate::pianoroll::lane_header_rect(zone);
        if !hit(header, x, y) {
            return false;
        }
        self.release_abandoned_drag();
        let lane = self.piano_lane_state();
        let chips = pl::chips(&lane);
        let rects = pl::chip_rects(f, &chips, Rect::new(0.0, 0.0, header.w, header.h));
        for (chip, r) in chips.iter().zip(rects) {
            if !hit(Rect::new(header.x + r.x, header.y, r.w, header.h), x, y) {
                continue;
            }
            if chip.kind == pl::ADD {
                self.open_lane_menu(header.x + r.x, header.y);
            } else {
                self.studio.piano_lane = (chip.kind, chip.number);
            }
            return true;
        }
        true // the header is the lane's own area
    }

    fn piano_lane_state(&self) -> pl::LaneState {
        pl::LaneState {
            kind: self.studio.piano_lane.0,
            number: self.studio.piano_lane.1,
            custom: self.studio.piano_custom,
            controls: Vec::new(),
        }
    }

    /// `LaneHeader::showAddMenu` (without "Hide the lane": the View menu that brings it back is not ported).
    fn open_lane_menu(&mut self, x: f32, y: f32) {
        let banks = (0..8u32)
            .map(|b| {
                let items = (b * 16..b * 16 + 16)
                    .map(|n| MenuItem::new(CC_BASE + n, &pl::control_name(pl::CC, i64::from(n))))
                    .collect();
                MenuItem::submenu(&format!("CC {} - {}", b * 16, b * 16 + 15), items)
            })
            .collect();
        let items = vec![
            MenuItem::new(VOLUME, "Volume (CC7)"),
            MenuItem::new(PAN, "Pan (CC10)"),
            MenuItem::new(PRESSURE, "Channel Pressure (aftertouch)"),
            MenuItem::new(POLY, "Poly Pressure of the selected note's pitch"),
            MenuItem::submenu("Other CC", banks),
        ];
        self.popup = Some(Popup::new(PopupKind::PianoLane, x, y, 0.0, items, None));
    }

    pub(super) fn piano_lane_action(&mut self, id: u32) {
        let (kind, number) = match id {
            VOLUME => (pl::CC, 7),
            PAN => (pl::CC, 10),
            PRESSURE => (pl::CHANNEL_PRESSURE, 0),
            // no note is selected in this editor yet: the original then uses middle C
            POLY => (pl::POLY_PRESSURE, 60),
            n if n >= CC_BASE => (pl::CC, i64::from(n - CC_BASE)),
            _ => return,
        };
        self.studio.piano_custom = Some((kind, number));
        self.studio.piano_lane = (kind, number);
    }

    /// The lane's drawing area for the editor zone `zone`.
    fn ctl_lane_rect(&self, zone: Rect) -> Rect {
        let header = crate::pianoroll::lane_header_rect(zone);
        let geo = crate::pianoroll::editor_geometry(zone);
        Rect::new(
            geo.grid.x,
            header.y + crate::pianoroll::LANE_HEADER_H,
            geo.grid.w,
            crate::pianoroll::LANE_H,
        )
    }

    /// The clip whose events the lane edits (a pattern's channel has none).
    fn ctl_clip(&mut self) -> Option<usize> {
        match self.piano_target() {
            Some(EditTarget::Clip(i)) if i < self.studio.clips.len() => Some(i),
            _ => None,
        }
    }

    fn ctl_in_lane(e: &ControlPoint, kind: i64, number: i64) -> bool {
        pl::same_lane(
            &pl::EdControl {
                kind: e.kind,
                number: e.number,
                beat: e.beat,
                value: e.value,
                selected: false,
            },
            kind,
            number,
        )
    }

    /// A press in a controller lane. True when the press was in the lane area of a controller lane (the Velocity lane is not
    /// handled here).
    pub(super) fn piano_ctl_press(&mut self, zone: Rect, x: f32, y: f32) -> bool {
        let (kind, number) = self.studio.piano_lane;
        let r = self.ctl_lane_rect(zone);
        if kind < 0 || !hit(r, x, y) {
            return false;
        }
        let Some(ci) = self.ctl_clip() else {
            return true;
        };
        let (ppb, scroll) = (self.studio.piano.ppb, self.studio.piano.scroll_x);
        let px = |b: f64| r.x + (b * ppb) as f32 - scroll;
        let py = |v: i64| y_of(r, kind, v);
        let near = self.studio.clips[ci]
            .controls
            .iter()
            .filter(|e| Self::ctl_in_lane(e, kind, number))
            .find(|e| (px(e.beat) - x).abs() <= 6.0 && (py(e.value) - y).abs() <= 6.0)
            .map(|e| e.id);
        if let Some(id) = near {
            self.studio.piano_ctl_sel = Some(id);
            self.drag = Some(Drag::Piano(PianoDrag::Ctl { id }));
            return true;
        }
        let clip_len = self.piano_span(EditTarget::Clip(ci)).1;
        let beat = self
            .studio
            .piano
            .snap(f64::from(x - r.x + scroll) / ppb)
            .clamp(0.0, clip_len);
        let value = pl::y_to_value(r, kind, y);
        let clip = &mut self.studio.clips[ci];
        // an event already at this beat in this lane takes the new value
        let id = match clip
            .controls
            .iter_mut()
            .find(|e| Self::ctl_in_lane(e, kind, number) && (e.beat - beat).abs() < 1e-9)
        {
            Some(e) => {
                e.value = value;
                e.id
            }
            None => {
                let id = clip.controls.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                clip.controls.push(ControlPoint {
                    id,
                    kind,
                    number: if kind == pl::CC || kind == pl::POLY_PRESSURE {
                        number
                    } else {
                        0
                    },
                    beat,
                    value,
                });
                id
            }
        };
        self.piano_ctl_sort();
        self.studio.piano_ctl_sel = Some(id);
        self.drag = Some(Drag::Piano(PianoDrag::Ctl { id }));
        true
    }

    /// The picked event follows the pointer.
    pub(super) fn piano_ctl_drag(&mut self, id: i64, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone() else {
            return false;
        };
        let kind = self.studio.piano_lane.0;
        let r = self.ctl_lane_rect(zone);
        let Some(ci) = self.ctl_clip() else {
            return false;
        };
        let (ppb, scroll) = (self.studio.piano.ppb, self.studio.piano.scroll_x);
        let clip_len = self.piano_span(EditTarget::Clip(ci)).1;
        let beat = self
            .studio
            .piano
            .snap(f64::from(x - r.x + scroll) / ppb)
            .clamp(0.0, clip_len);
        let value = pl::y_to_value(r, kind, y);
        if let Some(e) = self.studio.clips[ci]
            .controls
            .iter_mut()
            .find(|e| e.id == id)
        {
            e.beat = beat;
            e.value = value;
        }
        true
    }

    /// Keeps the clip's events in time order (stable, so events at one beat keep their order).
    pub(super) fn piano_ctl_sort(&mut self) {
        if let Some(ci) = self.ctl_clip() {
            self.studio.clips[ci].controls.sort_by(|a, b| {
                a.beat
                    .partial_cmp(&b.beat)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
    }

    /// Delete in a controller lane removes the picked event. True when there was one.
    pub(super) fn piano_ctl_delete(&mut self) -> bool {
        if self.studio.piano_lane.0 < 0 {
            return false;
        }
        let Some(id) = self.studio.piano_ctl_sel else {
            return false;
        };
        let Some(ci) = self.ctl_clip() else {
            return false;
        };
        let before = self.studio.clips[ci].controls.len();
        self.studio.clips[ci].controls.retain(|e| e.id != id);
        self.studio.piano_ctl_sel = None;
        self.studio.clips[ci].controls.len() != before
    }
}

fn y_of(r: Rect, kind: i64, v: i64) -> f32 {
    pl::value_to_y(r, kind, v as f64)
}
