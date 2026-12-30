//! yamaar-model — the in-memory project: settings, assets, tracks, clips, effects, sends, mixer rules, validation, undo.
//!
//! Fidelity rule: every object keeps the ordered key/value list it was read from (`raw`). Writing starts from `raw`
//! and only touches keys whose typed value really changed, so unknown fields, key order and unsupported
//! sections (rack, legacy lane data, plug-in state, automation, ...) survive a load/save cycle untouched.

pub mod assets;
pub mod autoclip;
pub mod clip;
pub mod creation;
pub mod delete;
pub mod effect;
pub mod fx;
pub mod ids;
pub mod inserts;
pub mod lanes;
pub mod markers;
pub mod midimap;
pub mod mixer;
pub mod patterns;
pub mod project;
pub mod rack;
pub mod rack_instruments;
pub mod raw;
pub mod recorded;
pub mod recorded_midi;
pub mod reorder;
pub mod routing;
pub mod strip;
pub mod takes;
pub mod tempo;
pub mod track;
pub mod unassigned;
pub mod undo;
pub mod validate;

pub use clip::{
    control_kind, control_max, control_min, Clip, ClipKind, ControlEvent, Note, ProgramEvent,
};
pub use effect::{Effect, EffectKind};
pub use mixer::{compute_mixer_gains, pan_gains, pan_gains_law, MixerGains, MixerTrack, PanLaw};
pub use project::{
    Asset, LaneInfo, Project, Settings, LANE_FORMAT_VERSION, TRACK_HEIGHT_ZOOM_MAX,
    TRACK_HEIGHT_ZOOM_MIN,
};
pub use recorded::RecordedTake;
pub use recorded_midi::{add_recorded_midi, MidiTake, RecordedControl, RecordedNote};
pub use track::{Send, Track, TrackKind};
pub use undo::UndoStack;
pub use validate::{validate, Issue};
