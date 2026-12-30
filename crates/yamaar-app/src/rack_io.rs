//! Channel Rack <-> project file (`rack` object of the original format, version 15+): channels, patterns with step rows.
//! Keys this version does not edit (sample path, root note, instrument, notes of a pattern ...) are kept from the
//! existing file.

use yamaar_core::{Obj, Value};
use yamaar_ui::arrangement::MidiNote;
use yamaar_ui::rack::{
    pattern_length_beats, RackChannel, RackNoteSet, RackPattern, RackRow, RackState,
    DEFAULT_VELOCITY,
};

/// The most notes one channel keeps in one pattern (the original's `maxNotesPerClip`).
const MAX_NOTES_PER_SET: usize = 100_000;

/// Reads the version-16 `notes` of a pattern (`[{channelId, notes: [[pitch, velocity, start, length], ...]}]`) with the
/// original's repair rules: a set for a missing channel, or a second set for one channel, is dropped; a note outside the
/// pattern is dropped; a length is cut at the pattern end; pitch and velocity are clamped.
fn read_note_sets(o: &Obj, steps: usize, channels: &[RackChannel]) -> Vec<RackNoteSet> {
    let plen = pattern_length_beats(steps);
    let mut out: Vec<RackNoteSet> = Vec::new();
    for so in o.get("notes").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(so) = so.as_obj() else { continue };
        let channel = num(so, "channelId", -1.0) as i64;
        if !channels.iter().any(|c| c.id == channel) || out.iter().any(|s| s.channel == channel) {
            continue;
        }
        let mut notes = Vec::new();
        for no in so.get("notes").and_then(|v| v.as_arr()).unwrap_or(&[]) {
            if notes.len() >= MAX_NOTES_PER_SET {
                break;
            }
            let Some(a) = no.as_arr() else { continue };
            let f = |i: usize, d: f64| a.get(i).map_or(d, |v| v.f64_or(d));
            let (pitch, vel, start, len) = (f(0, 60.0), f(1, 100.0), f(2, 0.0), f(3, 1.0));
            if !start.is_finite() || !len.is_finite() || start < 0.0 || start >= plen {
                continue;
            }
            notes.push(MidiNote {
                pitch: pitch.clamp(0.0, 127.0).round() as i32,
                velocity: (vel.clamp(1.0, 127.0).round() / 127.0) as f32,
                start,
                length: len.clamp(1.0 / 64.0, plen - start),
            });
        }
        if !notes.is_empty() {
            out.push(RackNoteSet { channel, notes });
        }
    }
    out
}

fn write_note_sets(sets: &[RackNoteSet]) -> Value {
    Value::Arr(
        sets.iter()
            .filter(|s| !s.notes.is_empty())
            .map(|s| {
                let mut so = Obj::new();
                so.set("channelId", Value::Num(s.channel as f64));
                so.set(
                    "notes",
                    Value::Arr(
                        s.notes
                            .iter()
                            .map(|n| {
                                Value::Arr(vec![
                                    Value::Num(n.pitch as f64),
                                    Value::Num((n.velocity * 127.0).round() as f64),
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

fn num(o: &Obj, k: &str, d: f64) -> f64 {
    o.get(k).map_or(d, |v| v.f64_or(d))
}
fn text(o: &Obj, k: &str) -> String {
    o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

pub fn read_rack(raw: &Obj) -> RackState {
    let Some(r) = raw.get("rack").and_then(|v| v.as_obj()) else {
        return RackState {
            selected_channel: -1,
            selected_pattern: -1,
            ..Default::default()
        };
    };
    let mut st = RackState {
        selected_channel: -1,
        selected_pattern: num(r, "selectedPatternId", -1.0) as i64,
        ..Default::default()
    };
    for c in r.get("channels").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(o) = c.as_obj() else { continue };
        st.channels.push(RackChannel {
            id: num(o, "id", 0.0) as i64,
            name: text(o, "name"),
            source: text(o, "source"),
            colour: num(o, "colour", 0xff4aa8ffu32 as f64) as u32,
            volume: num(o, "volume", 1.0) as f32,
            pan: num(o, "pan", 0.0) as f32,
            mute: o.get("mute").is_some_and(|v| v.bool_or(false)),
            solo: o.get("solo").is_some_and(|v| v.bool_or(false)),
            route_track: num(o, "routeTrackId", -1.0) as i64,
            insert: yamaar_model::inserts::rack_channel_insert(o),
        });
    }
    for p in r.get("patterns").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(o) = p.as_obj() else { continue };
        let steps = num(o, "steps", 16.0) as usize;
        let mut rows = Vec::new();
        for ro in o.get("rows").and_then(|v| v.as_arr()).unwrap_or(&[]) {
            let Some(ro) = ro.as_obj() else { continue };
            let mut list = Vec::new();
            for s in ro.get("steps").and_then(|v| v.as_arr()).unwrap_or(&[]) {
                let Some(a) = s.as_arr() else { continue };
                let k = a.first().map_or(-1.0, |v| v.f64_or(-1.0));
                if k < 0.0
                    || k as usize >= 64
                    || list.iter().any(|x: &(usize, i32, bool)| x.0 == k as usize)
                {
                    continue;
                }
                let vel = a.get(1).map_or(DEFAULT_VELOCITY as f64, |v| {
                    v.f64_or(DEFAULT_VELOCITY as f64)
                }) as i32;
                list.push((
                    k as usize,
                    vel.clamp(1, 127),
                    a.get(2).is_none_or(|v| v.bool_or(true)),
                ));
            }
            list.sort_by_key(|s| s.0);
            rows.push(RackRow {
                channel: num(ro, "channelId", 0.0) as i64,
                steps: list,
            });
        }
        let steps = if [16, 32, 64].contains(&steps) {
            steps
        } else {
            16
        };
        let note_sets = read_note_sets(o, steps, &st.channels);
        st.patterns.push(RackPattern {
            id: num(o, "id", 0.0) as i64,
            name: text(o, "name"),
            steps,
            colour: num(o, "colour", 0xff8a6cffu32 as f64) as u32,
            rows,
            note_sets,
        });
    }
    if !st.patterns.iter().any(|p| p.id == st.selected_pattern) {
        st.selected_pattern = st.patterns.first().map_or(-1, |p| p.id);
    }
    st.selected_channel = st.channels.first().map_or(-1, |c| c.id);
    st
}

fn find_by_id<'a>(v: Option<&'a Value>, key: &str, id: i64) -> Option<&'a Obj> {
    v.and_then(|v| v.as_arr())
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| x.as_obj())
        .find(|o| num(o, key, f64::NAN) as i64 == id)
}

/// Writes `st` into `raw["rack"]`. Returns true when the file content changed.
pub fn write_rack(raw: &mut Obj, st: &RackState) -> bool {
    if st.channels.is_empty() && st.patterns.is_empty() && raw.get("rack").is_none() {
        return false;
    }
    if read_rack(raw)
        == (RackState {
            selected_channel: st.selected_channel,
            selected_step: st.selected_step,
            selected_pattern: st.selected_pattern,
            ..st.clone()
        })
        && raw.get("rack").is_some()
    {
        // only the selection differs or nothing does: the file already has this rack
        return false;
    }
    let old = raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .cloned()
        .unwrap_or_default();
    let mut o = old.clone();
    let mut channels = Vec::new();
    for c in &st.channels {
        let mut co = find_by_id(old.get("channels"), "id", c.id)
            .cloned()
            .unwrap_or_default();
        co.set("id", Value::Num(c.id as f64));
        co.set("name", Value::Str(c.name.clone()));
        co.set("source", Value::Str(c.source.clone()));
        if !co.contains("rootNote") {
            co.set("rootNote", Value::Num(60.0));
        }
        co.set("volume", Value::Num(c.volume as f64));
        co.set("pan", Value::Num(c.pan as f64));
        co.set("mute", Value::Bool(c.mute));
        co.set("solo", Value::Bool(c.solo));
        co.set("routeTrackId", Value::Num(c.route_track as f64));
        // the Insert is written only above 0 (the original's `insert` key of a channel)
        if c.insert > 0 {
            co.set("insert", Value::Num(c.insert as f64));
        } else {
            co.remove("insert");
        }
        co.set("colour", Value::Num(c.colour as f64));
        channels.push(Value::Obj(co));
    }
    o.set("channels", Value::Arr(channels));
    let mut patterns = Vec::new();
    for p in &st.patterns {
        let mut po = find_by_id(old.get("patterns"), "id", p.id)
            .cloned()
            .unwrap_or_default();
        po.set("id", Value::Num(p.id as f64));
        po.set("name", Value::Str(p.name.clone()));
        po.set("steps", Value::Num(p.steps as f64));
        po.set("colour", Value::Num(p.colour as f64));
        let rows: Vec<Value> = p
            .rows
            .iter()
            .filter(|r| !r.steps.is_empty())
            .map(|r| {
                let mut ro = Obj::new();
                ro.set("channelId", Value::Num(r.channel as f64));
                ro.set(
                    "steps",
                    Value::Arr(
                        r.steps
                            .iter()
                            .map(|s| {
                                Value::Arr(vec![
                                    Value::Num(s.0 as f64),
                                    Value::Num(s.1 as f64),
                                    Value::Bool(s.2),
                                ])
                            })
                            .collect(),
                    ),
                );
                Value::Obj(ro)
            })
            .collect();
        po.set("rows", Value::Arr(rows));
        if p.note_sets.iter().any(|s| !s.notes.is_empty()) {
            po.set("notes", write_note_sets(&p.note_sets));
        } else {
            po.remove("notes");
        }
        patterns.push(Value::Obj(po));
    }
    o.set("patterns", Value::Arr(patterns));
    o.set("selectedPatternId", Value::Num(st.selected_pattern as f64));
    raw.set("rack", Value::Obj(o));
    true
}
