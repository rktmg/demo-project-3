//! The MIDI Editor's note editing (JUCE `PianoRollView::Grid`, `keyPressed` and the edit helpers): Draw, Select, Erase, Slice and
//! Chord tools, moving / resizing / marquee, delete, copy / cut / paste / duplicate, transpose, nudge, quantize, legato, tool
//! keys 1-5, the grid menu. Every edit changes the clip's real notes; the arrangement's undo records each gesture as one step.
//! The properties row, key / scale snap, ghost notes, audition and horizontal scroll are in `piano_extra.rs`.
//! The controller lane's editing (add, move, delete an event) is in `piano_lane.rs`.
use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::arrangement::MidiNote;
use crate::pianoroll::EditTarget;
use crate::pianoroll::{editor_geometry, toolbar_rect, TbItem, GRIDS, KEY_H};
use yamaar_midi::ops;
use yamaar_midi::types::Note;

/// Shortest note (`minNoteLength` of the original).
const MIN_NOTE: f64 = 1.0 / 64.0;
/// Velocity of a note drawn with a click (the original draws 100).
const DRAW_VELOCITY: f32 = 100.0 / 127.0;

#[derive(Clone, Debug)]
pub(super) enum PianoDrag {
    /// A new note being sized (Draw / Chord).
    Size {
        orig: Vec<(usize, MidiNote)>,
        lead: usize,
    },
    Move {
        orig: Vec<(usize, MidiNote)>,
        lead: usize,
        grab: f64,
    },
    ResizeR {
        orig: Vec<(usize, MidiNote)>,
        lead: usize,
    },
    ResizeL {
        orig: Vec<(usize, MidiNote)>,
        lead: usize,
    },
    Marquee {
        from: (f32, f32),
        additive: bool,
        before: Vec<usize>,
    },
    /// A controller event of the lane being moved (its id).
    Ctl {
        id: i64,
    },
    /// Erase tool: keep deleting what the pointer passes over.
    Erase,
    /// Dragging over the keyboard: each key the pointer reaches sounds (audition).
    Keys,
    /// The horizontal / vertical scroll bar's thumb, grabbed `grab` px from its start.
    HBar {
        grab: f32,
    },
    VBar {
        grab: f32,
    },
}

/// Keys of the MIDI Editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PianoKey {
    Delete,
    Left,
    Right,
    Up,
    Down,
    Char(char),
}

fn to_midi(notes: &[MidiNote], sel: &[usize]) -> Vec<Note> {
    notes
        .iter()
        .enumerate()
        .map(|(i, n)| Note {
            id: i as i32,
            pitch: n.pitch,
            start: n.start,
            length: n.length,
            velocity: ((n.velocity * 127.0).round() as i32).clamp(1, 127),
            selected: sel.contains(&i),
        })
        .collect()
}

fn from_midi(n: &[Note]) -> (Vec<MidiNote>, Vec<usize>) {
    let notes = n
        .iter()
        .map(|x| MidiNote {
            pitch: x.pitch,
            start: x.start,
            length: x.length,
            velocity: x.velocity as f32 / 127.0,
        })
        .collect();
    let sel = n
        .iter()
        .enumerate()
        .filter(|(_, x)| x.selected)
        .map(|(i, _)| i)
        .collect();
    (notes, sel)
}

impl StudioApp {
    pub(super) fn piano_zone(&self) -> Option<Rect> {
        (self.screen == Screen::Studio && self.studio.open_page == 2)
            .then(crate::studio::lower_zone_rect)
    }

    /// True while keys go to the MIDI Editor.
    pub fn piano_focused(&self) -> bool {
        self.piano_zone().is_some() && self.studio.piano.focused && !self.text_focus()
    }

    /// The clip being edited and a fresh selection list for it.
    /// The editor's target now; a change of target clears the selection (it held indices of the other notes).
    pub(super) fn piano_target(&mut self) -> Option<EditTarget> {
        let t = crate::studio::editor_target(&self.studio);
        if self.studio.piano.target != t {
            self.studio.piano.target = t;
            self.studio.piano.selected.clear();
        }
        t
    }

    /// Start and length (beats) of the target.
    pub(super) fn piano_span(&self, t: EditTarget) -> (f64, f64) {
        crate::studio::editor_span(&self.studio, t)
    }

    /// The target's notes (read).
    pub(super) fn piano_notes(&self, t: EditTarget) -> &[MidiNote] {
        crate::studio::editor_notes(&self.studio, t)
    }

    /// The target's notes (write); a pattern's channel gets its note set when it has none yet.
    pub(super) fn piano_notes_mut(&mut self, t: EditTarget) -> Option<&mut Vec<MidiNote>> {
        match t {
            EditTarget::Clip(i) => self.studio.clips.get_mut(i).map(|c| &mut c.notes),
            EditTarget::Pattern { id, channel } => self
                .studio
                .rack
                .patterns
                .iter_mut()
                .find(|p| p.id == id)
                .map(|p| p.notes_mut(channel)),
        }
    }

    fn pitch_at(&self, y: f32, gy: f32) -> i32 {
        let pe = &self.studio.piano;
        let row = ((y - gy + pe.scroll_off() - 1.0) / KEY_H).floor() as i32;
        (pe.top_pitch() - row).clamp(0, 127)
    }

    fn note_rect(&self, n: &MidiNote, gx: f32, gy: f32) -> Rect {
        let pe = &self.studio.piano;
        Rect::new(
            gx + (n.start * pe.ppb) as f32 - pe.scroll_x,
            gy + (pe.top_pitch() - n.pitch) as f32 * KEY_H + 2.0 - pe.scroll_off(),
            ((n.length * pe.ppb) as f32 - 1.0).max(3.0),
            KEY_H - 2.0,
        )
    }

    fn note_at(&self, notes: &[MidiNote], x: f32, y: f32, gx: f32, gy: f32) -> Option<usize> {
        // the later note is drawn on top
        notes.iter().rposition(|n| {
            let r = self.note_rect(n, gx, gy);
            hit(Rect::new(r.x, r.y - 1.0, r.w, r.h + 2.0), x, y)
        })
    }

    /// The window rectangle of note `index` of the editor's current target, in the MIDI Editor's note grid
    /// (`None` when the editor has no target, or `index` is out of range). Test support, mirroring
    /// `clip_window_rect`'s pattern for the arrangement.
    pub fn note_window_rect(&self, index: usize) -> Option<Rect> {
        let zone = self.piano_zone()?;
        let geo = editor_geometry(zone);
        let tg = crate::studio::editor_target(&self.studio)?;
        let notes = self.piano_notes(tg);
        notes
            .get(index)
            .map(|n| self.note_rect(n, geo.grid.x, geo.grid.y))
    }

    /// The cursor to show while hovering the MIDI Editor's note grid, mirroring `PianoRollView::mouseMove`: the
    /// Draw/Chord tool shows a crosshair everywhere on the grid; over a note, the Slice tool shows an I-beam, Erase
    /// shows a hand, a resize-width edge shows the horizontal-resize cursor, and anything else shows the default
    /// "move this note" hand (JUCE's `DraggingHandCursor`). `None` off the grid, or on it with nothing special to
    /// show (a plain arrow). Read-only: unlike `piano_target`, this never changes the current edit target or
    /// clears the selection, since a hover must not have side effects.
    pub(super) fn piano_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        let zone = self.piano_zone()?;
        if !hit(zone, x, y) {
            return None;
        }
        let geo = editor_geometry(zone);
        if !hit(geo.grid, x, y) {
            return None;
        }
        let tg = crate::studio::editor_target(&self.studio)?;
        let (gx, gy) = (geo.grid.x, geo.grid.y);
        let tool = self.studio.piano.tool;
        let mut cursor = (tool == 0 || tool == 4).then_some(crate::input::Cursor::Crosshair);
        let notes = self.piano_notes(tg);
        if let Some(i) = self.note_at(notes, x, y, gx, gy) {
            let r = self.note_rect(&notes[i], gx, gy);
            cursor = Some(if tool == 3 {
                crate::input::Cursor::IBeam
            } else if tool == 2 {
                crate::input::Cursor::Hand
            } else if r.w > 14.0 && (r.right() - x < 6.0 || x - r.x < 5.0) {
                crate::input::Cursor::ResizeH
            } else {
                crate::input::Cursor::Move
            });
        }
        cursor
    }

    /// A press anywhere: returns true when the MIDI Editor took it.
    pub(super) fn piano_down(&mut self, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone() else {
            self.studio.piano.focused = false;
            return false;
        };
        if !hit(zone, x, y) {
            self.studio.piano.focused = false;
            return false;
        }
        self.studio.piano.focused = true;
        let geo = editor_geometry(zone);
        let (lx, ly) = (x - zone.x, y - zone.y);
        if self.piano_press_extra(zone, x, y) {
            return true;
        }
        // toolbar: tools, grid
        if hit(geo.toolbar, x, y) {
            for i in 0..5 {
                if hit(toolbar_rect(TbItem::Tool(i)), lx, ly) {
                    self.studio.piano.tool = i;
                    return true;
                }
            }
            if hit(toolbar_rect(TbItem::Grid), lx, ly) {
                let items = GRIDS
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| {
                        MenuItem::ticked(
                            GRID_BASE + i as u32,
                            name,
                            true,
                            i == self.studio.piano.grid_idx,
                        )
                    })
                    .collect();
                self.popup = Some(Popup::new(
                    PopupKind::PianoGrid,
                    zone.x + 164.0,
                    zone.y + 30.0,
                    0.0,
                    items,
                    None,
                ));
                return true;
            }
            if hit(toolbar_rect(TbItem::Quantize), lx, ly) {
                self.piano_quantize();
                return true;
            }
            return true;
        }
        if self.piano_ctl_press(zone, x, y) {
            return true;
        }
        if !hit(geo.grid, x, y) {
            return true; // keyboard, ruler, props: part of the editor, nothing to do here
        }
        let Some(tg) = self.piano_target() else {
            return true;
        };
        let (gx, gy) = (geo.grid.x, geo.grid.y);
        let ppb = self.studio.piano.ppb;
        let beat = f64::from(x - gx + self.studio.piano.scroll_x) / ppb;
        let clip_len = self.piano_span(tg).1;
        let tool = self.studio.piano.tool;
        let shift = self.shift;
        let alt = false;
        let notes = self.piano_notes(tg).to_vec();
        let hit_note = self.note_at(&notes, x, y, gx, gy);
        if tool == 2 {
            if let Some(i) = hit_note {
                self.piano_delete_indices(&[i]);
            }
            self.drag = Some(Drag::Piano(PianoDrag::Erase));
            return true;
        }
        if tool == 3 {
            if let Some(i) = hit_note {
                let at = if alt {
                    beat
                } else {
                    self.studio.piano.snap(beat)
                };
                self.piano_slice(i, at);
            }
            return true;
        }
        if let Some(i) = hit_note {
            let pe = &mut self.studio.piano;
            if shift {
                if let Some(p) = pe.selected.iter().position(|&s| s == i) {
                    pe.selected.remove(p);
                } else {
                    pe.selected.push(i);
                }
            } else if !pe.selected.contains(&i) {
                pe.selected = vec![i];
            }
            let r = self.note_rect(&notes[i], gx, gy);
            let room = r.w > 14.0;
            let orig: Vec<(usize, MidiNote)> = self
                .studio
                .piano
                .selected
                .iter()
                .filter_map(|&s| notes.get(s).map(|n| (s, n.clone())))
                .collect();
            self.piano_audition_on(notes[i].pitch, (notes[i].velocity * 127.0).round() as i32);
            let d = if room && r.right() - x < 6.0 {
                PianoDrag::ResizeR { orig, lead: i }
            } else if room && x - r.x < 5.0 {
                PianoDrag::ResizeL { orig, lead: i }
            } else {
                PianoDrag::Move {
                    orig,
                    lead: i,
                    grab: beat - notes[i].start,
                }
            };
            self.drag = Some(Drag::Piano(d));
            return true;
        }
        if beat < 0.0 || beat >= clip_len {
            return true;
        }
        if tool == 0 || tool == 4 {
            let sn = self.studio.piano.grid_beats();
            let start = if sn > 0.0 && !alt {
                (beat / sn).floor() * sn
            } else {
                beat
            };
            let len = MIN_NOTE.max(self.studio.piano.insert.min(clip_len - start));
            let root = self.studio.piano.snap_pitch(self.pitch_at(y, gy));
            self.piano_audition_on(root, 100);
            let pitches = if tool == 4 {
                let pe = &self.studio.piano;
                yamaar_midi::chords::build_chord(root, pe.chord_preset, pe.chord_inversion)
            } else {
                vec![root]
            };
            let pitches = if pitches.is_empty() {
                vec![root]
            } else {
                pitches
            };
            let Some(n) = self.piano_notes_mut(tg) else {
                return false;
            };
            let first = n.len();
            for p in &pitches {
                n.push(MidiNote {
                    pitch: *p,
                    start,
                    length: len,
                    velocity: DRAW_VELOCITY,
                });
            }
            let idxs: Vec<usize> = (first..first + pitches.len()).collect();
            let orig = idxs
                .iter()
                .map(|&i| (i, self.piano_notes(tg)[i].clone()))
                .collect();
            self.studio.piano.selected = idxs;
            self.drag = Some(Drag::Piano(PianoDrag::Size { orig, lead: first }));
            if tool == 4 && pitches.len() > 1 {
                let name = yamaar_midi::chords::chord_name(pitches, false);
                self.studio.status_message = format!("Chord {name} added.");
            }
        } else {
            let before = if shift {
                self.studio.piano.selected.clone()
            } else {
                Vec::new()
            };
            if !shift {
                self.studio.piano.selected.clear();
            }
            self.drag = Some(Drag::Piano(PianoDrag::Marquee {
                from: (lx, ly),
                additive: shift,
                before,
            }));
            self.studio.piano.marquee = Some(Rect::new(lx, ly, 0.0, 0.0));
        }
        true
    }

    /// The pointer moves with the button down.
    pub(super) fn piano_drag(&mut self, d: &PianoDrag, x: f32, y: f32) -> bool {
        let Some(zone) = self.piano_zone() else {
            return false;
        };
        let geo = editor_geometry(zone);
        let (gx, gy) = (geo.grid.x, geo.grid.y);
        let Some(tg) = self.piano_target() else {
            return false;
        };
        let clip_len = self.piano_span(tg).1;
        let ppb = self.studio.piano.ppb;
        let free = false;
        let beat = f64::from(x - gx + self.studio.piano.scroll_x) / ppb;
        let pe = self.studio.piano.clone();
        let snap = |b: f64| if free { b } else { pe.snap(b) };
        let min_len = MIN_NOTE.max(if free { MIN_NOTE } else { pe.grid_beats() });
        match d {
            PianoDrag::Ctl { id } => self.piano_ctl_drag(*id, x, y),
            PianoDrag::Keys => self.piano_keys_drag(x, y),
            PianoDrag::HBar { grab } => self.piano_bar_drag(true, *grab, x, y),
            PianoDrag::VBar { grab } => self.piano_bar_drag(false, *grab, x, y),
            PianoDrag::Erase => {
                let notes = self.piano_notes(tg).to_vec();
                if let Some(i) = self.note_at(&notes, x, y, gx, gy) {
                    self.piano_delete_indices(&[i]);
                }
                true
            }
            PianoDrag::Marquee {
                from,
                additive,
                before,
            } => {
                let (lx, ly) = (x - zone.x, y - zone.y);
                let m = Rect::new(
                    from.0.min(lx),
                    from.1.min(ly),
                    (lx - from.0).abs(),
                    (ly - from.1).abs(),
                );
                self.studio.piano.marquee = Some(m);
                let abs = Rect::new(m.x + zone.x, m.y + zone.y, m.w, m.h);
                let notes = self.piano_notes(tg).to_vec();
                let sel: Vec<usize> = notes
                    .iter()
                    .enumerate()
                    .filter(|(i, n)| {
                        let r = self.note_rect(n, gx, gy);
                        let hitm = r.x < abs.right()
                            && r.right() > abs.x
                            && r.y < abs.bottom()
                            && r.bottom() > abs.y;
                        hitm || (*additive && before.contains(i))
                    })
                    .map(|(i, _)| i)
                    .collect();
                self.studio.piano.selected = sel;
                true
            }
            PianoDrag::Move { orig, lead, grab } => {
                let Some(lead_orig) = orig.iter().find(|(i, _)| i == lead).map(|(_, n)| n.clone())
                else {
                    return false;
                };
                let new_start = snap(beat - grab);
                let d_beat = new_start - lead_orig.start;
                let target = pe.snap_pitch(self.pitch_at(y, gy));
                let d_pitch = target - lead_orig.pitch;
                let Some(notes) = self.piano_notes_mut(tg) else {
                    return false;
                };
                for (i, o) in orig {
                    if let Some(n) = notes.get_mut(*i) {
                        n.start = (o.start + d_beat).clamp(0.0, (clip_len - n.length).max(0.0));
                        n.pitch = (o.pitch + d_pitch).clamp(0, 127);
                        if pe.scale_snap && pe.scale_active() {
                            n.pitch = pe.snap_pitch(n.pitch);
                        }
                    }
                }
                if self.studio.piano.aud_pitch != Some(target) {
                    self.piano_audition_on(target, 100);
                }
                true
            }
            PianoDrag::ResizeR { orig, lead } | PianoDrag::Size { orig, lead } => {
                let Some(lead_orig) = orig.iter().find(|(i, _)| i == lead).map(|(_, n)| n.clone())
                else {
                    return false;
                };
                if matches!(d, PianoDrag::Size { .. }) && (x - gx) < 0.0 {
                    return true;
                }
                let new_end = snap(beat);
                let d_len = new_end - (lead_orig.start + lead_orig.length);
                let Some(notes) = self.piano_notes_mut(tg) else {
                    return false;
                };
                for (i, o) in orig {
                    if let Some(n) = notes.get_mut(*i) {
                        n.length =
                            (o.length + d_len).clamp(min_len, (clip_len - n.start).max(min_len));
                    }
                }
                true
            }
            PianoDrag::ResizeL { orig, lead } => {
                let Some(lead_orig) = orig.iter().find(|(i, _)| i == lead).map(|(_, n)| n.clone())
                else {
                    return false;
                };
                let dd = snap(beat) - lead_orig.start;
                let Some(notes) = self.piano_notes_mut(tg) else {
                    return false;
                };
                for (i, o) in orig {
                    if let Some(n) = notes.get_mut(*i) {
                        let end = o.start + o.length;
                        n.start = (o.start + dd).clamp(0.0, end - min_len);
                        n.length = end - n.start;
                    }
                }
                true
            }
        }
    }

    /// The button went up: a moved note that now overlaps a note of the same pitch shortens the earlier one.
    pub(super) fn piano_release(&mut self, d: &PianoDrag) {
        self.studio.piano.marquee = None;
        self.piano_audition_off();
        if matches!(d, PianoDrag::Ctl { .. }) {
            self.piano_ctl_sort();
        }
        if matches!(
            d,
            PianoDrag::Move { .. }
                | PianoDrag::ResizeL { .. }
                | PianoDrag::ResizeR { .. }
                | PianoDrag::Size { .. }
        ) {
            self.piano_run(ops::fix_overlaps);
        }
    }

    /// Runs one `yamaar-midi` operation on the clip's notes (selection carried through); true when something changed.
    pub(super) fn piano_run(&mut self, f: impl FnOnce(&mut Vec<Note>) -> bool) -> bool {
        let Some(tg) = self.piano_target() else {
            return false;
        };
        let sel = self.studio.piano.selected.clone();
        let mut m = to_midi(self.piano_notes(tg), &sel);
        let changed = f(&mut m);
        if changed {
            let (notes, sel) = from_midi(&m);
            if let Some(n) = self.piano_notes_mut(tg) {
                *n = notes;
            }
            self.studio.piano.selected = sel;
        }
        changed
    }

    fn piano_delete_indices(&mut self, idx: &[usize]) {
        let Some(tg) = self.piano_target() else {
            return;
        };
        let mut v: Vec<usize> = idx.to_vec();
        v.sort_unstable();
        v.dedup();
        if let Some(n) = self.piano_notes_mut(tg) {
            for &i in v.iter().rev() {
                if i < n.len() {
                    n.remove(i);
                }
            }
        }
        // the selection follows the removal
        let sel = &mut self.studio.piano.selected;
        sel.retain(|s| !v.contains(s));
        for s in sel.iter_mut() {
            *s -= v.iter().filter(|&&d| d < *s).count();
        }
    }

    fn piano_slice(&mut self, index: usize, at: f64) {
        let mut next = self
            .studio
            .clips
            .iter()
            .flat_map(|c| c.notes.iter())
            .count() as i32
            + 1000;
        self.piano_run(|n| {
            ops::slice(n, index, at, &mut || {
                next += 1;
                next
            })
        });
    }

    fn piano_targets(&mut self) -> Vec<usize> {
        self.piano_target();
        self.studio.piano.selected.clone()
    }

    fn piano_quantize(&mut self) {
        let grid = self.studio.piano.grid_beats();
        let s = ops::QuantizeSettings {
            grid: if grid > 0.0 { grid } else { 0.25 },
            ..Default::default()
        };
        let changed = self.edit(|a| {
            a.piano_run(|n| {
                let t = ops::selected_or_all(n);
                ops::quantize(n, &t, &s)
            })
        });
        self.studio.status_message = if changed {
            "Quantized.".into()
        } else {
            "Nothing to quantize.".into()
        };
    }

    /// The grid menu's pick.
    pub(super) fn piano_grid_action(&mut self, id: u32) {
        if let Some(i) = id.checked_sub(GRID_BASE) {
            if (i as usize) < GRIDS.len() {
                self.studio.piano.grid_idx = i as usize;
            }
        }
    }

    /// A key while the MIDI Editor has the keyboard. Returns true when it was used.
    pub fn piano_key(&mut self, k: PianoKey, shift: bool, cmd: bool, alt: bool) -> bool {
        if !self.piano_focused() {
            return false;
        }
        let grid = self.studio.piano.grid_beats();
        let edits = match k {
            PianoKey::Delete | PianoKey::Up | PianoKey::Down | PianoKey::Left | PianoKey::Right => {
                true
            }
            PianoKey::Char('x' | 'v' | 'd') => cmd,
            PianoKey::Char('q' | 'l') => !cmd,
            _ => false,
        };
        if edits && self.edit_blocked() {
            return true; // swallowed: it must not reach the arrangement's shortcuts either
        }
        match k {
            PianoKey::Delete => {
                self.edit(|a| {
                    if a.piano_ctl_delete() {
                        return true;
                    }
                    let t = a.piano_targets();
                    if t.is_empty() {
                        return false;
                    }
                    a.piano_delete_indices(&t);
                    true
                });
            }
            PianoKey::Char('a') if cmd => {
                let on = !shift;
                let n = self.piano_target().map_or(0, |t| self.piano_notes(t).len());
                self.studio.piano.selected = if on { (0..n).collect() } else { Vec::new() };
            }
            PianoKey::Char('i') if cmd => {
                let n = self.piano_target().map_or(0, |t| self.piano_notes(t).len());
                let cur = self.studio.piano.selected.clone();
                self.studio.piano.selected = (0..n).filter(|i| !cur.contains(i)).collect();
            }
            PianoKey::Char('c') if cmd => self.piano_copy(false),
            PianoKey::Char('x') if cmd => self.piano_copy(true),
            PianoKey::Char('v') if cmd => {
                self.edit(|a| a.piano_paste());
            }
            PianoKey::Char('d') if cmd => {
                self.edit(|a| a.piano_duplicate());
            }
            PianoKey::Up | PianoKey::Down => {
                let d = if k == PianoKey::Up { 1 } else { -1 } * if shift { 12 } else { 1 };
                let has_sel = !self.piano_targets().is_empty();
                let ok = self.edit(|a| {
                    a.piano_run(|n| {
                        let t = ops::selected_only(n);
                        ops::transpose(n, &t, d)
                    })
                });
                if !has_sel {
                    self.studio.status_message = "Select notes to transpose.".into();
                } else if !ok {
                    self.studio.status_message =
                        "A note would leave the MIDI range (C-1 to G9): nothing was transposed."
                            .into();
                } else {
                    self.piano_audition_blip();
                }
            }
            PianoKey::Left | PianoKey::Right => {
                let step = if alt { 1.0 / 960.0 } else { grid.max(0.0) };
                let d = if k == PianoKey::Left { -step } else { step };
                if d != 0.0 {
                    self.edit(|a| {
                        a.piano_run(|n| {
                            let t = ops::selected_only(n);
                            ops::shift_time(n, &t, d)
                        })
                    });
                }
            }
            PianoKey::Char('q') if !cmd => self.piano_quantize(),
            PianoKey::Char('l') if !cmd => {
                self.edit(|a| {
                    a.piano_run(|n| {
                        let t = ops::selected_or_all(n);
                        ops::legato(n, &t)
                    })
                });
            }
            PianoKey::Char(c @ '1'..='5') if !cmd => {
                self.studio.piano.tool = (c as u8 - b'1') as usize
            }
            _ => return false,
        }
        true
    }

    fn piano_copy(&mut self, cut: bool) {
        let t = self.piano_targets();
        let Some(tg) = self.piano_target() else {
            return;
        };
        let notes = self.piano_notes(tg).to_vec();
        let mut picked: Vec<&MidiNote> = t.iter().filter_map(|&i| notes.get(i)).collect();
        if picked.is_empty() {
            return;
        }
        picked.sort_by(|a, b| a.start.total_cmp(&b.start));
        let first = picked[0].start;
        self.studio.piano.clipboard = picked
            .iter()
            .map(|n| (n.pitch, n.start - first, n.length, n.velocity))
            .collect();
        if cut {
            self.edit(|a| {
                a.piano_delete_indices(&t);
                true
            });
        }
    }

    /// Pastes at the playhead (inside the clip), selecting the pasted notes.
    fn piano_paste(&mut self) -> bool {
        let clip = self.studio.piano.clipboard.clone();
        let Some(tg) = self.piano_target() else {
            return false;
        };
        if clip.is_empty() {
            return false;
        }
        let at = (self.studio.view.playhead_beats - self.piano_span(tg).0).max(0.0);
        let at = self.studio.piano.snap(at);
        let len = self.piano_span(tg).1;
        let Some(n) = self.piano_notes_mut(tg) else {
            return false;
        };
        let first = n.len();
        for (pitch, off, l, v) in clip {
            if at + off < len {
                n.push(MidiNote {
                    pitch,
                    start: at + off,
                    length: l.min(len - at - off).max(MIN_NOTE),
                    velocity: v,
                });
            }
        }
        let total = self.piano_notes(tg).len();
        self.studio.piano.selected = (first..total).collect();
        true
    }

    /// Copies the selected notes to just after the selection (`midi::duplicate`).
    fn piano_duplicate(&mut self) -> bool {
        let mut next = 5000;
        self.piano_run(|n| {
            let t = ops::selected_only(n);
            if t.is_empty() {
                return false;
            }
            ops::duplicate(
                n,
                &t,
                &mut || {
                    next += 1;
                    next
                },
                0.0,
            ) > 0
        })
    }
}

/// Menu ids of the grid menu.
const GRID_BASE: u32 = 1;
