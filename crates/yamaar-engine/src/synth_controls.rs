//! What the built-in note renderer does with a MIDI clip's controller events (`AudioEngine.cpp` `applySustain` and the
//! `synthLevel` points, `EngineCore::applySynthLevel`):
//! * the sustain pedal (CC64, down at 64 or more) holds notes released while it is down until it comes up (or the clip ends);
//! * CC7 (volume, 100 = unity), CC11 (expression) and CC10 (pan) change the track's synth level and balance in steps.
//!
//! Pitch bend and pressure are only meant for hosted instruments and are not used by the built-in renderer (nor here).
//! All pure functions of the data, so the result does not depend on the block size.

use yamaar_model::{control_kind, ControlEvent, Note};

/// From `frame` on the synth output is scaled by `left` / `right` (until the next point).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthLevelPoint {
    pub frame: i64,
    pub left: f32,
    pub right: f32,
}

/// Lengthens notes released while the pedal is down (`applySustain`). `controls` must be sorted by beat.
pub fn apply_sustain(notes: &mut [Note], controls: &[ControlEvent], clip_length: f64) {
    let mut down: Vec<(f64, f64)> = Vec::new();
    let mut since: Option<f64> = None;
    for e in controls {
        if e.kind != control_kind::CC || e.number != 64 {
            continue;
        }
        if e.value >= 64 && since.is_none() {
            since = Some(e.beat);
        } else if e.value < 64 {
            if let Some(a) = since.take() {
                down.push((a, e.beat));
            }
        }
    }
    if let Some(a) = since {
        down.push((a, clip_length));
    }
    for n in notes.iter_mut() {
        let end = n.start + n.length;
        if let Some((_, b)) = down.iter().find(|(a, b)| end >= a - 1.0e-9 && end < *b) {
            n.length = b - n.start;
        }
    }
}

/// The gains (left, right) that CC7, CC11 and CC10 at these values make.
pub fn synth_level(volume: i64, expression: i64, pan: i64) -> (f32, f32) {
    let v = volume as f64 / 100.0;
    let x = expression as f64 / 127.0;
    let g = (v * v * x * x).clamp(0.0, 1.7) as f32;
    let p = ((pan - 64) as f64 / 63.0).clamp(-1.0, 1.0) as f32;
    (g * 1.0f32.min(1.0 - p), g * 1.0f32.min(1.0 + p))
}

/// The level / balance steps of one track from its CC7 / CC11 / CC10 events as `(frame, event)`, in any order.
/// The first point (frame 0, unity) is always there; a later point at the same frame replaces the earlier one.
pub fn synth_level_points(events: &mut [(i64, i64, i64)]) -> Vec<SynthLevelPoint> {
    // events: (frame, cc number, value)
    events.sort_by_key(|e| e.0);
    let (mut volume, mut expression, mut pan) = (100i64, 127i64, 64i64);
    let mut points = vec![SynthLevelPoint {
        frame: 0,
        left: 1.0,
        right: 1.0,
    }];
    for &(frame, number, value) in events.iter() {
        match number {
            7 => volume = value,
            11 => expression = value,
            _ => pan = value,
        }
        let (left, right) = synth_level(volume, expression, pan);
        let point = SynthLevelPoint {
            frame: frame.max(0),
            left,
            right,
        };
        match points.last_mut() {
            Some(last) if last.frame == point.frame => *last = point,
            _ => points.push(point),
        }
    }
    points
}

/// Scales one block by the step value at its first and last frame, ramped across the block (a change never clicks).
pub fn apply_synth_level(
    points: &[SynthLevelPoint],
    position: i64,
    left: &mut [f32],
    right: &mut [f32],
) {
    let n = left.len().min(right.len());
    if points.is_empty() || n == 0 {
        return;
    }
    let at = |f: i64| -> &SynthLevelPoint {
        let i = points.partition_point(|p| p.frame <= f);
        if i == 0 {
            &points[0]
        } else {
            &points[i - 1]
        }
    };
    let a = at(position);
    let b = at(position + n as i64 - 1);
    if a.left == 1.0 && a.right == 1.0 && b.left == 1.0 && b.right == 1.0 {
        return;
    }
    for i in 0..n {
        let w = if n > 1 {
            i as f32 / (n - 1) as f32
        } else {
            1.0
        };
        left[i] *= a.left + (b.left - a.left) * w;
        right[i] *= a.right + (b.right - a.right) * w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: i64, number: i64, beat: f64, value: i64) -> ControlEvent {
        ControlEvent {
            id: 0,
            kind,
            number,
            beat,
            value,
            raw: Default::default(),
        }
    }
    fn note(start: f64, length: f64) -> Note {
        Note {
            id: 1,
            pitch: 60,
            velocity: 100.0,
            start,
            length,
            raw: Default::default(),
        }
    }
    fn pedal(beat: f64, value: i64) -> ControlEvent {
        ev(control_kind::CC, 64, beat, value)
    }

    #[test]
    fn a_note_released_under_the_pedal_rings_until_it_comes_up() {
        let mut notes = [note(0.0, 1.0), note(3.0, 0.5)];
        apply_sustain(&mut notes, &[pedal(0.5, 127), pedal(2.0, 0)], 8.0);
        assert_eq!(
            notes[0].length, 2.0,
            "ends at 1.0, pedal is down: held to 2.0"
        );
        assert_eq!(notes[1].length, 0.5, "released after the pedal came up");
    }

    #[test]
    fn a_pedal_left_down_holds_to_the_clip_end_and_other_controllers_are_ignored() {
        let mut notes = [note(1.0, 1.0)];
        apply_sustain(
            &mut notes,
            &[ev(control_kind::CC, 1, 0.0, 127), pedal(0.0, 64)],
            4.0,
        );
        assert_eq!(notes[0].length, 3.0);
    }

    #[test]
    fn a_note_that_ended_before_the_pedal_went_down_is_not_touched() {
        let mut notes = [note(0.0, 1.0)];
        apply_sustain(&mut notes, &[pedal(2.0, 127)], 4.0);
        assert_eq!(notes[0].length, 1.0);
    }

    #[test]
    fn level_points_follow_cc7_cc11_and_cc10() {
        let mut e = [(100, 7, 50), (200, 10, 127), (200, 11, 127)];
        let p = synth_level_points(&mut e);
        assert_eq!(
            p[0],
            SynthLevelPoint {
                frame: 0,
                left: 1.0,
                right: 1.0
            }
        );
        assert_eq!(p[1].frame, 100);
        assert!(
            (p[1].left - 0.25).abs() < 1e-6 && (p[1].right - 0.25).abs() < 1e-6,
            "{p:?}"
        );
        assert_eq!(p.len(), 3, "two events on frame 200 make one point");
        assert!(
            (p[2].left - 0.0).abs() < 1e-6,
            "full right pan silences the left: {p:?}"
        );
        assert!((p[2].right - 0.25).abs() < 1e-6);
    }

    #[test]
    fn the_level_ramps_across_a_block_that_holds_a_change() {
        let pts = [
            SynthLevelPoint {
                frame: 0,
                left: 1.0,
                right: 1.0,
            },
            SynthLevelPoint {
                frame: 2,
                left: 0.5,
                right: 0.5,
            },
        ];
        let (mut l, mut r) = ([1.0f32; 4], [1.0f32; 4]);
        apply_synth_level(&pts, 0, &mut l, &mut r);
        assert_eq!(l[0], 1.0);
        assert!((l[3] - 0.5).abs() < 1e-6);
        assert!(l[1] < 1.0 && l[1] > l[2]);
        let (mut l2, mut r2) = ([1.0f32; 4], [1.0f32; 4]);
        apply_synth_level(&pts[..1], 0, &mut l2, &mut r2);
        assert_eq!(l2, [1.0; 4], "unity points leave the block alone");
    }
}
