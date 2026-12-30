//! Mixer Inserts: fixed mixer channels, numbered 1, 2, 3, ..., that a clip or a Channel Rack channel is routed to.
//!
//! - Insert N is a channel of its own (one fader, pan, effect chain, Mute and Solo), shared by everything routed to it.
//! - A clip keeps its own track and its lane; only its `insert` key changes. Its audio is processed by Insert N.
//! - Routing a clip never turns its Studio track's strip into an Insert (ADR-0020). The original did
//!   (`MockProject::assignClipInsertRoute`); a project saved that way has a track with `insertNumber` N, and that track's strip
//!   stays Insert N until nothing uses the number any more.
//! - A clip on a frozen track is not routed; a refusal changes nothing and returns the message the status line shows.

use crate::raw::{get_bool, get_f64, get_i64};
use crate::{Clip, ClipKind, Project, Track, TrackKind};
use yamaar_core::{Obj, Value};

/// The largest Insert number (the original's `MockProject::maxInsertIndex`).
pub const MAX_INSERT: i64 = 1_000_000_000;

/// The track whose strip is Insert `n`, if one carries it.
pub fn mapped_track_of_insert(p: &Project, n: i64) -> Option<i64> {
    if n <= 0 {
        return None;
    }
    p.tracks.iter().find(|t| t.insert_number == n).map(|t| t.id)
}

/// Clips that use Insert `n` other than `ignore_clip`.
fn users_of(p: &Project, n: i64, ignore_clip: i64) -> impl Iterator<Item = &Clip> {
    p.clips
        .iter()
        .filter(move |c| c.id != ignore_clip && c.kind == ClipKind::Audio && c.insert_index == n)
}

/// True when a clip other than `ignore_clip` still uses Insert `n`. Any clip counts, on this track or another: a strip that a
/// clip on another track still plays through must keep its number, its fader and its effects (ADR-0003: a channel outlives the
/// clip that happened to create it). `_track_id` is kept so the call sites read as before.
fn strip_still_used(p: &Project, _track_id: i64, n: i64, ignore_clip: i64) -> bool {
    users_of(p, n, ignore_clip).next().is_some()
}

/// Route audio clip `clip_id` through Insert `insert` (0 = no Insert). `Err` carries the status-line message; nothing changes then.
pub fn assign_clip_insert(p: &mut Project, clip_id: i64, insert: i64) -> Result<(), String> {
    if !(0..=MAX_INSERT).contains(&insert) {
        return Err("That Insert number is out of range.".into());
    }
    let Some(clip) = p.clips.iter().find(|c| c.id == clip_id) else {
        return Err("The clip is not in the project.".into());
    };
    if clip.kind != ClipKind::Audio {
        return Err("Only an audio clip can use a Mixer Insert.".into());
    }
    let own_track = clip.track_id;
    let old = clip.insert_index;
    if old == insert {
        return Ok(());
    }
    if insert == 0 {
        set_insert(p, clip_id, 0);
        free_own_strip(p, own_track, old, clip_id);
        return Ok(());
    }
    if let Some(m) = mapped_track_of_insert(p, insert) {
        let frozen = p
            .tracks
            .iter()
            .find(|t| t.id == m)
            .is_some_and(Track::is_frozen);
        if frozen {
            return Err(format!(
                "Insert {insert} belongs to a frozen track, so this clip was not assigned to it. Unfreeze the track first."
            ));
        }
        set_insert(p, clip_id, insert);
        free_own_strip(p, own_track, old, clip_id);
        return Ok(());
    }
    // Insert N is a stand-alone channel with settings of its own (a record or a channel): the clip is routed to it and
    // no track takes the number (the original's `insertMappingConflict`)
    if p.inserts.iter().any(|r| r.index == insert)
        || p.insert_channels.iter().any(|c| c.id == insert)
    {
        set_insert(p, clip_id, insert);
        free_own_strip(p, own_track, old, clip_id);
        return Ok(());
    }
    // No strip carries N: Insert N is a stand-alone Insert with default settings, which exists as soon as something is routed to it
    // (`route_inserts` makes its render-only strip) and is shared by every clip routed to it. The clip's own Studio track is not
    // touched: its strip never becomes an Insert (ADR-0020).
    if let Some(own) = p.tracks.iter().find(|t| t.id == own_track) {
        if own.kind != TrackKind::Audio || own.is_frozen() {
            return Err(format!(
                "A clip on this track cannot use Insert {insert} (the track must be an unfrozen audio track). Nothing changed."
            ));
        }
    }
    set_insert(p, clip_id, insert);
    free_own_strip(p, own_track, old, clip_id);
    Ok(())
}

fn set_insert(p: &mut Project, clip_id: i64, insert: i64) {
    if let Some(c) = p.clips.iter_mut().find(|c| c.id == clip_id) {
        c.insert_index = insert;
    }
}

/// The clip left Insert `old`: when no clip uses it any more, the track that carries Insert `old` as its strip (the clip's own
/// track or, for a shared Insert, another one) gives the number up. While any clip still uses it, the strip stays.
fn free_own_strip(p: &mut Project, own_track: i64, old: i64, clip_id: i64) {
    if old <= 0 || strip_still_used(p, own_track, old, clip_id) {
        return;
    }
    if let Some(t) = p.tracks.iter_mut().find(|t| t.insert_number == old) {
        t.insert_number = 0;
    }
}

/// Format version of a project that has plain Insert records (`beatLabInserts`).
pub const INSERT_FORMAT_VERSION: i64 = 17;
/// Format version of a project that has Insert channel records with effects or sends (`beatLabInsertChannels`).
pub const INSERT_CHANNEL_FORMAT_VERSION: i64 = 18;
/// Format version of a project whose Insert channels have volume or pan automation.
pub const INSERT_AUTOMATION_FORMAT_VERSION: i64 = 20;

/// True when a channel record has automation points for its fader or pan.
pub fn has_automation(c: &Track) -> bool {
    ["automation", "panAutomation"].iter().any(|k| {
        c.raw
            .get(k)
            .and_then(|v| v.as_arr())
            .is_some_and(|a| !a.is_empty())
    })
}

/// Repairs the fader / pan automation of an Insert channel like a track's: points with a beat below 0 or no number are dropped,
/// the value is kept in 0..1, an unknown curve becomes linear, the points are sorted by beat. Returns what it changed.
fn repair_automation(c: &mut Track) -> bool {
    let mut changed = false;
    for key in ["automation", "panAutomation"] {
        let Some(arr) = c.raw.get(key).and_then(|v| v.as_arr()) else {
            continue;
        };
        let mut pts: Vec<(f64, f64, String)> = Vec::new();
        for v in arr {
            let Some(o) = v.as_obj() else {
                changed = true;
                continue;
            };
            let beat = get_f64(o, "beat", f64::NAN);
            let value = get_f64(o, "value", f64::NAN);
            if !beat.is_finite() || beat < 0.0 || !value.is_finite() {
                changed = true;
                continue;
            }
            let curve = o.get("curve").and_then(|c| c.as_str()).unwrap_or("linear");
            let curve = if matches!(curve, "linear" | "smooth" | "hold") {
                curve
            } else {
                changed = true;
                "linear"
            };
            if value.clamp(0.0, 1.0) != value {
                changed = true;
            }
            pts.push((beat, value.clamp(0.0, 1.0), curve.to_string()));
        }
        let before: Vec<f64> = pts.iter().map(|p| p.0).collect();
        pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        if before != pts.iter().map(|p| p.0).collect::<Vec<_>>() {
            changed = true;
        }
        if changed {
            let out: Vec<Value> = pts
                .into_iter()
                .map(|(beat, value, curve)| {
                    let mut o = Obj::new();
                    o.set("beat", Value::Num(beat));
                    o.set("value", Value::Num(value));
                    o.set("curve", Value::Str(curve));
                    Value::Obj(o)
                })
                .collect();
            c.raw.set(key, Value::Arr(out));
        }
    }
    changed
}

/// The fader, pan, Mute and Solo of a Mixer Insert (linear 0..1.25 and -1..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsertSettings {
    pub volume: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
}

impl Default for InsertSettings {
    fn default() -> Self {
        InsertSettings {
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }
}

impl InsertSettings {
    pub fn is_default(&self) -> bool {
        *self == InsertSettings::default()
    }
    /// The same settings with every value brought into its legal range (a value that is not a number becomes the default).
    pub fn clamped(self) -> InsertSettings {
        let fix =
            |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        InsertSettings {
            volume: fix(self.volume, 0.0, 1.25, 1.0),
            pan: fix(self.pan, -1.0, 1.0, 0.0),
            ..self
        }
    }
}

/// A stand-alone Mixer Insert the user changed (an entry of the root `beatLabInserts` array: the original's `InsertRec`). An Insert
/// nobody changed or routes to is not stored; the numbers are sparse and have no upper limit below [`MAX_INSERT`].
#[derive(Clone, Debug, PartialEq)]
pub struct InsertRec {
    pub index: i64,
    pub settings: InsertSettings,
    pub raw: Obj,
}

impl InsertRec {
    pub fn new(index: i64, settings: InsertSettings) -> InsertRec {
        InsertRec {
            index,
            settings,
            raw: Obj::new(),
        }
    }
    pub fn from_value(v: &Value) -> Option<InsertRec> {
        let o = v.as_obj()?;
        Some(InsertRec {
            index: get_i64(o, "index", 0),
            settings: InsertSettings {
                volume: get_f64(o, "volume", 1.0),
                pan: get_f64(o, "pan", 0.0),
                mute: get_bool(o, "mute", false),
                solo: get_bool(o, "solo", false),
            },
            raw: o.clone(),
        })
    }
    pub fn to_value(&self) -> Value {
        // the original always writes all five keys of a record
        let mut o = self.raw.clone();
        o.set("index", Value::Num(self.index as f64));
        o.set("volume", Value::Num(self.settings.volume));
        o.set("pan", Value::Num(self.settings.pan));
        o.set("mute", Value::Bool(self.settings.mute));
        o.set("solo", Value::Bool(self.settings.solo));
        Value::Obj(o)
    }
}

/// The settings of Insert `n`: the strip's own when a track carries the Insert, else the stored record, else the defaults.
pub fn insert_settings(p: &Project, n: i64) -> InsertSettings {
    if let Some(t) = mapped_track_of_insert(p, n).and_then(|id| p.track(id)) {
        return InsertSettings {
            volume: t.volume,
            pan: t.pan,
            mute: t.mute,
            solo: t.solo,
        };
    }
    if let Some(c) = p.insert_channels.iter().find(|c| c.id == n) {
        return InsertSettings {
            volume: c.volume,
            pan: c.pan,
            mute: c.mute,
            solo: c.solo,
        };
    }
    p.inserts
        .iter()
        .find(|r| r.index == n)
        .map(|r| r.settings)
        .unwrap_or_default()
}

/// Sets the fader, pan, Mute and Solo of Insert `n` (the original's `setInsertSettings`): a mapped Insert changes its strip's track,
/// any other Insert its stored record; a record that goes back to the defaults is dropped again (the map is sparse).
/// `Err` carries the status-line message; nothing changes then.
pub fn set_insert_settings(p: &mut Project, n: i64, s: InsertSettings) -> Result<(), String> {
    if !(1..=MAX_INSERT).contains(&n) {
        return Err("That Insert number is out of range.".into());
    }
    let s = s.clamped();
    if let Some(id) = mapped_track_of_insert(p, n) {
        if let Some(t) = p.track_mut(id) {
            t.volume = s.volume;
            t.pan = s.pan;
            t.mute = s.mute;
            t.solo = s.solo;
        }
        return Ok(());
    }
    if insert_settings(p, n) == s {
        return Ok(());
    }
    // a channel record (an Insert with effects, sends or a chain bypass) carries its own fader, pan, Mute and Solo
    if let Some(c) = p.insert_channels.iter_mut().find(|c| c.id == n) {
        c.volume = s.volume;
        c.pan = s.pan;
        c.mute = s.mute;
        c.solo = s.solo;
        return Ok(());
    }
    if s.is_default() && p.insert_channels.iter().all(|c| c.id != n) {
        p.inserts.retain(|r| r.index != n);
        return Ok(());
    }
    match p.inserts.iter_mut().find(|r| r.index == n) {
        Some(r) => r.settings = s,
        None => {
            p.inserts.push(InsertRec::new(n, s));
            p.inserts.sort_by_key(|r| r.index);
        }
    }
    Ok(())
}

/// The highest Insert number anything uses: a stored record or channel, a strip, a clip or a Channel Rack channel routed to it.
pub fn highest_used_insert(p: &Project) -> i64 {
    let rack = p
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("channels"))
        .and_then(|v| v.as_arr())
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_obj())
                .map(|c| get_i64(c, "insert", 0))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    p.inserts
        .iter()
        .map(|r| r.index)
        .chain(p.insert_channels.iter().map(|c| c.id))
        .chain(p.tracks.iter().map(|t| t.insert_number))
        .chain(p.clips.iter().map(|c| c.insert_index))
        .chain(std::iter::once(rack))
        .max()
        .unwrap_or(0)
        .clamp(0, MAX_INSERT)
}

/// True when Insert `n` is a stand-alone channel: not the strip of a track.
pub fn is_standalone(p: &Project, n: i64) -> bool {
    n > 0 && mapped_track_of_insert(p, n).is_none()
}

/// Repairs the Insert routing data of a project that was just read, the way the original's repair pass does, and says what it did
/// in `p.warnings` (nothing is changed silently): damaged Insert records and channels are dropped or clamped, an Insert is stored once
/// (a channel record wins over a plain record), and a track's `outInsert` must name an existing Return track and the track must be an
/// audio or MIDI track.
pub fn repair(p: &mut Project) {
    let mut notes: Vec<String> = Vec::new();
    // Insert channels (records with effects or sends): number 1..MAX_INSERT, each number once
    let mut seen = std::collections::BTreeSet::new();
    let channels = std::mem::take(&mut p.insert_channels);
    for mut c in channels {
        if c.id < 1 || c.id > MAX_INSERT || !seen.insert(c.id) {
            notes.push("an Insert channel with an invalid or duplicate number was dropped".into());
            continue;
        }
        let fixed = InsertSettings {
            volume: c.volume,
            pan: c.pan,
            mute: c.mute,
            solo: c.solo,
        }
        .clamped();
        c.volume = fixed.volume;
        c.pan = fixed.pan;
        if repair_automation(&mut c) {
            notes.push(format!(
                "the automation of Insert {} was repaired (invalid points dropped, values limited, points sorted)",
                c.id
            ));
        }
        p.insert_channels.push(c);
    }
    // plain records: a valid number once; one that is also a channel record is dropped (the channel record wins)
    let mut plain = std::collections::BTreeSet::new();
    let recs = std::mem::take(&mut p.inserts);
    for mut r in recs {
        if r.index < 1 || r.index > MAX_INSERT {
            notes.push(format!(
                "an Insert record with the invalid number {} was dropped",
                r.index
            ));
            continue;
        }
        if seen.contains(&r.index) {
            continue;
        }
        if !plain.insert(r.index) {
            notes.push(format!(
                "a second record for Insert {} was dropped",
                r.index
            ));
            continue;
        }
        r.settings = r.settings.clamped();
        p.inserts.push(r);
    }
    // output inserts: only audio / MIDI tracks, only to an existing Return track
    let kinds: std::collections::HashMap<i64, TrackKind> =
        p.tracks.iter().map(|t| (t.id, t.kind.clone())).collect();
    for t in p.tracks.iter_mut() {
        if t.out_insert < 0 {
            t.out_insert = -1;
            continue;
        }
        let ok = matches!(kinds.get(&t.out_insert), Some(TrackKind::Return))
            && matches!(t.kind, TrackKind::Audio | TrackKind::Midi);
        if !ok {
            notes.push(format!(
                "track '{}' referred to a missing insert and goes to the Master again",
                t.name
            ));
            t.out_insert = -1;
        }
    }
    p.warnings.extend(notes);
}

/// True when track `track` may send its output to Return track `insert` (the original's `canRouteToInsert`): an audio or MIDI track
/// outside a folder, to a Return track.
pub fn can_route_to_insert(p: &Project, track: i64, insert: i64) -> bool {
    let (Some(t), Some(r)) = (p.track(track), p.track(insert)) else {
        return false;
    };
    r.kind == TrackKind::Return
        && matches!(t.kind, TrackKind::Audio | TrackKind::Midi)
        && p.track(t.parent_id).is_none()
}

/// Routes track `track`'s output to Return track `insert`, or back to the Master with `insert < 0`. `false` (nothing changed) when
/// the route is not allowed.
pub fn set_track_out_insert(p: &mut Project, track: i64, insert: i64) -> bool {
    if insert >= 0 && !can_route_to_insert(p, track, insert) {
        return false;
    }
    match p.track_mut(track) {
        Some(t) => {
            t.out_insert = insert.max(-1);
            true
        }
        None => false,
    }
}

/// Id of the render-only strip of stand-alone Insert `n` in a routed copy of a project: above every real track id so that it never
/// collides with one.
fn virtual_id(base: i64, n: i64) -> i64 {
    base + n
}

/// The track id under which the engine renders stand-alone Insert `n`'s strip (`route_inserts`). The Mixer reads that strip's meter with this id.
/// It is far above any track id, so that adding a track moves no strip: a plug-in on an Insert is known by its strip's id.
pub fn virtual_base(p: &Project) -> i64 {
    const FAR: i64 = 1 << 40;
    FAR.max(max_track_id(p) + 1)
}

/// The engine's track id for stand-alone Insert `n` (see [`virtual_base`]).
pub fn standalone_strip_id(p: &Project, n: i64) -> i64 {
    virtual_id(virtual_base(p), n)
}

/// The strip of stand-alone Insert `n` as the engine renders it: the Insert channel record (its effects and sends, fader, pan,
/// Mute, Solo) or, for a plain Insert, an audio strip with the stored fader, pan, Mute and Solo.
fn standalone_strip(p: &Project, n: i64, id: i64) -> Track {
    let mut t = match p.insert_channels.iter().find(|c| c.id == n) {
        Some(c) => c.clone(),
        None => {
            let s = insert_settings(p, n);
            let mut t = Track::new(id, &format!("Insert {n}"), TrackKind::Audio);
            t.volume = s.volume;
            t.pan = s.pan;
            t.mute = s.mute;
            t.solo = s.solo;
            t
        }
    };
    t.id = id;
    t.kind = TrackKind::Audio;
    t.parent_id = -1;
    t.insert_number = n;
    t.out_insert = -1;
    if insert_chain_bypass(p, n) {
        // the dry signal passes; the effects themselves are not changed in the project
        for e in &mut t.effects {
            e.bypassed = true;
        }
    }
    t
}

/// True when the whole effect chain of stand-alone Insert `n` is switched off (key `chainBypass` of its channel record).
pub fn insert_chain_bypass(p: &Project, n: i64) -> bool {
    is_standalone(p, n)
        && p.insert_channels
            .iter()
            .find(|c| c.id == n)
            .is_some_and(|c| get_bool(&c.raw, "chainBypass", false))
}

/// The original's `insertChainBypassAllowed`: only a stand-alone Insert has a chain bypass of its own (a track strip bypasses its
/// effects on the track).
pub fn insert_chain_bypass_allowed(p: &Project, n: i64) -> bool {
    (1..=MAX_INSERT).contains(&n) && is_standalone(p, n)
}

/// Switches the whole effect chain of stand-alone Insert `n` off or on. A bypass is a channel record (written as such, version 18);
/// switching it off again drops a record that has no effects and no sends, and keeps its fader, pan, Mute and Solo as a plain record.
pub fn set_insert_chain_bypass(p: &mut Project, n: i64, on: bool) -> Result<(), String> {
    if !insert_chain_bypass_allowed(p, n) {
        return Err(
            "Chain bypass is not available: this Insert is a Studio track strip - bypass its effects on the track.".into(),
        );
    }
    if insert_chain_bypass(p, n) == on {
        return Ok(());
    }
    let s = insert_settings(p, n);
    if on {
        if p.insert_channels.iter().all(|c| c.id != n) {
            let mut t = Track::new(n, &format!("Insert {n}"), TrackKind::Audio);
            t.volume = s.volume;
            t.pan = s.pan;
            t.mute = s.mute;
            t.solo = s.solo;
            p.insert_channels.push(t);
            p.insert_channels.sort_by_key(|c| c.id);
        }
        p.inserts.retain(|r| r.index != n);
        if let Some(c) = p.insert_channels.iter_mut().find(|c| c.id == n) {
            c.raw.set("chainBypass", Value::Bool(true));
        }
    } else if let Some(i) = p.insert_channels.iter().position(|c| c.id == n) {
        p.insert_channels[i].raw.remove("chainBypass");
        crate::strip::prune_insert(p, n); // a record with effects, sends or automation stays
    }
    Ok(())
}

/// The Insert a Channel Rack channel plays into (0 = none), from the rack object of the project.
pub fn rack_channel_insert(c: &Obj) -> i64 {
    get_i64(c, "insert", 0).clamp(0, MAX_INSERT)
}

fn max_track_id(p: &Project) -> i64 {
    p.tracks.iter().map(|t| t.id).max().unwrap_or(0)
}

/// True when the project has anything that routes through a stand-alone or mapped Insert.
fn uses_inserts(p: &Project) -> bool {
    let rack_uses = p
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("channels"))
        .and_then(|v| v.as_arr())
        .is_some_and(|a| {
            a.iter()
                .filter_map(|c| c.as_obj())
                .any(|c| rack_channel_insert(c) > 0)
        });
    rack_uses
        || p.clips
            .iter()
            .any(|c| c.insert_index > 0 && c.kind == ClipKind::Audio)
        || p.clips.iter().any(|c| is_unassigned_audio(p, c))
}

/// An audio clip that belongs to no track (its track was deleted or never existed) and is not routed to an Insert: Unassigned
/// content. ADR-0004 / O-1: it is never silent by accident - the engine plays it to the Master on a render-only unity strip
/// (no strip processing) until the user assigns it somewhere.
pub fn is_unassigned_audio(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Audio && c.insert_index == 0 && p.track(c.track_id).is_none()
}

/// Id of the render-only strip that plays Unassigned audio in a routed copy (never collides with a real track or an Insert strip,
/// whose ids are `virtual_base + n` with `n >= 1`).
pub fn unassigned_strip_id(p: &Project) -> i64 {
    virtual_base(p)
}

/// The project as the engine should render it. An audio clip routed through an Insert is moved onto the strip of that Insert: the
/// strip of the track that carries it, or - when no track does - a render-only strip made from the Insert's own record (its fader, pan,
/// Mute, Solo and, from an Insert channel record, its effects and sends). Projects without Inserts come back as `None`: the caller
/// renders the project itself. The project that is saved is never touched.
pub fn route_inserts(p: &Project) -> Option<Project> {
    let routed = insert_strips(p);
    if p.raw.get("rack").is_none() {
        return routed;
    }
    // the Beat Station's instruments play into those strips
    let was_routed = routed.is_some();
    let mut out = routed.unwrap_or_else(|| p.clone());
    let instruments = crate::rack_instruments::expand(&mut out);
    (was_routed || instruments).then_some(out)
}

/// The Inserts' strips and the clips on them; `None` when nothing is routed to an Insert.
fn insert_strips(p: &Project) -> Option<Project> {
    if !uses_inserts(p) {
        return None;
    }
    let base = virtual_base(p);
    let mut out = p.clone();
    // every stand-alone Insert that an audio clip or a Channel Rack channel plays into gets its render-only strip
    let mut wanted: std::collections::BTreeSet<i64> = Default::default();
    for c in &p.clips {
        if c.kind == ClipKind::Audio && c.insert_index > 0 {
            wanted.insert(c.insert_index);
        }
    }
    if let Some(chs) = p
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("channels"))
        .and_then(|v| v.as_arr())
    {
        for c in chs.iter().filter_map(|c| c.as_obj()) {
            let n = rack_channel_insert(c);
            if n > 0 {
                wanted.insert(n);
            }
        }
    }
    let master = out.tracks.iter().position(|t| t.kind == TrackKind::Master);
    if p.clips.iter().any(|c| is_unassigned_audio(p, c)) {
        let id = unassigned_strip_id(p);
        let mut strip = Track::new(id, "Unassigned", TrackKind::Audio);
        strip.volume = 1.0;
        let at = master.unwrap_or(out.tracks.len());
        out.tracks.insert(at.min(out.tracks.len()), strip);
        for (c, src) in out.clips.iter_mut().zip(p.clips.iter()) {
            if is_unassigned_audio(p, src) {
                c.track_id = id;
            }
        }
    }
    let master = out.tracks.iter().position(|t| t.kind == TrackKind::Master);
    for n in wanted {
        if mapped_track_of_insert(p, n).is_none() {
            let strip = standalone_strip(p, n, virtual_id(base, n));
            // the strip goes in front of the Master, where the tracks are
            let at = master.unwrap_or(out.tracks.len());
            out.tracks.insert(at.min(out.tracks.len()), strip);
        }
    }
    let strips: std::collections::BTreeMap<i64, i64> = out
        .tracks
        .iter()
        .filter(|t| t.insert_number > 0)
        .map(|t| (t.insert_number, t.id))
        .collect();
    for c in out.clips.iter_mut() {
        if c.kind == ClipKind::Audio && c.insert_index > 0 {
            // the first track that carries the number, like `mapped_track_of_insert`
            if let Some(m) = mapped_track_of_insert(p, c.insert_index)
                .or_else(|| strips.get(&c.insert_index).copied())
            {
                c.track_id = m;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clip;

    fn project() -> Project {
        let mut p = Project::new("t", "Inserts");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.tracks.push(Track::new(2, "B", TrackKind::Audio));
        p.tracks.push(Track::new(3, "Folder", TrackKind::Folder));
        p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
        p.clips.push(Clip::new_audio(11, 2, "b", 4.0, 4.0));
        p
    }

    #[test]
    fn routing_a_clip_leaves_its_studio_track_and_the_tracks_other_clips_alone() {
        let mut p = project();
        p.clips.push(Clip::new_audio(12, 1, "c", 8.0, 4.0)); // a second clip on track 1, not routed
        let tracks = p.tracks.clone();
        assign_clip_insert(&mut p, 10, 5).unwrap();
        assert_eq!(p.clips[0].insert_index, 5);
        assert_eq!(p.clips[0].track_id, 1, "the clip stays on its own track");
        assert_eq!(p.tracks, tracks, "no track changed (ADR-0020)");
        assert_eq!(mapped_track_of_insert(&p, 5), None);
        let routed = route_inserts(&p).unwrap();
        let five = standalone_strip_id(&p, 5);
        assert_eq!(routed.clips[0].track_id, five, "clip 10 plays on Insert 5");
        assert_eq!(routed.clips[2].track_id, 1, "clip 12 stays on its track");
        // moving on to Insert 6 leaves Insert 5 where it was and takes no strip along
        assign_clip_insert(&mut p, 12, 5).unwrap();
        assign_clip_insert(&mut p, 10, 6).unwrap();
        assert_eq!(p.tracks, tracks);
        let routed = route_inserts(&p).unwrap();
        assert_eq!(routed.clips[0].track_id, standalone_strip_id(&p, 6));
        assert_eq!(routed.clips[2].track_id, standalone_strip_id(&p, 5));
    }

    #[test]
    fn a_clip_on_another_track_routes_through_the_strip_an_older_project_mapped() {
        let mut p = project();
        p.tracks[0].insert_number = 5; // saved before ADR-0020: track 1 is Insert 5
        assign_clip_insert(&mut p, 10, 5).unwrap();
        assign_clip_insert(&mut p, 11, 5).unwrap();
        assert_eq!(p.clips[1].insert_index, 5);
        assert_eq!(p.clips[1].track_id, 2, "the clip keeps its own track");
        let routed = route_inserts(&p).unwrap();
        assert_eq!(
            routed.clips[1].track_id, 1,
            "the engine renders it on the strip of Insert 5"
        );
    }

    #[test]
    fn clips_of_different_tracks_share_an_insert_nobody_changed() {
        let mut p = project();
        assign_clip_insert(&mut p, 10, 7).unwrap();
        assign_clip_insert(&mut p, 11, 7).unwrap(); // refused before ADR-0020: "already used by other clips"
        let routed = route_inserts(&p).unwrap();
        let seven = standalone_strip_id(&p, 7);
        assert!(routed.clips.iter().all(|c| c.track_id == seven));
        assert_eq!(routed.tracks.len(), p.tracks.len() + 1, "one channel");
    }

    #[test]
    fn a_frozen_strip_and_a_non_audio_track_refuse_the_route() {
        let mut p = project();
        p.tracks[0].insert_number = 4; // track A carries Insert 4 ...
        p.tracks[0].set_freeze(99, &[]); // ... and is frozen
        let err = assign_clip_insert(&mut p, 11, 4).unwrap_err();
        assert!(err.contains("frozen"), "{err}");
        assert_eq!(
            p.clips[1].insert_index, 0,
            "a refused route changes nothing"
        );
        // a clip that is not on an audio track is not routed
        p.clips.push(Clip::new_audio(12, 3, "f", 0.0, 1.0));
        let err = assign_clip_insert(&mut p, 12, 9).unwrap_err();
        assert!(err.contains("cannot use Insert 9"), "{err}");
    }

    #[test]
    fn clearing_the_insert_frees_a_strip_nothing_uses() {
        let mut p = project();
        p.tracks[0].insert_number = 5; // saved before ADR-0020
        assign_clip_insert(&mut p, 10, 5).unwrap();
        assign_clip_insert(&mut p, 10, 0).unwrap();
        assert_eq!(p.clips[0].insert_index, 0);
        assert_eq!(p.tracks[0].insert_number, 0, "the strip is free again");
        assert!(route_inserts(&p).is_none());
    }

    #[test]
    fn out_of_range_and_non_audio_clips_are_refused() {
        let mut p = project();
        assert!(assign_clip_insert(&mut p, 10, MAX_INSERT + 1).is_err());
        assert!(assign_clip_insert(&mut p, 10, -1).is_err());
        p.clips[0].kind = ClipKind::Pattern;
        assert!(assign_clip_insert(&mut p, 10, 2).is_err());
    }

    fn file_with(extra: &str) -> Project {
        let text = format!(
            r#"{{"format":"YamAarStudioProject","version":17,"id":"x","name":"n","tracks":[
 {{"id":1,"name":"A","type":"audio"}},{{"id":2,"name":"B","type":"audio"}},
 {{"id":3,"name":"Folder","type":"folder"}},{{"id":9,"name":"Ret","type":"return"}}],"clips":[]{extra}}}"#
        );
        let v = yamaar_core_parse(&text);
        Project::from_value(&v).unwrap()
    }

    fn yamaar_core_parse(text: &str) -> yamaar_core::Value {
        // the model crate has no JSON reader of its own: build the tree through the project reader's own parser in a tiny local one
        let mut it = text.chars().peekable();
        parse_value(&mut it)
    }

    fn parse_value(it: &mut std::iter::Peekable<std::str::Chars>) -> yamaar_core::Value {
        use yamaar_core::{Obj, Value};
        fn ws(it: &mut std::iter::Peekable<std::str::Chars>) {
            while it.peek().is_some_and(|c| c.is_whitespace()) {
                it.next();
            }
        }
        ws(it);
        match it.peek().copied() {
            Some('{') => {
                it.next();
                let mut o = Obj::new();
                loop {
                    ws(it);
                    if it.peek() == Some(&'}') {
                        it.next();
                        break;
                    }
                    if it.peek() == Some(&',') {
                        it.next();
                        continue;
                    }
                    let Value::Str(k) = parse_value(it) else {
                        panic!("key")
                    };
                    ws(it);
                    assert_eq!(it.next(), Some(':'));
                    let v = parse_value(it);
                    o.set(&k, v);
                }
                Value::Obj(o)
            }
            Some('[') => {
                it.next();
                let mut a = Vec::new();
                loop {
                    ws(it);
                    if it.peek() == Some(&']') {
                        it.next();
                        break;
                    }
                    if it.peek() == Some(&',') {
                        it.next();
                        continue;
                    }
                    a.push(parse_value(it));
                }
                Value::Arr(a)
            }
            Some('"') => {
                it.next();
                let mut s = String::new();
                for c in it.by_ref() {
                    if c == '"' {
                        break;
                    }
                    s.push(c);
                }
                Value::Str(s)
            }
            _ => {
                let mut t = String::new();
                while it
                    .peek()
                    .is_some_and(|c| !matches!(c, ',' | '}' | ']') && !c.is_whitespace())
                {
                    t.push(it.next().unwrap());
                }
                match t.as_str() {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    "null" => Value::Null,
                    n => Value::Num(n.parse().unwrap()),
                }
            }
        }
    }

    #[test]
    fn legacy_insert_records_are_read_into_typed_inserts_and_written_back() {
        let p = file_with(
            r#","beatLabInserts":[{"index":3,"volume":0.5,"pan":-0.25,"mute":true,"solo":false},{"index":7,"volume":1.0,"pan":0.0,"mute":false,"solo":true}]"#,
        );
        assert_eq!(p.inserts.len(), 2);
        assert_eq!(
            insert_settings(&p, 3),
            InsertSettings {
                volume: 0.5,
                pan: -0.25,
                mute: true,
                solo: false
            }
        );
        assert!(insert_settings(&p, 7).solo);
        assert_eq!(insert_settings(&p, 4), InsertSettings::default());
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let back = Project::from_value(&p.to_value()).unwrap();
        assert_eq!(back.inserts, p.inserts);
        assert_eq!(back.to_value(), p.to_value(), "a second save is the same");
        assert_eq!(
            p.to_value()
                .as_obj()
                .unwrap()
                .get("version")
                .unwrap()
                .f64_or(0.0),
            17.0
        );
    }

    #[test]
    fn damaged_insert_records_are_repaired_and_reported_not_hidden() {
        let p = file_with(
            r#","beatLabInserts":[{"index":0,"volume":1,"pan":0,"mute":false,"solo":false},
{"index":2000000000,"volume":1,"pan":0,"mute":false,"solo":false},
{"index":4,"volume":9.0,"pan":-7.0,"mute":false,"solo":false},
{"index":4,"volume":0.1,"pan":0,"mute":true,"solo":false},
{"index":5,"volume":0.3,"pan":0,"mute":false,"solo":false}],
"beatLabInsertChannels":[{"id":5,"name":"I5","type":"audio","volume":0.9},{"id":5,"name":"dup","type":"audio"},{"id":-2,"name":"bad","type":"audio","volume":1}]"#,
        );
        // out-of-range numbers are dropped, a duplicate record is dropped, values are clamped, a channel record wins over a plain one
        let nums: Vec<i64> = p.inserts.iter().map(|r| r.index).collect();
        assert_eq!(nums, vec![4]);
        assert_eq!(p.inserts[0].settings.volume, 1.25);
        assert_eq!(p.inserts[0].settings.pan, -1.0);
        assert_eq!(p.insert_channels.len(), 1);
        assert_eq!(p.insert_channels[0].id, 5);
        let w = p.warnings.join("\n");
        assert!(w.contains("invalid number 0"), "{w}");
        assert!(w.contains("invalid number 2000000000"), "{w}");
        assert!(w.contains("second record for Insert 4"), "{w}");
        assert!(w.contains("invalid or duplicate number"), "{w}");
        assert_eq!(
            p.to_value()
                .as_obj()
                .unwrap()
                .get("version")
                .unwrap()
                .f64_or(0.0),
            18.0,
            "an Insert channel record makes the file version 18"
        );
    }

    #[test]
    fn out_insert_keeps_only_valid_routes_to_a_return_and_reports_the_rest() {
        let text = r#"{"format":"YamAarStudioProject","version":17,"id":"x","name":"n","tracks":[
 {"id":1,"name":"A","type":"audio","outInsert":9},{"id":2,"name":"B","type":"audio","outInsert":1},
 {"id":3,"name":"C","type":"audio","outInsert":77},{"id":9,"name":"Ret","type":"return"},
 {"id":10,"name":"Fol","type":"folder","outInsert":9}],"clips":[]}"#;
        let p = Project::from_value(&yamaar_core_parse(text)).unwrap();
        let out: Vec<(i64, i64)> = p.tracks.iter().map(|t| (t.id, t.out_insert)).collect();
        assert_eq!(out, vec![(1, 9), (2, -1), (3, -1), (9, -1), (10, -1)]);
        assert_eq!(
            p.warnings
                .iter()
                .filter(|w| w.contains("missing insert"))
                .count(),
            3
        );
        // the valid route is written back; the invalid ones are gone from the file
        let v = p.to_value();
        let tr = v.as_obj().unwrap().get("tracks").unwrap().as_arr().unwrap();
        assert_eq!(
            tr[0]
                .as_obj()
                .unwrap()
                .get("outInsert")
                .unwrap()
                .f64_or(-1.0),
            9.0
        );
        assert!(tr[1].as_obj().unwrap().get("outInsert").is_none());
    }

    #[test]
    fn the_insert_map_is_sparse_and_a_mapped_insert_edits_its_track() {
        let mut p = project();
        set_insert_settings(
            &mut p,
            12,
            InsertSettings {
                volume: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(p.inserts.len(), 1);
        // back to the defaults: the record goes away again
        set_insert_settings(&mut p, 12, InsertSettings::default()).unwrap();
        assert!(p.inserts.is_empty());
        // a mapped Insert (saved before ADR-0020) changes the track strip, never a record
        p.tracks[0].insert_number = 5;
        assign_clip_insert(&mut p, 10, 5).unwrap();
        set_insert_settings(
            &mut p,
            5,
            InsertSettings {
                mute: true,
                pan: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(p.tracks[0].mute && p.tracks[0].pan == 0.5);
        assert!(p.inserts.is_empty());
        assert!(insert_settings(&p, 5).mute);
        // out of range and non-finite values are handled safely
        assert!(set_insert_settings(&mut p, 0, InsertSettings::default()).is_err());
        assert!(set_insert_settings(&mut p, MAX_INSERT + 1, InsertSettings::default()).is_err());
        set_insert_settings(
            &mut p,
            8,
            InsertSettings {
                volume: f64::NAN,
                pan: 9.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            insert_settings(&p, 8),
            InsertSettings {
                pan: 1.0,
                ..Default::default()
            }
        );
        assert_eq!(highest_used_insert(&p), 8);
    }

    #[test]
    fn a_clip_routes_to_a_standalone_insert_without_a_track_taking_the_number() {
        let mut p = project();
        set_insert_settings(
            &mut p,
            6,
            InsertSettings {
                volume: 0.4,
                ..Default::default()
            },
        )
        .unwrap();
        assign_clip_insert(&mut p, 10, 6).unwrap();
        assert_eq!(p.clips[0].insert_index, 6);
        assert_eq!(
            p.tracks[0].insert_number, 0,
            "the stored Insert keeps its own settings"
        );
        assert_eq!(insert_settings(&p, 6).volume, 0.4);
        // and back to none
        assign_clip_insert(&mut p, 10, 0).unwrap();
        assert_eq!(p.clips[0].insert_index, 0);
    }

    #[test]
    fn chain_bypass_is_a_channel_record_of_a_standalone_insert_only() {
        let mut p = project();
        set_insert_settings(
            &mut p,
            4,
            InsertSettings {
                volume: 0.7,
                ..Default::default()
            },
        )
        .unwrap();
        set_insert_chain_bypass(&mut p, 4, true).unwrap();
        assert!(insert_chain_bypass(&p, 4));
        assert!(p.inserts.is_empty() && p.insert_channels.len() == 1);
        assert_eq!(insert_settings(&p, 4).volume, 0.7);
        // the channel record carries the fader from now on
        set_insert_settings(
            &mut p,
            4,
            InsertSettings {
                volume: 0.3,
                mute: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(p.insert_channels[0].volume, 0.3);
        assert!(p.insert_channels[0].mute);
        // written as version 18 and read back with the bypass
        let v = p.to_value();
        assert_eq!(
            v.as_obj().unwrap().get("version").unwrap().f64_or(0.0),
            18.0
        );
        // switching it off drops the record and keeps the settings as a plain record
        set_insert_chain_bypass(&mut p, 4, false).unwrap();
        assert!(!insert_chain_bypass(&p, 4));
        assert!(p.insert_channels.is_empty());
        assert_eq!(insert_settings(&p, 4).volume, 0.3);
        // a track strip has no chain bypass of its own
        p.tracks[0].insert_number = 9;
        assign_clip_insert(&mut p, 10, 9).unwrap();
        assert!(set_insert_chain_bypass(&mut p, 9, true).is_err());
        assert!(!insert_chain_bypass_allowed(&p, 9));
    }

    fn point(beat: f64, value: f64, curve: &str) -> Value {
        let mut o = Obj::new();
        o.set("beat", Value::Num(beat));
        o.set("value", Value::Num(value));
        o.set("curve", Value::Str(curve.into()));
        Value::Obj(o)
    }

    #[test]
    fn insert_automation_makes_a_version_20_file_and_damaged_points_are_repaired_and_reported() {
        let mut p = project();
        let mut c = Track::new(7, "Insert 7", TrackKind::Audio);
        c.raw.set(
            "automation",
            Value::Arr(vec![point(0.0, 1.0, "linear"), point(4.0, 0.25, "smooth")]),
        );
        p.insert_channels.push(c);
        let ver = |p: &Project| {
            p.to_value()
                .as_obj()
                .unwrap()
                .get("version")
                .unwrap()
                .f64_or(0.0)
        };
        assert_eq!(ver(&p), 20.0, "Insert automation: version 20");
        assert!(p.insert_channels[0].raw.get("automation").is_some());
        // without automation the channel record is the version 18 file it was
        p.insert_channels[0].raw.remove("automation");
        assert_eq!(ver(&p), 18.0);
        // damaged points: sorted, clamped, invalid ones dropped, an unknown curve is linear, all reported
        p.insert_channels[0].raw.set(
            "automation",
            Value::Arr(vec![
                point(4.0, 5.0, "linear"),
                point(-1.0, 0.5, "linear"),
                point(1.0, 0.2, "wobble"),
            ]),
        );
        repair(&mut p);
        let pts = p.insert_channels[0]
            .raw
            .get("automation")
            .and_then(|v| v.as_arr())
            .unwrap();
        assert_eq!(pts.len(), 2);
        let first = pts[0].as_obj().unwrap();
        assert_eq!(
            (
                get_f64(first, "beat", -9.0),
                first.get("curve").unwrap().as_str()
            ),
            (1.0, Some("linear"))
        );
        assert_eq!(get_f64(pts[1].as_obj().unwrap(), "value", -9.0), 1.0);
        assert!(
            p.warnings
                .iter()
                .any(|w| w.contains("automation of Insert 7 was repaired")),
            "{:?}",
            p.warnings
        );
    }
}
