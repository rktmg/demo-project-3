//! Binds a loaded project (`yamaar_model::Project`) to the Studio UI state and to the audio engine.
//! UI crates must not depend on the engine (architecture test), so this glue lives in the application crate.

use std::path::Path;
use yamaar_audio_io::{default_backend, Command, LiveSession, StreamConfig, TransportState};
use yamaar_engine::{RenderSettings, Renderer, StreamingSources};
use yamaar_gfx::Color;
use yamaar_model::tempo::Clock;
use yamaar_model::{ClipKind, Project, Track, TrackKind};
use yamaar_ui::app::TransportRequest;
use yamaar_ui::arrangement::{ArrClip, ControlPoint, MidiNote, RowKind};
use yamaar_ui::glyphs::Glyph;
use yamaar_ui::studio::{demo_state, StudioState, StudioTrack};
use yamaar_ui::tracklist::TrackHeaderState;

mod convert;
mod engine;
mod key;
mod to_project;
mod to_ui;
mod write_track;
pub use convert::*;
pub use engine::*;
pub use key::{choose_key, write_key};
pub use to_project::*;
pub use to_ui::*;
use write_track::*;

/// A small playable project (two MIDI tracks with notes) used by `--write-sample-project` and the tests.
pub fn sample_project() -> Project {
    use yamaar_model::{Clip, Note, Track};
    let mut p = Project::new("sample", "Sample Song");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a new project is current-format (O-5)
    p.settings.bpm = 110.0;
    let mut lead = Track::new(1, "Lead", TrackKind::Midi);
    lead.colour = 0xff4aa8ff;
    let mut bass = Track::new(2, "Bass", TrackKind::Midi);
    bass.colour = 0xff7bd88f;
    p.tracks = vec![lead, bass, Track::new(3, "Master", TrackKind::Master)];
    let mut mk = |id: i64, track: i64, name: &str, pitches: &[i64], len: f64| {
        let mut c = Clip::new_audio(id, track, "", 0.0, 8.0);
        c.kind = ClipKind::Midi;
        c.name = name.into();
        c.notes = pitches
            .iter()
            .enumerate()
            .map(|(i, &pt)| Note {
                id: id * 100 + i as i64,
                pitch: pt,
                velocity: 0.8,
                start: i as f64 * len,
                length: len * 0.9,
                raw: Default::default(),
            })
            .collect();
        p.clips.push(c);
    };
    mk(1, 1, "Melody", &[72, 74, 76, 79, 76, 74, 72, 67], 1.0);
    mk(2, 2, "Bassline", &[48, 48, 55, 55, 53, 53, 48, 43], 1.0);
    p
}
