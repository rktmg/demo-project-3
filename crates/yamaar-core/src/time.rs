//! Beat/time types. The project timeline is measured in beats (f64); the engine converts to frames.

/// Position or length on the project timeline, in quarter-note beats.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Default)]
pub struct Beats(pub f64);

impl Beats {
    pub fn to_seconds(self, bpm: f64) -> f64 {
        self.0 * 60.0 / bpm
    }
    pub fn to_frames(self, bpm: f64, sample_rate: f64) -> i64 {
        (self.to_seconds(bpm) * sample_rate).round() as i64
    }
    pub fn from_seconds(seconds: f64, bpm: f64) -> Beats {
        Beats(seconds * bpm / 60.0)
    }
}

/// Tempo and time signature of the project (the original has a single tempo and signature).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeBase {
    pub bpm: f64,
    pub sig_num: u32,
    pub sig_den: u32,
}

impl Default for TimeBase {
    fn default() -> Self {
        TimeBase {
            bpm: 120.0,
            sig_num: 4,
            sig_den: 4,
        }
    }
}

impl TimeBase {
    /// Beats per bar: numerator counted in units of the denominator note, expressed in quarter notes.
    pub fn beats_per_bar(&self) -> f64 {
        self.sig_num as f64 * 4.0 / self.sig_den as f64
    }
}

/// One tempo change: from `beat` on, the tempo is `bpm` (until the next change).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f64,
}

/// A piecewise-constant tempo map (P6): the tempo changes at given beats. Converts between beats and seconds in both
/// directions; with a single point it is the project's one tempo. A project's
/// map is made by `yamaar_model::tempo::Clock`.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    points: Vec<TempoPoint>,
}

impl TempoMap {
    /// A map with one tempo from beat 0.
    pub fn constant(bpm: f64) -> TempoMap {
        TempoMap {
            points: vec![TempoPoint {
                beat: 0.0,
                bpm: sane_bpm(bpm),
            }],
        }
    }

    /// Builds a map from changes in any order: sorted by beat, a later entry at the same beat wins, the tempo is clamped
    /// to 1..999, and the first segment starts at beat 0 (with the first entry's tempo, or 120 when there are none).
    pub fn new(changes: &[TempoPoint]) -> TempoMap {
        let mut pts: Vec<TempoPoint> = Vec::new();
        for c in changes
            .iter()
            .filter(|c| c.beat.is_finite() && c.beat >= 0.0)
        {
            let c = TempoPoint {
                beat: c.beat,
                bpm: sane_bpm(c.bpm),
            };
            match pts.iter_mut().find(|p| p.beat == c.beat) {
                Some(p) => *p = c,
                None => pts.push(c),
            }
        }
        pts.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        match pts.first() {
            None => pts.push(TempoPoint {
                beat: 0.0,
                bpm: 120.0,
            }),
            Some(f) if f.beat > 0.0 => {
                let bpm = f.bpm;
                pts.insert(0, TempoPoint { beat: 0.0, bpm });
            }
            _ => {}
        }
        TempoMap { points: pts }
    }

    pub fn points(&self) -> &[TempoPoint] {
        &self.points
    }

    /// The tempo in force at `beat`.
    pub fn bpm_at(&self, beat: f64) -> f64 {
        let i = self.points.partition_point(|p| p.beat <= beat.max(0.0));
        self.points[i.saturating_sub(1)].bpm
    }

    /// Seconds from the start to `beat`.
    pub fn seconds_at(&self, beat: f64) -> f64 {
        let beat = beat.max(0.0);
        let mut secs = 0.0;
        for (i, p) in self.points.iter().enumerate() {
            let end = self.points.get(i + 1).map_or(f64::INFINITY, |n| n.beat);
            if beat <= p.beat {
                break;
            }
            secs += (beat.min(end) - p.beat) * 60.0 / p.bpm;
            if beat <= end {
                break;
            }
        }
        secs
    }

    /// The beat at `seconds` from the start (the inverse of [`TempoMap::seconds_at`]).
    pub fn beat_at(&self, seconds: f64) -> f64 {
        let mut left = seconds.max(0.0);
        for (i, p) in self.points.iter().enumerate() {
            match self.points.get(i + 1) {
                Some(n) => {
                    let seg = (n.beat - p.beat) * 60.0 / p.bpm;
                    if left < seg {
                        return p.beat + left * p.bpm / 60.0;
                    }
                    left -= seg;
                }
                None => return p.beat + left * p.bpm / 60.0,
            }
        }
        0.0
    }

    /// Frames from the start to `beat` at `sample_rate`.
    pub fn frames_at(&self, beat: f64, sample_rate: f64) -> i64 {
        (self.seconds_at(beat) * sample_rate).round() as i64
    }
}

fn sane_bpm(b: f64) -> f64 {
    if b.is_finite() {
        b.clamp(1.0, 999.0)
    } else {
        120.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beat_conversion() {
        assert_eq!(Beats(2.0).to_seconds(120.0), 1.0);
        assert_eq!(Beats(2.0).to_frames(120.0, 48000.0), 48000);
        assert!((Beats::from_seconds(1.0, 90.0).0 - 1.5).abs() < 1e-12);
        assert_eq!(
            TimeBase {
                bpm: 120.0,
                sig_num: 6,
                sig_den: 8
            }
            .beats_per_bar(),
            3.0
        );
    }

    #[test]
    fn a_constant_map_is_the_single_tempo() {
        let m = TempoMap::constant(120.0);
        assert_eq!(m.seconds_at(8.0), Beats(8.0).to_seconds(120.0));
        assert!((m.beat_at(4.0) - 8.0).abs() < 1e-12);
        assert_eq!(m.bpm_at(100.0), 120.0);
    }

    #[test]
    fn tempo_changes_add_up_segment_by_segment() {
        let m = TempoMap::new(&[
            TempoPoint {
                beat: 0.0,
                bpm: 120.0,
            },
            TempoPoint {
                beat: 4.0,
                bpm: 60.0,
            },
            TempoPoint {
                beat: 8.0,
                bpm: 240.0,
            },
        ]);
        // 4 beats at 120 = 2 s; 4 beats at 60 = 4 s; then 240: 1 beat = 0.25 s
        assert_eq!(m.seconds_at(4.0), 2.0);
        assert_eq!(m.seconds_at(8.0), 6.0);
        assert_eq!(m.seconds_at(10.0), 6.5);
        assert_eq!(m.bpm_at(3.999), 120.0);
        assert_eq!(m.bpm_at(4.0), 60.0);
        assert_eq!(m.frames_at(8.0, 48000.0), 288_000);
    }

    #[test]
    fn beats_and_seconds_are_inverse_everywhere() {
        let m = TempoMap::new(&[
            TempoPoint {
                beat: 0.0,
                bpm: 97.0,
            },
            TempoPoint {
                beat: 3.5,
                bpm: 143.0,
            },
            TempoPoint {
                beat: 20.0,
                bpm: 51.0,
            },
        ]);
        for i in 0..400 {
            let b = i as f64 * 0.1;
            assert!((m.beat_at(m.seconds_at(b)) - b).abs() < 1e-9, "beat {b}");
        }
        // continuous across a change, and increasing
        assert!(m.seconds_at(3.5001) > m.seconds_at(3.5));
    }

    #[test]
    fn the_map_is_made_safe() {
        let m = TempoMap::new(&[
            TempoPoint {
                beat: 4.0,
                bpm: 90.0,
            },
            TempoPoint {
                beat: 4.0,
                bpm: 100.0,
            },
            TempoPoint {
                beat: -1.0,
                bpm: 10.0,
            },
            TempoPoint {
                beat: 8.0,
                bpm: f64::NAN,
            },
            TempoPoint {
                beat: 12.0,
                bpm: 5000.0,
            },
        ]);
        assert_eq!(
            m.points()[0],
            TempoPoint {
                beat: 0.0,
                bpm: 100.0
            },
            "starts at beat 0"
        );
        assert_eq!(m.bpm_at(4.0), 100.0, "the later entry at a beat wins");
        assert_eq!(m.bpm_at(8.5), 120.0, "NaN becomes 120");
        assert_eq!(m.bpm_at(13.0), 999.0, "clamped");
        assert_eq!(TempoMap::new(&[]).bpm_at(1.0), 120.0);
    }
}
