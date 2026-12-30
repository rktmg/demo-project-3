//! Chords and the arpeggiator (`Midi/Chords.cpp`).
use crate::names::{pitch_class, pitch_class_name};
use crate::rng::Mt19937;
use crate::scales::{snap_to_scale, transpose_in_scale, Key, ScaleType};
use crate::types::Note;
use std::collections::BTreeSet;

pub struct ChordPreset {
    pub name: &'static str,
    pub suffix: &'static str,
    pub intervals: &'static [i32],
}

pub const CHORD_PRESETS: [ChordPreset; 14] = [
    ChordPreset {
        name: "Major",
        suffix: "",
        intervals: &[0, 4, 7],
    },
    ChordPreset {
        name: "Minor",
        suffix: "m",
        intervals: &[0, 3, 7],
    },
    ChordPreset {
        name: "Diminished",
        suffix: "dim",
        intervals: &[0, 3, 6],
    },
    ChordPreset {
        name: "Augmented",
        suffix: "aug",
        intervals: &[0, 4, 8],
    },
    ChordPreset {
        name: "Sus2",
        suffix: "sus2",
        intervals: &[0, 2, 7],
    },
    ChordPreset {
        name: "Sus4",
        suffix: "sus4",
        intervals: &[0, 5, 7],
    },
    ChordPreset {
        name: "Sixth",
        suffix: "6",
        intervals: &[0, 4, 7, 9],
    },
    ChordPreset {
        name: "Minor sixth",
        suffix: "m6",
        intervals: &[0, 3, 7, 9],
    },
    ChordPreset {
        name: "Dominant 7",
        suffix: "7",
        intervals: &[0, 4, 7, 10],
    },
    ChordPreset {
        name: "Major 7",
        suffix: "maj7",
        intervals: &[0, 4, 7, 11],
    },
    ChordPreset {
        name: "Minor 7",
        suffix: "m7",
        intervals: &[0, 3, 7, 10],
    },
    ChordPreset {
        name: "Half-diminished",
        suffix: "m7b5",
        intervals: &[0, 3, 6, 10],
    },
    ChordPreset {
        name: "Diminished 7",
        suffix: "dim7",
        intervals: &[0, 3, 6, 9],
    },
    ChordPreset {
        name: "Add 9",
        suffix: "add9",
        intervals: &[0, 4, 7, 14],
    },
];

/// The pitches of a preset on `root_pitch`, inverted `inversion` times; pitches outside 0..127 are left out.
pub fn build_chord(root_pitch: i32, preset: i32, inversion: i32) -> Vec<i32> {
    if preset < 0 || preset as usize >= CHORD_PRESETS.len() {
        return Vec::new();
    }
    let mut v: Vec<i32> = CHORD_PRESETS[preset as usize]
        .intervals
        .iter()
        .map(|i| root_pitch + i)
        .collect();
    let n = (inversion.max(0) as usize) % v.len();
    for _ in 0..n {
        v.sort();
        v[0] += 12;
    }
    v.sort();
    v.retain(|p| (0..=127).contains(p));
    v
}

/// A chord built from the key on the scale degree of `pitch`: stacked thirds of the scale.
pub fn diatonic_chord(key: &Key, pitch: i32, size: i32) -> Vec<i32> {
    let size = size.clamp(1, 7);
    if key.scale == ScaleType::Chromatic {
        return build_chord(pitch, if size >= 4 { 8 } else { 0 }, 0);
    }
    let mut v = Vec::new();
    let mut p = snap_to_scale(key, pitch);
    for _ in 0..size {
        if !(0..=127).contains(&p) {
            break;
        }
        v.push(p);
        p = transpose_in_scale(key, p, 2);
    }
    v
}

/// "Am7", "C/E", "F#dim" - or "" when the pitches are not one of the presets.
pub fn chord_name(mut pitches: Vec<i32>, flats: bool) -> String {
    if pitches.len() < 2 {
        return String::new();
    }
    pitches.sort();
    let bass = pitch_class(pitches[0]);
    let classes: BTreeSet<i32> = pitches.iter().map(|p| pitch_class(*p)).collect();
    for pass in 0..2 {
        for &root in &classes {
            if (pass == 0) != (root == bass) {
                continue;
            }
            let rel: BTreeSet<i32> = classes.iter().map(|c| pitch_class(c - root)).collect();
            for pr in CHORD_PRESETS.iter() {
                let shape: BTreeSet<i32> = pr.intervals.iter().map(|i| pitch_class(*i)).collect();
                if shape == rel {
                    let mut name = format!("{}{}", pitch_class_name(root, flats), pr.suffix);
                    if root != bass {
                        name.push('/');
                        name.push_str(pitch_class_name(bass, flats));
                    }
                    return name;
                }
            }
        }
    }
    String::new()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArpPattern {
    Up,
    Down,
    UpDown,
    Random,
}

#[derive(Clone, Copy, Debug)]
pub struct ArpSettings {
    pub pattern: ArpPattern,
    /// Beats per step.
    pub rate: f64,
    /// Note length as a part of a step (0.05 .. 1).
    pub gate: f64,
    /// 1 .. 3
    pub octaves: i32,
    pub seed: u32,
}

impl Default for ArpSettings {
    fn default() -> ArpSettings {
        ArpSettings {
            pattern: ArpPattern::Up,
            rate: 0.25,
            gate: 0.9,
            octaves: 1,
            seed: 1,
        }
    }
}

/// Each group of notes that start together becomes a pattern over that chord's length (ids stay 0).
pub fn arpeggiate(input: &[Note], s: &ArpSettings) -> Vec<Note> {
    let mut notes = input.to_vec();
    notes.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.pitch.cmp(&b.pitch))
    });
    let rate = s.rate.max(1.0 / 64.0);
    let gate = s.gate.clamp(0.05, 1.0);
    let octaves = s.octaves.clamp(1, 3);
    let mut rng = Mt19937::new(s.seed);
    let mut out = Vec::new();
    let mut i = 0;
    while i < notes.len() {
        let mut j = i;
        let mut end = notes[i].end();
        let mut vel = 1;
        let mut pitches = Vec::new();
        while j < notes.len() && (notes[j].start - notes[i].start).abs() < 0.001 {
            pitches.push(notes[j].pitch);
            end = end.max(notes[j].end());
            vel = vel.max(notes[j].velocity);
            j += 1;
        }
        let mut up = Vec::new();
        for o in 0..octaves {
            for p in &pitches {
                if p + 12 * o <= 127 {
                    up.push(p + 12 * o);
                }
            }
        }
        up.sort();
        up.dedup();
        let seq: Vec<i32> = match s.pattern {
            ArpPattern::Up | ArpPattern::Random => up.clone(),
            ArpPattern::Down => up.iter().rev().copied().collect(),
            ArpPattern::UpDown => {
                let mut v = up.clone();
                let mut k = up.len() as i64 - 2;
                while k > 0 {
                    v.push(up[k as usize]);
                    k -= 1;
                }
                v
            }
        };
        if !seq.is_empty() {
            let from = notes[i].start;
            let mut step = 0usize;
            let mut t = from;
            while t < end - 1.0e-9 {
                let pitch = if s.pattern == ArpPattern::Random {
                    seq[rng.next_u32() as usize % seq.len()]
                } else {
                    seq[step % seq.len()]
                };
                out.push(Note {
                    id: 0,
                    pitch,
                    start: t,
                    length: (1.0f64 / 256.0).max((rate * gate).min(end - t)),
                    velocity: vel,
                    selected: false,
                });
                t += rate;
                step += 1;
            }
        }
        i = j;
    }
    out
}
