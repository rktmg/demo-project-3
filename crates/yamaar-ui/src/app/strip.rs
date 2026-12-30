//! The strip under the tracks (see `crate::strip`): the mouse on a curve and on the takes. The project is changed when a gesture ends,
//! by one typed command, so every gesture is one undo step.

use super::arr::{MenuItem, Popup, PopupKind, Prompt, PromptTarget};
use super::*;
use crate::strip::{self, Shows, Strip, StripRects};
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::autoclip;
use yamaar_model::fx::{self, AutoPoint, AutoTarget, Curve};
use yamaar_model::ids::ClipId;

/// A gesture in the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum StripDrag {
    /// Point of the curve; `moved` past the click slop.
    Point {
        index: usize,
        x0: f32,
        y0: f32,
        moved: bool,
    },
    /// A part of a take: the take and the beat of the press.
    Take {
        take: i64,
        from: f64,
        x0: f32,
        moved: bool,
    },
    /// Clips without a track (the selected ones like the one pressed) on their way to a track: the clip under the pointer and how far
    /// into it the press was, in beats.
    Loose {
        clip: i64,
        grab: f64,
        x0: f32,
        y0: f32,
        moved: bool,
    },
}

const ADD: u32 = 1;
const DELETE: u32 = 2;
const LINEAR: u32 = 3;
const SMOOTH: u32 = 4;
const HOLD: u32 = 5;
const CLEAR: u32 = 6;
const TO_CLIP: u32 = 7;
const CLOSE: u32 = 8;
const EVERYWHERE: u32 = 11;
const RENAME: u32 = 12;
const DELETE_TAKE: u32 = 13;
const FLATTEN: u32 = 14;
/// "Other automation": this + the position in `automated`.
const OTHER: u32 = 100;
const OTHERS_SHOWN: usize = 40;

fn near(a: (f32, f32), x: f32, y: f32) -> bool {
    (a.0 - x).abs() <= 7.0 && (a.1 - y).abs() <= 7.0
}

impl StudioApp {
    pub(super) fn strip_rects(&self) -> Option<StripRects> {
        if !self.studio.panel.arrangement_visible() {
            return None;
        }
        self.studio.strip_rects()
    }

    /// Opens the strip on something of the project; the same again closes it.
    pub(super) fn open_strip(&mut self, shows: Shows) {
        if self.studio.strip.as_ref().is_some_and(|s| s.shows == shows) {
            self.studio.strip = None;
            return;
        }
        self.studio.strip = Some(Strip::new(shows, String::new()));
        self.refresh_strip();
    }

    /// Shows take group `group` under the tracks (after a recording over audio).
    pub fn show_takes(&mut self, group: i64) {
        self.studio.strip = None;
        self.open_strip(Shows::Takes(group));
    }

    /// Reads what the strip shows from the project again. It closes when that is gone.
    pub(super) fn refresh_strip(&mut self) {
        let Some(mut s) = self.studio.strip.take() else {
            return;
        };
        let Some(p) = self.manager.as_ref().map(|m| m.project()) else {
            return;
        };
        match s.shows {
            Shows::Lane(t) => {
                let Some(points) = fx::lane_full(p, t) else {
                    return;
                };
                s.points = points;
                s.title = self.control_name(t);
            }
            Shows::Clip(id) => {
                let clip = p.clips.iter().find(|c| c.id == id);
                let Some(c) = clip.filter(|c| c.kind == yamaar_model::ClipKind::Automation) else {
                    return;
                };
                let zero = c.start - autoclip::offset_of(c);
                s.points = autoclip::points_of(c);
                for q in &mut s.points {
                    q.beat += zero;
                }
                s.range = Some((c.start, c.start + c.length));
                s.title = match autoclip::target_of(c) {
                    Some(t) if fx::lane_points(p, t).is_some() => self.control_name(t),
                    _ => format!("{} (the control was deleted)", c.name),
                };
            }
            Shows::Takes(id) => {
                let Some(g) = strip::group(&self.studio, id) else {
                    return;
                };
                let name = p.track(g.track).map_or("", |t| t.name.as_str());
                s.title = format!("{name} - takes");
                s.first = s
                    .first
                    .min(g.takes.len().saturating_sub(strip::TAKES_SHOWN));
            }
            Shows::Unassigned => {
                let n = self.studio.song.unassigned.len();
                if n == 0 {
                    return;
                }
                s.title = format!("Unassigned clips ({n})");
                let rows = strip::loose_rows(&self.studio).len();
                s.first = s.first.min(rows.saturating_sub(strip::LOOSE_SHOWN));
            }
        }
        s.selected = s.selected.filter(|i| *i < s.points.len());
        self.studio.strip = Some(s);
    }

    fn strip_point_at(&self, r: &StripRects, x: f32, y: f32) -> Option<usize> {
        let s = self.studio.strip.as_ref()?;
        let on = |p: &AutoPoint| near(strip::point_pos(r.body, &self.studio.view, p), x, y);
        s.points.iter().rposition(on)
    }

    fn strip_beat(&self, r: &StripRects, x: f32) -> f64 {
        let v = &self.studio.view;
        ((f64::from(x - r.body.x) + v.scroll_x) / v.ppb).max(0.0)
    }

    /// The take whose row is at `y`.
    fn take_at(&self, r: &StripRects, y: f32) -> Option<i64> {
        let s = self.studio.strip.as_ref()?;
        let Shows::Takes(id) = s.shows else {
            return None;
        };
        let g = strip::group(&self.studio, id)?;
        let shown = g.takes.iter().skip(s.first).enumerate();
        let mut at = shown.filter(|(k, _)| {
            let row = strip::take_row(r, *k);
            y >= row.y && y < row.bottom().min(r.all.bottom())
        });
        at.next().map(|(_, t)| t.id)
    }

    /// A press in the strip. True when it was in it.
    pub(super) fn strip_click(&mut self, x: f32, y: f32) -> bool {
        let Some(r) = self.strip_rects().filter(|r| hit(r.all, x, y)) else {
            return false;
        };
        if hit(r.close, x, y) {
            self.studio.strip = None;
            return true;
        }
        if self.strip_shows_unassigned() {
            self.loose_click(&r, x, y);
            return true;
        }
        if x < r.body.x {
            return true;
        }
        if let Some(take) = self.take_at(&r, y) {
            let from = self.strip_beat(&r, x);
            let (x0, moved) = (x, false);
            self.drag = Some(Drag::Strip(StripDrag::Take {
                take,
                from,
                x0,
                moved,
            }));
            return true;
        }
        let at = self.strip_point_at(&r, x, y);
        if let Some(s) = self.studio.strip.as_mut() {
            s.selected = at;
        }
        self.studio.selected_auto = None;
        if let Some(index) = at {
            let (x0, y0, moved) = (x, y, false);
            self.drag = Some(Drag::Strip(StripDrag::Point {
                index,
                x0,
                y0,
                moved,
            }));
        }
        true
    }

    pub(super) fn strip_shows_unassigned(&self) -> bool {
        let s = self.studio.strip.as_ref();
        s.is_some_and(|s| s.shows == Shows::Unassigned)
    }

    pub(super) fn strip_drag(&mut self, d: StripDrag, x: f32, y: f32) -> bool {
        if let StripDrag::Loose { .. } = d {
            return self.loose_drag(d, x, y);
        }
        let Some(r) = self.strip_rects() else {
            self.drag = None;
            return false;
        };
        let to = self.studio.snap(self.strip_beat(&r, x)).max(0.0);
        match d {
            StripDrag::Point {
                index,
                x0,
                y0,
                moved,
            } => {
                if !moved && (x - x0).abs().max((y - y0).abs()) < 3.0 {
                    return false;
                }
                let moved = true;
                self.drag = Some(Drag::Strip(StripDrag::Point {
                    index,
                    x0,
                    y0,
                    moved,
                }));
                let t = strip::target(&self.studio);
                let sig = self.studio.view.sig_num;
                let Some(s) = self
                    .studio
                    .strip
                    .as_mut()
                    .filter(|s| index < s.points.len())
                else {
                    return false;
                };
                let zero = s.points[0].beat.min(s.range.map_or(0.0, |r| r.0));
                let lo = index
                    .checked_sub(1)
                    .map_or(zero.min(0.0), |i| s.points[i].beat + 0.01);
                let hi = s
                    .points
                    .get(index + 1)
                    .map_or(f64::INFINITY, |n| n.beat - 0.01);
                let value = strip::value_of(r.body, y);
                let q = &mut s.points[index];
                (q.beat, q.value) = (to.max(lo).min(hi.max(lo)), value);
                let at = crate::studio::fmt_time(q.beat, sig, false);
                let text = format!("{} {} at {at}", s.title, strip::value_text(t, value));
                self.studio.status_message = text;
            }
            StripDrag::Take {
                take,
                from,
                x0,
                moved,
            } => {
                if !moved && (x - x0).abs() < 4.0 {
                    return false;
                }
                let moved = true;
                self.drag = Some(Drag::Strip(StripDrag::Take {
                    take,
                    from,
                    x0,
                    moved,
                }));
                let start = self.studio.snap(from);
                if let Some(s) = self.studio.strip.as_mut() {
                    s.choosing = Some((take, start.min(to), start.max(to)));
                }
            }
            StripDrag::Loose { .. } => {}
        }
        true
    }

    pub(super) fn strip_release(&mut self, d: StripDrag, at: Option<(f32, f32)>) {
        match d {
            StripDrag::Point { moved, .. } => {
                if moved {
                    self.commit_curve();
                }
            }
            StripDrag::Take { take, .. } => {
                let part = self.studio.strip.as_mut().and_then(|s| s.choosing.take());
                if let Some((_, from, to)) = part.filter(|(_, a, b)| b > a) {
                    self.choose_take(take, from, to);
                }
            }
            StripDrag::Loose { .. } => self.loose_drop(d, at),
        }
    }

    /// The curve of the strip becomes the curve of the project; when it is refused the strip shows the project's again.
    fn commit_curve(&mut self) {
        let Some(s) = self.studio.strip.as_ref() else {
            return;
        };
        let mut points = s.points.clone();
        let c = match s.shows {
            Shows::Lane(target) => C::SetAutomation { target, points },
            Shows::Clip(id) => {
                let p = self.manager.as_ref().map(|m| m.project());
                let Some(c) = p.and_then(|p| p.clips.iter().find(|c| c.id == id)) else {
                    return;
                };
                let zero = c.start - autoclip::offset_of(c);
                for q in &mut points {
                    q.beat = (q.beat - zero).max(0.0);
                }
                let clip = ClipId::new(id);
                C::SetAutomationClip { clip, points }
            }
            Shows::Takes(_) | Shows::Unassigned => return,
        };
        self.strip_command(c);
    }

    pub(super) fn strip_command(&mut self, c: C) {
        if let Err(e) = self.apply_command(c) {
            self.studio.status_message = e.to_string();
            self.refresh_strip();
        }
    }

    fn choose_take(&mut self, take: i64, from: f64, to: f64) {
        let Some(Shows::Takes(group)) = self.studio.strip.as_ref().map(|s| s.shows) else {
            return;
        };
        let name = strip::group(&self.studio, group)
            .and_then(|g| g.takes.iter().find(|t| t.id == take))
            .map_or(String::new(), |t| t.name.clone());
        self.studio.status_message = format!("\"{name}\" plays here now.");
        self.strip_command(C::ChooseTake {
            group,
            take,
            from,
            to,
        });
    }

    fn add_strip_point(&mut self, beat: f64, value: f64) {
        let Some(s) = self.studio.strip.as_mut() else {
            return;
        };
        if let Some(q) = s.points.iter_mut().find(|q| (q.beat - beat).abs() < 1e-6) {
            q.value = value;
        } else {
            let at = s.points.partition_point(|q| q.beat < beat);
            // the new point goes on with the shape of the piece it stands in
            let before = at.checked_sub(1).and_then(|i| s.points[i].curve);
            let curve = Some(before.unwrap_or(Curve::Linear));
            s.points.insert(at, AutoPoint { beat, value, curve });
            s.selected = Some(at);
        }
        self.commit_curve();
    }

    pub(super) fn strip_double_click(&mut self, x: f32, y: f32) -> bool {
        let Some(r) = self.strip_rects().filter(|r| hit(r.all, x, y)) else {
            return false;
        };
        self.drag = None;
        if self.strip_shows_unassigned() {
            self.loose_double_click(&r, x, y);
            return true;
        }
        if x < r.body.x {
            return true;
        }
        if let Some(take) = self.take_at(&r, y) {
            self.choose_take(take, 0.0, f64::from(u32::MAX));
        } else if self.strip_point_at(&r, x, y).is_none() {
            let beat = self.studio.snap(self.strip_beat(&r, x)).max(0.0);
            self.add_strip_point(beat, strip::value_of(r.body, y));
        }
        true
    }

    /// Delete / Backspace while a point of the strip is selected.
    pub(super) fn delete_strip_point(&mut self) -> bool {
        let Some(s) = self.studio.strip.as_mut() else {
            return false;
        };
        let Some(i) = s.selected.take().filter(|i| *i < s.points.len()) else {
            return false;
        };
        if s.points.len() == 1 && matches!(s.shows, Shows::Clip(_)) {
            self.studio.status_message = "An automation clip needs at least one point.".into();
            return true;
        }
        s.points.remove(i);
        self.commit_curve();
        true
    }

    pub(super) fn strip_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let Some(r) = self.strip_rects().filter(|r| hit(r.all, x, y)) else {
            return false;
        };
        let _ = r;
        let most = match self.studio.strip.as_ref().map(|s| s.shows) {
            Some(Shows::Takes(id)) => {
                let n = strip::group(&self.studio, id).map_or(0, |g| g.takes.len());
                n.saturating_sub(strip::TAKES_SHOWN)
            }
            Some(Shows::Unassigned) => {
                let n = strip::loose_rows(&self.studio).len();
                n.saturating_sub(strip::LOOSE_SHOWN)
            }
            _ => return false, // over a curve the wheel moves the arrangement, as over a track
        };
        if most == 0 || dy == 0.0 {
            return false;
        }
        if let Some(s) = self.studio.strip.as_mut() {
            s.first = if dy > 0.0 {
                (s.first + 1).min(most)
            } else {
                s.first.saturating_sub(1)
            };
        }
        true
    }

    /// Everything of the project that is automated: the lanes, then the clips.
    pub(super) fn automated(&self) -> Vec<Shows> {
        let Some(p) = self.manager.as_ref().map(|m| m.project()) else {
            return Vec::new();
        };
        let lanes = autoclip::automated(p).into_iter().map(Shows::Lane);
        let clips = p.clips.iter().filter(|c| autoclip::target_of(c).is_some());
        lanes.chain(clips.map(|c| Shows::Clip(c.id))).collect()
    }

    fn shows_name(&self, s: Shows) -> String {
        match s {
            Shows::Lane(t) => self.control_name(t),
            Shows::Clip(id) => {
                let c = self.studio.clips.iter().find(|c| c.id == id);
                let sig = f64::from(self.studio.view.sig_num.max(1));
                c.map_or(String::new(), |c| {
                    let bar = (c.start / sig).floor() as i64 + 1;
                    format!("{} (clip at bar {bar})", c.name)
                })
            }
            Shows::Takes(_) => "Takes".into(),
            Shows::Unassigned => "Unassigned clips".into(),
        }
    }

    pub(super) fn strip_context_click(&mut self, x: f32, y: f32) -> bool {
        let Some(r) = self.strip_rects().filter(|r| hit(r.all, x, y)) else {
            return false;
        };
        if self.strip_shows_unassigned() {
            self.loose_context_click(&r, x, y);
            return true;
        }
        let Some(s) = self.studio.strip.as_ref() else {
            return false;
        };
        let mut items = Vec::new();
        let what;
        if let Shows::Takes(id) = s.shows {
            let take = self.take_at(&r, y);
            let several = strip::group(&self.studio, id).is_some_and(|g| g.takes.len() > 1);
            what = take.unwrap_or(0);
            items.extend([
                MenuItem::enabled(EVERYWHERE, "Play this take everywhere", take.is_some()),
                MenuItem::enabled(RENAME, "Rename take...", take.is_some()),
                MenuItem::enabled(DELETE_TAKE, "Delete take", take.is_some() && several),
                MenuItem::separator(),
                MenuItem::new(FLATTEN, "Keep what is chosen, forget the other takes"),
            ]);
        } else {
            let at = self.strip_point_at(&r, x, y);
            let beat = self.strip_beat(&r, x);
            // the shape belongs to the piece under the pointer: it is kept with the point the piece starts at
            let piece = at.or_else(|| s.points.partition_point(|q| q.beat <= beat).checked_sub(1));
            let now = piece.and_then(|i| s.points[i].curve);
            let lane = matches!(s.shows, Shows::Lane(_));
            what = piece.map_or(-1, |i| i as i64);
            let shape =
                |id, text: &str, c| MenuItem::ticked(id, text, piece.is_some(), now == Some(c));
            items.push(match at {
                Some(_) => MenuItem::enabled(DELETE, "Delete point", lane || s.points.len() > 1),
                None => MenuItem::enabled(ADD, "Add point here", x >= r.body.x),
            });
            items.extend([
                MenuItem::separator(),
                shape(LINEAR, "Straight line from here", Curve::Linear),
                shape(SMOOTH, "Smooth curve from here", Curve::Smooth),
                shape(HOLD, "Hold, then jump", Curve::Hold),
            ]);
            if lane {
                let any = !s.points.is_empty();
                items.extend([
                    MenuItem::separator(),
                    MenuItem::enabled(TO_CLIP, "Turn into an automation clip", any),
                    MenuItem::enabled(CLEAR, "Clear this automation", any),
                ]);
            }
            let others: Vec<MenuItem> = self
                .automated()
                .into_iter()
                .take(OTHERS_SHOWN)
                .enumerate()
                .map(|(i, o)| {
                    let on = o == s.shows;
                    MenuItem::ticked(OTHER + i as u32, &self.shows_name(o), true, on)
                })
                .collect();
            if !others.is_empty() {
                items.push(MenuItem::submenu("Show other automation", others));
            }
        }
        items.extend([MenuItem::separator(), MenuItem::new(CLOSE, "Close")]);
        let kind = PopupKind::Strip { what, x, y };
        self.popup = Some(Popup::new(kind, x, y, 0.0, items, None));
        true
    }

    pub(super) fn strip_menu_action(&mut self, what: i64, (x, y): (f32, f32), id: u32) {
        let Some(s) = self.studio.strip.as_ref() else {
            return;
        };
        let shows = s.shows;
        let point = usize::try_from(what).ok().filter(|i| *i < s.points.len());
        match (id, shows) {
            (ADD, _) => {
                if let Some(r) = self.strip_rects() {
                    let beat = self.studio.snap(self.strip_beat(&r, x)).max(0.0);
                    self.add_strip_point(beat, strip::value_of(r.body, y));
                }
            }
            (DELETE, _) => {
                if let Some(s) = self.studio.strip.as_mut() {
                    s.selected = point;
                }
                self.delete_strip_point();
            }
            (LINEAR | SMOOTH | HOLD, _) => {
                let curve = match id {
                    LINEAR => Curve::Linear,
                    SMOOTH => Curve::Smooth,
                    _ => Curve::Hold,
                };
                if let (Some(i), Some(s)) = (point, self.studio.strip.as_mut()) {
                    s.points[i].curve = Some(curve);
                    self.commit_curve();
                }
            }
            (CLEAR, Shows::Lane(target)) => {
                let points = Vec::new();
                self.strip_command(C::SetAutomation { target, points });
            }
            (TO_CLIP, Shows::Lane(target)) => self.lane_to_clip(target),
            (CLOSE, _) => self.studio.strip = None,
            (EVERYWHERE, _) => self.choose_take(what, 0.0, f64::from(u32::MAX)),
            (DELETE_TAKE, Shows::Takes(group)) => {
                self.strip_command(C::DeleteTake { group, take: what })
            }
            (FLATTEN, Shows::Takes(group)) => {
                self.strip_command(C::FlattenTakes { group });
                self.studio.status_message = "The clips stay as they are; the other takes are forgotten (Undo brings them back).".into();
            }
            (RENAME, Shows::Takes(group)) => {
                let g = strip::group(&self.studio, group);
                let t = g.and_then(|g| g.takes.iter().find(|t| t.id == what));
                if let Some(t) = t {
                    self.prompt = Some(Prompt {
                        title: "Rename take".into(),
                        label: "New take name:".into(),
                        text: t.name.clone(),
                        target: PromptTarget::RenameTake { group, take: what },
                    });
                }
            }
            (n, _) if n >= OTHER => {
                if let Some(o) = self.automated().get((n - OTHER) as usize).copied() {
                    self.studio.strip = None;
                    self.open_strip(o);
                }
            }
            _ => {}
        }
    }

    /// The lane of a control becomes an automation clip from its first bar to its last point. One undo step.
    fn lane_to_clip(&mut self, target: AutoTarget) {
        let Some(s) = self.studio.strip.as_ref().filter(|s| !s.points.is_empty()) else {
            return;
        };
        let bar = f64::from(self.studio.view.sig_num.max(1));
        let (first, last) = (s.points[0].beat, s.points[s.points.len() - 1].beat);
        let start = (first / bar + 1e-9).floor() * bar;
        let end = ((last / bar - 1e-9).ceil() * bar).max(start + bar);
        let mut points = s.points.clone();
        for q in &mut points {
            q.beat -= start;
        }
        let make = C::AddAutomationClip {
            target,
            name: self.control_name(target),
            start,
            length: end - start,
            points: Some(points),
            track: None,
            lane: 0,
        };
        let clear = C::SetAutomation {
            target,
            points: Vec::new(),
        };
        self.strip_command(C::Batch(vec![make, clear]));
        self.show_newest_automation_clip();
    }

    pub(super) fn show_newest_automation_clip(&mut self) {
        let newest = self.studio.song.auto_clips.keys().max().copied();
        if let Some(id) = newest {
            for c in &mut self.studio.clips {
                c.selected = c.id == id;
            }
            self.studio.refresh_clip_bar();
            self.studio.strip = None;
            self.open_strip(Shows::Clip(id));
        }
    }
}
