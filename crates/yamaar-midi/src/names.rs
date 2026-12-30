//! Note names (`Midi/NoteNames.h`): MIDI note 60 = C4, 0 = C-1, 127 = G9.

pub fn pitch_class(pitch: i32) -> i32 {
    pitch.rem_euclid(12)
}
pub fn octave_of(pitch: i32) -> i32 {
    (if pitch >= 0 {
        pitch / 12
    } else {
        (pitch - 11) / 12
    }) - 1
}
pub fn is_black_key(pitch: i32) -> bool {
    matches!(pitch_class(pitch), 1 | 3 | 6 | 8 | 10)
}
pub fn pitch_class_name(pc: i32, flats: bool) -> &'static str {
    const SHARP: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const FLAT: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    let i = pc.rem_euclid(12) as usize;
    if flats {
        FLAT[i]
    } else {
        SHARP[i]
    }
}
pub fn note_name(pitch: i32, flats: bool) -> String {
    format!(
        "{}{}",
        pitch_class_name(pitch_class(pitch), flats),
        octave_of(pitch)
    )
}

/// "C4", "c#4", "Db3", "Bb-1", "60" -> MIDI number; -1 when it is not a note in 0..127.
pub fn parse_note_name(text: &str) -> i32 {
    let t: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() {
        return -1;
    }
    if t[0].is_ascii_digit() {
        if !t.iter().all(|c| c.is_ascii_digit()) || t.len() > 3 {
            return -1;
        }
        let v: i32 = t.iter().collect::<String>().parse().unwrap_or(999);
        return if v <= 127 { v } else { -1 };
    }
    const BASE: [i32; 7] = [9, 11, 0, 2, 4, 5, 7];
    let letter = t[0].to_ascii_uppercase();
    if !('A'..='G').contains(&letter) {
        return -1;
    }
    let mut pc = BASE[(letter as u8 - b'A') as usize];
    let mut i = 1;
    while i < t.len() && (t[i] == '#' || t[i] == 'b') {
        if t[i] == '#' {
            pc += 1;
        } else {
            pc -= 1;
        }
        i += 1;
        if i > 3 {
            return -1;
        }
    }
    if i >= t.len() {
        return -1;
    }
    let negative = t[i] == '-';
    let digits = &t[i + usize::from(negative)..];
    if digits.is_empty() || digits.len() > 2 || !digits.iter().all(|c| c.is_ascii_digit()) {
        return -1;
    }
    let n: i32 = digits.iter().collect::<String>().parse().unwrap_or(0);
    let octave = if negative { -n } else { n };
    let pitch = (octave + 1) * 12 + pc;
    if (0..=127).contains(&pitch) {
        pitch
    } else {
        -1
    }
}
