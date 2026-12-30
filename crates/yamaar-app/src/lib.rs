//! yamaar-app — command-line front end for the engine (devices, tone test, project playback, offline render) and the GUI
//! foundation demo (`yamaar-gui`).
//!
//! STATUS (Checkpoint 06): the GUI *foundation* (window, renderer, theme, layout, widgets) is implemented and exercised by
//! the demo in [`gui`]. The demo only shows the foundation.

pub mod assets;
pub mod autosave;
pub mod browser_source;
pub mod device_host;
pub mod export_midi;
pub mod export_summary;
pub mod file_dialog;
pub mod gui;
pub mod midi_input_filter;
pub mod midi_options;
pub mod midi_out;
pub mod midi_recording;
pub mod plugin_manager;
pub mod plugins;
pub mod preview;
pub mod project_guard;
pub mod project_view;
pub mod rack_io;
pub mod recording;
pub mod recording_input;
pub mod reveal;
pub mod settings_io;
pub mod studio_status;
pub mod templates;
pub mod theme_file;
