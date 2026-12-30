//! The MIDI Editor's properties row (typed Start / End / Length / Pitch / Velocity), key and Scale Snap, ghost notes,
//! note audition, horizontal scroll (bar, wheel, zoom, follow) and the keyboard's own mouse handling
//! (`PianoRollView::Keyboard`, `applyStart` ... `applyVelocity`, `showKeyMenu`, `showGhostMenu`, `auditionOn / Off`,
//! `setScroll`, `setZoom`, `handleWheel`, `updatePlayhead`).
//!
//! Differences / NOT PORTED: the row height (Ctrl+Shift wheel) (the Velocity / Chords / Tools / View menus are in
//! `piano_menus.rs`); the key, Scale Snap, ghost and audition settings live in the editor's view state and are not saved
//! with the project (the original keeps them in the project's settings).
use super::arr::{MenuItem, Popup, PopupKind};
use super::piano_edit::PianoDrag;
use super::*;
use crate::pianoroll::{
    content_width, editor_geometry, hbar_rect, hbar_thumb, max_scroll_x, prop_field_rect,
    toolbar_rect, TbItem, KEY_H, PROPS_H, SCROLL_H, TOOLBAR_H,
};
use yamaar_midi::scales::{self, ALL_SCALES};
use yamaar_midi::{names, ops};

/// A note the host plays on the live instrument path (audition needs no armed track).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditionNote {
    pub pitch: u8,
    pub velocity: u8,
    pub on: bool,
}

const MIN_NOTE: f64 = 1.0 / 64.0;
// key menu
const K_HEADER: u32 = 1;
const K_NOKEY: u32 = 2;
const K_SNAP: u32 = 3;
const K_FLATS: u32 = 4;
const K_SNAP_NOTES: u32 = 5;
const K_ROOT: u32 = 100;
const K_SCALE: u32 = 200;
// ghost menu
const G_SHOW: u32 = 2;
const G_TRACK: u32 = 100;
const G_OPACITY: u32 = 400;
// insert length menu
const I_LEN: u32 = 1;

fn status_pitch(p: i32, flats: bool) -> String {
    names::note_name(p, flats)
}

impl StudioApp {
    /// Notes for the instrument path, in the order they were played.
    pub fn take_audition_notes(&mut self) -> Vec<AuditionNote> {
        std::mem::take(&mut self.audition_notes)
    }

    // ------------------------------------------------------------------ scrolling

    pub(super) fn piano_grid_size(&self) -> (f32, f32) {
        let g = editor_geometry(crate::studio::lower_zone_rect()).grid;
        (g.w, g.h)
    }

    /// `contentBeats()` = `MockProject::lengthBeats()`: 1000 bars of the time signature.
    fn piano_clip_beats(&self) -> f64 {
        crate::studio::timeline_beats(&self.studio)
    }

    /// `PianoRollView::setScroll` + `updateScrollRanges`' clamping.
    pub fn piano_set_scroll(&mut self, x: f32, y: f32) {
        let (gw, gh) = self.piano_grid_size();
        let beats = self.piano_clip_beats();
        let pe = &mut self.studio.piano;
        pe.scroll_x = x.clamp(0.0, max_scroll_x(beats, pe.ppb, gw));
        pe.scroll_y = y.clamp(0.0, (128.0 * KEY_H - gh).max(0.0));
    }

    /// `PianoRollView::setZoom`: around the centre of the view.
    pub fn piano_set_zoom(&mut self, ppb: f64) {
        let ppb = ppb.clamp(8.0, 480.0);
        let (gw, _) = self.piano_grid_size();
        let pe = &mut self.studio.piano;
        if (ppb - pe.ppb).abs() < 0.001 {
            return;
        }
        let centre = (f64::from(pe.scroll_x) + f64::from(gw) * 0.5) / pe.ppb;
        pe.ppb = ppb;
        let (sx, sy) = ((centre * ppb - f64::from(gw) * 0.5) as f32, pe.scroll_y);
        self.piano_set_scroll(sx, sy);
    }

    /// `PianoRollView::handleWheel` (the row height is not ported). `dy` is positive for down.
    pub(super) fn piano_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let Some(zone) = self.piano_zone_open() else {
            return false;
        };
        if self.popup.is_some() || !hit(zone, x, y) || y < zone.y + TOOLBAR_H + PROPS_H {
            return false;
        }
        let (sx, sy) = (self.studio.piano.scroll_x, self.studio.piano.scroll_y);
        let ppb = self.studio.piano.ppb;
        if self.ctrl && self.shift {
            return false;
        } else if self.ctrl {
            self.piano_set_zoom(ppb * if dy < 0.0 { 1.12 } else { 1.0 / 1.12 });
        } else if self.shift || dx.abs() > dy.abs() {
            let d = if dx != 0.0 { dx } else { dy };
            self.piano_set_scroll(sx + d * 600.0, sy);
        } else {
            self.piano_set_scroll(sx, sy + dy * 300.0);
        }
        let pe = &self.studio.piano;
        pe.scroll_x != sx || pe.scroll_y != sy || (pe.ppb - ppb).abs() > 1e-9
    }

    /// `PianoRollView::updatePlayhead`: while playing, the view turns a page when the playhead reaches its right side.
    pub(super) fn piano_follow(&mut self) {
        if !self.studio.piano.follow
            || !self.studio.header.playing
            || self.piano_zone_open().is_none()
        {
            return;
        }
        let Some(tg) = crate::studio::editor_target(&self.studio) else {
            return;
        };
        let (gw, _) = self.piano_grid_size();
        let (start, len) = crate::studio::editor_span(&self.studio, tg);
        let ph = self.studio.view.playhead_beats - start;
        let pe = &self.studio.piano;
        let px = (ph * pe.ppb) as f32 - pe.scroll_x;
        if ph >= 0.0 && ph <= len && (px > gw * 0.9 || px < 0.0) {
            let (nx, sy) = (((ph * pe.ppb) as f32 - gw * 0.1).max(0.0), pe.scroll_y);
            self.piano_set_scroll(nx, sy);
        }
    }

    pub(super) fn piano_zone_open(&self) -> Option<Rect> {
        (self.screen == Screen::Studio && self.studio.open_page == 2)
            .then(crate::studio::lower_zone_rect)
    }

    // ------------------------------------------------------------------ pointer

    /// Hover over the keyboard (the key under the pointer shows its name). True when it changed.
    pub(super) fn piano_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone_open() else {
            return false;
        };
        let kb = editor_geometry(zone).keyboard;
        let now = hit(kb, x, y).then(|| self.piano_pitch_at(y, kb.y));
        let changed = self.studio.piano.hover_pitch != now;
        self.studio.piano.hover_pitch = now;
        changed
    }

    fn piano_pitch_at(&self, y: f32, gy: f32) -> i32 {
        let pe = &self.studio.piano;
        let row = ((y - gy + pe.scroll_off() - 1.0) / KEY_H).floor() as i32;
        (pe.top_pitch() - row).clamp(0, 127)
    }

    /// Presses on the properties row, the keyboard, the scroll bars and the toolbar items of this file. True when taken.
    pub(super) fn piano_press_extra(&mut self, zone: Rect, x: f32, y: f32) -> bool {
        let (lx, ly) = (x - zone.x, y - zone.y);
        // a click anywhere but the open field commits it
        if let Some((i, _, _)) = self.studio.piano.field.clone() {
            if !hit(prop_field_rect(i), lx, ly) {
                self.piano_finish_field(true);
            } else {
                return true;
            }
        }
        let geo = editor_geometry(zone);
        // toolbar items
        if hit(geo.toolbar, x, y) {
            if hit(toolbar_rect(TbItem::Key), lx, ly) {
                self.open_key_menu(zone);
            } else if hit(toolbar_rect(TbItem::ScaleSnap), lx, ly) {
                self.piano_toggle_scale_snap();
            } else if hit(toolbar_rect(TbItem::Ghost), lx, ly) {
                self.open_ghost_menu(zone);
            } else if hit(toolbar_rect(TbItem::Audition), lx, ly) {
                self.piano_audition_off();
                let pe = &mut self.studio.piano;
                pe.audition = !pe.audition;
            } else if hit(toolbar_rect(TbItem::Follow), lx, ly) {
                let pe = &mut self.studio.piano;
                pe.follow = !pe.follow;
            } else if let Some(m) = [
                (TbItem::Velocity, super::piano_menus::PianoMenu::Velocity),
                (TbItem::Chords, super::piano_menus::PianoMenu::Chords),
                (TbItem::Tools, super::piano_menus::PianoMenu::Tools),
                (TbItem::View, super::piano_menus::PianoMenu::View),
            ]
            .into_iter()
            .find(|(t, _)| hit(toolbar_rect(*t), lx, ly))
            {
                self.open_piano_menu(m.1, zone);
            } else {
                return false;
            }
            return true;
        }
        // properties row
        if hit(Rect::new(0.0, TOOLBAR_H, zone.w, PROPS_H), lx, ly) {
            for i in 0..5 {
                if hit(prop_field_rect(i), lx, ly) {
                    self.piano_open_field(i);
                    return true;
                }
            }
            if hit(toolbar_rect(TbItem::Insert), lx, ly) {
                self.open_insert_menu(zone);
            }
            return true;
        }
        // keyboard
        if hit(geo.keyboard, x, y) {
            let pitch = self.piano_pitch_at(y, geo.keyboard.y);
            if self.ctrl {
                self.piano_select_pitch(pitch, self.shift);
            } else {
                self.piano_key_press(pitch, x - geo.keyboard.x, geo.keyboard.w);
                self.drag = Some(Drag::Piano(PianoDrag::Keys));
            }
            return true;
        }
        // scroll bars
        let hb = hbar_rect(Rect::new(0.0, 0.0, zone.w, zone.h));
        if hit(hb, lx, ly) {
            let beats = self.piano_clip_beats();
            let pe = &self.studio.piano;
            let th = hbar_thumb(hb, pe.scroll_x, beats, pe.ppb);
            if hit(th, lx, ly) {
                self.drag = Some(Drag::Piano(PianoDrag::HBar { grab: lx - th.x }));
            } else {
                let page = hb.w;
                let d = if lx < th.x { -page } else { page };
                let (sx, sy) = (pe.scroll_x, pe.scroll_y);
                self.piano_set_scroll(sx + d, sy);
            }
            return true;
        }
        let vb = Rect::new(zone.w - SCROLL_H, geo.grid.y - zone.y, SCROLL_H, geo.grid.h);
        if hit(vb, lx, ly) {
            let (tl, tp) = self.vbar_thumb(geo.grid.h);
            if ly >= vb.y + tp && ly <= vb.y + tp + tl {
                self.drag = Some(Drag::Piano(PianoDrag::VBar {
                    grab: ly - vb.y - tp,
                }));
            } else {
                let (sx, sy) = (self.studio.piano.scroll_x, self.studio.piano.scroll_y);
                let d = if ly < vb.y + tp {
                    -geo.grid.h
                } else {
                    geo.grid.h
                };
                self.piano_set_scroll(sx, sy + d);
            }
            return true;
        }
        false
    }

    /// Length and offset of the vertical bar's thumb (the painter's formula).
    fn vbar_thumb(&self, grid_h: f32) -> (f32, f32) {
        let content = 128.0 * KEY_H;
        let tl = (grid_h * grid_h / content).max(20.0);
        let tp = self.studio.piano.scroll_y / (content - grid_h).max(1.0) * (grid_h - tl);
        (tl, tp)
    }

    pub(super) fn piano_bar_drag(&mut self, horizontal: bool, grab: f32, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone_open() else {
            return false;
        };
        let (sx, sy) = (self.studio.piano.scroll_x, self.studio.piano.scroll_y);
        if horizontal {
            let hb = hbar_rect(Rect::new(0.0, 0.0, zone.w, zone.h));
            let beats = self.piano_clip_beats();
            let total = (content_width(beats, self.studio.piano.ppb) as f32).max(hb.w);
            let nx = (x - zone.x - hb.x - grab) / hb.w * total;
            self.piano_set_scroll(nx, sy);
        } else {
            let g = editor_geometry(zone).grid;
            let content = 128.0 * KEY_H;
            let (tl, _) = self.vbar_thumb(g.h);
            let ny = (y - g.y - grab) / (g.h - tl).max(1.0) * (content - g.h);
            self.piano_set_scroll(sx, ny);
        }
        let pe = &self.studio.piano;
        pe.scroll_x != sx || pe.scroll_y != sy
    }

    // ------------------------------------------------------------------ keyboard / audition

    /// `Keyboard::press`: the further right on the key, the louder.
    fn piano_key_press(&mut self, pitch: i32, local_x: f32, kb_w: f32) {
        if self.studio.piano.aud_pitch == Some(pitch) {
            return;
        }
        let vel = (40.0 + (87.0 * local_x / kb_w.max(1.0)).round()).clamp(30.0, 127.0) as i32;
        self.piano_audition_on(pitch, vel);
        let pe = &self.studio.piano;
        self.studio.status_message = format!(
            "Key {} (MIDI {pitch}){}",
            status_pitch(pitch, pe.flat_names()),
            if pe.audition {
                ""
            } else {
                " - audition is off (speaker button)"
            }
        );
    }

    pub(super) fn piano_keys_drag(&mut self, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone_open() else {
            return false;
        };
        if self.ctrl {
            return false;
        }
        let kb = editor_geometry(zone).keyboard;
        let pitch = self.piano_pitch_at(y, kb.y);
        let before = self.studio.piano.aud_pitch;
        self.piano_key_press(pitch, x - kb.x, kb.w);
        before != self.studio.piano.aud_pitch
    }

    /// `PianoRollView::auditionOn`: the key sounds (also while stopped) until `piano_audition_off`.
    pub(super) fn piano_audition_on(&mut self, pitch: i32, velocity: i32) {
        if !self.studio.piano.audition
            || crate::studio::editor_target(&self.studio).is_none()
            || self.studio.piano.aud_pitch == Some(pitch)
        {
            return;
        }
        self.piano_audition_off();
        self.studio.piano.aud_pitch = Some(pitch);
        self.audition_notes.push(AuditionNote {
            pitch: pitch.clamp(0, 127) as u8,
            velocity: velocity.clamp(1, 127) as u8,
            on: true,
        });
    }

    pub(super) fn piano_audition_off(&mut self) {
        if let Some(p) = self.studio.piano.aud_pitch.take() {
            // the note-off is always queued, so a note can never outlive its key
            self.audition_notes.push(AuditionNote {
                pitch: p.clamp(0, 127) as u8,
                velocity: 0,
                on: false,
            });
        }
    }

    /// `selectPitchNotes`: Ctrl-click on a key selects that pitch's notes (Shift adds).
    fn piano_select_pitch(&mut self, pitch: i32, add: bool) {
        let Some(tg) = self.piano_target() else {
            return;
        };
        let was = self.studio.piano.selected.clone();
        let sel: Vec<usize> = self
            .piano_notes(tg)
            .iter()
            .enumerate()
            .filter(|(i, n)| n.pitch == pitch || (add && was.contains(i)))
            .map(|(i, _)| i)
            .collect();
        self.studio.status_message = format!(
            "Selected the {} notes ({} selected).",
            status_pitch(pitch, self.studio.piano.flat_names()),
            sel.len()
        );
        self.studio.piano.selected = sel;
    }

    // ------------------------------------------------------------------ scale snap

    fn piano_toggle_scale_snap(&mut self) {
        let pe = &mut self.studio.piano;
        pe.scale_snap = !pe.scale_snap;
    }

    // ------------------------------------------------------------------ properties row

    fn piano_open_field(&mut self, i: usize) {
        let st = crate::studio::piano_roll_state(&self.studio);
        if !st.props.editable {
            return;
        }
        self.studio.piano.field = Some((i, st.props.values[i].clone(), true));
    }

    /// Ends the typed value: commits it (Enter / click elsewhere) or drops it (Escape).
    pub(super) fn piano_finish_field(&mut self, commit: bool) -> bool {
        let Some((i, text, _)) = self.studio.piano.field.take() else {
            return false;
        };
        if commit {
            let st = crate::studio::piano_roll_state(&self.studio);
            if text != st.props.values[i] {
                self.edit(|a| a.piano_apply_prop(i, &text));
            }
        }
        true
    }

    pub(super) fn piano_field_key(&mut self, k: AppKey) -> bool {
        match k {
            AppKey::Enter => {
                self.piano_finish_field(true);
            }
            AppKey::Escape => {
                self.piano_finish_field(false);
            }
            AppKey::Backspace => {
                if let Some((_, t, fresh)) = self.studio.piano.field.as_mut() {
                    if *fresh {
                        t.clear();
                        *fresh = false;
                    } else {
                        t.pop();
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn piano_field_text(&mut self, ch: char) -> bool {
        let Some((_, t, fresh)) = self.studio.piano.field.as_mut() else {
            return false;
        };
        if !ch.is_control() && t.chars().count() < 16 {
            if *fresh {
                t.clear();
                *fresh = false;
            }
            t.push(ch);
        }
        true
    }

    /// `applyStart` / `applyEnd` / `applyLength` / `applyPitch` / `applyVelocity` (one undo step through `edit`).
    fn piano_apply_prop(&mut self, field: usize, text: &str) -> bool {
        let Some(tg) = self.piano_target() else {
            return false;
        };
        let sig = self.studio.view.sig_num.max(1);
        let mut chosen: Vec<usize> = self
            .studio
            .piano
            .selected
            .iter()
            .copied()
            .filter(|&i| i < self.piano_notes(tg).len())
            .collect();
        chosen.sort_unstable();
        chosen.dedup();
        let Some(&front) = chosen.first() else {
            return false;
        };
        let fnote = self.piano_notes(tg)[front].clone();
        let parse = crate::studio::parse_time;
        let (ok, what) = match field {
            0 => {
                let min_start = chosen
                    .iter()
                    .map(|&i| self.piano_notes(tg)[i].start)
                    .fold(f64::MAX, f64::min);
                let delta = parse(text, sig, false, min_start).max(0.0) - min_start;
                (
                    self.piano_run(|n| {
                        let t = ops::selected_only(n);
                        let c = ops::shift_time(n, &t, delta);
                        ops::fix_overlaps(n);
                        c
                    }),
                    "Moved the selected notes.".to_string(),
                )
            }
            1 => {
                let end = parse(text, sig, false, fnote.start + fnote.length);
                let len = MIN_NOTE.max(end - fnote.start);
                if let Some(n) = self.piano_notes_mut(tg) {
                    n[front].length = len;
                }
                self.piano_run(ops::fix_overlaps);
                (true, "Note end changed.".to_string())
            }
            2 => {
                let len = MIN_NOTE.max(parse(text, sig, true, fnote.length));
                (
                    self.piano_run(|n| {
                        let t = ops::selected_only(n);
                        let c = ops::set_length(n, &t, len);
                        ops::fix_overlaps(n);
                        c
                    }),
                    format!("Note length {}.", crate::studio::fmt_time(len, sig, true)),
                )
            }
            3 => {
                let target = names::parse_note_name(text);
                if target < 0 {
                    self.studio.status_message =
                        "Type a note like C4, F#3, Bb2 or a MIDI number (0 - 127).".into();
                    return false;
                }
                let semis = target - fnote.pitch;
                let ok = self.piano_run(|n| {
                    let t = ops::selected_only(n);
                    ops::transpose(n, &t, semis)
                });
                if !ok {
                    self.studio.status_message =
                        "A note would leave the MIDI range (C-1 to G9): nothing was transposed."
                            .into();
                    return false;
                }
                self.piano_audition_blip();
                (
                    true,
                    format!(
                        "Transposed by {semis} {}.",
                        if semis.abs() == 1 {
                            "semitone"
                        } else {
                            "semitones"
                        }
                    ),
                )
            }
            _ => {
                let v = (crate::studio::int_value(text) as i32).clamp(1, 127);
                (
                    self.piano_run(|n| {
                        let t = ops::selected_only(n);
                        ops::set_velocity(n, &t, v)
                    }),
                    format!("Velocity {v}."),
                )
            }
        };
        if ok {
            self.studio.status_message = what;
        }
        ok
    }

    /// `transposeBy`'s last step: the first selected note sounds briefly at its new pitch.
    pub(super) fn piano_audition_blip(&mut self) {
        let Some(tg) = self.piano_target() else {
            return;
        };
        let mut sel: Vec<usize> = self.studio.piano.selected.clone();
        sel.sort_unstable();
        if let Some(n) = sel.first().and_then(|&i| self.piano_notes(tg).get(i)) {
            let (p, v) = (n.pitch, (n.velocity * 127.0).round() as i32);
            self.piano_audition_on(p, v);
            self.piano_audition_off();
        }
    }

    // ------------------------------------------------------------------ menus

    fn open_key_menu(&mut self, zone: Rect) {
        let pe = &self.studio.piano;
        let flats = pe.flat_names();
        let roots: Vec<MenuItem> = (0..12)
            .map(|r| {
                MenuItem::ticked(
                    K_ROOT + r as u32,
                    names::pitch_class_name(r, flats),
                    true,
                    pe.key_root == r,
                )
            })
            .collect();
        let scale_items: Vec<MenuItem> = ALL_SCALES
            .iter()
            .enumerate()
            .map(|(t, s)| {
                MenuItem::ticked(
                    K_SCALE + t as u32,
                    scales::scale_name(*s),
                    true,
                    pe.key_scale == t,
                )
            })
            .collect();
        let items = vec![
            MenuItem::enabled(K_HEADER, "Key (existing notes never change)", false),
            MenuItem::submenu(
                &format!("Root: {}", names::pitch_class_name(pe.key_root, flats)),
                roots,
            ),
            MenuItem::submenu(
                &format!("Scale: {}", scales::scale_name(pe.key().scale)),
                scale_items,
            ),
            MenuItem::ticked(K_NOKEY, "No key (chromatic)", true, !pe.scale_active()),
            MenuItem::separator(),
            MenuItem::ticked(K_SNAP, "Scale Snap", true, pe.scale_snap),
            MenuItem::ticked(
                K_FLATS,
                "Write note names with flats",
                true,
                pe.prefer_flats,
            ),
            MenuItem::separator(),
            MenuItem::enabled(
                K_SNAP_NOTES,
                "Snap the selected notes into the key",
                pe.scale_active(),
            ),
        ];
        let r = toolbar_rect(TbItem::Key);
        self.popup = Some(Popup::new(
            PopupKind::PianoKey,
            zone.x + r.x,
            zone.y + r.y + r.h,
            0.0,
            items,
            None,
        ));
    }

    pub(super) fn piano_key_action(&mut self, id: u32) {
        match id {
            r if (K_ROOT..K_ROOT + 12).contains(&r) => {
                let pe = &mut self.studio.piano;
                pe.key_root = (r - K_ROOT) as i32;
                if !pe.scale_active() {
                    pe.key_scale = 0; // Major
                }
            }
            t if (K_SCALE..K_SCALE + 15).contains(&t) => {
                self.studio.piano.key_scale = (t - K_SCALE) as usize;
            }
            K_NOKEY => self.studio.piano.key_scale = 14,
            K_SNAP => self.piano_toggle_scale_snap(),
            K_FLATS => {
                let pe = &mut self.studio.piano;
                pe.prefer_flats = !pe.prefer_flats;
            }
            K_SNAP_NOTES => {
                let k = self.studio.piano.key();
                let flats = self.studio.piano.flat_names();
                let any = self.edit(|a| {
                    a.piano_target();
                    let sel = a.studio.piano.selected.clone();
                    let _ = sel;
                    a.piano_run(|n| {
                        let t = ops::selected_or_all(n);
                        ops::snap_pitches_to_scale(n, &t, &k)
                    })
                });
                self.studio.status_message = if any {
                    format!("Moved the notes into {}.", scales::key_name(&k, flats))
                } else {
                    "Nothing changed.".into()
                };
            }
            _ => {}
        }
    }

    fn open_ghost_menu(&mut self, zone: Rect) {
        let pe = &self.studio.piano;
        let edited_row = crate::studio::editor_clip_index(&self.studio)
            .and_then(|i| self.studio.clips.get(i))
            .map(|c| c.row);
        let mut items = vec![
            MenuItem::ticked(G_SHOW, "Show ghost notes", true, pe.ghost_visible),
            MenuItem::enabled(1, "Show notes of", false),
        ];
        let mut count = 0;
        for (row, t) in self.studio.tracks.iter().enumerate() {
            if t.kind != crate::arrangement::RowKind::Midi {
                continue;
            }
            let label = format!(
                "{}{}",
                t.header.name,
                if Some(row) == edited_row {
                    " (this track's other clips)"
                } else {
                    ""
                }
            );
            items.push(MenuItem::ticked(
                G_TRACK + row as u32,
                &label,
                true,
                pe.ghost_rows.contains(&row),
            ));
            count += 1;
        }
        if count == 0 {
            items.push(MenuItem::enabled(1, "(no other MIDI tracks)", false));
        }
        let opacity: Vec<MenuItem> = [10u32, 20, 35, 50, 65, 80]
            .iter()
            .map(|&pct| {
                MenuItem::ticked(
                    G_OPACITY + pct,
                    &format!("{pct} %"),
                    true,
                    (pe.ghost_opacity * 100.0 - pct as f32).abs() < 2.5,
                )
            })
            .collect();
        items.push(MenuItem::submenu("Opacity", opacity));
        let r = toolbar_rect(TbItem::Ghost);
        self.popup = Some(Popup::new(
            PopupKind::PianoGhost,
            zone.x + r.x,
            zone.y + r.y + r.h,
            0.0,
            items,
            None,
        ));
    }

    pub(super) fn piano_ghost_action(&mut self, id: u32) {
        let pe = &mut self.studio.piano;
        match id {
            G_SHOW => pe.ghost_visible = !pe.ghost_visible,
            r if (G_TRACK..G_OPACITY).contains(&r) => {
                let row = (r - G_TRACK) as usize;
                if let Some(p) = pe.ghost_rows.iter().position(|&x| x == row) {
                    pe.ghost_rows.remove(p);
                } else {
                    pe.ghost_rows.push(row);
                }
            }
            o if o > G_OPACITY => pe.ghost_opacity = (o - G_OPACITY) as f32 / 100.0,
            _ => {}
        }
    }

    fn open_insert_menu(&mut self, zone: Rect) {
        let cur = self.studio.piano.insert;
        let items: Vec<MenuItem> = crate::studio::LENGTH_NAMES
            .iter()
            .zip(crate::studio::LENGTH_VALUES)
            .enumerate()
            .map(|(i, (n, v))| MenuItem::ticked(I_LEN + i as u32, n, true, (v - cur).abs() < 1e-9))
            .collect();
        let r = toolbar_rect(TbItem::Insert);
        self.popup = Some(Popup::new(
            PopupKind::PianoInsert,
            zone.x + r.x,
            zone.y + r.y + r.h,
            0.0,
            items,
            None,
        ));
    }

    pub(super) fn piano_insert_action(&mut self, id: u32) {
        if let Some(i) = id.checked_sub(I_LEN) {
            if let Some(v) = crate::studio::LENGTH_VALUES.get(i as usize) {
                self.studio.piano.insert = *v;
            }
        }
    }
}
