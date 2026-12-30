//! CP09b step 6: the notes a plug-in instrument is played with. There is no second note model: clips keep `yamaar_midi::
//! MidiNote` (pitch, velocity, start and length in beats) and `schedule_notes` turns those into `MidiEvent`s for one block.
//! A `MidiEvent` is only the block-local, timed message VST3 needs at the plug-in boundary (offset in frames, channel).
//! The live keyboard's `NoteEvent` (in `yamaar-audio-io`) has no channel or offset; the adapter of CP09d maps it with
//! offset 0 and channel 0 (that crate is not a dependency here, to keep this one free of the engine).

use yamaar_midi::MidiNote;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiKind {
    /// Velocity 1..=127 (a note-on with velocity 0 is turned into a note-off, as MIDI defines it).
    NoteOn {
        pitch: u8,
        velocity: u8,
    },
    NoteOff {
        pitch: u8,
        velocity: u8,
    },
    /// Ends every sounding note on every channel (the host sends the note-offs).
    AllNotesOff,
    /// A MIDI CC (sustain pedal = 64, mod wheel = 1, ...). Delivered as a parameter point through the plug-in's `IMidiMapping`;
    /// a controller the plug-in does not map is counted (`EventStats::unmapped`), never invented.
    ControlChange {
        cc: u8,
        value: u8,
    },
    /// 14 bit pitch bend, 0..=16383, 8192 = centre. Through `IMidiMapping` (controller 129).
    PitchBend {
        value: u16,
    },
    /// Channel pressure (aftertouch), 0..=127. Through `IMidiMapping` (controller 128).
    ChannelPressure {
        value: u8,
    },
    /// Polyphonic key pressure, 0..=127: a real VST3 event (`kPolyPressureEvent`) for a sounding note, otherwise dropped.
    PolyPressure {
        pitch: u8,
        value: u8,
    },
    /// Program change, 0..=127. Delivered as a parameter point of the plug-in's own program-change parameter
    /// (`kIsProgramChange`; value = program / step count); a plug-in without one counts it as unmapped.
    ProgramChange {
        program: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiEvent {
    /// Frame inside the block (values at or beyond the block length are moved to its last frame).
    pub offset: u32,
    /// 0..=15.
    pub channel: u8,
    pub kind: MidiKind,
}

impl MidiEvent {
    pub fn note_on(offset: u32, channel: u8, pitch: u8, velocity: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::NoteOn { pitch, velocity },
        }
    }
    pub fn control_change(offset: u32, channel: u8, cc: u8, value: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::ControlChange { cc, value },
        }
    }
    pub fn pitch_bend(offset: u32, channel: u8, value: u16) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::PitchBend { value },
        }
    }
    pub fn channel_pressure(offset: u32, channel: u8, value: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::ChannelPressure { value },
        }
    }
    pub fn poly_pressure(offset: u32, channel: u8, pitch: u8, value: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::PolyPressure { pitch, value },
        }
    }
    pub fn program_change(offset: u32, channel: u8, program: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::ProgramChange { program },
        }
    }
    pub fn note_off(offset: u32, channel: u8, pitch: u8) -> MidiEvent {
        MidiEvent {
            offset,
            channel,
            kind: MidiKind::NoteOff { pitch, velocity: 0 },
        }
    }
}

impl MidiEvent {
    /// Four words (offset, channel | tag << 8, a, b) for carrying the event through shared memory (CP09f).
    pub fn to_words(&self) -> [u32; 4] {
        let (tag, a, b) = match self.kind {
            MidiKind::NoteOn { pitch, velocity } => (1u32, pitch as u32, velocity as u32),
            MidiKind::NoteOff { pitch, velocity } => (2, pitch as u32, velocity as u32),
            MidiKind::AllNotesOff => (3, 0, 0),
            MidiKind::ControlChange { cc, value } => (4, cc as u32, value as u32),
            MidiKind::PitchBend { value } => (5, value as u32, 0),
            MidiKind::ChannelPressure { value } => (6, value as u32, 0),
            MidiKind::PolyPressure { pitch, value } => (7, pitch as u32, value as u32),
            MidiKind::ProgramChange { program } => (8, program as u32, 0),
        };
        [self.offset, self.channel as u32 | (tag << 8), a, b]
    }
    /// `None` for words that are not an event (never trusts the other process).
    pub fn from_words(w: [u32; 4]) -> Option<MidiEvent> {
        let channel = (w[1] & 0xff) as u8;
        if channel > 15 || w[2] > 0x3fff || w[3] > 127 {
            return None;
        }
        let (a, b) = (w[2], w[3] as u8);
        let kind = match w[1] >> 8 {
            1 if a < 128 => MidiKind::NoteOn {
                pitch: a as u8,
                velocity: b,
            },
            2 if a < 128 => MidiKind::NoteOff {
                pitch: a as u8,
                velocity: b,
            },
            3 => MidiKind::AllNotesOff,
            4 if a < 128 => MidiKind::ControlChange {
                cc: a as u8,
                value: b,
            },
            5 => MidiKind::PitchBend { value: a as u16 },
            6 if a < 128 => MidiKind::ChannelPressure { value: a as u8 },
            7 if a < 128 => MidiKind::PolyPressure {
                pitch: a as u8,
                value: b,
            },
            8 if a < 128 => MidiKind::ProgramChange { program: a as u8 },
            _ => return None,
        };
        Some(MidiEvent {
            offset: w[0],
            channel,
            kind,
        })
    }
}

/// The note-on and note-off events of `notes` that fall in the block `[start_beat, end_beat)`, appended to `out` (cleared
/// first) in playing order: by frame, note-offs before note-ons at the same frame. A note that began before the block and is
/// still sounding is not started again. Not for the audio thread (it sorts); fill `out` before the block is processed.
/// Nothing is produced for a tempo or sample rate that is not positive and finite, or an empty range.
pub fn schedule_notes(
    notes: &[MidiNote],
    channel: u8,
    start_beat: f64,
    end_beat: f64,
    tempo_bpm: f64,
    sample_rate: f64,
    out: &mut Vec<MidiEvent>,
) {
    out.clear();
    let ok = [start_beat, end_beat, tempo_bpm, sample_rate]
        .iter()
        .all(|v| v.is_finite())
        && tempo_bpm > 0.0
        && sample_rate > 0.0
        && end_beat > start_beat;
    if !ok {
        return;
    }
    let per_beat = sample_rate * 60.0 / tempo_bpm;
    let frames = ((end_beat - start_beat) * per_beat)
        .round()
        .clamp(1.0, u32::MAX as f64) as u32;
    let at = |beat: f64| (((beat - start_beat) * per_beat).round().max(0.0) as u32).min(frames - 1);
    let inside = |beat: f64| beat >= start_beat && beat < end_beat;
    for n in notes {
        if n.pitch > 127
            || n.velocity == 0
            || !n.start.is_finite()
            || !n.length.is_finite()
            || n.length <= 0.0
        {
            continue;
        }
        if inside(n.start) {
            out.push(MidiEvent::note_on(
                at(n.start),
                channel,
                n.pitch,
                n.velocity.min(127),
            ));
        }
        let end = n.start + n.length;
        if inside(end) {
            out.push(MidiEvent::note_off(at(end), channel, n.pitch));
        }
    }
    out.sort_by_key(|e| (e.offset, matches!(e.kind, MidiKind::NoteOn { .. })));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(pitch: u8, velocity: u8, start: f64, length: f64) -> MidiNote {
        MidiNote {
            pitch,
            velocity,
            start,
            length,
        }
    }
    fn run(notes: &[MidiNote], a: f64, b: f64) -> Vec<MidiEvent> {
        let mut out = vec![MidiEvent::note_on(9, 9, 9, 9)]; // must be cleared
                                                            // 120 bpm at 48 kHz: 24000 frames per beat
        schedule_notes(notes, 3, a, b, 120.0, 48_000.0, &mut out);
        out
    }

    #[test]
    fn notes_inside_a_block_become_timed_events_in_playing_order() {
        let out = run(
            &[note(60, 100, 1.25, 0.125), note(64, 90, 1.0, 0.25)],
            1.0,
            1.5,
        );
        assert_eq!(
            out,
            [
                MidiEvent::note_on(0, 3, 64, 90),
                MidiEvent::note_off(6000, 3, 64),
                MidiEvent::note_on(6000, 3, 60, 100),
                MidiEvent::note_off(9000, 3, 60),
            ]
        );
    }

    #[test]
    fn a_sounding_note_is_not_restarted_and_its_end_falls_in_the_later_block() {
        let n = [note(60, 100, 0.5, 1.0)];
        assert_eq!(run(&n, 1.0, 2.0), [MidiEvent::note_off(12_000, 3, 60)]);
        assert!(
            run(&n, 1.0, 1.5).is_empty(),
            "a note ending exactly at the block end ends in the next block"
        );
        assert!(run(&n, 2.0, 2.5).is_empty());
        assert_eq!(
            run(&n, 0.0, 0.5).len(),
            0,
            "starts exactly at the block end: belongs to the next block"
        );
        assert_eq!(run(&n, 0.5, 1.0)[0], MidiEvent::note_on(0, 3, 60, 100));
    }

    #[test]
    fn unusable_notes_and_unusable_ranges_give_nothing() {
        assert!(run(
            &[
                note(200, 100, 0.1, 0.1),
                note(60, 0, 0.1, 0.1),
                note(60, 5, 0.1, 0.0),
                note(60, 5, f64::NAN, 1.0)
            ],
            0.0,
            1.0
        )
        .is_empty());
        let mut out = vec![MidiEvent::note_on(0, 0, 1, 1)];
        for (a, b, t, r) in [
            (1.0, 1.0, 120.0, 48e3),
            (0.0, 1.0, 0.0, 48e3),
            (0.0, 1.0, 120.0, f64::NAN),
            (0.0, f64::INFINITY, 120.0, 48e3),
        ] {
            schedule_notes(&[note(60, 9, 0.5, 0.2)], 0, a, b, t, r, &mut out);
            assert!(out.is_empty());
        }
    }

    #[test]
    fn velocity_above_127_is_limited() {
        assert_eq!(
            run(&[note(60, 255, 0.0, 0.5)], 0.0, 1.0)[0],
            MidiEvent::note_on(0, 3, 60, 127)
        );
    }
}
