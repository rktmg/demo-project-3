//! Automation recording rules (port of the original's `AutomationRecord.h`). A "take" is one touch of one control: from the
//! first change to the moment the control is let go. While a take is open every change writes the control's value at the
//! playhead into the parameter's lane; the lane between the start of the take and the playhead is replaced by what was
//! recorded, everything outside that range is left untouched. Pure functions of their arguments.

use crate::studio::AutoPoint;

/// How a take ends.
/// * `Write`: the take follows the control and ends when the control has been still for `RELEASE_SECONDS`.
/// * `Touch`: the take lasts as long as the control is held; on release the lane after that point is the old automation.
/// * `Latch`: the first touch starts the take and it goes on with the last value until the transport stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Write,
    Touch,
    Latch,
}

/// At most one point per 1/32 beat while the value moves.
pub const MIN_BEAT_STEP: f64 = 1.0 / 32.0;
/// Smaller changes (0.2 % of the range) are not a new point.
pub const MIN_VALUE_STEP: f32 = 0.002;
/// A value that does not move still gets a point every quarter beat.
pub const FLAT_BEAT_STEP: f64 = 0.25;
/// A take ends when its control has not changed for this long.
pub const RELEASE_SECONDS: f64 = 0.5;

/// One open (or finished) take of one control.
#[derive(Clone, Debug, Default)]
pub struct Take {
    pub open: bool,
    pub start_beat: f64,
    pub last_beat: f64,
    pub last_value: f32,
    pub idle_seconds: f64,
    pub recorded: Vec<AutoPoint>,
    /// Points written in this take (for the status line).
    pub written: usize,
}

/// Writes `value` (0..1) at `beat`. Returns true when the lane changed.
pub fn write(lane: &mut Vec<AutoPoint>, take: &mut Take, beat: f64, value: f32) -> bool {
    if !value.is_finite() || !beat.is_finite() {
        return false;
    }
    let value = value.clamp(0.0, 1.0);
    let beat = beat.max(0.0);

    // the playhead jumped back (loop, locate): a new pass starts here
    if take.open && beat < take.last_beat - 1.0e-9 {
        take.open = false;
    }
    if !take.open {
        take.open = true;
        take.start_beat = beat;
        take.recorded.clear();
        take.written = 0;
    }
    take.idle_seconds = 0.0;
    take.last_beat = beat;
    take.last_value = value;

    let rec = &mut take.recorded;
    match rec.last().copied() {
        None => rec.push(AutoPoint { beat, value }),
        Some(back) => {
            let moved = (value - back.value).abs() >= MIN_VALUE_STEP;
            if beat - back.beat < MIN_BEAT_STEP {
                let b = rec.last_mut().expect("not empty");
                b.beat = b.beat.max(beat);
                b.value = value;
            } else if moved || beat - back.beat >= FLAT_BEAT_STEP {
                // a long flat stretch is one segment: slide its end point along instead of adding more
                let flat_before =
                    rec.len() >= 2 && (rec[rec.len() - 2].value - value).abs() < MIN_VALUE_STEP;
                if !moved && flat_before {
                    let b = rec.last_mut().expect("not empty");
                    b.beat = beat;
                    b.value = value;
                } else {
                    rec.push(AutoPoint { beat, value });
                }
            }
        }
    }
    // the last point always follows the playhead and the value, so the lane is exactly what the control did
    let b = rec.last_mut().expect("not empty");
    b.beat = b.beat.max(beat);
    b.value = value;

    const EPS: f64 = 1.0e-9;
    lane.retain(|p| !(p.beat >= take.start_beat - EPS && p.beat <= beat + EPS));
    lane.extend(rec.iter().copied());
    lane.sort_by(|a, b| {
        a.beat
            .partial_cmp(&b.beat)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    take.written = rec.len();
    true
}

/// Called every tick while recording. The control keeps its value while it is held still, so the take follows the playhead
/// with the last value until the control has been quiet for `RELEASE_SECONDS`. Returns true when the take just ended.
/// `held`: the control is being held right now (only Touch looks at it).
pub fn hold(
    lane: &mut Vec<AutoPoint>,
    take: &mut Take,
    beat: f64,
    seconds: f64,
    mode: Mode,
    held: bool,
) -> bool {
    if !take.open {
        return false;
    }
    if mode == Mode::Touch && !held {
        take.open = false; // let go: the old automation takes over again
        return true;
    }
    let idle_before = take.idle_seconds + seconds;
    if mode == Mode::Write && idle_before >= RELEASE_SECONDS {
        take.open = false;
        return true;
    }
    if beat >= take.last_beat {
        write(lane, take, beat, take.last_value);
    }
    take.idle_seconds = if mode == Mode::Write {
        idle_before
    } else {
        0.0
    };
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(beat: f64, value: f32) -> AutoPoint {
        AutoPoint { beat, value }
    }

    #[test]
    fn the_first_change_opens_a_take_and_writes_a_point() {
        let (mut lane, mut t) = (vec![], Take::default());
        assert!(write(&mut lane, &mut t, 2.0, 0.5));
        assert!(t.open);
        assert_eq!(lane, vec![p(2.0, 0.5)]);
    }

    #[test]
    fn a_pass_replaces_only_its_own_range() {
        let mut lane = vec![p(0.0, 0.1), p(1.0, 0.2), p(2.5, 0.3), p(4.0, 0.9)];
        let mut t = Take::default();
        write(&mut lane, &mut t, 2.0, 0.6);
        write(&mut lane, &mut t, 3.0, 0.7);
        let beats: Vec<_> = lane.iter().map(|x| x.beat).collect();
        assert_eq!(
            beats,
            vec![0.0, 1.0, 2.0, 3.0, 4.0],
            "the old point at 2.5 is inside the pass and gone"
        );
        assert_eq!(lane[3].value, 0.7);
        assert_eq!(lane[4].value, 0.9);
    }

    #[test]
    fn tiny_value_changes_and_quick_steps_do_not_add_points() {
        let (mut lane, mut t) = (vec![], Take::default());
        write(&mut lane, &mut t, 0.0, 0.5);
        write(&mut lane, &mut t, 0.01, 0.9); // too soon: the point follows
        write(&mut lane, &mut t, 0.1, 0.9005); // too small a move
        assert_eq!(t.recorded.len(), 1, "{:?}", t.recorded);
        write(&mut lane, &mut t, 0.5, 0.2);
        assert_eq!(t.recorded.len(), 2);
    }

    #[test]
    fn a_long_flat_stretch_is_one_segment() {
        let (mut lane, mut t) = (vec![], Take::default());
        for k in 0..8 {
            write(&mut lane, &mut t, k as f64 * 0.25, 0.4);
        }
        assert_eq!(t.recorded.len(), 2, "{:?}", t.recorded);
        assert_eq!(t.recorded[1].beat, 1.75);
    }

    #[test]
    fn jumping_back_starts_a_new_pass() {
        let (mut lane, mut t) = (vec![], Take::default());
        write(&mut lane, &mut t, 3.0, 0.5);
        write(&mut lane, &mut t, 1.0, 0.8);
        assert_eq!(t.start_beat, 1.0);
        assert_eq!(t.recorded.len(), 1);
    }

    #[test]
    fn values_are_clamped_and_nonsense_is_refused() {
        let (mut lane, mut t) = (vec![], Take::default());
        assert!(!write(&mut lane, &mut t, f64::NAN, 0.5));
        assert!(!write(&mut lane, &mut t, 1.0, f32::INFINITY));
        write(&mut lane, &mut t, -2.0, 7.0);
        assert_eq!(lane, vec![p(0.0, 1.0)]);
    }

    #[test]
    fn write_mode_ends_after_half_a_second_of_stillness() {
        let (mut lane, mut t) = (vec![], Take::default());
        write(&mut lane, &mut t, 1.0, 0.5);
        assert!(!hold(&mut lane, &mut t, 1.2, 0.3, Mode::Write, false));
        assert_eq!(
            lane.last().unwrap().beat,
            1.2,
            "the take follows the playhead"
        );
        assert!(hold(&mut lane, &mut t, 1.4, 0.3, Mode::Write, false));
        assert!(!t.open);
    }

    #[test]
    fn touch_mode_ends_when_the_control_is_let_go_and_latch_never_does() {
        let (mut lane, mut t) = (vec![], Take::default());
        write(&mut lane, &mut t, 1.0, 0.5);
        assert!(!hold(&mut lane, &mut t, 2.0, 9.0, Mode::Touch, true));
        assert!(hold(&mut lane, &mut t, 3.0, 0.01, Mode::Touch, false));
        let (mut lane, mut t) = (vec![], Take::default());
        write(&mut lane, &mut t, 1.0, 0.5);
        assert!(!hold(&mut lane, &mut t, 6.0, 30.0, Mode::Latch, false));
        assert!(t.open);
        assert_eq!(lane.last().unwrap().beat, 6.0);
    }
}
