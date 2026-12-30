//! The Settings page (original `Components/SettingsPanel.*`, `Models/ShortcutMap.*`, `Models/ComputerKeyboard.*`).
//! STATUS: see `docs/SETTINGS_PANEL_TRACEABILITY.md`. Implemented: section menu and navigation, General (interface
//! scale, theme), Keyboard shortcuts (rebind / reset / persistence rules), Computer MIDI keyboard (model, page,
//! key map). Audio and MIDI pages show the device views the host fills (`devices`); without a host they keep the
//! original's "engine not available" text.

pub mod chord;
pub mod devices;
pub mod draw;
pub mod keyboard;
pub mod layout;
pub mod plugins;
pub mod shortcuts;
pub mod state;

pub use chord::{Chord, KeyCode};
pub use devices::{AudioView, MidiInputRow, MidiView};
pub use layout::{compute as compute_layout, Ctl, PanelLayout};
pub use plugins::PluginsView;
pub use shortcuts::{CheckResult, ShortcutCommand, ShortcutMap};
pub use state::{Flavour, Section, SettingsRequest, SettingsState};
