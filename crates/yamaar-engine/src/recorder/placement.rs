//! Where a recorded take goes on the timeline (port of the JUCE `placeTake`).

/// Placement of a take: the clip starts at `clip_start` on the timeline, plays the file from `file_offset`
/// and is `length` frames long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakePlacement {
    pub clip_start: i64,
    pub file_offset: i64,
    pub length: i64,
}

/// `pass_start` is the transport frame at which the pass began, `pass_frames` its length, `latency` the frames the
/// input arrived late (negative = the user offset moves the take later). `range_start`/`range_end` limit the take
/// (punch in / out); pass a negative `range_end` for "no end". Returns `None` when nothing is left to place.
pub fn place_take(
    pass_start: i64,
    pass_frames: i64,
    latency: i64,
    range_start: i64,
    range_end: i64,
) -> Option<TakePlacement> {
    if pass_frames <= 0 {
        return None;
    }
    let file_start = pass_start - latency;
    let a = file_start.max(range_start).max(0);
    let mut b = file_start + pass_frames;
    if range_end >= 0 {
        b = b.min(range_end);
    }
    if b <= a {
        return None;
    }
    Some(TakePlacement {
        clip_start: a,
        file_offset: a - file_start,
        length: b - a,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: i64, b: i64, c: i64, d: i64, e: i64) -> Option<TakePlacement> {
        place_take(a, b, c, d, e)
    }

    #[test]
    fn latency_moves_the_file_earlier() {
        let t = p(10000, 5000, 300, -1, -1).unwrap();
        assert_eq!((t.clip_start, t.file_offset, t.length), (9700, 0, 5000));
    }

    #[test]
    fn a_take_that_begins_where_recording_started_keeps_a_handle() {
        let t = p(10000, 5000, 300, 10000, -1).unwrap();
        assert_eq!((t.clip_start, t.file_offset, t.length), (10000, 300, 4700));
    }

    #[test]
    fn punch_range_cuts_both_ends() {
        let t = p(10000, 5000, 300, 11000, 12000).unwrap();
        assert_eq!((t.clip_start, t.file_offset, t.length), (11000, 1300, 1000));
    }

    #[test]
    fn the_timeline_start_is_a_floor() {
        let t = p(0, 1000, 300, 0, -1).unwrap();
        assert_eq!((t.clip_start, t.file_offset, t.length), (0, 300, 700));
    }

    #[test]
    fn nothing_to_place() {
        assert!(p(10000, 5000, 0, 20000, 30000).is_none());
        assert!(p(10000, 0, 0, -1, -1).is_none());
        assert!(p(10000, -5, 0, -1, -1).is_none());
    }

    #[test]
    fn negative_latency_moves_later() {
        let t = p(10000, 100, -50, -1, -1).unwrap();
        assert_eq!((t.clip_start, t.length), (10050, 100));
    }
}
