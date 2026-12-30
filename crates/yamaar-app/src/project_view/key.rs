//! The piano roll's key in the project file: `scaleRoot`, `scaleType` and `scaleSnap` of `settings`, the keys the original
//! application writes. They stay out of a project that has no key, so its file does not change.

use yamaar_core::Value;
use yamaar_model::project::Settings;
use yamaar_ui::pianoroll::PianoEdit;

/// `yamaar_midi::scales::ALL_SCALES[14]`: chromatic, that is no key.
const NO_KEY: i64 = 14;

fn int(s: &Settings, key: &str, default: i64) -> i64 {
    s.raw
        .get(key)
        .map_or(default, |v| v.f64_or(default as f64) as i64)
}

/// (root, scale, snap) of the project.
fn read(s: &Settings) -> (i64, i64, bool) {
    let (root, scale) = (int(s, "scaleRoot", 0), int(s, "scaleType", NO_KEY));
    if !(0..12).contains(&root) || !(0..=NO_KEY).contains(&scale) {
        return (0, NO_KEY, false); // a damaged value is no key, as in the original
    }
    let snap = s.raw.get("scaleSnap").is_some_and(|v| v.bool_or(false));
    (root, scale, snap)
}

/// Writes the key; `snap`: drawn notes are moved into the scale.
pub fn write_key(s: &mut Settings, root: i64, scale: i64, snap: bool) {
    s.raw.set("scaleRoot", Value::Num(root as f64));
    s.raw.set("scaleType", Value::Num(scale as f64));
    s.raw.set("scaleSnap", Value::Bool(snap));
}

/// The key a new project was asked for; `None` leaves it without one.
pub fn choose_key(s: &mut Settings, key: Option<(i64, i64)>) {
    match key {
        Some((root, scale)) => write_key(s, root, scale, true),
        None => {
            for k in ["scaleRoot", "scaleType", "scaleSnap"] {
                s.raw.remove(k);
            }
        }
    }
}

pub(super) fn key_to_ui(s: &Settings, pe: &mut PianoEdit) {
    let (root, scale, snap) = read(s);
    pe.key_root = root as i32;
    pe.key_scale = scale as usize;
    pe.scale_snap = snap;
}

/// True when the piano roll's key was changed since the project had it.
pub(super) fn key_from_ui(pe: &PianoEdit, s: &mut Settings) -> bool {
    let now = (pe.key_root as i64, pe.key_scale as i64, pe.scale_snap);
    if now == read(s) {
        return false;
    }
    write_key(s, now.0, now.1, now.2);
    true
}
