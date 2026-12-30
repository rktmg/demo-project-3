//! Arrangement markers (ADR-0023): named places in the song - Intro, Verse, Chorus. A marker also names the section from itself to
//! the next one. They belong to the project.
//!
//! Stored in the optional root key `arrangementMarkers`, a list of `{id, beat, name}`. Older versions keep the key untouched and a
//! project without markers does not have it, so the format version stays the same. An entry this version cannot read is kept.

use crate::raw::{get_f64, get_i64, get_str};
use crate::Project;
use yamaar_core::{Obj, Value};

const KEY: &str = "arrangementMarkers";
/// The longest name kept, in characters.
pub const MAX_NAME: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: i64,
    pub beat: f64,
    pub name: String,
}

fn from_value(v: &Value) -> Option<Marker> {
    let o = v.as_obj()?;
    let m = Marker {
        id: get_i64(o, "id", 0),
        beat: get_f64(o, "beat", -1.0),
        name: get_str(o, "name", ""),
    };
    (m.id > 0 && m.beat.is_finite() && m.beat >= 0.0).then_some(m)
}

/// The project's markers in the order of the song.
pub fn all(p: &Project) -> Vec<Marker> {
    let mut v: Vec<Marker> = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.iter().filter_map(from_value).collect(),
        _ => Vec::new(),
    };
    v.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    v
}

fn free_place(p: &Project, beat: f64, except: i64) -> Result<(), String> {
    if !beat.is_finite() || beat < 0.0 {
        return Err("A marker cannot stand before the start of the song.".into());
    }
    match all(p)
        .iter()
        .find(|m| m.id != except && (m.beat - beat).abs() < 1e-6)
    {
        Some(m) => Err(format!("\"{}\" is already here.", m.name)),
        None => Ok(()),
    }
}

fn clean(name: &str) -> Result<String, String> {
    let n: String = name.trim().chars().take(MAX_NAME).collect();
    if n.is_empty() {
        return Err("A marker needs a name.".into());
    }
    Ok(n)
}

/// Adds a marker and returns its id. Two markers never share a place.
pub fn add(p: &mut Project, beat: f64, name: &str) -> Result<i64, String> {
    let name = clean(name)?;
    free_place(p, beat, 0)?;
    let mut list = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    let used = list.iter().filter_map(Value::as_obj);
    let id = used.map(|o| get_i64(o, "id", 0)).max().unwrap_or(0).max(0) + 1;
    let mut o = Obj::new();
    o.set("id", Value::Num(id as f64));
    o.set("beat", Value::Num(beat));
    o.set("name", Value::Str(name));
    list.push(Value::Obj(o));
    p.raw.set(KEY, Value::Arr(list));
    Ok(id)
}

/// Changes one key of marker `id`.
fn set(p: &mut Project, id: i64, key: &str, value: Value) -> Result<(), String> {
    let entry = match p.raw.get_mut(KEY) {
        Some(Value::Arr(a)) => a
            .iter_mut()
            .find(|v| from_value(v).is_some_and(|m| m.id == id)),
        _ => None,
    };
    match entry {
        Some(Value::Obj(o)) => {
            o.set(key, value);
            Ok(())
        }
        _ => Err(format!("Marker {id} does not exist.")),
    }
}

pub fn rename(p: &mut Project, id: i64, name: &str) -> Result<(), String> {
    set(p, id, "name", Value::Str(clean(name)?))
}

pub fn move_to(p: &mut Project, id: i64, beat: f64) -> Result<(), String> {
    free_place(p, beat, id)?;
    set(p, id, "beat", Value::Num(beat))
}

pub fn delete(p: &mut Project, id: i64) -> Result<(), String> {
    let Some(Value::Arr(a)) = p.raw.get_mut(KEY) else {
        return Err(format!("Marker {id} does not exist."));
    };
    let n = a.len();
    a.retain(|v| from_value(v).is_none_or(|m| m.id != id));
    if a.len() == n {
        return Err(format!("Marker {id} does not exist."));
    }
    if a.is_empty() {
        p.raw.remove(KEY);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_sorted_checked_and_leave_no_trace_when_all_are_gone() {
        let mut p = Project::new("p", "P");
        let clean = p.clone();
        let verse = add(&mut p, 16.0, " Verse ").unwrap();
        let intro = add(&mut p, 0.0, "Intro").unwrap();
        let names = |p: &Project| -> Vec<String> { all(p).into_iter().map(|m| m.name).collect() };
        assert_eq!(names(&p), ["Intro", "Verse"]);
        assert!(add(&mut p, 16.0, "Again").unwrap_err().contains("Verse"));
        assert!(add(&mut p, -1.0, "x").is_err() && add(&mut p, f64::NAN, "x").is_err());
        assert!(add(&mut p, 4.0, "  ").is_err() && rename(&mut p, intro, "").is_err());
        assert!(move_to(&mut p, intro, 16.0).is_err());
        move_to(&mut p, intro, 32.0).unwrap();
        rename(&mut p, intro, "Outro").unwrap();
        assert_eq!(names(&p), ["Verse", "Outro"]);
        assert!(delete(&mut p, 99).is_err() && rename(&mut p, 99, "x").is_err());
        delete(&mut p, verse).unwrap();
        delete(&mut p, intro).unwrap();
        assert_eq!(p, clean);
    }

    #[test]
    fn a_saved_marker_keeps_its_unknown_keys_and_unreadable_entries_survive_an_edit() {
        let mut p = Project::new("p", "P");
        let mut o = Obj::new();
        o.set("id", Value::Num(3.0));
        o.set("beat", Value::Num(8.0));
        o.set("name", Value::Str("Drop".into()));
        o.set("later", Value::Bool(true));
        let list = vec![Value::Obj(o), Value::Str("?".into())];
        p.raw.set(KEY, Value::Arr(list));
        rename(&mut p, 3, "Chorus").unwrap();
        assert_eq!(add(&mut p, 1.0, "Intro"), Ok(4));
        let back = Project::from_value(&p.to_value()).unwrap();
        let Some(Value::Arr(a)) = back.raw.get(KEY) else {
            panic!()
        };
        assert_eq!(a.len(), 3);
        assert!(a[0].as_obj().unwrap().get("later").is_some());
        assert_eq!(all(&back)[1].name, "Chorus");
    }
}
