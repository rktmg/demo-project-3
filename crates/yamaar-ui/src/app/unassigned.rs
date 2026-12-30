//! The clips that belong to no track (ADR-0004, ADR-0030). They are listed twice: on the Browser's Home page (the
//! Unassigned Content Area) and in the strip under the tracks, each at its place in the song. The project says which they are
//! (`yamaar_model::unassigned`); giving them a track and deleting them are typed commands, one undo step each.

use super::arr::{MenuItem, Popup, PopupKind};
use super::drop_target::DropTarget;
use super::strip::StripDrag;
use super::*;
use crate::browser::BrowserItem;
use crate::strip::{self, Shows, StripRects};
use std::collections::HashSet;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::{ClipId, TrackId};
use yamaar_model::unassigned::{self, Need, Unassigned};
use yamaar_model::ClipKind;

/// Prefix of the key of an Unassigned row (`unassigned:<clip id>`).
const KEY: &str = "unassigned:";

/// Menu ids: to track `id - ASSIGN` of the project's track list, to Insert `id - ROUTE` (0 = none), and the single entries.
pub(super) const FIRST_ID: u32 = 1_000_000;
const NEW_TRACK: u32 = FIRST_ID;
const NEW_TRACKS_FOR_ALL: u32 = FIRST_ID + 1;
const DELETE: u32 = FIRST_ID + 2;
const CLOSE: u32 = FIRST_ID + 3;
/// A line that only says something.
const NOTE: u32 = FIRST_ID + 4;
const ASSIGN: u32 = 2_000_000;
const ROUTE: u32 = 3_000_000;
pub(super) const LAST_ID: u32 = 3_999_999;

pub(super) fn clip_id_of(it: &BrowserItem) -> Option<i64> {
    it.key.strip_prefix(KEY)?.parse().ok()
}

fn kind_name(u: &Unassigned) -> &'static str {
    match u.kind {
        ClipKind::Pattern => "Pattern",
        ClipKind::Automation => "Automation",
        ClipKind::Midi => "MIDI",
        ClipKind::Audio | ClipKind::Other(_) => "Audio",
    }
}

fn shown_name(u: &Unassigned) -> &str {
    if u.name.is_empty() {
        "Clip"
    } else {
        &u.name
    }
}

/// "an audio track", "a MIDI track", "a pattern track".
fn a_track(need: Need) -> String {
    let a = if need == Need::Audio { "an" } else { "a" };
    format!("{a} {} track", need.word())
}

impl StudioApp {
    fn unassigned(&self, clip: i64) -> Option<&Unassigned> {
        let all = &self.studio.song.unassigned;
        all.iter().find(|u| u.clip == clip)
    }

    /// The selected clips without a track.
    pub(super) fn picked_unassigned(&self) -> Vec<i64> {
        let st = &self.studio;
        let clips = st.clips.iter().chain(&st.parked_clips);
        let on: HashSet<i64> = clips.filter(|c| c.selected).map(|c| c.id).collect();
        let all = st.song.unassigned.iter().map(|u| u.clip);
        all.filter(|id| on.contains(id)).collect()
    }

    /// Selects `ids`; with `keep` beside what is selected.
    fn pick_clips(&mut self, ids: &[i64], keep: bool) {
        let st = &mut self.studio;
        for c in st.clips.iter_mut().chain(&mut st.parked_clips) {
            c.selected = ids.contains(&c.id) || (keep && c.selected);
        }
        self.studio.selected_auto = None;
        self.studio.refresh_clip_bar();
    }

    /// The rows of the Unassigned Content Area (name, type, position, lane and Insert).
    pub(super) fn unassigned_items(&self) -> Vec<BrowserItem> {
        let sig = f64::from(self.studio.view.sig_num.max(1));
        let item = |u: &Unassigned| {
            let bar = (u.start / sig).floor() as i64 + 1;
            let mut d = format!("{}  -  bar {bar}, {:.2} beats", kind_name(u), u.length);
            if u.lane > 0 {
                d.push_str(&format!("  -  lane {}", u.lane));
            }
            if u.insert > 0 {
                d.push_str(&format!("  -  Insert {}", u.insert));
            }
            if self
                .studio
                .unassigned_meta
                .get(&u.clip)
                .is_some_and(|m| m.missing)
            {
                d.push_str("  -  audio file missing");
            }
            if u.silent {
                d.push_str("  -  silent: needs a MIDI track");
            }
            if let Some(f) = u.from.as_ref().filter(|f| !f.name.is_empty()) {
                d.push_str(&format!("  -  from \"{}\"", f.name));
            }
            BrowserItem::new("unassigned", shown_name(u), &d, &format!("{KEY}{}", u.clip))
        };
        self.studio.song.unassigned.iter().map(item).collect()
    }

    /// A click on an Unassigned row selects its clip (and previews an audio clip whose file is known).
    pub(super) fn unassigned_select(&mut self, it: &BrowserItem) {
        let Some(id) = clip_id_of(it) else { return };
        self.pick_clips(&[id], false);
        let meta = self.studio.unassigned_meta.get(&id);
        let missing = meta.is_some_and(|m| m.missing);
        if missing {
            self.studio.status_message = format!(
                "\"{}\": the audio file is missing, so there is nothing to preview. The clip is kept.",
                it.name
            );
        } else if let Some(f) = meta.and_then(|m| m.file.clone()) {
            self.start_preview(&f);
        } else {
            self.studio.status_message = format!("\"{}\": no audio file to preview.", it.name);
        }
    }

    /// The tracks a clip can be given, with their places in the project's track list.
    fn tracks_for(&self, need: Need) -> Vec<(usize, i64, String)> {
        let tracks = self.manager.as_ref().map(|m| &m.project().tracks);
        let tracks = tracks.into_iter().flatten().enumerate();
        tracks
            .filter(|(_, t)| unassigned::fits(need, t))
            .map(|(i, t)| (i, t.id, t.name.clone()))
            .collect()
    }

    fn say_clips(&self, ids: &[i64]) -> String {
        match ids {
            [id] => format!("\"{}\"", self.unassigned(*id).map_or("Clip", shown_name)),
            _ => format!("{} clips", ids.len()),
        }
    }

    /// Puts clips on track `track`, moved by `by` beats. One undo step; a refusal says why.
    fn put_on_track(&mut self, ids: &[i64], track: i64, by: f64) {
        let name = self.manager.as_ref().and_then(|m| m.project().track(track));
        let done = format!(
            "Assigned {} to {}.",
            self.say_clips(ids),
            name.map_or("the track", |t| t.name.as_str())
        );
        let c = C::AssignClips {
            clips: ids.to_vec(),
            track: TrackId::new(track),
            by,
        };
        self.assign_command(c, done);
    }

    fn put_on_new_track(&mut self, ids: &[i64]) {
        let Some(need) = self.unassigned(ids.first().copied().unwrap_or(0)) else {
            return;
        };
        let done = format!(
            "Made a new {} track for {}.",
            need.need().word(),
            self.say_clips(ids)
        );
        let c = C::AssignClipsToNewTrack {
            clips: ids.to_vec(),
            name: None,
        };
        self.assign_command(c, done);
    }

    fn assign_command(&mut self, c: C, done: String) {
        self.studio.status_message = match self.apply_command(c) {
            Ok(()) => done,
            Err(e) => e.to_string(),
        };
        self.studio.refresh_clip_bar();
    }

    /// Double click: the selected track when it fits, else the first one that does, else a new one.
    fn assign_somewhere(&mut self, id: i64) {
        let Some(need) = self.unassigned(id).map(Unassigned::need) else {
            return;
        };
        let fitting = self.tracks_for(need);
        let on = |t: &i64| {
            let rows = self.studio.tracks.iter();
            rows.clone().any(|r| r.id == *t && r.header.selected)
        };
        let chosen = fitting.iter().find(|(_, t, _)| on(t)).or(fitting.first());
        match chosen.map(|(_, t, _)| *t) {
            Some(t) => self.put_on_track(&[id], t, 0.0),
            None => self.put_on_new_track(&[id]),
        }
    }

    /// Double click on an Unassigned row of the Browser.
    pub(super) fn unassigned_double_click(&mut self, it: &BrowserItem) {
        let Some(id) = clip_id_of(it) else { return };
        self.assign_somewhere(id);
    }

    /// Deletes clips without a track. One undo step.
    pub(super) fn delete_unassigned(&mut self, ids: &[i64]) -> bool {
        if ids.is_empty() {
            return false;
        }
        let done = format!("Deleted {} (Undo brings it back).", self.say_clips(ids));
        let done = if ids.len() > 1 {
            done.replace("brings it", "brings them")
        } else {
            done
        };
        let one = |id: &i64| C::DeleteClip {
            clip: ClipId::new(*id),
        };
        let depth = self.manager.as_ref().map(|m| m.revision());
        self.assign_command(C::Batch(ids.iter().map(one).collect()), done);
        self.manager.as_ref().map(|m| m.revision()) != depth
    }

    /// What can be done with `ids`. `spread`: the tracks stand in the menu itself (the Browser) and not in a sub menu.
    pub(super) fn unassigned_menu_items(&self, ids: &[i64], spread: bool) -> Vec<MenuItem> {
        let list: Vec<&Unassigned> = ids.iter().filter_map(|id| self.unassigned(*id)).collect();
        let Some(first) = list.first() else {
            return Vec::new();
        };
        let mut items = Vec::new();
        let one = list.len() == 1;
        let need = first.need();
        if list.iter().all(|u| u.need() == need) {
            let text = |name: &str| match spread {
                true => format!("Assign to track: {name}"),
                false => name.to_string(),
            };
            let tracks: Vec<MenuItem> = self
                .tracks_for(need)
                .iter()
                .map(|(i, _, name)| MenuItem::new(ASSIGN + *i as u32, &text(name)))
                .collect();
            match (tracks.is_empty(), spread) {
                (true, _) => {
                    let text = format!("No {} track to assign it to", need.word());
                    items.push(MenuItem::enabled(NOTE, &text, false));
                }
                (_, true) => items.extend(tracks),
                (_, false) => items.push(MenuItem::submenu("Assign to track", tracks)),
            }
            let text = format!(
                "New {} track from {}",
                need.word(),
                if one { "this clip" } else { "these clips" }
            );
            items.push(MenuItem::new(NEW_TRACK, &text));
        } else {
            let text = "These clips need different kinds of tracks";
            items.push(MenuItem::enabled(NOTE, text, false));
        }
        // notes play through the instrument of a track: only audio is routed by the clip
        if need == Need::Audio && one {
            let cur = first.insert;
            let mut to = vec![MenuItem::ticked(
                ROUTE,
                "Route to: Master (no Insert)",
                true,
                cur == 0,
            )];
            let used: Vec<i64> = self.studio.inserts.records.keys().copied().collect();
            for n in &used {
                let text = format!("Route to: Insert {n}");
                to.push(MenuItem::ticked(ROUTE + *n as u32, &text, true, cur == *n));
            }
            let free = used.last().copied().unwrap_or(0) + 1;
            if free <= yamaar_model::inserts::MAX_INSERT {
                let text = format!("Route to: new Insert {free}");
                to.push(MenuItem::new(ROUTE + free as u32, &text));
            }
            items.push(MenuItem::separator());
            match spread {
                true => items.extend(to),
                false => items.push(MenuItem::submenu("Mixer Insert", to)),
            }
        }
        items
    }

    fn delete_item(ids: &[i64]) -> MenuItem {
        match ids.len() {
            0 | 1 => MenuItem::enabled(DELETE, "Delete clip", !ids.is_empty()),
            n => MenuItem::new(DELETE, &format!("Delete {n} clips")),
        }
    }

    /// The menu of an Unassigned row of the Browser.
    pub(super) fn unassigned_row_menu(&self, clip: i64) -> Vec<MenuItem> {
        let mut items = self.unassigned_menu_items(&[clip], true);
        items.extend([MenuItem::separator(), Self::delete_item(&[clip])]);
        items
    }

    /// Runs an entry of [`StudioApp::unassigned_menu_items`]; false when `id` is none of them.
    pub(super) fn unassigned_action(&mut self, ids: &[i64], id: u32) -> bool {
        match id {
            NEW_TRACK => self.put_on_new_track(ids),
            NEW_TRACKS_FOR_ALL => self.new_track_for_every_row(),
            DELETE => {
                self.delete_unassigned(ids);
            }
            CLOSE => self.studio.strip = None,
            ROUTE..=LAST_ID => {
                let n = i64::from(id - ROUTE);
                let ids = ids.to_vec();
                self.as_one_undo_step(|a| {
                    for id in ids {
                        a.set_selector(crate::insert_selector::Target::Clip(id), n);
                    }
                });
            }
            ASSIGN..ROUTE => {
                let tracks = self.manager.as_ref().map(|m| &m.project().tracks);
                let t = tracks.and_then(|t| t.get((id - ASSIGN) as usize));
                if let Some(t) = t.map(|t| t.id) {
                    self.put_on_track(ids, t, 0.0);
                }
            }
            _ => return false,
        }
        true
    }

    /// Every deleted track whose clips are still here comes back as a new track with its name. One undo step.
    fn new_track_for_every_row(&mut self) {
        let row = |r: &strip::LooseRow| C::AssignClipsToNewTrack {
            clips: r.clips.iter().map(|u| u.clip).collect(),
            name: None,
        };
        let rows: Vec<C> = strip::loose_rows(&self.studio).iter().map(row).collect();
        let done = match rows.len() {
            1 => "Every clip is on a track again.".to_string(),
            n => format!("Every clip is on a track again ({n} new tracks)."),
        };
        self.assign_command(C::Batch(rows), done);
    }

    /// Opens the strip on the clips without a track (it stays open when it is).
    pub(super) fn show_unassigned(&mut self) {
        if !self.strip_shows_unassigned() {
            self.open_strip(Shows::Unassigned);
        }
    }

    // ---- the strip ----

    /// The clip of the strip at a point, with the row's rectangle.
    fn loose_at(&self, r: &StripRects, x: f32, y: f32) -> Option<&Unassigned> {
        let (k, _) = self.loose_row_at(r, y)?;
        let row = strip::loose_row(r, k - self.studio.strip.as_ref()?.first);
        let rows = strip::loose_rows(&self.studio);
        let v = &self.studio.view;
        let on = |u: &&&Unassigned| hit(strip::loose_rect(r, v, row, u), x, y);
        let mut clips = rows.get(k)?.clips.iter().rev();
        (x >= r.body.x).then(|| clips.find(on).copied()).flatten()
    }

    /// The row at `y`: its number and its clips.
    fn loose_row_at(&self, r: &StripRects, y: f32) -> Option<(usize, Vec<i64>)> {
        let first = self.studio.strip.as_ref()?.first;
        let rows = strip::loose_rows(&self.studio);
        let k = (first..rows.len()).find(|k| {
            let row = strip::loose_row(r, k - first);
            y >= row.y && y < row.bottom().min(r.all.bottom())
        })?;
        Some((k, rows[k].clips.iter().map(|u| u.clip).collect()))
    }

    /// A press in the strip: on a clip it selects it (Shift adds or takes away) and may become a drag; on the name it selects all of
    /// that track's clips.
    pub(super) fn loose_click(&mut self, r: &StripRects, x: f32, y: f32) {
        if x < r.body.x {
            if let Some((_, ids)) = self.loose_row_at(r, y) {
                self.pick_clips(&ids, self.shift);
            }
            return;
        }
        let Some((clip, start)) = self.loose_at(r, x, y).map(|u| (u.clip, u.start)) else {
            self.pick_clips(&[], self.shift);
            return;
        };
        let was = self.picked_unassigned().contains(&clip);
        if self.shift && was {
            let st = &mut self.studio;
            for c in st.clips.iter_mut().chain(&mut st.parked_clips) {
                c.selected &= c.id != clip;
            }
            return;
        }
        if !was {
            self.pick_clips(&[clip], self.shift);
        }
        self.drag = Some(Drag::Strip(StripDrag::Loose {
            clip,
            grab: self.x_to_beat(x) - start,
            x0: x,
            y0: y,
            moved: false,
        }));
    }

    pub(super) fn loose_double_click(&mut self, r: &StripRects, x: f32, y: f32) {
        if let Some(clip) = self.loose_at(r, x, y).map(|u| u.clip) {
            self.assign_somewhere(clip);
        }
    }

    pub(super) fn loose_context_click(&mut self, r: &StripRects, x: f32, y: f32) {
        let on = match self.loose_at(r, x, y).map(|u| vec![u.clip]) {
            None if x < r.body.x => self.loose_row_at(r, y).map(|(_, ids)| ids),
            clip => clip,
        };
        if let Some(ids) = &on {
            if !ids.iter().all(|id| self.picked_unassigned().contains(id)) {
                self.pick_clips(ids, false);
            }
        }
        let ids = on.map_or(Vec::new(), |_| self.picked_unassigned());
        let mut items = self.unassigned_menu_items(&ids, false);
        if !ids.is_empty() {
            items.extend([MenuItem::separator(), Self::delete_item(&ids)]);
            items.push(MenuItem::separator());
        }
        items.extend([
            MenuItem::new(NEW_TRACKS_FOR_ALL, "Give every clip a new track"),
            MenuItem::separator(),
            MenuItem::new(CLOSE, "Close"),
        ]);
        self.popup = Some(Popup::new(PopupKind::Unassigned, x, y, 0.0, items, None));
    }

    /// The clips a drag of `clip` takes along: the selected ones that need the same kind of track.
    fn dragged_with(&self, clip: i64) -> Vec<i64> {
        let need = self.unassigned(clip).map(Unassigned::need);
        let same = |id: &i64| self.unassigned(*id).map(Unassigned::need) == need;
        self.picked_unassigned().into_iter().filter(same).collect()
    }

    /// The row of the arrangement under a point that is not over the strip: `None` = no row there.
    fn row_over(&self, x: f32, y: f32) -> Option<Option<usize>> {
        let area = self.arr_area();
        if !hit(area, x, y) || self.strip_rects().is_some_and(|r| hit(r.all, x, y)) {
            return None;
        }
        let rows = crate::studio::arrangement_rows(&self.studio);
        let at = y - area.y;
        Some(
            rows.iter()
                .position(|r| r.height > 0.0 && at >= r.y && at < r.y + r.height),
        )
    }

    fn row_takes(&self, row: usize, need: Need) -> bool {
        let Some(t) = self.studio.tracks.get(row) else {
            return false;
        };
        let m = self.manager.as_ref();
        m.and_then(|m| m.project().track(t.id))
            .is_some_and(|t| unassigned::fits(need, t))
    }

    pub(super) fn loose_drag(&mut self, d: StripDrag, x: f32, y: f32) -> bool {
        let StripDrag::Loose {
            clip,
            grab,
            x0,
            y0,
            moved,
        } = d
        else {
            return false;
        };
        if !moved && (x - x0).abs().max((y - y0).abs()) < 5.0 {
            return false;
        }
        let Some(need) = self.unassigned(clip).map(Unassigned::need) else {
            self.drag = None;
            return false;
        };
        let moved = true;
        self.drag = Some(Drag::Strip(StripDrag::Loose {
            clip,
            grab,
            x0,
            y0,
            moved,
        }));
        let beat = self.studio.snap(self.x_to_beat(x) - grab).max(0.0);
        self.drop_hint = match self.row_over(x, y) {
            Some(Some(row)) => {
                let ok = self.row_takes(row, need);
                Some(DropTarget::Timeline { row, beat, ok })
            }
            _ => None,
        };
        let what = self.say_clips(&self.dragged_with(clip));
        self.studio.status_message = match (&self.drop_hint, self.row_over(x, y)) {
            (Some(h), _) if !h.ok() => format!("{what} needs {}.", a_track(need)),
            (Some(_), _) => format!("Release to put {what} here."),
            (_, Some(None)) => {
                format!("Release to make a new {} track for {what}.", need.word())
            }
            _ => format!("Drag {what} onto a track."),
        };
        true
    }

    pub(super) fn loose_drop(&mut self, d: StripDrag, at: Option<(f32, f32)>) {
        let hint = self.drop_hint.take();
        let StripDrag::Loose {
            clip, moved: true, ..
        } = d
        else {
            return;
        };
        let Some((x, y)) = at else { return };
        let ids = self.dragged_with(clip);
        match hint {
            Some(DropTarget::Timeline { row, beat, .. }) => {
                self.drop_unassigned(clip, &ids, row, beat)
            }
            _ if self.row_over(x, y) == Some(None) => self.put_on_new_track(&ids),
            _ => self.studio.status_message.clear(),
        }
    }

    /// `ids` were dropped on a track row, `clip` of them at `beat`.
    fn drop_unassigned(&mut self, clip: i64, ids: &[i64], row: usize, beat: f64) {
        let Some((need, start)) = self.unassigned(clip).map(|u| (u.need(), u.start)) else {
            return;
        };
        match self.studio.tracks.get(row).map(|t| t.id) {
            Some(t) if self.row_takes(row, need) => self.put_on_track(ids, t, beat - start),
            _ => {
                let k = need.word();
                let a = if need == Need::Audio { "An" } else { "A" };
                self.studio.status_message = format!("{a} {k} clip goes on {}.", a_track(need));
            }
        }
    }

    /// A row of the Browser's area was dropped at `(x, y)` on the arrangement.
    pub(super) fn unassigned_drop(&mut self, it: &BrowserItem, x: f32, y: f32) {
        let Some(id) = clip_id_of(it) else { return };
        if let Some(Some(row)) = self.row_over(x, y) {
            let beat = self.studio.snap(self.x_to_beat(x)).max(0.0);
            self.drop_unassigned(id, &[id], row, beat);
        }
    }
}
