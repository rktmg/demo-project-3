//! Init Mode (ADR-0009): the project's `creationMode`, a stored DEFAULT for what creation commands make first.
//!
//! The specification is deliberately small. `creationMode` is `"studio"` or `"beatLab"` in the project's root (`raw`), absent = Studio
//! (so every file written before it exists reads as Studio and is byte-for-byte unchanged by a load / save). A value this build does
//! not know reads as Studio and is left exactly as it is. It is changed only by the typed command `SetCreationMode`, and it is
//! consulted ONLY by [`default_template`] (and so by creation commands such as "New project from the default template"); no
//! workspace switch, playback, rendering, routing or export code may read it (a source-scan test in `yamaar-tests` enforces that).

use crate::Project;
use yamaar_core::Value;

/// The root key.
pub const KEY: &str = "creationMode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreationMode {
    Studio,
    BeatLab,
}

impl CreationMode {
    pub fn tag(self) -> &'static str {
        match self {
            CreationMode::Studio => "studio",
            CreationMode::BeatLab => "beatLab",
        }
    }
}

/// The project's creation mode (Studio when absent or unknown).
pub fn creation_mode(p: &Project) -> CreationMode {
    match p.raw.get(KEY).and_then(|v| v.as_str()) {
        Some("beatLab") => CreationMode::BeatLab,
        _ => CreationMode::Studio,
    }
}

/// Sets the creation mode. Studio is stored as no key at all, so choosing it again gives back the exact file.
pub fn set_creation_mode(p: &mut Project, mode: CreationMode) {
    match mode {
        CreationMode::Studio => {
            p.raw.remove(KEY);
        }
        CreationMode::BeatLab => p.raw.set(KEY, Value::Str(mode.tag().to_string())),
    }
}

/// The template a creation command uses when the person names none: Studio starts empty, Beat Lab starts from the Beat Making
/// template (its tracks and tempo are that template's own).
pub fn default_template(mode: CreationMode) -> &'static str {
    match mode {
        CreationMode::Studio => "Empty Project",
        CreationMode::BeatLab => "Beat Making",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_and_unknown_read_as_studio_and_studio_stores_nothing() {
        let mut p = Project::new("c", "C");
        assert_eq!(creation_mode(&p), CreationMode::Studio);
        set_creation_mode(&mut p, CreationMode::BeatLab);
        assert_eq!(creation_mode(&p), CreationMode::BeatLab);
        set_creation_mode(&mut p, CreationMode::Studio);
        assert!(p.raw.get(KEY).is_none(), "Studio is no key at all");
        p.raw.set(KEY, Value::Str("someFutureMode".into()));
        assert_eq!(creation_mode(&p), CreationMode::Studio);
        assert_eq!(
            p.raw.get(KEY).and_then(|v| v.as_str()),
            Some("someFutureMode"),
            "an unknown value is left alone"
        );
    }

    #[test]
    fn each_mode_has_its_own_default_template() {
        assert_eq!(default_template(CreationMode::Studio), "Empty Project");
        assert_eq!(default_template(CreationMode::BeatLab), "Beat Making");
    }
}
