//! Keys and scales (`Midi/Scales.cpp`).
use crate::names::{pitch_class, pitch_class_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleType {
    Major,
    NaturalMinor,
    HarmonicMinor,
    MelodicMinor,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
    WholeTone,
    Diminished,
    Chromatic,
}
pub const SCALE_TYPE_COUNT: usize = 15;
pub const ALL_SCALES: [ScaleType; SCALE_TYPE_COUNT] = [
    ScaleType::Major,
    ScaleType::NaturalMinor,
    ScaleType::HarmonicMinor,
    ScaleType::MelodicMinor,
    ScaleType::MajorPentatonic,
    ScaleType::MinorPentatonic,
    ScaleType::Blues,
    ScaleType::Dorian,
    ScaleType::Phrygian,
    ScaleType::Lydian,
    ScaleType::Mixolydian,
    ScaleType::Locrian,
    ScaleType::WholeTone,
    ScaleType::Diminished,
    ScaleType::Chromatic,
];

pub fn scale_name(t: ScaleType) -> &'static str {
    match t {
        ScaleType::Major => "Major",
        ScaleType::NaturalMinor => "Natural Minor",
        ScaleType::HarmonicMinor => "Harmonic Minor",
        ScaleType::MelodicMinor => "Melodic Minor",
        ScaleType::MajorPentatonic => "Major Pentatonic",
        ScaleType::MinorPentatonic => "Minor Pentatonic",
        ScaleType::Blues => "Blues",
        ScaleType::Dorian => "Dorian",
        ScaleType::Phrygian => "Phrygian",
        ScaleType::Lydian => "Lydian",
        ScaleType::Mixolydian => "Mixolydian",
        ScaleType::Locrian => "Locrian",
        ScaleType::WholeTone => "Whole Tone",
        ScaleType::Diminished => "Diminished (half-whole)",
        ScaleType::Chromatic => "Chromatic",
    }
}

/// Semitones above the root, ascending, starting with 0.
pub fn scale_intervals(t: ScaleType) -> &'static [i32] {
    match t {
        ScaleType::Major => &[0, 2, 4, 5, 7, 9, 11],
        ScaleType::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
        ScaleType::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
        ScaleType::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
        ScaleType::MajorPentatonic => &[0, 2, 4, 7, 9],
        ScaleType::MinorPentatonic => &[0, 3, 5, 7, 10],
        ScaleType::Blues => &[0, 3, 5, 6, 7, 10],
        ScaleType::Dorian => &[0, 2, 3, 5, 7, 9, 10],
        ScaleType::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
        ScaleType::Lydian => &[0, 2, 4, 6, 7, 9, 11],
        ScaleType::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
        ScaleType::Locrian => &[0, 1, 3, 5, 6, 8, 10],
        ScaleType::WholeTone => &[0, 2, 4, 6, 8, 10],
        ScaleType::Diminished => &[0, 1, 3, 4, 6, 7, 9, 10],
        ScaleType::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Pitch class 0..11.
    pub root: i32,
    pub scale: ScaleType,
}

impl Default for Key {
    fn default() -> Key {
        Key {
            root: 0,
            scale: ScaleType::Chromatic,
        }
    }
}

pub fn in_scale(k: &Key, pitch: i32) -> bool {
    let rel = pitch_class(pitch - k.root);
    scale_intervals(k.scale).contains(&rel)
}
pub fn is_root(k: &Key, pitch: i32) -> bool {
    pitch_class(pitch - k.root) == 0
}

/// The nearest pitch of the key (ties go up), kept inside 0..127.
pub fn snap_to_scale(k: &Key, pitch: i32) -> i32 {
    let pitch = pitch.clamp(0, 127);
    if in_scale(k, pitch) {
        return pitch;
    }
    for d in 1..12 {
        if pitch + d <= 127 && in_scale(k, pitch + d) {
            return pitch + d;
        }
        if pitch - d >= 0 && in_scale(k, pitch - d) {
            return pitch - d;
        }
    }
    pitch
}

/// Moves `pitch` by `steps` scale degrees; -1 when the result is outside 0..127.
pub fn transpose_in_scale(k: &Key, pitch: i32, steps: i32) -> i32 {
    if k.scale == ScaleType::Chromatic {
        let r = pitch + steps;
        return if (0..=127).contains(&r) { r } else { -1 };
    }
    let mut p = snap_to_scale(k, pitch);
    let dir = if steps >= 0 { 1 } else { -1 };
    for _ in 0..steps.abs() {
        loop {
            p += dir;
            if !(0..=127).contains(&p) {
                return -1;
            }
            if in_scale(k, p) {
                break;
            }
        }
    }
    p
}

/// Whether the key is written with flats (for note names).
pub fn key_uses_flats(k: &Key) -> bool {
    let iv = scale_intervals(k.scale);
    let minor = iv.contains(&3) && !iv.contains(&4);
    const MAJOR_FLAT: [bool; 12] = [
        false, true, false, true, false, true, false, false, true, false, true, false,
    ];
    const MINOR_FLAT: [bool; 12] = [
        true, false, true, false, false, true, false, true, false, false, true, false,
    ];
    if k.scale == ScaleType::Chromatic {
        return false;
    }
    let pc = pitch_class(k.root) as usize;
    if minor {
        MINOR_FLAT[pc]
    } else {
        MAJOR_FLAT[pc]
    }
}

pub fn key_name(k: &Key, flats: bool) -> String {
    format!(
        "{} {}",
        pitch_class_name(k.root, flats),
        scale_name(k.scale)
    )
}
