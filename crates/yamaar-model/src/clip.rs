use crate::raw::*;
use yamaar_core::{List, Obj, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum ClipKind {
    Audio,
    Midi,
    Pattern,
    /// A curve for one control (see [`crate::autoclip`]).
    Automation,
    Other(String),
}

impl ClipKind {
    pub fn from_tag(s: &str) -> ClipKind {
        match s {
            "audio" => ClipKind::Audio,
            "midi" => ClipKind::Midi,
            "pattern" => ClipKind::Pattern,
            "automation" => ClipKind::Automation,
            o => ClipKind::Other(o.to_string()),
        }
    }
    pub fn tag(&self) -> &str {
        match self {
            ClipKind::Audio => "audio",
            ClipKind::Midi => "midi",
            ClipKind::Pattern => "pattern",
            ClipKind::Automation => "automation",
            ClipKind::Other(s) => s,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: i64,
    pub pitch: i64,
    pub velocity: f64,
    pub start: f64,
    pub length: f64,
    pub raw: Obj,
}

impl Note {
    fn from_value(v: &Value) -> Option<Note> {
        let o = v.as_obj()?;
        Some(Note {
            id: get_i64(o, "id", 0),
            pitch: get_i64(o, "pitch", 60),
            velocity: get_f64(o, "velocity", 0.8),
            start: get_f64(o, "start", 0.0),
            length: get_f64(o, "length", 1.0),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.f64("pitch", self.pitch as f64, 60.0);
            p.f64("velocity", self.velocity, 0.8);
            p.f64("start", self.start, 0.0);
            p.f64("length", self.length, 1.0);
        }
        Value::Obj(o)
    }
}

/// What a controller event is (`midi::ControlKind`); stored as the number the project file holds.
pub mod control_kind {
    pub const CC: i64 = 0;
    pub const PITCH_BEND: i64 = 1;
    pub const CHANNEL_PRESSURE: i64 = 2;
    pub const POLY_PRESSURE: i64 = 3;
}

/// Lowest value of a controller kind (pitch bend is centred on 0).
pub fn control_min(kind: i64) -> i64 {
    if kind == control_kind::PITCH_BEND {
        -8192
    } else {
        0
    }
}

/// Highest value of a controller kind.
pub fn control_max(kind: i64) -> i64 {
    if kind == control_kind::PITCH_BEND {
        8191
    } else {
        127
    }
}

/// A controller event of a MIDI clip (`MockControlEvent`): a CC, a pitch bend, channel or polyphonic pressure.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlEvent {
    pub id: i64,
    pub kind: i64,
    /// CC number, or the pitch for polyphonic pressure; 0 for the others.
    pub number: i64,
    /// Beats from the clip start.
    pub beat: f64,
    pub value: i64,
    pub raw: Obj,
}

impl ControlEvent {
    fn from_value(v: &Value) -> Option<ControlEvent> {
        let o = v.as_obj()?;
        Some(ControlEvent {
            id: get_i64(o, "id", 0),
            kind: get_i64(o, "kind", 0).clamp(-1, 4),
            number: get_i64(o, "number", 0),
            beat: get_f64(o, "beat", 0.0),
            value: get_i64(o, "value", 0),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.f64("kind", self.kind as f64, 0.0);
            p.f64("number", self.number as f64, 0.0);
            p.f64("beat", self.beat, 0.0);
            p.f64("value", self.value as f64, 0.0);
        }
        Value::Obj(o)
    }
}

/// A program change inside a MIDI clip (CP09q). Kept apart from [`ControlEvent`] under its own project key (`programChanges`)
/// so the controller `kind` numbers stay exactly as the project file format defines them; a project without the key loads
/// as before, and a reader that does not know the key keeps it with the clip's other unknown fields.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramEvent {
    pub id: i64,
    /// Beats from the clip start.
    pub beat: f64,
    /// 0..=127.
    pub program: i64,
    /// 0 = the track's MIDI channel, 1..=16 = that channel.
    pub channel: i64,
    pub raw: Obj,
}

impl ProgramEvent {
    fn from_value(v: &Value) -> Option<ProgramEvent> {
        let o = v.as_obj()?;
        Some(ProgramEvent {
            id: get_i64(o, "id", 0),
            beat: get_f64(o, "beat", 0.0),
            program: get_i64(o, "program", 0).clamp(0, 127),
            channel: get_i64(o, "channel", 0).clamp(0, 16),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.f64("beat", self.beat, 0.0);
            p.f64("program", self.program as f64, 0.0);
            p.f64("channel", self.channel as f64, 0.0);
        }
        Value::Obj(o)
    }
}

/// A clip on the arrangement. Legacy placement keys (`lane`, `insert`), audio edits and other extensions stay in `raw`.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: i64,
    pub track_id: i64,
    pub kind: ClipKind,
    pub name: String,
    /// Start on the timeline, in beats.
    pub start: f64,
    /// Length on the timeline, in beats.
    pub length: f64,
    pub reversed: bool,
    pub stretched: bool,
    pub source_length: f64,
    pub asset_id: String,
    pub source_offset_seconds: f64,
    /// Shared with the copies of this clip until one of them is written.
    pub notes: List<Note>,
    /// Controller events of a MIDI clip (project file version 12).
    pub controls: List<ControlEvent>,
    /// Program changes of a MIDI clip (key `programChanges`, CP09q).
    pub programs: List<ProgramEvent>,
    /// legacy playlist lane of the clip (key `lane`, written only above 0). 0 = not resolved yet, see `lanes::clip_lane`.
    pub beat_lab_lane: i64,
    /// Mixer Insert this clip is routed through (key `insert`, written only above 0). 0 = its own track's strip.
    pub insert_index: i64,
    pub raw: Obj,
}

impl Clip {
    pub fn new_audio(id: i64, track_id: i64, asset_id: &str, start: f64, length: f64) -> Clip {
        Clip {
            id,
            track_id,
            kind: ClipKind::Audio,
            name: String::new(),
            start,
            length,
            reversed: false,
            stretched: false,
            source_length: length,
            asset_id: asset_id.to_string(),
            source_offset_seconds: 0.0,
            notes: Default::default(),
            controls: Default::default(),
            programs: Default::default(),
            beat_lab_lane: 0,
            insert_index: 0,
            raw: Obj::new(),
        }
    }

    pub fn from_value(v: &Value) -> Option<Clip> {
        let o = v.as_obj()?;
        let notes = o
            .get("notes")
            .and_then(|x| x.as_arr())
            .map(|a| a.iter().filter_map(Note::from_value).collect())
            .unwrap_or_default();
        let controls = o
            .get("controls")
            .and_then(|x| x.as_arr())
            .map(|a| a.iter().filter_map(ControlEvent::from_value).collect())
            .unwrap_or_default();
        let programs = o
            .get("programChanges")
            .and_then(|x| x.as_arr())
            .map(|a| a.iter().filter_map(ProgramEvent::from_value).collect())
            .unwrap_or_default();
        Some(Clip {
            id: get_i64(o, "id", 0),
            track_id: get_i64(o, "trackId", -1),
            kind: ClipKind::from_tag(&get_str(o, "type", "")),
            name: get_str(o, "name", ""),
            start: get_f64(o, "start", 0.0),
            length: get_f64(o, "length", 0.0),
            reversed: get_bool(o, "reversed", false),
            stretched: get_bool(o, "stretched", false),
            source_length: get_f64(o, "sourceLength", 0.0),
            asset_id: get_str(o, "assetId", ""),
            source_offset_seconds: get_f64(o, "sourceOffsetSeconds", 0.0),
            notes,
            controls,
            programs,
            beat_lab_lane: get_i64(o, "lane", 0).max(0),
            insert_index: get_i64(o, "insert", 0).max(0),
            raw: o.clone(),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.f64("trackId", self.track_id as f64, -1.0);
            p.str("type", self.kind.tag(), "");
            p.str("name", &self.name, "");
            p.f64("start", self.start, 0.0);
            p.f64("length", self.length, 0.0);
            p.bool("reversed", self.reversed, false);
            p.bool("stretched", self.stretched, false);
            p.f64("sourceLength", self.source_length, 0.0);
            p.str("assetId", &self.asset_id, "");
            p.f64("sourceOffsetSeconds", self.source_offset_seconds, 0.0);
            let notes: Vec<Value> = self.notes.iter().map(|n| n.to_value()).collect();
            if p.fresh || p.o.contains("notes") || !notes.is_empty() {
                p.value("notes", Value::Arr(notes));
            }
            let controls: Vec<Value> = self.controls.iter().map(|e| e.to_value()).collect();
            if p.o.contains("controls") || !controls.is_empty() {
                p.value("controls", Value::Arr(controls));
            }
            let programs: Vec<Value> = self.programs.iter().map(|e| e.to_value()).collect();
            if p.o.contains("programChanges") || !programs.is_empty() {
                p.value("programChanges", Value::Arr(programs));
            }
            if self.beat_lab_lane > 0 {
                p.f64("lane", self.beat_lab_lane as f64, 0.0);
            } else {
                p.o.remove("lane");
            }
            if self.insert_index > 0 {
                p.f64("insert", self.insert_index as f64, 0.0);
            } else {
                p.o.remove("insert");
            }
        }
        Value::Obj(o)
    }
}
