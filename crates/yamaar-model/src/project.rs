use crate::clip::Clip;
use crate::raw::*;
use crate::track::Track;
use yamaar_core::{List, Obj, Value, YamAarError, YamAarResult};

pub const FORMAT_TAG: &str = "YamAarStudioProject";
/// Highest project-file version known to this build (the original writes up to 20).
///
/// 23 (ADR-0016) is a Rack Channel sample source; it is not a rewrite of the rack section and nothing else changes.
/// A project is written at 23 only once it actually has a sample channel (`rack::add_channel` sets `version` then);
/// an ordinary save still writes `yamaar_project::migrate::TARGET_VERSION` (22). A v22 build (`MAX_KNOWN_VERSION` 22)
/// opens a v23 file read-only; this build understands 23, so it does not.
pub const MAX_KNOWN_VERSION: i64 = 23;
/// The project version a Rack Channel sample source (ADR-0016) requires.
pub const SAMPLE_CHANNEL_VERSION: i64 = 23;

/// Limits of the track height zoom (the original's `arrange::minTrackZoom` / `maxTrackZoom`).
pub const TRACK_HEIGHT_ZOOM_MIN: f64 = 0.5;
pub const TRACK_HEIGHT_ZOOM_MAX: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub bpm: f64,
    pub sig_num: i64,
    pub sig_den: i64,
    pub loop_on: bool,
    pub loop_start: f64,
    pub loop_end: f64,
    pub playhead_beats: f64,
    pub pixels_per_beat: f64,
    pub snap_index: i64,
    pub note_snap_index: i64,
    pub clip_insert_length: f64,
    pub note_insert_length: f64,
    pub automation_read: bool,
    pub selected_track_id: i64,
    /// A click on every beat while playing and recording (live only).
    pub metronome_on: bool,
    /// Bars of metronome before a recording starts (0..=2; only with the metronome on).
    pub count_in_bars: i64,
    /// MIDI recording replaces the notes in the recorded range (false: it adds to the clip, "overdub").
    pub midi_replace: bool,
    /// Vertical navigation bar's track height zoom (0.5..=3.0; 1 = the stored heights). Saved as `trackHeightZoom`.
    pub track_height_zoom: f64,
    pub raw: Obj,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bpm: 120.0,
            sig_num: 4,
            sig_den: 4,
            loop_on: false,
            loop_start: 0.0,
            loop_end: 16.0,
            playhead_beats: 0.0,
            pixels_per_beat: 24.0,
            snap_index: 3,
            note_snap_index: 5,
            clip_insert_length: 4.0,
            note_insert_length: 0.5,
            automation_read: true,
            selected_track_id: -1,
            metronome_on: false,
            count_in_bars: 1,
            midi_replace: false,
            track_height_zoom: 1.0,
            raw: Obj::new(),
        }
    }
}

impl Settings {
    fn from_value(v: Option<&Value>) -> Settings {
        let d = Settings::default();
        let Some(o) = v.and_then(|x| x.as_obj()) else {
            return d;
        };
        Settings {
            bpm: get_f64(o, "bpm", d.bpm),
            sig_num: get_i64(o, "sigNum", d.sig_num),
            sig_den: get_i64(o, "sigDen", d.sig_den),
            loop_on: get_bool(o, "loopOn", d.loop_on),
            loop_start: get_f64(o, "loopStart", d.loop_start),
            loop_end: get_f64(o, "loopEnd", d.loop_end),
            playhead_beats: get_f64(o, "playheadBeats", d.playhead_beats),
            pixels_per_beat: get_f64(o, "pixelsPerBeat", d.pixels_per_beat),
            snap_index: get_i64(o, "snapIndex", d.snap_index),
            note_snap_index: get_i64(o, "noteSnapIndex", d.note_snap_index),
            clip_insert_length: get_f64(o, "clipInsertLength", d.clip_insert_length),
            note_insert_length: get_f64(o, "noteInsertLength", d.note_insert_length),
            automation_read: get_bool(o, "automationRead", d.automation_read),
            selected_track_id: get_i64(o, "selectedTrackId", d.selected_track_id),
            metronome_on: get_bool(o, "metronomeOn", d.metronome_on),
            count_in_bars: get_i64(o, "countInBars", d.count_in_bars).clamp(0, 2),
            midi_replace: get_bool(o, "midiReplace", d.midi_replace),
            track_height_zoom: get_f64(o, "trackHeightZoom", d.track_height_zoom)
                .clamp(TRACK_HEIGHT_ZOOM_MIN, TRACK_HEIGHT_ZOOM_MAX),
            raw: o.clone(),
        }
    }
    fn to_value(&self) -> Value {
        let d = Settings::default();
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.f64("bpm", self.bpm, d.bpm);
            p.f64("sigNum", self.sig_num as f64, d.sig_num as f64);
            p.f64("sigDen", self.sig_den as f64, d.sig_den as f64);
            p.bool("loopOn", self.loop_on, d.loop_on);
            p.f64("loopStart", self.loop_start, d.loop_start);
            p.f64("loopEnd", self.loop_end, d.loop_end);
            p.f64("playheadBeats", self.playhead_beats, d.playhead_beats);
            p.f64("pixelsPerBeat", self.pixels_per_beat, d.pixels_per_beat);
            p.f64("snapIndex", self.snap_index as f64, d.snap_index as f64);
            p.f64(
                "noteSnapIndex",
                self.note_snap_index as f64,
                d.note_snap_index as f64,
            );
            p.f64(
                "clipInsertLength",
                self.clip_insert_length,
                d.clip_insert_length,
            );
            p.f64(
                "noteInsertLength",
                self.note_insert_length,
                d.note_insert_length,
            );
            p.bool("automationRead", self.automation_read, d.automation_read);
            p.f64(
                "selectedTrackId",
                self.selected_track_id as f64,
                d.selected_track_id as f64,
            );
            p.bool("metronomeOn", self.metronome_on, d.metronome_on);
            p.f64(
                "countInBars",
                self.count_in_bars.clamp(0, 2) as f64,
                d.count_in_bars as f64,
            );
            p.bool("midiReplace", self.midi_replace, d.midi_replace);
            p.f64(
                "trackHeightZoom",
                self.track_height_zoom,
                d.track_height_zoom,
            );
        }
        Value::Obj(o)
    }
}

/// An audio file the project refers to. Only the reference is stored; the audio itself lives on disk.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Asset {
    pub id: String,
    pub storage: String,
    pub path: String,
    pub relative_path: String,
    pub sample_rate: f64,
    pub duration_seconds: f64,
    pub channels: i64,
    pub raw: Obj,
}

impl Asset {
    fn from_value(v: &Value) -> Option<Asset> {
        let o = v.as_obj()?;
        Some(Asset {
            id: get_str(o, "id", ""),
            storage: get_str(o, "storage", "absolute"),
            path: get_str(o, "path", ""),
            relative_path: get_str(o, "relativePath", ""),
            sample_rate: get_f64(o, "sampleRate", 0.0),
            duration_seconds: get_f64(o, "durationSeconds", 0.0),
            channels: get_i64(o, "channels", 0),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.str("id", &self.id, "");
            p.str("storage", &self.storage, "absolute");
            p.str("path", &self.path, "");
            p.str("relativePath", &self.relative_path, "");
            p.f64("sampleRate", self.sample_rate, 0.0);
            p.f64("durationSeconds", self.duration_seconds, 0.0);
            p.f64("channels", self.channels as f64, 0.0);
        }
        Value::Obj(o)
    }
}

/// Format version written by a project that holds legacy lane data (`lane` keys, `beatLabLanes`).
pub const LANE_FORMAT_VERSION: i64 = 17;

/// Header data of a legacy playlist lane (an entry of the root `beatLabLanes` array): name, colour, icon, Mute and Solo
/// of the lane itself. Only the keys that are set are written; everything else stays in `raw`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LaneInfo {
    pub lane: i64,
    pub name: Option<String>,
    pub colour: Option<u32>,
    pub icon: Option<String>,
    pub mute: bool,
    pub solo: bool,
    pub raw: Obj,
}

impl LaneInfo {
    fn from_value(v: &Value) -> Option<LaneInfo> {
        let o = v.as_obj()?;
        Some(LaneInfo {
            lane: get_i64(o, "lane", 0),
            name: o.get("name").and_then(|x| x.as_str()).map(str::to_string),
            colour: o
                .get("colour")
                .and_then(|x| x.as_f64())
                .map(|c| c.clamp(0.0, u32::MAX as f64) as u32),
            icon: o.get("icon").and_then(|x| x.as_str()).map(str::to_string),
            mute: get_bool(o, "mute", false),
            solo: get_bool(o, "solo", false),
            raw: o.clone(),
        })
    }
    fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        o.set("lane", Value::Num(self.lane as f64));
        match &self.name {
            Some(n) => o.set("name", Value::Str(n.clone())),
            None => {
                o.remove("name");
            }
        }
        match self.colour {
            Some(c) => o.set("colour", Value::Num(c as f64)),
            None => {
                o.remove("colour");
            }
        }
        match &self.icon {
            Some(i) => o.set("icon", Value::Str(i.clone())),
            None => {
                o.remove("icon");
            }
        }
        if self.mute {
            o.set("mute", Value::Bool(true));
        } else {
            o.remove("mute");
        }
        if self.solo {
            o.set("solo", Value::Bool(true));
        } else {
            o.remove("solo");
        }
        Value::Obj(o)
    }
}

#[derive(Clone, Debug)]
pub struct Project {
    pub version: i64,
    pub id: String,
    pub name: String,
    pub notes: String,
    pub modified: String,
    pub settings: Settings,
    pub assets: Vec<Asset>,
    pub tracks: Vec<Track>,
    /// Shared with the copies of this project until one of them is written: a copy of a project that is only read costs next to nothing.
    pub clips: List<Clip>,
    /// legacy lane headers (root key `beatLabLanes`). Empty unless the project uses lanes.
    pub beat_lab_lanes: Vec<LaneInfo>,
    /// Stand-alone Mixer Inserts the user changed (root key `beatLabInserts`, version 17). Sparse; see `inserts`.
    pub inserts: Vec<crate::inserts::InsertRec>,
    /// Stand-alone Mixer Inserts with effects or sends (root key `beatLabInsertChannels`, version 18): a track record whose `id`
    /// is the Insert number. See `inserts`.
    pub insert_channels: Vec<Track>,
    /// Runtime only, never saved and not part of equality: an isolated render (a stem, a track freeze, a pattern audition)
    /// ignores the lanes' Mute / Solo (the original's `onlyTracks`). A lane's Mute / Solo are project state (ADR-0002): they
    /// reach playback everywhere, so what is heard never depends on what is shown.
    pub lanes_bypassed: bool,
    /// Runtime only (never saved, not compared): clip id -> the lane the legacy resolution gave it in this session
    /// (JUCE `beatLabResolvedClips`). A new clip of a track joins the lane its resolved clips are on.
    pub beat_lab_resolved: std::collections::BTreeMap<i64, i64>,
    /// False when the file has no `tracks` array (version 1/2 files): `audioClips` is kept in `raw`, not interpreted.
    pub has_arrangement: bool,
    /// Entries of `assets`/`tracks`/`clips` that were not objects and therefore could not be modelled.
    pub warnings: Vec<String>,
    /// Everything else: rack, legacy lane data, mixer inserts, unknown future keys. Preserved verbatim.
    pub raw: Obj,
}

impl Project {
    /// A rough count of the bytes this project holds in memory (a budget for the undo history, not an exact measure).
    pub fn approx_bytes(&self) -> usize {
        let tracks: usize = self.tracks.iter().map(approx_track_bytes).sum();
        let clips: usize = self.clips.iter().map(approx_clip_bytes).sum();
        tracks
            + clips
            + self.assets.len() * 256
            + self.inserts.len() * 128
            + self.beat_lab_lanes.len() * 128
            + self.raw.approx_bytes()
            + 4096
    }

    /// Whether the clips of `self` and `other` are the same memory: a copy of the project that is only read (ADR-0029).
    pub fn shares_with(&self, other: &Project) -> bool {
        self.clips.same(&other.clips)
    }

    /// A copy of everything except the clips (which are by far the largest part of a big project). Used by the edit layer to keep
    /// a small undo record: the clips it changed are stored separately.
    pub fn clone_without_clips(&self) -> Project {
        Project {
            version: self.version,
            id: self.id.clone(),
            name: self.name.clone(),
            notes: self.notes.clone(),
            modified: self.modified.clone(),
            settings: self.settings.clone(),
            assets: self.assets.clone(),
            tracks: self.tracks.clone(),
            clips: Default::default(),
            beat_lab_lanes: self.beat_lab_lanes.clone(),
            inserts: self.inserts.clone(),
            insert_channels: self.insert_channels.clone(),
            lanes_bypassed: self.lanes_bypassed,
            beat_lab_resolved: self.beat_lab_resolved.clone(),
            has_arrangement: self.has_arrangement,
            warnings: self.warnings.clone(),
            raw: self.raw.clone(),
        }
    }
}

impl PartialEq for Project {
    /// Everything that is saved; the runtime flag `lanes_bypassed` is not compared.
    fn eq(&self, o: &Project) -> bool {
        self.version == o.version
            && self.id == o.id
            && self.name == o.name
            && self.notes == o.notes
            && self.modified == o.modified
            && self.settings == o.settings
            && self.assets == o.assets
            && self.tracks == o.tracks
            && self.clips == o.clips
            && self.beat_lab_lanes == o.beat_lab_lanes
            && self.inserts == o.inserts
            && self.insert_channels == o.insert_channels
            && self.has_arrangement == o.has_arrangement
            && self.warnings == o.warnings
            && self.raw == o.raw
    }
}

impl Project {
    pub fn new(id: &str, name: &str) -> Project {
        Project {
            version: 16,
            id: id.into(),
            name: name.into(),
            notes: String::new(),
            modified: String::new(),
            settings: Settings {
                raw: Obj::new(),
                ..Settings::default()
            },
            assets: vec![],
            tracks: vec![],
            clips: Default::default(),
            beat_lab_lanes: vec![],
            inserts: vec![],
            insert_channels: vec![],
            lanes_bypassed: false,
            beat_lab_resolved: Default::default(),
            has_arrangement: true,
            warnings: vec![],
            raw: Obj::new(),
        }
    }

    /// Empties `raw`'s copies of the lists that are modelled (`assets`, `tracks`, `clips`): [`Project::to_value`] overwrites
    /// every one of them from the model, so what the file held is never read again, yet every copy of the project (and every
    /// undo step) would carry it, several times the size of the model itself. The keys stay where they were, so the saved file
    /// keeps its key order. A file without an arrangement (versions 1 and 2) keeps them: there `raw` is the only copy.
    fn drop_modelled_lists(&mut self) {
        if !self.has_arrangement {
            return;
        }
        for key in ["assets", "tracks", "clips"] {
            if let Some(v) = self.raw.get_mut(key) {
                *v = Value::Arr(Vec::new());
            }
        }
    }

    pub fn from_value(root: &Value) -> YamAarResult<Project> {
        let o = root
            .as_obj()
            .ok_or_else(|| YamAarError::Invalid("the project file is not a JSON object".into()))?;
        if o.get("format").and_then(|v| v.as_str()) != Some(FORMAT_TAG) {
            return Err(YamAarError::Invalid(format!(
                "not a YamAarStudio project (missing format \"{FORMAT_TAG}\")"
            )));
        }
        let mut warnings = Vec::new();
        let list = |key: &str, warnings: &mut Vec<String>| -> Vec<Value> {
            match o.get(key) {
                Some(Value::Arr(a)) => {
                    for (i, x) in a.iter().enumerate() {
                        if x.as_obj().is_none() {
                            warnings
                                .push(format!("{key}[{i}] is not an object and was not modelled"));
                        }
                    }
                    a.clone()
                }
                _ => Vec::new(),
            }
        };
        let assets = list("assets", &mut warnings);
        let tracks = list("tracks", &mut warnings);
        let clips = list("clips", &mut warnings);
        let mut project = Project {
            version: get_i64(o, "version", 1),
            id: get_str(o, "id", ""),
            name: get_str(o, "name", ""),
            notes: get_str(o, "notes", ""),
            modified: get_str(o, "modified", ""),
            settings: Settings::from_value(o.get("settings")),
            assets: assets.iter().filter_map(Asset::from_value).collect(),
            tracks: tracks.iter().filter_map(Track::from_value).collect(),
            clips: clips.iter().filter_map(Clip::from_value).collect(),
            beat_lab_lanes: match o.get("beatLabLanes") {
                Some(Value::Arr(a)) => a.iter().filter_map(LaneInfo::from_value).collect(),
                _ => Vec::new(),
            },
            inserts: match o.get("beatLabInserts") {
                Some(Value::Arr(a)) => a
                    .iter()
                    .filter_map(crate::inserts::InsertRec::from_value)
                    .collect(),
                _ => Vec::new(),
            },
            insert_channels: match o.get("beatLabInsertChannels") {
                Some(Value::Arr(a)) => a
                    .iter()
                    .filter_map(Track::from_value)
                    .map(|mut t| {
                        t.kind = crate::track::TrackKind::Audio;
                        t
                    })
                    .collect(),
                _ => Vec::new(),
            },
            lanes_bypassed: false,
            beat_lab_resolved: Default::default(),
            has_arrangement: matches!(o.get("tracks"), Some(Value::Arr(_))),
            warnings,
            raw: o.clone(),
        };
        project.drop_modelled_lists();
        crate::inserts::repair(&mut project);
        Ok(project)
    }

    pub fn to_value(&self) -> Value {
        let mut o = self.raw.clone();
        {
            let mut p = Put::new(&mut o);
            p.str("format", FORMAT_TAG, "");
            // a file that holds lane data is written as format 17 (the original's rule for legacy lanes)
            let has_lanes = !self.beat_lab_lanes.is_empty()
                || self.clips.iter().any(|c| c.beat_lab_lane > 0)
                || self.tracks.iter().any(|t| t.beat_lab_lane > 0);
            let mut version = if has_lanes || !self.inserts.is_empty() {
                self.version.max(LANE_FORMAT_VERSION)
            } else {
                self.version
            };
            if !self.insert_channels.is_empty() {
                version = version.max(crate::inserts::INSERT_CHANNEL_FORMAT_VERSION);
            }
            if self
                .insert_channels
                .iter()
                .any(crate::inserts::has_automation)
            {
                version = version.max(crate::inserts::INSERT_AUTOMATION_FORMAT_VERSION);
            }
            p.f64("version", version as f64, 1.0);
            p.str("id", &self.id, "");
            p.str("name", &self.name, "");
            p.str("notes", &self.notes, "");
            p.str("modified", &self.modified, "");
            if p.fresh || p.o.contains("settings") || self.settings != Settings::default() {
                p.value("settings", self.settings.to_value());
            }
            if p.fresh || p.o.contains("assets") || !self.assets.is_empty() {
                p.value(
                    "assets",
                    Value::Arr(self.assets.iter().map(|a| a.to_value()).collect()),
                );
            }
            if self.has_arrangement {
                p.value(
                    "tracks",
                    Value::Arr(self.tracks.iter().map(|t| t.to_value()).collect()),
                );
                p.value(
                    "clips",
                    Value::Arr(self.clips.iter().map(|c| c.to_value()).collect()),
                );
            }
            if self.inserts.is_empty() {
                p.o.remove("beatLabInserts");
            } else {
                let recs: Vec<Value> = self.inserts.iter().map(|r| r.to_value()).collect();
                p.value("beatLabInserts", Value::Arr(recs));
            }
            if self.insert_channels.is_empty() {
                p.o.remove("beatLabInsertChannels");
            } else {
                let chans: Vec<Value> = self.insert_channels.iter().map(|t| t.to_value()).collect();
                p.value("beatLabInsertChannels", Value::Arr(chans));
            }
            if self.beat_lab_lanes.is_empty() {
                p.o.remove("beatLabLanes");
            } else {
                let lanes: Vec<Value> = self.beat_lab_lanes.iter().map(|l| l.to_value()).collect();
                p.value("beatLabLanes", Value::Arr(lanes));
            }
        }
        Value::Obj(o)
    }

    pub fn track(&self, id: i64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn track_mut(&mut self, id: i64) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }
    pub fn asset(&self, id: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.id == id)
    }
    pub fn master(&self) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|t| t.kind == crate::track::TrackKind::Master)
    }
    /// True when the file is newer than this build knows (loading is allowed; saving would drop unknown meaning).
    pub fn is_newer_than_known(&self) -> bool {
        self.version > MAX_KNOWN_VERSION
    }
}

/// Estimated memory one track holds.
pub fn approx_track_bytes(t: &crate::Track) -> usize {
    use std::mem::size_of;
    size_of::<crate::Track>()
        + t.name.len()
        + t.raw.approx_bytes()
        + t.effects.len() * (size_of::<crate::Effect>() + 64)
        + t.sends.len() * size_of::<crate::Send>()
}

/// A rough count of the bytes of one clip (its notes and controller events dominate a MIDI clip).
pub fn approx_clip_bytes(c: &crate::Clip) -> usize {
    std::mem::size_of::<crate::Clip>()
        + 96 * (c.notes.len() + c.controls.len() + c.programs.len())
        + c.raw.approx_bytes()
}
