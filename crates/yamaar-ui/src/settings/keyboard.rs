//! The computer keyboard as a MIDI keyboard (`Models/ComputerKeyboard.h`): layout, octave, velocity, which keys sound.
//! Plain model: the host gives each note to a `sink` closure that returns false when nothing could play it. Not saved
//! with the project (a property of the machine in front of you).
//!
//!   lower row  Z S X D C V G B H N J M , L . ; /   = semitone 0 .. 16 from the octave's C
//!   upper row  Q 2 W 3 E R 5 T 6 Y 7 U I 9 O 0 P   = semitone 12 .. 28
//!   '-' / '='  octave down / up

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Qwerty,
    Qwertz,
    Azerty,
}

pub const LAYOUT_NAMES: [&str; 3] = ["QWERTY", "QWERTZ", "AZERTY"];

impl Layout {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn from_index(i: usize) -> Layout {
        [Layout::Qwerty, Layout::Qwertz, Layout::Azerty][i.min(2)]
    }
}

pub const MIN_OCTAVE: i32 = -3;
pub const MAX_OCTAVE: i32 = 3;

/// The semitone (0..28) a key plays on a layout; `None` = not a note key. `c` is the character the key produces.
pub fn semitone_for(layout: Layout, c: char) -> Option<i32> {
    let mut c = c.to_lowercase().next().unwrap_or(c);
    match layout {
        Layout::Qwerty => {}
        Layout::Qwertz => {
            if c == 'z' {
                c = 'y';
            } else if c == 'y' {
                c = 'z';
            }
        }
        Layout::Azerty => {
            c = match c {
                'a' => 'q',
                'q' => 'a',
                'z' => 'w',
                'w' => 'z',
                ',' => 'm',
                ';' => ',',
                ':' => '.',
                '!' => '/',
                'm' => ';',
                other => other,
            };
        }
    }
    const LOWER: &str = "zsxdcvgbhnjm,l.;/";
    const UPPER: &str = "q2w3er5t6y7ui9o0p";
    if let Some(i) = LOWER.chars().position(|x| x == c) {
        return Some(i as i32);
    }
    UPPER.chars().position(|x| x == c).map(|i| 12 + i as i32)
}

#[derive(Clone, Debug)]
pub struct ComputerKeyboard {
    enabled: bool,
    layout: Layout,
    octave: i32,
    velocity: i32,
    /// Key character -> pitch it started with.
    held: BTreeMap<char, i32>,
    status_text: String,
    /// "Piano (armed MIDI track)" ...; empty = no target.
    pub target: String,
    /// Grows on every change (the page redraws).
    pub revision: u32,
}

impl Default for ComputerKeyboard {
    fn default() -> Self {
        ComputerKeyboard {
            enabled: false,
            layout: Layout::Qwerty,
            octave: 0,
            velocity: 100,
            held: BTreeMap::new(),
            status_text: String::new(),
            target: String::new(),
            revision: 0,
        }
    }
}

type Sink<'a> = &'a mut dyn FnMut(i32, i32, bool) -> bool;

impl ComputerKeyboard {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn layout(&self) -> Layout {
        self.layout
    }
    pub fn octave(&self) -> i32 {
        self.octave
    }
    pub fn velocity(&self) -> i32 {
        self.velocity
    }
    pub fn lowest_pitch(&self) -> i32 {
        60 + 12 * self.octave
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn set_enabled(&mut self, on: bool, sink: Sink) {
        if on == self.enabled {
            return;
        }
        if !on {
            self.release_all(sink);
        }
        self.enabled = on;
        self.status_text.clear();
        self.touch();
    }

    pub fn set_layout(&mut self, l: Layout, sink: Sink) {
        if l != self.layout {
            self.release_all(sink);
            self.layout = l;
            self.touch();
        }
    }

    pub fn set_octave(&mut self, o: i32) {
        let o = o.clamp(MIN_OCTAVE, MAX_OCTAVE);
        if o != self.octave {
            self.octave = o;
            self.touch();
        }
    }

    pub fn set_velocity(&mut self, v: i32) {
        let v = v.clamp(1, 127);
        if v != self.velocity {
            self.velocity = v;
            self.touch();
        }
    }

    /// True when this key press belongs to the keyboard (so S, Q, L, 1-5 and the rest must not act on it).
    pub fn would_capture(&self, c: char, ctrl: bool, alt: bool, text_focus: bool) -> bool {
        if !self.enabled || text_focus || ctrl || alt {
            return false;
        }
        let c = c.to_lowercase().next().unwrap_or(c);
        c == '-' || c == '=' || semitone_for(self.layout, c).is_some()
    }

    /// A key went down (auto-repeat included). Returns true when the keyboard used it.
    pub fn key_down(
        &mut self,
        c: char,
        ctrl: bool,
        alt: bool,
        text_focus: bool,
        sink: Sink,
    ) -> bool {
        if !self.would_capture(c, ctrl, alt, text_focus) {
            return false;
        }
        let c = c.to_lowercase().next().unwrap_or(c);
        if c == '-' || c == '=' {
            if self.held.contains_key(&c) {
                return true;
            }
            self.set_octave(self.octave + if c == '=' { 1 } else { -1 });
            return true;
        }
        if self.held.contains_key(&c) {
            return true; // auto-repeat: the note already sounds
        }
        let Some(semi) = semitone_for(self.layout, c) else {
            return false;
        };
        let pitch = self.lowest_pitch() + semi;
        if !(0..=127).contains(&pitch) {
            self.status_text = "That key is out of range at this octave.".into();
            self.touch();
            return true;
        }
        let ok = sink(pitch, self.velocity, true);
        if ok {
            self.held.insert(c, pitch);
            self.status_text.clear();
        } else {
            self.status_text =
                "No destination: arm a MIDI track (R) or select a Beat Station channel.".into();
        }
        self.touch();
        true
    }

    /// A key went up: exactly one note-off with the pitch the note started with.
    pub fn key_up(&mut self, c: char, sink: Sink) {
        let c = c.to_lowercase().next().unwrap_or(c);
        if let Some(pitch) = self.held.remove(&c) {
            sink(pitch, 0, false);
            self.touch();
        }
    }

    /// The window lost focus, the keyboard was disabled, a text field took the keys: every sounding note stops.
    pub fn release_all(&mut self, sink: Sink) {
        if self.held.is_empty() {
            return;
        }
        let held = std::mem::take(&mut self.held);
        for pitch in held.values() {
            sink(*pitch, 0, false);
        }
        self.touch();
    }

    pub fn held_pitches(&self) -> Vec<i32> {
        let mut v: Vec<i32> = self.held.values().copied().collect();
        v.sort_unstable();
        v
    }

    /// One line for the Settings page.
    pub fn status(&self) -> String {
        if !self.enabled {
            return "Off - the computer keyboard types and runs shortcuts as usual.".into();
        }
        if self.target.is_empty() {
            return "On, but nothing to play: arm a MIDI track (R) or select a Beat Station channel."
                .into();
        }
        let mut s = format!("On - plays {}", self.target);
        if !self.status_text.is_empty() {
            s.push_str(". ");
            s.push_str(&self.status_text);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_and_octaves() {
        use Layout::*;
        assert_eq!(semitone_for(Qwerty, 'z'), Some(0));
        assert_eq!(semitone_for(Qwerty, 's'), Some(1));
        assert_eq!(semitone_for(Qwerty, 'm'), Some(11));
        assert_eq!(semitone_for(Qwerty, ','), Some(12));
        assert_eq!(semitone_for(Qwerty, 'q'), Some(12));
        assert_eq!(semitone_for(Qwerty, 'u'), Some(23));
        assert_eq!(semitone_for(Qwerty, 'p'), Some(28));
        assert_eq!(semitone_for(Qwerty, '1'), None);
        assert_eq!(semitone_for(Qwerty, 'a'), None);
        assert_eq!(semitone_for(Qwertz, 'y'), Some(0));
        assert_eq!(semitone_for(Qwertz, 'z'), Some(21));
        assert_eq!(semitone_for(Azerty, 'w'), Some(0));

        let mut kb = ComputerKeyboard::default();
        let mut none = |_: i32, _: i32, _: bool| true;
        kb.set_enabled(true, &mut none);
        assert_eq!(kb.lowest_pitch(), 60);
        kb.set_octave(1);
        assert_eq!(kb.lowest_pitch(), 72);
        kb.set_octave(-9);
        assert_eq!((kb.octave(), kb.lowest_pitch()), (MIN_OCTAVE, 24));
        kb.set_octave(9);
        assert_eq!((kb.octave(), kb.lowest_pitch()), (MAX_OCTAVE, 96));
        kb.set_velocity(500);
        assert_eq!(kb.velocity(), 127);
        kb.set_velocity(-3);
        assert_eq!(kb.velocity(), 1);
    }

    #[test]
    fn note_on_off_octave_keys_modifiers_and_focus() {
        let mut kb = ComputerKeyboard::default();
        let got: std::cell::RefCell<Vec<(i32, i32, bool)>> = Default::default();
        let mut sink = |p: i32, v: i32, on: bool| {
            got.borrow_mut().push((p, v, on));
            true
        };
        // disabled: nothing is taken
        assert!(!kb.key_down('z', false, false, false, &mut sink));
        kb.set_enabled(true, &mut sink);
        kb.set_velocity(90);
        assert!(kb.key_down('z', false, false, false, &mut sink));
        assert!(kb.key_down('z', false, false, false, &mut sink)); // auto-repeat
        assert!(kb.key_down('c', false, false, false, &mut sink)); // a chord
        assert_eq!(kb.held_pitches(), vec![60, 64]);
        kb.key_up('z', &mut sink);
        assert_eq!(kb.held_pitches(), vec![64]);
        // octave up while C is held: the sounding note keeps its pitch
        assert!(kb.key_down('=', false, false, false, &mut sink));
        assert_eq!(kb.octave(), 1);
        assert!(kb.key_down('z', false, false, false, &mut sink));
        assert!(kb.key_down('-', false, false, false, &mut sink));
        assert_eq!(kb.octave(), 0);
        kb.key_up('c', &mut sink);
        // modifiers and text focus: not notes
        assert!(!kb.key_down('s', true, false, false, &mut sink));
        assert!(!kb.key_down('z', false, true, false, &mut sink));
        assert!(!kb.key_down('z', false, false, true, &mut sink));
        kb.release_all(&mut sink);
        assert!(kb.held_pitches().is_empty());
        kb.key_down('z', false, false, false, &mut sink);
        kb.set_enabled(false, &mut sink);
        assert!(kb.held_pitches().is_empty());
        kb.set_enabled(true, &mut sink);
        kb.set_octave(MAX_OCTAVE);
        let n = got.borrow().len();
        kb.key_down('p', false, false, false, &mut sink); // 96 + 28 = 124: in range
        assert_eq!(got.borrow().len(), n + 1);
        let got = got.into_inner();
        let ons = got.iter().filter(|e| e.2).count();
        let offs = got.iter().filter(|e| !e.2).count();
        assert_eq!(ons, offs + 1, "every released note had exactly one off"); // 'p' still sounds
        assert_eq!(got[0], (60, 90, true));
        assert!(got.contains(&(72, 90, true)));
    }

    #[test]
    fn without_a_destination_the_keys_are_still_taken_and_the_status_says_why() {
        let mut kb = ComputerKeyboard::default();
        let mut refuse = |_: i32, _: i32, _: bool| false;
        assert!(kb.status().starts_with("Off"));
        kb.set_enabled(true, &mut refuse);
        assert!(kb.status().starts_with("On, but nothing to play"));
        assert!(kb.key_down('z', false, false, false, &mut refuse));
        assert!(kb.held_pitches().is_empty());
        kb.target = "Piano (armed MIDI track)".into();
        assert_eq!(
            kb.status(),
            "On - plays Piano (armed MIDI track). No destination: arm a MIDI track (R) or select a Beat Station channel."
        );
    }
}
