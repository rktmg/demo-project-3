//! Channel Rack entities (project format v22, ADR-0008): typed `Channel`, `Pattern`, `ChannelId`, `PatternId` and `Output`.
//!
//! The rack lives in the project's `rack` object (channels, patterns with step rows and note sets). Before v22 it was untyped
//! JSON; now it is read into typed entities, validated, and written back. There is still ONE authority: `Project.raw["rack"]`.
//! [`Rack::read`] and [`Rack::write`] are the only conversions, and `write` touches a key only when the typed value differs from
//! what the stored object already says, so unknown keys and the stored order survive (fidelity rule of this crate).
//!
//! A channel's output is a typed reference ([`Output`]): the Master, a project track, or a Mixer Insert. It is stored with the
//! unchanged v21 keys (`routeTrackId`, `insert`), so the layout of the rack did not change in v22; what changed is that ids are
//! unique and every reference is validated ([`Rack::problems`]).
//!
//! Commands ([`add_pattern`], [`set_step`], [`set_channel`], ...) are the typed edits the project manager applies. Every one is
//! all-or-nothing: it is refused when it would add a problem the rack did not already have, and it never deletes user content
//! (a pattern a clip plays, or a channel that still has steps or notes, cannot be deleted).

use crate::ids::{ChannelId, InsertNo, PatternId, TrackId};
use crate::{ClipKind, Project, TrackKind};
use yamaar_core::{Obj, Value};

/// The most channels a rack can be given by creating one (ADR-0013, amended 2026-12-11). Existing projects
/// with more channels load, validate, edit and round-trip unchanged; this bound applies to creation only.
pub const MAX_CHANNELS: usize = 64;
/// Pattern lengths in steps (a step is a sixteenth note).
pub const STEP_CHOICES: [usize; 3] = [16, 32, 64];
pub const DEFAULT_VELOCITY: i64 = 100;

/// Where a channel plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The Master (stored as `routeTrackId` -1 and no `insert`).
    Master,
    /// A project track (stored as `routeTrackId`).
    Track(TrackId),
    /// A Mixer Insert (stored as `insert`; wins over `routeTrackId`).
    Insert(InsertNo),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    pub source: String,
    pub colour: u32,
    pub volume: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    pub output: Output,
    /// `source == "sample"` (ADR-0016): the project's asset id the channel plays. Empty when not a sample channel,
    /// or a sample channel with no sample chosen yet (shown as missing).
    pub sample: String,
    /// Start of the played range, in frames of the sample's own rate. 0 = the start of the sample.
    pub sample_start: i64,
    /// Length of the played range, in frames. 0 means "the whole sample from `sample_start`", not a zero-length clip.
    pub sample_length: i64,
    /// Linear gain applied to the sample, clamped to [`SAMPLE_GAIN_RANGE`] (the same range as `volume`).
    pub sample_gain: f64,
    /// The pitch (0..127) a step plays the sample at; `None` is unpitched (the sample's own, recorded pitch).
    pub sample_root: Option<i64>,
    pub raw: Obj,
}

/// Length of one step in beats (a 1/16 note).
pub const STEP_BEATS: f64 = 0.25;

/// Where step `index` starts, in beats from the pattern's start. `swing` (0..1) moves every second step later, by half a step at
/// most; notes drawn in the Piano Roll are not moved.
pub fn step_beat(index: usize, swing: f64) -> f64 {
    let late = if index % 2 == 1 {
        swing.clamp(0.0, 1.0) * 0.5
    } else {
        0.0
    };
    (index as f64 + late) * STEP_BEATS
}

/// Linear range `sample_gain` is clamped to (the same as the channel's own `volume`, JUCE's `RackChannel::volume`).
pub const SAMPLE_GAIN_RANGE: std::ops::RangeInclusive<f64> = 0.0..=1.25;

/// One step of a row: index, velocity 1..127 and whether it is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub index: usize,
    pub velocity: i64,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub channel: ChannelId,
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteRec {
    pub pitch: i64,
    pub velocity: i64,
    pub start: f64,
    pub length: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoteSet {
    pub channel: ChannelId,
    pub notes: Vec<NoteRec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub id: PatternId,
    pub name: String,
    pub steps: usize,
    pub colour: u32,
    pub rows: Vec<Row>,
    pub note_sets: Vec<NoteSet>,
    pub raw: Obj,
}

impl Pattern {
    /// Length in beats.
    pub fn beats(&self) -> f64 {
        self.steps as f64 * 0.25
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rack {
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub selected_pattern: i64,
    pub raw: Obj,
}

fn num(o: &Obj, k: &str, d: f64) -> f64 {
    o.get(k).map_or(d, |v| v.f64_or(d))
}
fn text(o: &Obj, k: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

impl Channel {
    pub fn from_obj(o: &Obj) -> Channel {
        let insert = num(o, "insert", 0.0) as i64;
        let route = num(o, "routeTrackId", -1.0) as i64;
        let output = match InsertNo::new(insert.clamp(0, crate::inserts::MAX_INSERT)) {
            Some(n) => Output::Insert(n),
            None if route >= 0 => Output::Track(TrackId::new(route)),
            None => Output::Master,
        };
        Channel {
            id: ChannelId::new(num(o, "id", 0.0) as i64),
            name: text(o, "name"),
            source: text(o, "source"),
            colour: num(o, "colour", 0xff4aa8ffu32 as f64) as u32,
            volume: num(o, "volume", 1.0),
            pan: num(o, "pan", 0.0),
            mute: o.get("mute").is_some_and(|v| v.bool_or(false)),
            solo: o.get("solo").is_some_and(|v| v.bool_or(false)),
            output,
            sample: text(o, "sample"),
            sample_start: num(o, "sampleStart", 0.0) as i64,
            sample_length: num(o, "sampleLength", 0.0) as i64,
            sample_gain: num(o, "sampleGain", 1.0)
                .clamp(*SAMPLE_GAIN_RANGE.start(), *SAMPLE_GAIN_RANGE.end()),
            sample_root: o
                .get("sampleRoot")
                .map(|v| v.f64_or(60.0) as i64)
                .map(|r| r.clamp(0, 127)),
            raw: o.clone(),
        }
    }

    pub fn to_obj(&self) -> Obj {
        let base = Channel::from_obj(&self.raw);
        let mut o = self.raw.clone();
        if self.id != base.id {
            o.set("id", Value::Num(self.id.get() as f64));
        }
        if self.name != base.name {
            o.set("name", Value::Str(self.name.clone()));
        }
        if self.source != base.source {
            o.set("source", Value::Str(self.source.clone()));
        }
        if self.colour != base.colour {
            o.set("colour", Value::Num(self.colour as f64));
        }
        if self.volume != base.volume {
            o.set("volume", Value::Num(self.volume));
        }
        if self.pan != base.pan {
            o.set("pan", Value::Num(self.pan));
        }
        if self.mute != base.mute {
            o.set("mute", Value::Bool(self.mute));
        }
        if self.solo != base.solo {
            o.set("solo", Value::Bool(self.solo));
        }
        if self.sample != base.sample {
            o.set("sample", Value::Str(self.sample.clone()));
        }
        if self.sample_start != base.sample_start {
            o.set("sampleStart", Value::Num(self.sample_start as f64));
        }
        if self.sample_length != base.sample_length {
            o.set("sampleLength", Value::Num(self.sample_length as f64));
        }
        if self.sample_gain != base.sample_gain {
            o.set("sampleGain", Value::Num(self.sample_gain));
        }
        if self.sample_root != base.sample_root {
            match self.sample_root {
                Some(r) => o.set("sampleRoot", Value::Num(r as f64)),
                None => {
                    o.remove("sampleRoot");
                }
            }
        }
        if self.output != base.output {
            match self.output {
                Output::Master => {
                    o.set("routeTrackId", Value::Num(-1.0));
                    o.remove("insert");
                }
                Output::Track(t) => {
                    o.set("routeTrackId", Value::Num(t.get() as f64));
                    o.remove("insert");
                }
                Output::Insert(n) => {
                    if !o.contains("routeTrackId") {
                        o.set("routeTrackId", Value::Num(-1.0));
                    }
                    o.set("insert", Value::Num(n.get() as f64));
                }
            }
        }
        o
    }
}

fn read_rows(o: &Obj) -> Vec<Row> {
    let mut rows = Vec::new();
    for ro in o.get("rows").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(ro) = ro.as_obj() else { continue };
        let mut steps = Vec::new();
        for s in ro.get("steps").and_then(|v| v.as_arr()).unwrap_or(&[]) {
            let Some(a) = s.as_arr() else { continue };
            let k = a.first().map_or(-1.0, |v| v.f64_or(-1.0));
            if k < 0.0 {
                continue;
            }
            steps.push(Step {
                index: k as usize,
                velocity: a.get(1).map_or(DEFAULT_VELOCITY as f64, |v| {
                    v.f64_or(DEFAULT_VELOCITY as f64)
                }) as i64,
                on: a.get(2).is_none_or(|v| v.bool_or(true)),
            });
        }
        rows.push(Row {
            channel: ChannelId::new(num(ro, "channelId", 0.0) as i64),
            steps,
        });
    }
    rows
}

fn write_rows(rows: &[Row]) -> Value {
    Value::Arr(
        rows.iter()
            .filter(|r| !r.steps.is_empty())
            .map(|r| {
                let mut ro = Obj::new();
                ro.set("channelId", Value::Num(r.channel.get() as f64));
                ro.set(
                    "steps",
                    Value::Arr(
                        r.steps
                            .iter()
                            .map(|s| {
                                Value::Arr(vec![
                                    Value::Num(s.index as f64),
                                    Value::Num(s.velocity as f64),
                                    Value::Bool(s.on),
                                ])
                            })
                            .collect(),
                    ),
                );
                Value::Obj(ro)
            })
            .collect(),
    )
}

fn read_note_sets(o: &Obj) -> Vec<NoteSet> {
    let mut out = Vec::new();
    for so in o.get("notes").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(so) = so.as_obj() else { continue };
        let mut notes = Vec::new();
        for no in so.get("notes").and_then(|v| v.as_arr()).unwrap_or(&[]) {
            let Some(a) = no.as_arr() else { continue };
            let f = |i: usize, d: f64| a.get(i).map_or(d, |v| v.f64_or(d));
            notes.push(NoteRec {
                pitch: f(0, 60.0) as i64,
                velocity: f(1, 100.0) as i64,
                start: f(2, 0.0),
                length: f(3, 1.0),
            });
        }
        out.push(NoteSet {
            channel: ChannelId::new(num(so, "channelId", -1.0) as i64),
            notes,
        });
    }
    out
}

fn write_note_sets(sets: &[NoteSet]) -> Value {
    Value::Arr(
        sets.iter()
            .filter(|s| !s.notes.is_empty())
            .map(|s| {
                let mut so = Obj::new();
                so.set("channelId", Value::Num(s.channel.get() as f64));
                so.set(
                    "notes",
                    Value::Arr(
                        s.notes
                            .iter()
                            .map(|n| {
                                Value::Arr(vec![
                                    Value::Num(n.pitch as f64),
                                    Value::Num(n.velocity as f64),
                                    Value::Num(n.start),
                                    Value::Num(n.length),
                                ])
                            })
                            .collect(),
                    ),
                );
                Value::Obj(so)
            })
            .collect(),
    )
}

impl Pattern {
    pub fn from_obj(o: &Obj) -> Pattern {
        Pattern {
            id: PatternId::new(num(o, "id", 0.0) as i64),
            name: text(o, "name"),
            steps: num(o, "steps", 16.0).max(0.0) as usize,
            colour: num(o, "colour", 0xff8a6cffu32 as f64) as u32,
            rows: read_rows(o),
            note_sets: read_note_sets(o),
            raw: o.clone(),
        }
    }

    pub fn to_obj(&self) -> Obj {
        let base = Pattern::from_obj(&self.raw);
        let mut o = self.raw.clone();
        if self.id != base.id {
            o.set("id", Value::Num(self.id.get() as f64));
        }
        if self.name != base.name {
            o.set("name", Value::Str(self.name.clone()));
        }
        if self.steps != base.steps {
            o.set("steps", Value::Num(self.steps as f64));
        }
        if self.colour != base.colour {
            o.set("colour", Value::Num(self.colour as f64));
        }
        if self.rows != base.rows {
            o.set("rows", write_rows(&self.rows));
        }
        if self.note_sets != base.note_sets {
            if self.note_sets.iter().any(|s| !s.notes.is_empty()) {
                o.set("notes", write_note_sets(&self.note_sets));
            } else {
                o.remove("notes");
            }
        }
        o
    }
}

impl Rack {
    /// The rack of project object `raw`; `None` when it has no `rack` object.
    pub fn read(raw: &Obj) -> Option<Rack> {
        let r = raw.get("rack")?.as_obj()?;
        let objs = |k: &str| -> Vec<Obj> {
            r.get(k)
                .and_then(|v| v.as_arr())
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| v.as_obj().cloned())
                .collect()
        };
        Some(Rack {
            channels: objs("channels").iter().map(Channel::from_obj).collect(),
            patterns: objs("patterns").iter().map(Pattern::from_obj).collect(),
            selected_pattern: num(r, "selectedPatternId", -1.0) as i64,
            raw: r.clone(),
        })
    }

    /// Writes the rack into `raw["rack"]`. Nothing is touched when it already says the same. True when the file content changed.
    pub fn write(&self, raw: &mut Obj) -> bool {
        if Rack::read(raw).as_ref() == Some(self) {
            return false;
        }
        let mut o = raw
            .get("rack")
            .and_then(|v| v.as_obj())
            .cloned()
            .unwrap_or_default();
        let old = Rack::read(raw);
        if old.as_ref().is_none_or(|r| r.channels != self.channels) {
            o.set(
                "channels",
                Value::Arr(
                    self.channels
                        .iter()
                        .map(|c| Value::Obj(c.to_obj()))
                        .collect(),
                ),
            );
        }
        if old.as_ref().is_none_or(|r| r.patterns != self.patterns) {
            o.set(
                "patterns",
                Value::Arr(
                    self.patterns
                        .iter()
                        .map(|p| Value::Obj(p.to_obj()))
                        .collect(),
                ),
            );
        }
        if old
            .as_ref()
            .is_none_or(|r| r.selected_pattern != self.selected_pattern)
        {
            o.set(
                "selectedPatternId",
                Value::Num(self.selected_pattern as f64),
            );
        }
        raw.set("rack", Value::Obj(o));
        true
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }
    pub fn pattern(&self, id: PatternId) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    /// What is wrong with the rack, as one line each (empty = sound). Dangling rows and note sets are reported and KEPT, never
    /// deleted: the user decides.
    pub fn problems(&self, p: &Project) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.channels {
            if c.id.get() <= 0 {
                out.push(format!("channel \"{}\" has no valid id", c.name));
            } else if !seen.insert(c.id.get()) {
                out.push(format!("channel id {} is used twice", c.id));
            }
            if !(c.volume.is_finite() && (0.0..=1.25).contains(&c.volume))
                || !(c.pan.is_finite() && (-1.0..=1.0).contains(&c.pan))
            {
                out.push(format!("channel {} has a volume or pan out of range", c.id));
            }
            if let Output::Track(t) = c.output {
                if p.track(t.get()).is_none() {
                    out.push(format!(
                        "channel {} plays into track {t}, which does not exist",
                        c.id
                    ));
                }
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for pat in &self.patterns {
            if pat.id.get() <= 0 {
                out.push(format!("pattern \"{}\" has no valid id", pat.name));
            } else if !seen.insert(pat.id.get()) {
                out.push(format!("pattern id {} is used twice", pat.id));
            }
            if !STEP_CHOICES.contains(&pat.steps) {
                out.push(format!(
                    "pattern {} has {} steps (16, 32 or 64 only)",
                    pat.id, pat.steps
                ));
            }
            for r in &pat.rows {
                if self.channel(r.channel).is_none() {
                    out.push(format!(
                        "pattern {} has steps for channel {}, which does not exist",
                        pat.id, r.channel
                    ));
                }
                if r.steps.iter().any(|s| s.index >= pat.steps.max(1)) {
                    out.push(format!("pattern {} has a step beyond its length", pat.id));
                }
            }
            for s in &pat.note_sets {
                if self.channel(s.channel).is_none() {
                    out.push(format!(
                        "pattern {} has notes for channel {}, which does not exist",
                        pat.id, s.channel
                    ));
                }
                if s.notes.iter().any(|n| {
                    !(n.start.is_finite() && n.length.is_finite())
                        || n.start < 0.0
                        || n.length <= 0.0
                        || n.start >= pat.beats()
                }) {
                    out.push(format!("pattern {} has a note outside its length", pat.id));
                }
            }
        }
        if self.patterns.len() > crate::patterns::MAX_PATTERNS {
            out.push("the rack has too many patterns".into());
        }
        for c in &p.clips {
            if c.kind == ClipKind::Pattern {
                if let Some(id) = crate::patterns::pattern_of(c) {
                    if self.pattern(PatternId::new(id)).is_none() {
                        out.push(format!(
                            "clip {} plays pattern {id}, which does not exist",
                            c.id
                        ));
                    }
                }
            }
        }
        out
    }
}

/// Reads the rack of `p`, lets `f` change it, and writes it back. Refused (project untouched) when `f` fails or when the change
/// ADDS a problem the rack did not have before.
fn edit(p: &mut Project, f: impl FnOnce(&mut Rack) -> Result<(), String>) -> Result<(), String> {
    let Some(mut rack) = Rack::read(&p.raw) else {
        return Err("The project has no Channel Rack.".into());
    };
    let before = rack.problems(p);
    f(&mut rack)?;
    let added: Vec<String> = rack
        .problems(p)
        .into_iter()
        .filter(|m| !before.contains(m))
        .collect();
    if let Some(m) = added.first() {
        return Err(m.clone());
    }
    rack.write(&mut p.raw);
    Ok(())
}

const PATTERN_COLOURS: [u32; 6] = [
    0xff4aa8ff, 0xffff8a3d, 0xff3ecf8e, 0xffc678dd, 0xffe9b949, 0xfff06292,
];

/// A new empty pattern of 16 steps; returns its id. Creates the rack when the project has none.
pub fn add_pattern(p: &mut Project) -> Result<PatternId, String> {
    if Rack::read(&p.raw).is_none() {
        p.raw.set("rack", Value::Obj(Obj::new()));
    }
    let mut made = PatternId::new(0);
    edit(p, |r| {
        if r.patterns.len() >= crate::patterns::MAX_PATTERNS {
            return Err(format!(
                "A project keeps at most {} patterns.",
                crate::patterns::MAX_PATTERNS
            ));
        }
        let id = r.patterns.iter().map(|x| x.id.get()).max().unwrap_or(0) + 1;
        made = PatternId::new(id);
        let mut raw = Obj::new();
        raw.set("id", Value::Num(id as f64));
        raw.set("name", Value::Str(format!("Pattern {id}")));
        raw.set("steps", Value::Num(16.0));
        raw.set(
            "colour",
            Value::Num(PATTERN_COLOURS[(id as usize - 1) % PATTERN_COLOURS.len()] as f64),
        );
        raw.set("rows", Value::Arr(Vec::new()));
        r.patterns.push(Pattern::from_obj(&raw));
        r.selected_pattern = id;
        Ok(())
    })?;
    Ok(made)
}

/// Deletes a pattern no clip plays. A pattern a clip plays is refused (deleting a clip never deletes a pattern, and the reverse).
pub fn delete_pattern(p: &mut Project, id: PatternId) -> Result<(), String> {
    let used = crate::patterns::clips_using(p, id.get());
    if !used.is_empty() {
        return Err(format!(
            "Pattern {id} is played by {} clip(s); delete or change them first.",
            used.len()
        ));
    }
    edit(p, |r| {
        let n = r.patterns.len();
        r.patterns.retain(|x| x.id != id);
        if r.patterns.len() == n {
            return Err(format!("Pattern {id} does not exist."));
        }
        if r.selected_pattern == id.get() {
            r.selected_pattern = r.patterns.first().map_or(-1, |x| x.id.get());
        }
        Ok(())
    })
}

pub fn rename_pattern(p: &mut Project, id: PatternId, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A pattern needs a name.".into());
    }
    edit(p, |r| {
        let pat = r
            .patterns
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Pattern {id} does not exist."))?;
        pat.name = name.to_string();
        Ok(())
    })
}

impl Pattern {
    /// Swing of the pattern's steps, 0 (straight) to 1 (key `swing`, written only when set).
    pub fn swing(&self) -> f64 {
        num(&self.raw, "swing", 0.0).clamp(0.0, 1.0)
    }
}

/// Sets the swing of a pattern's steps, 0 (straight) to 1.
pub fn set_pattern_swing(p: &mut Project, id: PatternId, swing: f64) -> Result<(), String> {
    if !(0.0..=1.0).contains(&swing) {
        return Err("Swing is a number from 0 to 1.".into());
    }
    edit(p, |r| {
        let pat = r
            .patterns
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Pattern {id} does not exist."))?;
        if swing == 0.0 {
            pat.raw.remove("swing");
        } else {
            pat.raw.set("swing", Value::Num(swing));
        }
        Ok(())
    })
}

/// Sets a pattern's length (16, 32 or 64 steps). Shortening below content is refused: nothing is cut off silently.
pub fn set_pattern_steps(p: &mut Project, id: PatternId, steps: usize) -> Result<(), String> {
    if !STEP_CHOICES.contains(&steps) {
        return Err("A pattern has 16, 32 or 64 steps.".into());
    }
    edit(p, |r| {
        let pat = r
            .patterns
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Pattern {id} does not exist."))?;
        let beats = steps as f64 * 0.25;
        if pat
            .rows
            .iter()
            .any(|r| r.steps.iter().any(|s| s.index >= steps))
            || pat
                .note_sets
                .iter()
                .any(|s| s.notes.iter().any(|n| n.start >= beats))
        {
            return Err("The pattern has content beyond that length; clear it first.".into());
        }
        pat.steps = steps;
        Ok(())
    })
}

/// Sets (`Some((velocity 1..127, on))`) or clears (`None`) one step. A step that is off at the default velocity is not stored.
pub fn set_step(
    p: &mut Project,
    pattern: PatternId,
    channel: ChannelId,
    index: usize,
    state: Option<(i64, bool)>,
) -> Result<(), String> {
    if let Some((v, _)) = state {
        if !(1..=127).contains(&v) {
            return Err("A step velocity is 1 to 127.".into());
        }
    }
    edit(p, |r| {
        if r.channel(channel).is_none() {
            return Err(format!("Channel {channel} does not exist."));
        }
        let pat = r
            .patterns
            .iter_mut()
            .find(|x| x.id == pattern)
            .ok_or_else(|| format!("Pattern {pattern} does not exist."))?;
        if index >= pat.steps {
            return Err(format!(
                "Step {index} is beyond the pattern ({} steps).",
                pat.steps
            ));
        }
        let ri = match pat.rows.iter().position(|x| x.channel == channel) {
            Some(i) => i,
            None => {
                pat.rows.push(Row {
                    channel,
                    steps: Vec::new(),
                });
                pat.rows.len() - 1
            }
        };
        let row = &mut pat.rows[ri];
        row.steps.retain(|s| s.index != index);
        if let Some((velocity, on)) = state {
            if on || velocity != DEFAULT_VELOCITY {
                row.steps.push(Step {
                    index,
                    velocity,
                    on,
                });
                row.steps.sort_by_key(|s| s.index);
            }
        }
        Ok(())
    })
}

/// Replaces the notes one channel plays in one pattern (empty = none). Every note must start inside the pattern and have a length.
pub fn set_notes(
    p: &mut Project,
    pattern: PatternId,
    channel: ChannelId,
    notes: Vec<NoteRec>,
) -> Result<(), String> {
    edit(p, |r| {
        if r.channel(channel).is_none() {
            return Err(format!("Channel {channel} does not exist."));
        }
        let pat = r
            .patterns
            .iter_mut()
            .find(|x| x.id == pattern)
            .ok_or_else(|| format!("Pattern {pattern} does not exist."))?;
        let beats = pat.beats();
        for n in &notes {
            if !(0..=127).contains(&n.pitch) || !(1..=127).contains(&n.velocity) {
                return Err("A note needs a pitch of 0 to 127 and a velocity of 1 to 127.".into());
            }
            if !(n.start.is_finite() && n.length.is_finite())
                || n.start < 0.0
                || n.start >= beats
                || n.length <= 0.0
            {
                return Err("A note must start inside the pattern and have a length.".into());
            }
        }
        pat.note_sets.retain(|s| s.channel != channel);
        if !notes.is_empty() {
            pat.note_sets.push(NoteSet { channel, notes });
        }
        Ok(())
    })
}

/// A new channel (sample or synth source). Returns its id.
/// `sample`: the project asset id for a `source == "sample"` channel (ADR-0016); ignored for every other source.
/// Refused, with nothing changed and no history entry, when `source` is `"sample"` and `sample` is `None`, empty, or
/// not an asset id the project actually has (AGENTS §6: validated all-or-nothing).
pub fn add_channel(
    p: &mut Project,
    name: &str,
    source: &str,
    colour: u32,
    sample: Option<&str>,
) -> Result<ChannelId, String> {
    let sample = if source == "sample" {
        let key = sample.unwrap_or("");
        if key.is_empty() || !p.assets.iter().any(|a| a.id == key) {
            return Err("Choose a sample first.".into());
        }
        Some(key)
    } else {
        None
    };
    if Rack::read(&p.raw).is_none() {
        p.raw.set("rack", Value::Obj(Obj::new()));
    }
    let mut made = ChannelId::new(0);
    edit(p, |r| {
        if r.channels.len() >= MAX_CHANNELS {
            return Err(format!("A rack keeps at most {MAX_CHANNELS} channels."));
        }
        let id = r.channels.iter().map(|x| x.id.get()).max().unwrap_or(0) + 1;
        made = ChannelId::new(id);
        let mut raw = Obj::new();
        raw.set("id", Value::Num(id as f64));
        raw.set("name", Value::Str(name.to_string()));
        raw.set("source", Value::Str(source.to_string()));
        raw.set("colour", Value::Num(colour as f64));
        raw.set("rootNote", Value::Num(60.0));
        raw.set("volume", Value::Num(1.0));
        raw.set("pan", Value::Num(0.0));
        raw.set("mute", Value::Bool(false));
        raw.set("solo", Value::Bool(false));
        raw.set("routeTrackId", Value::Num(-1.0));
        if let Some(key) = sample {
            raw.set("sample", Value::Str(key.to_string()));
            raw.set("sampleStart", Value::Num(0.0));
            raw.set("sampleLength", Value::Num(0.0));
            raw.set("sampleGain", Value::Num(1.0));
            // C5: a note drawn in the Piano Roll plays the sample at that pitch; a step plays it as recorded
            raw.set("sampleRoot", Value::Num(60.0));
        }
        r.channels.push(Channel::from_obj(&raw));
        Ok(())
    })?;
    if sample.is_some() {
        p.version = p.version.max(crate::project::SAMPLE_CHANNEL_VERSION);
    }
    Ok(made)
}

/// Deletes a channel that has no steps and no notes in any pattern (nothing the user made is lost). Otherwise refused.
pub fn delete_channel(p: &mut Project, id: ChannelId) -> Result<(), String> {
    edit(p, |r| {
        if r.channel(id).is_none() {
            return Err(format!("Channel {id} does not exist."));
        }
        let has_content = r.patterns.iter().any(|pat| {
            pat.rows
                .iter()
                .any(|x| x.channel == id && !x.steps.is_empty())
                || pat
                    .note_sets
                    .iter()
                    .any(|s| s.channel == id && !s.notes.is_empty())
        });
        if has_content {
            return Err(format!(
                "Channel {id} still has steps or notes; clear them first."
            ));
        }
        r.channels.retain(|c| c.id != id);
        for pat in &mut r.patterns {
            pat.rows.retain(|x| x.channel != id);
            pat.note_sets.retain(|s| s.channel != id);
        }
        Ok(())
    })
}

/// The settings of a channel that a mixer control edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelParams {
    pub volume: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
}

pub fn set_channel(p: &mut Project, id: ChannelId, s: ChannelParams) -> Result<(), String> {
    edit(p, |r| {
        let c = r
            .channels
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("Channel {id} does not exist."))?;
        c.volume = s.volume;
        c.pan = s.pan;
        c.mute = s.mute;
        c.solo = s.solo;
        Ok(())
    })
}

/// A `source == "sample"` channel's own settings (ADR-0016), edited one gesture at a time (AGENTS §6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleParams {
    /// Start of the played range, in frames.
    pub start: i64,
    /// Length of the played range, in frames; 0 is "the whole sample from `start`".
    pub length: i64,
    /// Linear gain, clamped to [`SAMPLE_GAIN_RANGE`].
    pub gain: f64,
    /// The pitch a step plays the sample at; `None` is the sample's own, recorded pitch.
    pub root: Option<i64>,
}

/// Sets a sample channel's start, length, gain and root pitch. Refused (nothing changed, no history entry) when the
/// channel does not exist. Does not change which asset the channel plays (`sample`) or require `source == "sample"`:
/// like `volume`/`pan`, the fields are simply unused while the channel plays something else.
pub fn set_sample_params(p: &mut Project, id: ChannelId, s: SampleParams) -> Result<(), String> {
    edit(p, |r| {
        let c = r
            .channels
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("Channel {id} does not exist."))?;
        c.sample_start = s.start.max(0);
        c.sample_length = s.length.max(0);
        c.sample_gain = s
            .gain
            .clamp(*SAMPLE_GAIN_RANGE.start(), *SAMPLE_GAIN_RANGE.end());
        c.sample_root = s.root.map(|r| r.clamp(0, 127));
        Ok(())
    })
}

/// Where a channel plays: the Master, an existing audio/MIDI/Group/Return track, or a Mixer Insert.
pub fn set_channel_output(p: &mut Project, id: ChannelId, to: Output) -> Result<(), String> {
    if let Output::Track(t) = to {
        match p.track(t.get()).map(|x| &x.kind) {
            None => return Err(format!("Track {t} does not exist.")),
            Some(TrackKind::Master) => return Err("Use Master, not the Master track.".into()),
            _ => {}
        }
    }
    edit(p, |r| {
        let c = r
            .channels
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("Channel {id} does not exist."))?;
        c.output = to;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.tracks.push(crate::Track::new(1, "A", TrackKind::Audio));
        p.tracks
            .push(crate::Track::new(100, "Master", TrackKind::Master));
        let mut rack = Obj::new();
        let mut ch = Obj::new();
        ch.set("id", Value::Num(1.0));
        ch.set("name", Value::Str("Kick".into()));
        ch.set("source", Value::Str("kick".into()));
        ch.set("custom", Value::Str("keep me".into()));
        ch.set("volume", Value::Num(1.0));
        ch.set("pan", Value::Num(0.0));
        ch.set("routeTrackId", Value::Num(-1.0));
        rack.set("channels", Value::Arr(vec![Value::Obj(ch)]));
        let mut pat = Obj::new();
        pat.set("id", Value::Num(1.0));
        pat.set("name", Value::Str("Drums".into()));
        pat.set("steps", Value::Num(16.0));
        pat.set("future", Value::Num(7.0));
        rack.set("patterns", Value::Arr(vec![Value::Obj(pat)]));
        rack.set("selectedPatternId", Value::Num(1.0));
        p.raw.set("rack", Value::Obj(rack));
        p
    }

    #[test]
    fn reading_and_writing_an_unchanged_rack_changes_nothing() {
        let mut p = project();
        let before = p.raw.clone();
        let r = Rack::read(&p.raw).unwrap();
        assert!(!r.write(&mut p.raw), "nothing to write");
        assert_eq!(p.raw, before);
        assert!(r.problems(&p).is_empty());
    }

    #[test]
    fn unknown_keys_survive_edits_and_commands_validate() {
        let mut p = project();
        let ch = ChannelId::new(1);
        let pat = PatternId::new(1);
        set_step(&mut p, pat, ch, 4, Some((100, true))).unwrap();
        set_step(&mut p, pat, ch, 6, Some((80, false))).unwrap();
        let r = Rack::read(&p.raw).unwrap();
        assert_eq!(r.patterns[0].rows[0].steps.len(), 2);
        assert_eq!(
            r.patterns[0].raw.get("future").map(|v| v.f64_or(0.0)),
            Some(7.0)
        );
        assert_eq!(
            r.channels[0].raw.get("custom").and_then(|v| v.as_str()),
            Some("keep me")
        );
        // refusals leave the project exactly as it was
        let snap = p.raw.clone();
        assert!(set_step(&mut p, pat, ch, 16, Some((100, true))).is_err());
        assert!(set_step(&mut p, pat, ChannelId::new(9), 1, Some((100, true))).is_err());
        assert!(set_step(&mut p, pat, ch, 1, Some((0, true))).is_err());
        assert!(set_pattern_steps(&mut p, pat, 20).is_err());
        assert!(set_notes(
            &mut p,
            pat,
            ch,
            vec![NoteRec {
                pitch: 60,
                velocity: 100,
                start: 99.0,
                length: 1.0
            }]
        )
        .is_err());
        assert_eq!(p.raw, snap);
        // a step off at the default velocity is not stored
        set_step(&mut p, pat, ch, 4, Some((100, false))).unwrap();
        assert!(Rack::read(&p.raw).unwrap().patterns[0].rows[0]
            .steps
            .iter()
            .all(|s| s.index != 4));
    }

    #[test]
    fn shortening_deleting_and_content_rules_never_lose_user_content() {
        let mut p = project();
        let (ch, pat) = (ChannelId::new(1), PatternId::new(1));
        set_pattern_steps(&mut p, pat, 32).unwrap();
        set_step(&mut p, pat, ch, 20, Some((100, true))).unwrap();
        assert!(
            set_pattern_steps(&mut p, pat, 16).is_err(),
            "step 20 would be cut"
        );
        assert!(
            delete_channel(&mut p, ch).is_err(),
            "the channel still has a step"
        );
        set_step(&mut p, pat, ch, 20, None).unwrap();
        delete_channel(&mut p, ch).unwrap();
        assert!(Rack::read(&p.raw).unwrap().channels.is_empty());
        // a pattern a clip plays cannot be deleted
        let mut c = crate::Clip::new_audio(5, 1, "", 0.0, 4.0);
        c.kind = ClipKind::Pattern;
        c.raw.set("patternId", Value::Num(1.0));
        p.clips.push(c);
        assert!(delete_pattern(&mut p, pat).is_err());
        p.clips.clear();
        delete_pattern(&mut p, pat).unwrap();
    }

    #[test]
    fn channel_output_is_a_typed_reference_stored_with_the_v21_keys() {
        let mut p = project();
        let ch = ChannelId::new(1);
        set_channel_output(&mut p, ch, Output::Insert(InsertNo::new(5).unwrap())).unwrap();
        let o = Rack::read(&p.raw).unwrap();
        assert_eq!(
            o.channels[0].output,
            Output::Insert(InsertNo::new(5).unwrap())
        );
        assert_eq!(
            o.channels[0].raw.get("insert").map(|v| v.f64_or(0.0)),
            Some(5.0)
        );
        set_channel_output(&mut p, ch, Output::Track(TrackId::new(1))).unwrap();
        let o = Rack::read(&p.raw).unwrap();
        assert!(o.channels[0].raw.get("insert").is_none());
        assert!(set_channel_output(&mut p, ch, Output::Track(TrackId::new(77))).is_err());
        assert!(set_channel_output(&mut p, ch, Output::Track(TrackId::new(100))).is_err());
        set_channel_output(&mut p, ch, Output::Master).unwrap();
        assert_eq!(
            Rack::read(&p.raw).unwrap().channels[0].output,
            Output::Master
        );
        assert!(set_channel(
            &mut p,
            ch,
            ChannelParams {
                volume: 2.0,
                pan: 0.0,
                mute: false,
                solo: false
            }
        )
        .is_err());
        set_channel(
            &mut p,
            ch,
            ChannelParams {
                volume: 0.5,
                pan: -0.5,
                mute: true,
                solo: false,
            },
        )
        .unwrap();
        assert!(Rack::read(&p.raw).unwrap().channels[0].mute);
    }

    #[test]
    fn a_dangling_reference_is_reported_and_kept_not_deleted() {
        let mut p = project();
        let mut r = Rack::read(&p.raw).unwrap();
        r.patterns[0].rows.push(Row {
            channel: ChannelId::new(42),
            steps: vec![Step {
                index: 1,
                velocity: 100,
                on: true,
            }],
        });
        r.write(&mut p.raw);
        let r = Rack::read(&p.raw).unwrap();
        assert!(r.problems(&p).iter().any(|m| m.contains("channel 42")));
        assert_eq!(r.patterns[0].rows.len(), 1, "kept");
        // an unrelated edit is still allowed (the problem was there before) and keeps the row
        rename_pattern(&mut p, PatternId::new(1), "Beat").unwrap();
        assert_eq!(Rack::read(&p.raw).unwrap().patterns[0].rows.len(), 1);
    }

    /// ADR-0016: a sample channel's fields parse, round-trip and bump the version; an ordinary (non-sample) channel
    /// writes none of them, so a v22 project with no sample channel is unaffected byte for byte.
    #[test]
    fn a_sample_channel_round_trips_and_an_ordinary_channel_writes_no_sample_keys() {
        let mut p = project(); // its one channel is a plain "kick", not a sample
        let before = p.raw.clone();
        add_channel(
            &mut p,
            "Kick 808",
            "sample",
            0xff4aa8ff,
            Some("kit/kick.wav"),
        )
        .unwrap_err(); // no such asset yet: refused, nothing changed
        assert_eq!(p.raw, before);
        p.assets.push(crate::project::Asset {
            id: "kit/kick.wav".into(),
            path: "/samples/kit/kick.wav".into(),
            sample_rate: 48_000.0,
            duration_seconds: 2.0,
            channels: 2,
            ..Default::default()
        });
        let id = add_channel(
            &mut p,
            "Kick 808",
            "sample",
            0xff4aa8ff,
            Some("kit/kick.wav"),
        )
        .unwrap();
        assert_eq!(p.version, crate::project::SAMPLE_CHANNEL_VERSION);
        let r = Rack::read(&p.raw).unwrap();
        let ch = r.channels.iter().find(|c| c.id == id).unwrap();
        assert_eq!(ch.sample, "kit/kick.wav");
        assert_eq!(ch.sample_start, 0);
        assert_eq!(ch.sample_length, 0, "0 means the whole sample");
        assert_eq!(ch.sample_gain, 1.0);
        assert_eq!(
            ch.sample_root,
            Some(60),
            "C5 plays it as recorded (ADR-0021)"
        );
        // the original kick channel never gained any sample key
        let kick = r
            .channels
            .iter()
            .find(|c| c.id == ChannelId::new(1))
            .unwrap();
        assert_eq!(kick.sample, "");
        assert!(!kick.raw.contains("sample"));
        assert!(!kick.raw.contains("sampleStart"));
        assert!(!kick.raw.contains("sampleGain"));
        assert!(!kick.raw.contains("sampleRoot"));

        // set_sample_params changes exactly those fields, clamped, and a cleared root removes the key rather than
        // writing a sentinel
        set_sample_params(
            &mut p,
            id,
            SampleParams {
                start: 480,
                length: 24_000,
                gain: 9.0,       // clamped to SAMPLE_GAIN_RANGE
                root: Some(200), // clamped to 0..127
            },
        )
        .unwrap();
        let r = Rack::read(&p.raw).unwrap();
        let ch = r.channels.iter().find(|c| c.id == id).unwrap();
        assert_eq!(ch.sample_start, 480);
        assert_eq!(ch.sample_length, 24_000);
        assert_eq!(ch.sample_gain, *SAMPLE_GAIN_RANGE.end());
        assert_eq!(ch.sample_root, Some(127));
        assert!(ch.raw.contains("sampleRoot"));
        set_sample_params(
            &mut p,
            id,
            SampleParams {
                start: 0,
                length: 0,
                gain: 1.0,
                root: None,
            },
        )
        .unwrap();
        assert!(
            !Rack::read(&p.raw)
                .unwrap()
                .channels
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .raw
                .contains("sampleRoot"),
            "clearing root removes the key, not a sentinel value"
        );
    }

    #[test]
    fn a_missing_sample_asset_is_refused_whether_absent_or_empty() {
        let mut p = project();
        for bad in [None, Some(""), Some("not/registered.wav")] {
            let before = p.raw.clone();
            assert!(add_channel(&mut p, "Tom", "sample", 0xffffffff, bad).is_err());
            assert_eq!(p.raw, before, "a refused add leaves the rack untouched");
        }
    }
}
