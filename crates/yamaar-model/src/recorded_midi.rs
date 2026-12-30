//! Putting recorded MIDI notes and controller events into the project (port of the JUCE `MockProject::addRecordedMidi`): they go
//! into the MIDI clip under the start of the recording (or a new clip from the bar before the first note). With
//! `settings.midi_replace` the notes that start inside the recorded range are removed first (replace); otherwise the
//! recording is added to what is there (overdub).
//!
//! NOT PORTED: looped clips (the model has no clip loop), a frozen track gets no take.

use crate::clip::{control_max, control_min};
use crate::{Clip, ClipKind, ControlEvent, Note, Project, TrackKind};
use yamaar_core::Obj;

const EPS: f64 = 1.0e-9;
/// The shortest note a recording makes (1/64 beat), and the shortest the overlap fix leaves (1/256 beat).
pub const MIN_RECORDED_LENGTH: f64 = 1.0 / 64.0;
const MIN_LENGTH: f64 = 1.0 / 256.0;

/// One note the recorder heard, on the timeline (beats).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedNote {
    pub pitch: i64,
    pub start: f64,
    pub length: f64,
    pub velocity: i64,
}

/// One controller event the recorder heard, on the timeline (beats).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedControl {
    /// One of `clip::control_kind`.
    pub kind: i64,
    pub number: i64,
    pub beat: f64,
    pub value: i64,
}

/// What one track recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiTake {
    pub track_id: i64,
    pub notes: Vec<RecordedNote>,
    pub controls: Vec<RecordedControl>,
}

/// Two notes of one pitch never sound at once (`midi::fixOverlaps`): an earlier note is cut where the next one starts;
/// the same note twice (starts closer than 1/256 beat) keeps the longer, louder one. Returns true when something changed.
pub fn fix_overlaps(notes: &mut Vec<Note>) -> bool {
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by(|&a, &b| {
        (notes[a].pitch, notes[a].start)
            .partial_cmp(&(notes[b].pitch, notes[b].start))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut remove = vec![false; notes.len()];
    let mut any = false;
    for k in 1..order.len() {
        let (p, c) = (order[k - 1], order[k]);
        if remove[p] || notes[p].pitch != notes[c].pitch {
            continue;
        }
        if notes[c].start < notes[p].start + notes[p].length - EPS {
            if notes[c].start - notes[p].start < MIN_LENGTH {
                notes[c].length = notes[c].length.max(notes[p].length);
                notes[c].velocity = notes[c].velocity.max(notes[p].velocity);
                remove[p] = true;
            } else {
                notes[p].length = notes[c].start - notes[p].start;
            }
            any = true;
        }
    }
    if any {
        let mut i = 0;
        notes.retain(|_| {
            i += 1;
            !remove[i - 1]
        });
    }
    any
}

/// Adds the takes; `from` .. `to` is the recorded range in beats. Returns the number of notes added. A take for a
/// track that is gone or is not a MIDI track is skipped. Nothing at all happens when no take has notes and replace is off.
pub fn add_recorded_midi(p: &mut Project, takes: &[MidiTake], from: f64, to: f64) -> usize {
    let replace = p.settings.midi_replace;
    if !takes
        .iter()
        .any(|t| !t.notes.is_empty() || !t.controls.is_empty())
        && !replace
    {
        return 0;
    }
    let bar = p.settings.sig_num.max(1) as f64;
    let mut added = 0;
    for take in takes {
        let is_midi = p
            .track(take.track_id)
            .is_some_and(|t| t.kind == TrackKind::Midi && !t.is_frozen());
        if !is_midi || (take.notes.is_empty() && take.controls.is_empty() && !replace) {
            continue;
        }
        let (mut first, mut last) = (from, to);
        for n in &take.notes {
            first = first.min(n.start);
            last = last.max(n.start + n.length);
        }
        for e in &take.controls {
            first = first.min(e.beat);
            last = last.max(e.beat);
        }
        // the clip under the start of the recording, or a new one from the bar before the first note
        let found = p.clips.iter().position(|c| {
            c.track_id == take.track_id
                && c.kind == ClipKind::Midi
                && c.start <= first + EPS
                && c.start + c.length > first + EPS
        });
        let index = match found {
            Some(i) => i,
            None => {
                let start = (first / bar).floor() * bar;
                let length = bar.max(((last - start) / bar - EPS).ceil() * bar);
                let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                let name = p
                    .track(take.track_id)
                    .map(|t| format!("{} Rec", t.name))
                    .unwrap_or_default();
                p.clips
                    .push(new_midi_clip(id, take.track_id, &name, start, length));
                p.clips.len() - 1
            }
        };
        let first_note_id = p
            .clips
            .iter()
            .flat_map(|c| {
                c.notes
                    .iter()
                    .map(|n| n.id)
                    .chain(c.controls.iter().map(|e| e.id))
            })
            .max()
            .unwrap_or(0)
            + 1;
        let clip = &mut p.clips[index];
        if replace {
            let origin = clip.start;
            clip.notes
                .retain(|n| !(origin + n.start >= from - EPS && origin + n.start < to - EPS));
            clip.controls
                .retain(|e| !(origin + e.beat >= from - EPS && origin + e.beat < to - EPS));
        }
        for (k, r) in take.notes.iter().enumerate() {
            clip.notes.push(Note {
                id: first_note_id + k as i64,
                pitch: r.pitch.clamp(0, 127),
                velocity: r.velocity.clamp(1, 127) as f64,
                start: (r.start - clip.start).max(0.0),
                length: r.length.max(MIN_RECORDED_LENGTH),
                raw: Obj::new(),
            });
            added += 1;
        }
        // notes and controller events share one id counter, like the original's `nextNoteId`
        let first_control_id = first_note_id + take.notes.len() as i64;
        for (k, r) in take.controls.iter().enumerate() {
            clip.controls.push(ControlEvent {
                id: first_control_id + k as i64,
                kind: r.kind,
                number: r.number,
                beat: (r.beat - clip.start).max(0.0),
                value: r.value.clamp(control_min(r.kind), control_max(r.kind)),
                raw: Obj::new(),
            });
        }
        fix_overlaps(&mut clip.notes);
        clip.controls.sort_by(|a, b| {
            a.beat
                .partial_cmp(&b.beat)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // the clip grows to the end of what was recorded (whole bars)
        let end = clip
            .notes
            .iter()
            .fold(clip.length, |e, n| e.max(n.start + n.length));
        clip.length = (end / bar - EPS).ceil() * bar;
    }
    added
}

fn new_midi_clip(id: i64, track_id: i64, name: &str, start: f64, length: f64) -> Clip {
    let mut c = Clip::new_audio(id, track_id, "", start, length);
    c.kind = ClipKind::Midi;
    c.name = name.to_string();
    c.source_length = 0.0;
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;

    fn project() -> Project {
        let mut p = Project::new("p", "P");
        p.tracks.push(Track::new(1, "Keys", TrackKind::Midi));
        p.tracks.push(Track::new(2, "Vox", TrackKind::Audio));
        p
    }
    fn note(id: i64, pitch: i64, start: f64, length: f64) -> Note {
        Note {
            id,
            pitch,
            velocity: 100.0,
            start,
            length,
            raw: Obj::new(),
        }
    }
    fn rec(pitch: i64, start: f64, length: f64) -> RecordedNote {
        RecordedNote {
            pitch,
            start,
            length,
            velocity: 90,
        }
    }
    fn take(notes: Vec<RecordedNote>) -> Vec<MidiTake> {
        vec![MidiTake {
            track_id: 1,
            notes,
            controls: Vec::new(),
        }]
    }
    /// A clip of 8 beats at bar 2 (beat 4) with notes at its beats 0, 2, 4 (timeline 4, 6, 8).
    fn with_clip() -> Project {
        let mut p = project();
        let mut c = new_midi_clip(5, 1, "Old", 4.0, 8.0);
        c.notes = vec![
            note(1, 60, 0.0, 1.0),
            note(2, 62, 2.0, 1.0),
            note(3, 64, 4.0, 1.0),
        ]
        .into();
        p.clips.push(c);
        p
    }

    #[test]
    fn with_no_notes_and_overdub_nothing_happens() {
        let mut p = project();
        assert_eq!(add_recorded_midi(&mut p, &take(vec![]), 0.0, 4.0), 0);
        assert!(p.clips.is_empty());
    }

    #[test]
    fn a_recording_without_a_clip_makes_one_from_the_bar_before_the_first_note() {
        let mut p = project();
        let n = add_recorded_midi(
            &mut p,
            &take(vec![rec(60, 5.5, 1.0), rec(64, 9.0, 0.5)]),
            5.0,
            10.0,
        );
        assert_eq!(n, 2);
        let c = &p.clips[0];
        assert_eq!(
            (c.kind.clone(), c.name.as_str(), c.start, c.length),
            (ClipKind::Midi, "Keys Rec", 4.0, 8.0)
        );
        assert_eq!(
            (c.notes[0].start, c.notes[1].start),
            (1.5, 5.0),
            "relative to the clip"
        );
        assert_eq!(c.notes[0].velocity, 90.0);
    }

    #[test]
    fn overdub_adds_to_the_clip_and_keeps_the_old_notes() {
        let mut p = with_clip();
        add_recorded_midi(&mut p, &take(vec![rec(67, 6.5, 1.0)]), 4.0, 8.0);
        assert_eq!(p.clips.len(), 1);
        assert_eq!(p.clips[0].notes.len(), 4);
    }

    #[test]
    fn replace_removes_the_notes_that_start_inside_the_recorded_range_only() {
        let mut p = with_clip();
        p.settings.midi_replace = true;
        // range beats 5..8: the old note at 6 goes; those at 4 and 8 stay (8 is the range's end)
        add_recorded_midi(&mut p, &take(vec![rec(67, 6.0, 1.0)]), 5.0, 8.0);
        let mut pitches: Vec<_> = p.clips[0].notes.iter().map(|n| n.pitch).collect();
        pitches.sort();
        assert_eq!(pitches, vec![60, 64, 67]);
    }

    #[test]
    fn replace_with_no_notes_still_clears_the_range() {
        let mut p = with_clip();
        p.settings.midi_replace = true;
        assert_eq!(add_recorded_midi(&mut p, &take(vec![]), 5.0, 8.0), 0);
        assert_eq!(p.clips[0].notes.len(), 2);
    }

    #[test]
    fn the_clip_grows_to_whole_bars_and_equal_pitches_do_not_overlap() {
        let mut p = with_clip();
        add_recorded_midi(&mut p, &take(vec![rec(60, 4.5, 9.0)]), 4.0, 14.0);
        let c = &p.clips[0];
        assert_eq!(
            c.length, 12.0,
            "a note ending at beat 13.5 (clip beat 9.5) needs 12 beats"
        );
        let mut same: Vec<_> = c.notes.iter().filter(|n| n.pitch == 60).collect();
        same.sort_by(|a, b| a.start.total_cmp(&b.start));
        assert!(same[0].start + same[0].length <= same[1].start + 1e-9);
    }

    #[test]
    fn a_take_for_an_audio_track_or_a_missing_track_is_skipped() {
        let mut p = project();
        let takes = vec![
            MidiTake {
                track_id: 2,
                notes: vec![rec(60, 1.0, 1.0)],
                controls: Vec::new(),
            },
            MidiTake {
                track_id: 9,
                notes: vec![rec(60, 1.0, 1.0)],
                controls: Vec::new(),
            },
        ];
        assert_eq!(add_recorded_midi(&mut p, &takes, 0.0, 4.0), 0);
        assert!(p.clips.is_empty());
    }

    #[test]
    fn midi_replace_is_saved_in_the_project_settings() {
        let mut p = project();
        p.settings.midi_replace = true;
        let q = Project::from_value(&p.to_value()).unwrap();
        assert!(q.settings.midi_replace);
        let q = Project::from_value(&project().to_value()).unwrap();
        assert!(!q.settings.midi_replace);
    }
}
