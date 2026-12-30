//! The MIDI Editor's Velocity, Chords, Tools and View menus (`PianoRollView` toolbar). Every pick that changes notes is
//! one undo step (`edit`) and works on the selected notes, or on all notes when none is selected - except Chords, which
//! builds on the selected notes only. The operations themselves are `yamaar_midi::ops` / `yamaar_midi::chords`.

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::pianoroll::{toolbar_rect, TbItem};
use yamaar_midi::{chords, ops};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PianoMenu {
    Velocity,
    Chords,
    Tools,
    View,
}

// velocity
const V_SET: u32 = 100; // + 0..4: 32 / 64 / 96 / 127
const V_PLUS: u32 = 110;
const V_MINUS: u32 = 111;
const V_LOUDER: u32 = 112;
const V_SOFTER: u32 = 113;
const V_RAMP_UP: u32 = 114;
const V_RAMP_DOWN: u32 = 115;
const V_COMPRESS: u32 = 116;
const V_RANDOM: u32 = 117;
const V_HUMANIZE: u32 = 118;
// chords
const C_PRESET: u32 = 200; // + preset index
const C_SCALE3: u32 = 260;
const C_SCALE4: u32 = 261;
// tools
const T_UP: u32 = 300;
const T_DOWN: u32 = 301;
const T_OCT_UP: u32 = 302;
const T_OCT_DOWN: u32 = 303;
const T_DEGREE_UP: u32 = 304;
const T_DEGREE_DOWN: u32 = 305;
const T_SNAP_SCALE: u32 = 306;
const T_LEGATO: u32 = 307;
const T_FIX_OVERLAPS: u32 = 308;
const T_DOUBLE: u32 = 309;
const T_HALVE: u32 = 310;
const T_HUMANIZE_TIME: u32 = 311;
const T_SELECT_ALL: u32 = 312;
const T_SELECT_NONE: u32 = 313;
const T_INVERT: u32 = 314;
const T_DUPLICATE: u32 = 315;
// view
const W_ZOOM_IN: u32 = 400;
const W_ZOOM_OUT: u32 = 401;
const W_ZOOM_RESET: u32 = 402;
const W_FIT: u32 = 403;
const W_START: u32 = 404;

fn next_note_id(n: &[yamaar_midi::types::Note]) -> i32 {
    n.iter().map(|x| x.id).max().unwrap_or(0) + 1
}

impl StudioApp {
    pub(super) fn open_piano_menu(&mut self, which: PianoMenu, zone: Rect) {
        let has_key = self.studio.piano.scale_active();
        let mut it: Vec<MenuItem> = Vec::new();
        let tb = match which {
            PianoMenu::Velocity => {
                for (i, v) in [32, 64, 96, 127].iter().enumerate() {
                    it.push(MenuItem::new(V_SET + i as u32, &format!("Set to {v}")));
                }
                it.push(MenuItem::separator());
                it.push(MenuItem::new(V_PLUS, "Louder (+10)"));
                it.push(MenuItem::new(V_MINUS, "Softer (-10)"));
                it.push(MenuItem::new(V_LOUDER, "Scale up (x1.25)"));
                it.push(MenuItem::new(V_SOFTER, "Scale down (x0.8)"));
                it.push(MenuItem::separator());
                it.push(MenuItem::new(V_RAMP_UP, "Ramp up (30 to 120)"));
                it.push(MenuItem::new(V_RAMP_DOWN, "Ramp down (120 to 30)"));
                it.push(MenuItem::new(V_COMPRESS, "Compress (halve the spread)"));
                it.push(MenuItem::new(V_RANDOM, "Random (50 to 110)"));
                it.push(MenuItem::new(V_HUMANIZE, "Humanize (+/-10)"));
                TbItem::Velocity
            }
            PianoMenu::Chords => {
                for (i, p) in chords::CHORD_PRESETS.iter().enumerate() {
                    it.push(MenuItem::new(C_PRESET + i as u32, p.name));
                }
                it.push(MenuItem::separator());
                it.push(MenuItem::enabled(
                    C_SCALE3,
                    "Scale chord (3 notes)",
                    has_key,
                ));
                it.push(MenuItem::enabled(
                    C_SCALE4,
                    "Scale chord (4 notes)",
                    has_key,
                ));
                TbItem::Chords
            }
            PianoMenu::Tools => {
                it.push(MenuItem::new(T_UP, "Transpose up (semitone)"));
                it.push(MenuItem::new(T_DOWN, "Transpose down (semitone)"));
                it.push(MenuItem::new(T_OCT_UP, "Transpose up (octave)"));
                it.push(MenuItem::new(T_OCT_DOWN, "Transpose down (octave)"));
                it.push(MenuItem::enabled(
                    T_DEGREE_UP,
                    "Up one scale degree",
                    has_key,
                ));
                it.push(MenuItem::enabled(
                    T_DEGREE_DOWN,
                    "Down one scale degree",
                    has_key,
                ));
                it.push(MenuItem::enabled(
                    T_SNAP_SCALE,
                    "Snap pitches to the scale",
                    has_key,
                ));
                it.push(MenuItem::separator());
                it.push(MenuItem::new(T_LEGATO, "Legato"));
                it.push(MenuItem::new(T_FIX_OVERLAPS, "Fix overlaps"));
                it.push(MenuItem::new(T_DOUBLE, "Double the length"));
                it.push(MenuItem::new(T_HALVE, "Halve the length"));
                it.push(MenuItem::new(T_HUMANIZE_TIME, "Humanize timing"));
                it.push(MenuItem::separator());
                it.push(MenuItem::new(T_DUPLICATE, "Duplicate after the selection"));
                it.push(MenuItem::new(T_SELECT_ALL, "Select all"));
                it.push(MenuItem::new(T_SELECT_NONE, "Select none"));
                it.push(MenuItem::new(T_INVERT, "Invert selection"));
                TbItem::Tools
            }
            PianoMenu::View => {
                it.push(MenuItem::new(W_ZOOM_IN, "Zoom in"));
                it.push(MenuItem::new(W_ZOOM_OUT, "Zoom out"));
                it.push(MenuItem::new(W_ZOOM_RESET, "Reset zoom"));
                it.push(MenuItem::new(W_FIT, "Fit the clip"));
                it.push(MenuItem::new(W_START, "Scroll to the start"));
                TbItem::View
            }
        };
        let r = toolbar_rect(tb);
        self.popup = Some(Popup::new(
            PopupKind::PianoMenu,
            zone.x + r.x,
            zone.y + r.y + r.h,
            0.0,
            it,
            None,
        ));
    }

    pub(super) fn piano_menu_action(&mut self, id: u32) {
        let grid = self.studio.piano.grid_beats();
        let key = self
            .studio
            .piano
            .scale_active()
            .then(|| self.studio.piano.key());
        let msg = |a: &mut StudioApp, changed: bool, done: &str| {
            a.studio.status_message = if changed {
                done.into()
            } else {
                "Nothing changed.".into()
            };
        };
        macro_rules! run {
            ($done:expr, |$n:ident, $t:ident| $body:expr) => {{
                let changed = self.edit(|a| {
                    a.piano_run(|$n| {
                        let $t = ops::selected_or_all($n);
                        $body
                    })
                });
                msg(self, changed, $done);
            }};
        }
        match id {
            i if (V_SET..V_SET + 4).contains(&i) => {
                let v = [32, 64, 96, 127][(i - V_SET) as usize];
                run!("Velocity set.", |n, t| ops::set_velocity(n, &t, v));
            }
            V_PLUS => run!("Louder.", |n, t| ops::add_velocity(n, &t, 10)),
            V_MINUS => run!("Softer.", |n, t| ops::add_velocity(n, &t, -10)),
            V_LOUDER => run!("Scaled up.", |n, t| ops::scale_velocity(n, &t, 1.25)),
            V_SOFTER => run!("Scaled down.", |n, t| ops::scale_velocity(n, &t, 0.8)),
            V_RAMP_UP => run!("Ramped up.", |n, t| ops::ramp_velocity(n, &t, 30, 120)),
            V_RAMP_DOWN => run!("Ramped down.", |n, t| ops::ramp_velocity(n, &t, 120, 30)),
            V_COMPRESS => run!("Compressed.", |n, t| ops::compress_velocity(n, &t, 0.5)),
            V_RANDOM => run!("Randomised.", |n, t| ops::random_velocity(
                n, &t, 50, 110, 1
            )),
            V_HUMANIZE => run!("Humanised.", |n, t| ops::humanize_velocity(n, &t, 10, 1)),
            i if (C_PRESET..C_PRESET + 60).contains(&i) => {
                let preset = (i - C_PRESET) as i32;
                self.piano_build_chords(move |root| chords::build_chord(root, preset, 0));
            }
            C_SCALE3 | C_SCALE4 => {
                if let Some(k) = key {
                    let size = if id == C_SCALE3 { 3 } else { 4 };
                    self.piano_build_chords(move |root| chords::diatonic_chord(&k, root, size));
                }
            }
            T_UP => run!("Transposed.", |n, t| ops::transpose(n, &t, 1)),
            T_DOWN => run!("Transposed.", |n, t| ops::transpose(n, &t, -1)),
            T_OCT_UP => run!("Transposed.", |n, t| ops::transpose(n, &t, 12)),
            T_OCT_DOWN => run!("Transposed.", |n, t| ops::transpose(n, &t, -12)),
            T_DEGREE_UP | T_DEGREE_DOWN | T_SNAP_SCALE => {
                if let Some(k) = key {
                    match id {
                        T_DEGREE_UP => run!("Moved in the scale.", |n, t| ops::transpose_scale(
                            n, &t, &k, 1
                        )),
                        T_DEGREE_DOWN => run!("Moved in the scale.", |n, t| ops::transpose_scale(
                            n, &t, &k, -1
                        )),
                        _ => run!("Snapped to the scale.", |n, t| ops::snap_pitches_to_scale(
                            n, &t, &k
                        )),
                    }
                }
            }
            T_LEGATO => run!("Legato.", |n, t| ops::legato(n, &t)),
            T_FIX_OVERLAPS => {
                let changed = self.edit(|a| a.piano_run(ops::fix_overlaps));
                msg(self, changed, "Overlaps fixed.");
            }
            T_DOUBLE => run!("Lengthened.", |n, t| ops::scale_length(n, &t, 2.0)),
            T_HALVE => run!("Shortened.", |n, t| ops::scale_length(n, &t, 0.5)),
            T_HUMANIZE_TIME => run!("Humanised.", |n, t| ops::humanize_timing(n, &t, 0.02, 1)),
            T_DUPLICATE => {
                let changed = self.edit(|a| {
                    a.piano_run(|n| {
                        let t = ops::selected_or_all(n);
                        let mut next = next_note_id(n) - 1;
                        ops::duplicate(
                            n,
                            &t,
                            &mut || {
                                next += 1;
                                next
                            },
                            grid,
                        ) > 0
                    })
                });
                msg(self, changed, "Duplicated.");
            }
            T_SELECT_ALL => {
                self.edit(|a| {
                    a.piano_run(|n| {
                        ops::select_all(n, true);
                        true
                    })
                });
            }
            T_SELECT_NONE => {
                self.edit(|a| {
                    a.piano_run(|n| {
                        ops::select_all(n, false);
                        true
                    })
                });
            }
            T_INVERT => {
                self.edit(|a| {
                    a.piano_run(|n| {
                        ops::invert_selection(n);
                        true
                    })
                });
            }
            W_ZOOM_IN => self.piano_set_zoom(self.studio.piano.ppb * 1.5),
            W_ZOOM_OUT => self.piano_set_zoom(self.studio.piano.ppb / 1.5),
            W_ZOOM_RESET => self.piano_set_zoom(48.0),
            W_FIT => {
                if let Some(tg) = self.piano_target() {
                    let len = self.piano_span(tg).1.max(1.0);
                    let (gw, _) = self.piano_grid_size();
                    self.piano_set_zoom(f64::from(gw) / len);
                    let y = self.studio.piano.scroll_y;
                    self.piano_set_scroll(0.0, y);
                }
            }
            W_START => {
                let y = self.studio.piano.scroll_y;
                self.piano_set_scroll(0.0, y);
            }
            _ => {}
        }
    }

    /// Adds the chord of every selected note on top of it (same start, length and velocity); the new notes are selected too.
    fn piano_build_chords(&mut self, chord: impl Fn(i32) -> Vec<i32>) {
        let changed = self.edit(|a| {
            a.piano_run(|n| {
                let roots: Vec<_> = n.iter().filter(|x| x.selected).cloned().collect();
                if roots.is_empty() {
                    return false;
                }
                let mut next = next_note_id(n) - 1;
                let mut added = Vec::new();
                for r in &roots {
                    for p in chord(r.pitch) {
                        let exists =
                            n.iter()
                                .chain(added.iter())
                                .any(|x: &yamaar_midi::types::Note| {
                                    x.pitch == p && (x.start - r.start).abs() < 1e-9
                                });
                        if p == r.pitch || exists {
                            continue;
                        }
                        next += 1;
                        let mut c = r.clone();
                        c.id = next;
                        c.pitch = p;
                        c.selected = true;
                        added.push(c);
                    }
                }
                let any = !added.is_empty();
                n.extend(added);
                any
            })
        });
        self.studio.status_message = if changed {
            "Chord built.".into()
        } else {
            "Select a note to build a chord on.".into()
        };
    }
}
