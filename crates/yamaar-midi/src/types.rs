//! MIDI clip data (`Midi/MidiTypes.h`): times are beats from the clip start.

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: i32,
    /// MIDI note number 0..127 (C4 = 60).
    pub pitch: i32,
    pub start: f64,
    pub length: f64,
    /// 1..127
    pub velocity: i32,
    /// Editor state only: never saved.
    pub selected: bool,
}

impl Default for Note {
    fn default() -> Note {
        Note {
            id: 0,
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
            selected: false,
        }
    }
}

impl Note {
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    CC = 0,
    PitchBend = 1,
    ChannelPressure = 2,
    PolyPressure = 3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlEvent {
    pub id: i32,
    pub kind: ControlKind,
    pub number: i32,
    pub beat: f64,
    pub value: i32,
    pub selected: bool,
}

pub fn control_min(k: ControlKind) -> i32 {
    if k == ControlKind::PitchBend {
        -8192
    } else {
        0
    }
}
pub fn control_max(k: ControlKind) -> i32 {
    if k == ControlKind::PitchBend {
        8191
    } else {
        127
    }
}
pub fn control_default(k: ControlKind, number: i32) -> i32 {
    match (k, number) {
        (ControlKind::PitchBend, _) => 0,
        (ControlKind::CC, 7) => 100,
        (ControlKind::CC, 10) => 64,
        (ControlKind::CC, 11) => 127,
        _ => 0,
    }
}
pub fn same_lane(e: &ControlEvent, k: ControlKind, number: i32) -> bool {
    e.kind == k && (!(k == ControlKind::CC || k == ControlKind::PolyPressure) || e.number == number)
}
pub fn control_name(k: ControlKind, number: i32) -> String {
    match k {
        ControlKind::PitchBend => "Pitch Bend".into(),
        ControlKind::ChannelPressure => "Channel Pressure".into(),
        ControlKind::PolyPressure => "Poly Pressure".into(),
        ControlKind::CC => match number {
            1 => "Mod Wheel (CC1)".into(),
            7 => "Volume (CC7)".into(),
            10 => "Pan (CC10)".into(),
            11 => "Expression (CC11)".into(),
            64 => "Sustain (CC64)".into(),
            n => format!("CC{n}"),
        },
    }
}

/// Ticks used by the MIDI file export and the nudge-by-tick command.
pub const TICKS_PER_BEAT: i32 = 960;
