//! Turns the MIDI messages heard while recording into notes (port of the JUCE `AudioEngine::pollMidiRecording` and
//! `stopMidiRecording`). Pure logic: the caller says WHEN (a timeline position in beats) each message arrived.
//!
//! Rules (as in the original): a message before the recording's start beat (count-in, pre-roll) or outside the punch range
//! is dropped; a note-off pairs with the oldest note-on of that track, channel and pitch; a note released after the loop
//! wrapped ends at the loop end; a note still sounding at the punch-out ends there; notes still held when the recording
//! stops end at the stop position; no note is shorter than 1/64 beat.
//!
//! Controller messages (CC, pitch bend, channel pressure, polyphonic pressure) are kept as events at their arrival beat, inside
//! the same start / punch range; program change is not recorded (as in the original).

use std::collections::{BTreeMap, HashMap};
use yamaar_model::recorded_midi::MIN_RECORDED_LENGTH;
use yamaar_model::{control_kind, MidiTake, RecordedControl, RecordedNote};

const EPS: f64 = 1.0e-9;

/// Where a recording's notes are kept and what the take covers.
pub struct Finished {
    pub takes: Vec<MidiTake>,
    /// The recorded range on the timeline, in beats.
    pub from: f64,
    pub to: f64,
}

/// A controller message as an event (`None` for notes, program change and anything else).
fn control_of(kind: u8, d1: u8, d2: u8, beat: f64) -> Option<RecordedControl> {
    let (d1, d2) = (i64::from(d1 & 0x7F), i64::from(d2 & 0x7F));
    let (kind, number, value) = match kind {
        0xB0 => (control_kind::CC, d1, d2),
        0xE0 => (control_kind::PITCH_BEND, 0, (d1 | (d2 << 7)) - 8192),
        0xD0 => (control_kind::CHANNEL_PRESSURE, 0, d1),
        0xA0 => (control_kind::POLY_PRESSURE, d1, d2),
        _ => return None,
    };
    Some(RecordedControl {
        kind,
        number,
        beat,
        value,
    })
}

pub struct MidiRecorder {
    from_beats: f64,
    punch: Option<(f64, f64)>,
    loop_end: Option<f64>,
    /// (track, channel * 128 + pitch) -> note-ons not released yet: (beat, velocity).
    held: HashMap<(i64, u16), Vec<(f64, u8)>>,
    takes: BTreeMap<i64, (Vec<RecordedNote>, Vec<RecordedControl>)>,
    note_count: usize,
    last_beat: f64,
}

impl MidiRecorder {
    /// `from_beats`: where the recording starts (the playhead); `punch`: the punch range; `loop_end`: the loop's end
    /// while the loop is on (a note released after the wrap ends there).
    pub fn new(from_beats: f64, punch: Option<(f64, f64)>, loop_end: Option<f64>) -> MidiRecorder {
        MidiRecorder {
            from_beats,
            punch,
            loop_end,
            held: HashMap::new(),
            takes: BTreeMap::new(),
            note_count: 0,
            last_beat: 0.0,
        }
    }

    /// Notes recorded so far (released notes only).
    pub fn note_count(&self) -> usize {
        self.note_count
    }

    fn keep(&self, beat: f64) -> bool {
        if beat < self.from_beats - EPS {
            return false;
        }
        match self.punch {
            Some((a, b)) => beat >= a - EPS && beat < b - EPS,
            None => true,
        }
    }

    /// One channel message (`status`, two data bytes) that reached `track` at timeline position `beat`.
    pub fn push(&mut self, track: i64, status: u8, d1: u8, d2: u8, beat: f64) {
        self.last_beat = beat;
        let (kind, channel) = (status & 0xF0, u16::from(status & 0x0F));
        let key = (track, channel * 128 + u16::from(d1 & 0x7F));
        if let Some(control) = control_of(kind, d1, d2, beat) {
            if self.keep(beat) {
                self.takes.entry(track).or_default().1.push(control);
            }
            return;
        }
        if kind == 0x90 && d2 > 0 {
            self.held.entry(key).or_default().push((beat, d2));
        } else if kind == 0x80 || kind == 0x90 {
            let Some(list) = self.held.get_mut(&key) else {
                return;
            };
            if list.is_empty() {
                return;
            }
            let (start, velocity) = list.remove(0);
            let mut end = beat;
            if end < start {
                if let Some(le) = self.loop_end {
                    end = le;
                }
            }
            if !self.keep(start) {
                return;
            }
            if let Some((_, out)) = self.punch {
                end = end.min(out);
            }
            self.takes.entry(track).or_default().0.push(RecordedNote {
                pitch: i64::from(d1 & 0x7F),
                start,
                length: (end - start).max(MIN_RECORDED_LENGTH),
                velocity: i64::from(velocity),
            });
            self.note_count += 1;
        }
    }

    /// Ends the recording at timeline position `stop_beat`: notes still held end there.
    pub fn finish(mut self, stop_beat: f64) -> Finished {
        let stop = stop_beat.max(self.last_beat);
        let mut open: Vec<_> = std::mem::take(&mut self.held).into_iter().collect();
        open.sort_by_key(|a| a.0); // the same result every time
        for ((track, key), list) in open {
            for (start, velocity) in list {
                if !self.keep(start) {
                    continue;
                }
                let end = self.punch.map_or(stop, |(_, out)| stop.min(out));
                self.takes.entry(track).or_default().0.push(RecordedNote {
                    pitch: i64::from(key % 128),
                    start,
                    length: (end - start).max(MIN_RECORDED_LENGTH),
                    velocity: i64::from(velocity),
                });
                self.note_count += 1;
            }
        }
        let from = self.punch.map_or(self.from_beats, |(a, _)| a);
        let to = self.punch.map_or(stop, |(_, out)| out.min(stop));
        Finished {
            takes: self
                .takes
                .into_iter()
                .map(|(track_id, (notes, controls))| MidiTake {
                    track_id,
                    notes,
                    controls,
                })
                .collect(),
            from,
            to: to.max(from),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(r: &mut MidiRecorder, t: i64, pitch: u8, vel: u8, beat: f64) {
        r.push(t, 0x90, pitch, vel, beat);
    }
    fn off(r: &mut MidiRecorder, t: i64, pitch: u8, beat: f64) {
        r.push(t, 0x80, pitch, 0, beat);
    }

    #[test]
    fn a_note_on_and_off_make_a_note() {
        let mut r = MidiRecorder::new(4.0, None, None);
        on(&mut r, 1, 60, 100, 4.5);
        off(&mut r, 1, 60, 5.5);
        let f = r.finish(6.0);
        assert_eq!(f.takes.len(), 1);
        assert_eq!(
            f.takes[0].notes,
            vec![RecordedNote {
                pitch: 60,
                start: 4.5,
                length: 1.0,
                velocity: 100
            }]
        );
        assert_eq!((f.from, f.to), (4.0, 6.0));
    }

    #[test]
    fn note_on_with_velocity_zero_is_a_note_off() {
        let mut r = MidiRecorder::new(0.0, None, None);
        on(&mut r, 1, 64, 90, 1.0);
        r.push(1, 0x90, 64, 0, 2.0);
        assert_eq!(r.note_count(), 1);
    }

    #[test]
    fn messages_before_the_start_beat_are_the_count_in_and_are_dropped() {
        let mut r = MidiRecorder::new(8.0, None, None);
        on(&mut r, 1, 60, 100, 6.0);
        off(&mut r, 1, 60, 7.0);
        on(&mut r, 1, 62, 100, 8.0);
        off(&mut r, 1, 62, 9.0);
        let f = r.finish(10.0);
        assert_eq!(f.takes[0].notes.len(), 1);
        assert_eq!(f.takes[0].notes[0].pitch, 62);
    }

    #[test]
    fn a_note_held_at_stop_ends_at_the_stop_position_and_is_never_zero_length() {
        let mut r = MidiRecorder::new(0.0, None, None);
        on(&mut r, 1, 60, 100, 1.0);
        on(&mut r, 1, 61, 100, 3.0);
        let f = r.finish(3.0);
        let n = &f.takes[0].notes;
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].pitch, n[0].length), (60, 2.0));
        assert_eq!((n[1].pitch, n[1].length), (61, MIN_RECORDED_LENGTH));
    }

    #[test]
    fn punch_drops_notes_outside_and_cuts_a_note_at_the_punch_out() {
        let mut r = MidiRecorder::new(0.0, Some((4.0, 8.0)), None);
        on(&mut r, 1, 60, 100, 2.0); // before the punch-in
        off(&mut r, 1, 60, 3.0);
        on(&mut r, 1, 62, 100, 7.0);
        off(&mut r, 1, 62, 9.0); // released after the punch-out
        on(&mut r, 1, 64, 100, 8.5); // after it
        off(&mut r, 1, 64, 9.0);
        let f = r.finish(10.0);
        assert_eq!(f.takes[0].notes.len(), 1);
        assert_eq!(
            (f.takes[0].notes[0].pitch, f.takes[0].notes[0].length),
            (62, 1.0)
        );
        assert_eq!((f.from, f.to), (4.0, 8.0));
    }

    #[test]
    fn a_note_released_after_the_loop_wrapped_ends_at_the_loop_end() {
        let mut r = MidiRecorder::new(0.0, None, Some(8.0));
        on(&mut r, 1, 60, 100, 7.5);
        off(&mut r, 1, 60, 0.5); // the transport wrapped
        let f = r.finish(1.0);
        assert_eq!(f.takes[0].notes[0].length, 0.5);
    }

    #[test]
    fn each_track_and_channel_pairs_its_own_notes() {
        let mut r = MidiRecorder::new(0.0, None, None);
        on(&mut r, 1, 60, 100, 1.0);
        on(&mut r, 2, 60, 80, 1.5);
        off(&mut r, 2, 60, 2.0);
        off(&mut r, 1, 60, 3.0);
        let f = r.finish(4.0);
        assert_eq!(f.takes.len(), 2);
        assert_eq!(f.takes[0].notes[0].length, 2.0);
        assert_eq!(f.takes[1].notes[0].velocity, 80);
        // a note-off on another channel does not release it
        let mut r = MidiRecorder::new(0.0, None, None);
        r.push(1, 0x90, 60, 100, 1.0);
        r.push(1, 0x81, 60, 0, 2.0);
        assert_eq!(r.note_count(), 0);
    }

    #[test]
    fn a_note_off_without_a_note_on_is_ignored() {
        let mut r = MidiRecorder::new(0.0, None, None);
        off(&mut r, 1, 60, 1.0);
        assert!(r.finish(2.0).takes.is_empty());
    }

    #[test]
    fn controllers_are_kept_as_events_with_the_originals_values() {
        let mut r = MidiRecorder::new(0.0, None, None);
        r.push(1, 0xB0, 64, 127, 1.0); // sustain pedal
        r.push(1, 0xE0, 0x00, 0x40, 1.5); // pitch bend centre
        r.push(1, 0xE0, 0x7F, 0x7F, 1.75); // pitch bend maximum
        r.push(1, 0xD0, 90, 0, 2.0); // channel pressure
        r.push(1, 0xA0, 60, 33, 2.5); // polyphonic pressure on pitch 60
        r.push(1, 0xC0, 5, 0, 3.0); // program change: not recorded
        let f = r.finish(4.0);
        let c = &f.takes[0].controls;
        let got: Vec<_> = c
            .iter()
            .map(|e| (e.kind, e.number, e.value, e.beat))
            .collect();
        assert_eq!(
            got,
            vec![
                (control_kind::CC, 64, 127, 1.0),
                (control_kind::PITCH_BEND, 0, 0, 1.5),
                (control_kind::PITCH_BEND, 0, 8191, 1.75),
                (control_kind::CHANNEL_PRESSURE, 0, 90, 2.0),
                (control_kind::POLY_PRESSURE, 60, 33, 2.5),
            ]
        );
        assert!(f.takes[0].notes.is_empty());
    }

    #[test]
    fn controllers_before_the_start_or_outside_the_punch_are_dropped() {
        let mut r = MidiRecorder::new(4.0, Some((6.0, 8.0)), None);
        r.push(1, 0xB0, 1, 10, 3.0); // count-in
        r.push(1, 0xB0, 1, 20, 5.0); // before the punch-in
        r.push(1, 0xB0, 1, 30, 7.0); // inside
        r.push(1, 0xB0, 1, 40, 8.0); // the punch-out itself is outside
        let f = r.finish(9.0);
        let values: Vec<_> = f.takes[0].controls.iter().map(|e| e.value).collect();
        assert_eq!(values, vec![30]);
    }
}
