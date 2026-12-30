use crate::effect::Effect;
use crate::raw::*;
use yamaar_core::{Obj, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum TrackKind {
    Audio,
    Midi,
    Folder,
    Master,
    Return,
    Pattern,
    Other(String),
}

impl TrackKind {
    pub fn from_tag(s: &str) -> TrackKind {
        match s {
            "audio" => TrackKind::Audio,
            "midi" => TrackKind::Midi,
            "folder" => TrackKind::Folder,
            "master" => TrackKind::Master,
            "return" => TrackKind::Return,
            "pattern" => TrackKind::Pattern,
            o => TrackKind::Other(o.to_string()),
        }
    }
    pub fn tag(&self) -> &str {
        match self {
            TrackKind::Audio => "audio",
            TrackKind::Midi => "midi",
            TrackKind::Folder => "folder",
            TrackKind::Master => "master",
            TrackKind::Return => "return",
            TrackKind::Pattern => "pattern",
            TrackKind::Other(s) => s,
        }
    }
}

/// A send from a track to a return track.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    pub id: i64,
    pub return_id: i64,
    pub level: f64,
    pub pre_fader: bool,
    pub enabled: bool,
    pub muted: bool,
    pub raw: Obj,
}

impl Send {
    pub fn new(id: i64, return_id: i64, level: f64, pre_fader: bool) -> Send {
        Send {
            id,
            return_id,
            level,
            pre_fader,
            enabled: true,
            muted: false,
            raw: Obj::new(),
        }
    }
    fn from_value(v: &Value) -> Option<Send> {
        let o = v.as_obj()?;
        Some(Send {
            id: get_i64(o, "id", 0),
            return_id: get_i64(o, "returnId", -1),
            level: get_f64(o, "level", 0.0),
            pre_fader: get_bool(o, "preFader", false),
            enabled: get_bool(o, "enabled", true),
            muted: get_bool(o, "muted", false),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.f64("returnId", self.return_id as f64, -1.0);
            p.f64("level", self.level, 0.0);
            p.bool("preFader", self.pre_fader, false);
            p.bool("enabled", self.enabled, true);
            p.bool("muted", self.muted, false);
        }
        Value::Obj(o)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub name: String,
    pub kind: TrackKind,
    pub colour: u32,
    pub parent_id: i64,
    pub collapsed: bool,
    pub minimized: bool,
    pub mute: bool,
    pub solo: bool,
    pub armed: bool,
    /// Audio tracks: the first device input channel this track records from (0-based) and whether it records a
    /// stereo pair (this channel and the next). `monitor_input`: hear the input while armed.
    pub input_channel: i64,
    pub input_stereo: bool,
    pub monitor_input: bool,
    /// MIDI tracks (`MockTrack::midiChannel / midiInput / midiInputChannel / midiOutput`): the channel of the events sent to the
    /// instrument and the MIDI output (1..16); the input device ("all", "none" or a port id); which input channel is heard
    /// (0 = all, else 1..16); the output port id ("" = none).
    pub midi_channel: i64,
    pub midi_input: String,
    pub midi_input_channel: i64,
    pub midi_output: String,
    pub volume: f64,
    pub pan: f64,
    pub height: f64,
    pub sends: Vec<Send>,
    pub effects: Vec<Effect>,
    /// legacy lane number of this track (key `lane`, written only above 0). A lane is a row of the removed Beat Lab view, see `lanes`.
    pub beat_lab_lane: i64,
    /// Organiser track of an Insert (key `autoOrganised`): it processes clips and is no lane.
    pub auto_organised: bool,
    /// A hidden processing track of older projects (key `studioHidden`): not shown in Studio's track list.
    pub studio_hidden: bool,
    /// The icon the user chose for the track (`icon`, e.g. "piano"); "" = the icon of its type. Written only when set.
    pub icon: String,
    /// Mixer Insert number this track's strip IS (key `insertNumber`, written only above 0). Shared channel: clips with that Insert process through this strip.
    pub insert_number: i64,
    /// Return routing (key `outInsert`, written only when 0 or more): the Return track this track's output goes to instead of
    /// the Master. -1 = the Master. Validated when the project is opened (see `inserts::repair`).
    pub out_insert: i64,
    pub raw: Obj,
}

impl Track {
    pub fn new(id: i64, name: &str, kind: TrackKind) -> Track {
        Track {
            id,
            name: name.to_string(),
            kind,
            colour: 0xff4aa8ff,
            parent_id: -1,
            collapsed: false,
            minimized: false,
            mute: false,
            solo: false,
            armed: false,
            input_channel: 0,
            input_stereo: false,
            monitor_input: false,
            midi_channel: 1,
            midi_input: "all".into(),
            midi_input_channel: 0,
            midi_output: String::new(),
            volume: 1.0,
            pan: 0.0,
            height: 72.0,
            sends: Vec::new(),
            effects: Vec::new(),
            beat_lab_lane: 0,
            insert_number: 0,
            out_insert: -1,
            auto_organised: false,
            studio_hidden: false,
            icon: String::new(),
            raw: Obj::new(),
        }
    }

    pub fn from_value(v: &Value) -> Option<Track> {
        let o = v.as_obj()?;
        let list = |k: &str| -> Vec<Value> {
            o.get(k)
                .and_then(|x| x.as_arr())
                .map(|a| a.to_vec())
                .unwrap_or_default()
        };
        Some(Track {
            id: get_i64(o, "id", 0),
            name: get_str(o, "name", ""),
            kind: TrackKind::from_tag(&get_str(o, "type", "")),
            colour: get_f64(o, "colour", 0xff4aa8ffu32 as f64).clamp(0.0, u32::MAX as f64) as u32,
            parent_id: get_i64(o, "parentId", -1),
            collapsed: get_bool(o, "collapsed", false),
            minimized: get_bool(o, "minimized", false),
            mute: get_bool(o, "mute", false),
            solo: get_bool(o, "solo", false),
            armed: get_bool(o, "armed", false),
            input_channel: get_i64(o, "inputChannel", 0),
            input_stereo: get_bool(o, "inputStereo", false),
            monitor_input: get_bool(o, "monitorInput", false),
            // out-of-range values are repaired as the original's loader does (channel 1, all channels, all inputs)
            midi_channel: Some(get_i64(o, "midiChannel", 1))
                .filter(|c| (1..=16).contains(c))
                .unwrap_or(1),
            midi_input: Some(get_str(o, "midiInput", "all"))
                .filter(|s| !s.is_empty() && s.len() <= 1000)
                .unwrap_or_else(|| "all".into()),
            midi_input_channel: Some(get_i64(o, "midiInputChannel", 0))
                .filter(|c| (0..=16).contains(c))
                .unwrap_or(0),
            midi_output: Some(get_str(o, "midiOutput", ""))
                .filter(|s| s.len() <= 1000)
                .unwrap_or_default(),
            volume: get_f64(o, "volume", 1.0),
            pan: get_f64(o, "pan", 0.0),
            height: get_f64(o, "height", 72.0),
            sends: list("sends").iter().filter_map(Send::from_value).collect(),
            effects: list("effects")
                .iter()
                .filter_map(Effect::from_value)
                .collect(),
            beat_lab_lane: get_i64(o, "lane", 0).max(0),
            insert_number: get_i64(o, "insertNumber", 0).max(0),
            out_insert: get_i64(o, "outInsert", -1).max(-1),
            auto_organised: get_bool(o, "autoOrganised", false),
            studio_hidden: get_bool(o, "studioHidden", false),
            icon: get_str(o, "icon", ""),
            raw: o.clone(),
        })
    }

    /// Freeze (project file version 9 of the original, key `freeze`): the id of the rendered audio clip that plays instead
    /// of the track's own content, or `None` when the track is not frozen. The track's own clips wait inside the
    /// `freeze` object (see [`Track::freeze_clips`]) and are NOT in the project's clip list while frozen.
    pub fn freeze_clip_id(&self) -> Option<i64> {
        let o = self.raw.get("freeze")?.as_obj()?;
        Some(get_i64(o, "clipId", -1)).filter(|id| *id >= 0)
    }

    /// The clips a frozen track keeps for when it is unfrozen (empty when not frozen).
    pub fn freeze_clips(&self) -> Vec<crate::Clip> {
        let Some(o) = self.raw.get("freeze").and_then(|v| v.as_obj()) else {
            return Vec::new();
        };
        o.get("clips")
            .and_then(|v| v.as_arr())
            .map(|a| a.iter().filter_map(crate::Clip::from_value).collect())
            .unwrap_or_default()
    }

    /// Marks the track frozen: `render_clip` plays, `own` waits inside the track.
    pub fn set_freeze(&mut self, render_clip: i64, own: &[crate::Clip]) {
        let mut f = Obj::new();
        f.set("clipId", Value::Num(render_clip as f64));
        f.set(
            "clips",
            Value::Arr(own.iter().map(|c| c.to_value()).collect()),
        );
        self.raw.set("freeze", Value::Obj(f));
    }

    pub fn clear_freeze(&mut self) {
        self.raw.remove("freeze");
    }

    pub fn is_frozen(&self) -> bool {
        self.freeze_clip_id().is_some()
    }

    /// Only audio and MIDI tracks can be frozen or bounced.
    pub fn can_freeze(&self) -> bool {
        matches!(self.kind, TrackKind::Audio | TrackKind::Midi)
    }

    pub fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("id", self.id as f64, 0.0);
            p.str("name", &self.name, "");
            p.str("type", self.kind.tag(), "");
            p.f64("colour", self.colour as f64, 0xff4aa8ffu32 as f64);
            p.f64("parentId", self.parent_id as f64, -1.0);
            p.bool("collapsed", self.collapsed, false);
            p.bool("minimized", self.minimized, false);
            p.bool("mute", self.mute, false);
            p.bool("solo", self.solo, false);
            p.bool("armed", self.armed, false);
            p.f64("inputChannel", self.input_channel as f64, 0.0);
            p.bool("inputStereo", self.input_stereo, false);
            p.bool("monitorInput", self.monitor_input, false);
            p.f64("midiChannel", self.midi_channel as f64, 1.0);
            p.str("midiInput", &self.midi_input, "all");
            p.f64("midiInputChannel", self.midi_input_channel as f64, 0.0);
            p.str("midiOutput", &self.midi_output, "");
            p.f64("volume", self.volume, 1.0);
            p.f64("pan", self.pan, 0.0);
            p.f64("height", self.height, 72.0);
            // children: rewrite only when they differ from what the raw list says
            let sends: Vec<Value> = self.sends.iter().map(|s| s.to_value()).collect();
            if p.fresh || p.o.contains("sends") || !sends.is_empty() {
                p.value("sends", Value::Arr(sends));
            }
            let fx: Vec<Value> = self.effects.iter().map(|e| e.to_value()).collect();
            if p.fresh || p.o.contains("effects") || !fx.is_empty() {
                p.value("effects", Value::Arr(fx));
            }
            if self.beat_lab_lane > 0 {
                p.f64("lane", self.beat_lab_lane as f64, 0.0);
            } else {
                p.o.remove("lane");
            }
            if self.insert_number > 0 {
                p.f64("insertNumber", self.insert_number as f64, 0.0);
            } else {
                p.o.remove("insertNumber");
            }
            // only a track routed to an insert writes the key: other files stay as they were
            if self.out_insert >= 0 {
                p.f64("outInsert", self.out_insert as f64, -1.0);
            } else {
                p.o.remove("outInsert");
            }
            // flags written only when set: a file without them, or a track made in code, carries no lane keys
            if self.auto_organised {
                p.o.set("autoOrganised", Value::Bool(true));
            } else {
                p.o.remove("autoOrganised");
            }
            if self.studio_hidden {
                p.o.set("studioHidden", Value::Bool(true));
            } else {
                p.o.remove("studioHidden");
            }
            if self.icon.is_empty() {
                p.o.remove("icon");
            } else {
                p.o.set("icon", Value::Str(self.icon.clone()));
            }
        }
        Value::Obj(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_track_keeps_its_own_clips_inside_and_round_trips() {
        let mut t = Track::new(3, "Bass", TrackKind::Midi);
        assert!(!t.is_frozen() && t.can_freeze());
        let own = crate::Clip::new_audio(7, 3, "a", 4.0, 2.0);
        t.set_freeze(9, std::slice::from_ref(&own));
        let back = Track::from_value(&t.to_value()).unwrap();
        assert_eq!(back.freeze_clip_id(), Some(9));
        assert_eq!(back.freeze_clips().len(), 1);
        assert_eq!(back.freeze_clips()[0].id, 7);
        let mut b = back;
        b.clear_freeze();
        assert!(!Track::from_value(&b.to_value()).unwrap().is_frozen());
        assert!(!Track::new(1, "M", TrackKind::Master).can_freeze());
    }

    #[test]
    fn a_chosen_track_icon_is_written_only_when_set_and_round_trips() {
        // defaults write no `icon` key at all
        let plain = Track::new(4, "Keys", TrackKind::Midi);
        assert!(!format!("{:?}", plain.to_value()).contains("\"icon\""));
        // a chosen icon is saved and comes back unchanged
        let mut t = Track::new(4, "Keys", TrackKind::Midi);
        t.icon = "piano".into();
        let back = Track::from_value(&t.to_value()).unwrap();
        assert_eq!(back.icon, "piano");
        // an unknown catalogue key from a newer JUCE file is kept verbatim
        let mut b = back;
        b.icon = "tuning-fork".into();
        assert_eq!(
            Track::from_value(&b.to_value()).unwrap().icon,
            "tuning-fork"
        );
        // clearing it removes the key again (Default)
        b.icon.clear();
        assert!(!format!("{:?}", b.to_value()).contains("\"icon\""));
    }

    #[test]
    fn midi_routing_round_trips_writes_nothing_for_defaults_and_is_repaired_on_load() {
        // an older file without the keys: loading and saving does not add them
        let mut old = Obj::new();
        old.set("id", Value::Num(1.0));
        old.set("type", Value::Str("midi".into()));
        let mut t = Track::from_value(&Value::Obj(old)).unwrap();
        assert_eq!(
            (t.midi_channel, t.midi_input.as_str(), t.midi_input_channel),
            (1, "all", 0)
        );
        assert!(
            t.to_value().as_obj().unwrap().get("midiChannel").is_none(),
            "defaults are not written"
        );
        t.midi_channel = 5;
        t.midi_input = "none".into();
        t.midi_input_channel = 3;
        t.midi_output = "hw:1,0".into();
        let v = t.to_value();
        let back = Track::from_value(&v).unwrap();
        assert_eq!(
            (
                back.midi_channel,
                back.midi_input.as_str(),
                back.midi_input_channel,
                back.midi_output.as_str()
            ),
            (5, "none", 3, "hw:1,0")
        );
        // invalid values are repaired as the original's loader does
        let mut o = v.as_obj().unwrap().clone();
        o.set("midiChannel", Value::Num(40.0));
        o.set("midiInputChannel", Value::Num(-2.0));
        o.set("midiInput", Value::Str(String::new()));
        let fixed = Track::from_value(&Value::Obj(o)).unwrap();
        assert_eq!(
            (
                fixed.midi_channel,
                fixed.midi_input_channel,
                fixed.midi_input.as_str()
            ),
            (1, 0, "all")
        );
    }
}
