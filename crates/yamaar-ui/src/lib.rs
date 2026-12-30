//! yamaar-ui — the YamAarStudio UI toolkit: input events, theme, layout engine, retained widget tree and the widgets
//! (panel, label, button, checkbox/toggle, slider, knob, scrollbar, scroll view, tab bar, text input, dropdown,
//! splitter, custom surface, popup/context menus, tooltips), plus a docking model.
//!
//! STATUS (Checkpoint 06): IMPLEMENTED and tested headlessly on Linux. It draws through `yamaar-gfx` only, never touches
//! the audio engine, and receives input as plain [`input::Event`] values from any window back-end.
//! Not implemented: IME composition, right-to-left/complex text, accessibility tree, docking drag-and-drop UI.
#![forbid(unsafe_code)]

pub mod app;
pub mod appmenu;
pub mod arrangement;
pub mod audioeditor;
pub mod audiolayout;
pub mod audiopages;
pub mod audiowave;
pub mod autorecord;
pub mod beatstation;
pub mod browser;
pub mod clipbar;
pub mod controls;
pub mod dashboard;
pub mod dashboard_pages;
pub mod device;
pub mod dock;
pub mod editorbar;
pub mod fxeditor;
pub mod fxmath;
pub mod glyphs;
pub mod header;
pub mod hostparams;
pub mod i18n;
pub mod icon_keys;
pub mod icons;
pub mod input;
pub mod insert_mixer;
pub mod insert_selector;
pub mod layout;
pub mod lcd;
pub mod lookandfeel;
pub mod material;
pub mod mixer;
pub mod mixer_graph;
pub mod navbar;
pub mod navzoom;
pub mod notes;
pub mod palette;
pub mod pianoroll;
pub mod pianoroll_lane;
pub mod pluginmgr;
pub mod plugins;
pub mod popup;
pub mod rack;
pub mod render_page;
pub mod sends_editor;
pub mod settings;
pub mod sidebar;
pub mod song;
pub mod strip;
pub mod studio;
pub mod theme;
pub mod theme_files;
pub mod timeline;
pub mod tips;
pub mod toolbar;
pub mod tooltip;
pub mod tracklist;
pub mod tuneeditor;
pub mod ui;
pub mod uiscale;
pub mod viewport;
pub mod widget;
pub mod widgets;

pub use icons::Icon;
pub use input::{Cursor, Event, Key, Modifiers, MouseButton};
pub use layout::{Align, Dim, Direction, FlexConfig, Justify, LayoutSpec};
pub use popup::MenuItem;
pub use theme::{StateKind, Surface, TextRole, Theme, WidgetState};
pub use ui::{Action, ActionKind, Ui};
pub use widget::{Arrange, EventCtx, PaintCtx, Widget, WidgetEvent, WidgetId};
pub use widgets::*;
