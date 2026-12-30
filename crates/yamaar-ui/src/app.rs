//! The application state that the real window drives: which screen is shown (Studio / Dashboard), the Studio window
//! state and the Dashboard state, plus mouse hit-testing for the controls that already have painters. Pure logic - no
//! window system - so it can be tested headlessly. The painters stay in their modules; this only decides what changes.
//!
//! With a project open the app is backed by a `ProjectManager` (`app/history.rs`): edits are typed project commands
//! (`ProjectCommand`) or, for the gestures that are still authored by the view, one mirrored undo step (see
//! docs/MASTER_ARCHITECTURE/CAMPAIGN_7_AUDIT.md for the exact list). With no project open the Studio shows the demo project.
//! Input is split by area into the `app/*.rs` modules (transport and tempo, clips, piano roll, mixer, menus, settings ...).

use crate::arrangement::{AudioEdit, MidiNote, RowKind};
use crate::dashboard::{draw_dashboard, DashboardState};
use crate::editorbar::{EDITOR_TABS, LOWER_TABS};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::ThemeState;
mod add_track;
mod arr;
mod audio_edit;
mod automation_write;
mod browser_ui;
mod clip_clipboard;
mod dashboard_samples;
mod dashboard_templates;
mod dashboard_themes;
mod dashboard_ui;
mod drag_guard;
mod drop_target;
mod floating;
mod layout_split;
pub use floating::editor_window_title;
mod controls;
mod fx_typed;
mod header_presets;
mod history;
mod input;
mod insert_automation;
mod insert_fx;
mod insert_strips;
mod lane_menu;
mod lane_typed;
mod markers;
mod menu_ui;
mod meters;
mod midi_routing;
mod mixer_graph_ui;
mod notes_ui;
mod overlays;
mod pat_song;
mod pattern_chip;
mod pattern_links;
mod pattern_place;
mod piano_edit;
mod piano_extra;
mod piano_lane;
mod piano_menus;
mod rack_typed;
mod rack_ui;
mod record_menu;
mod render_ui;
mod reorder_ui;
mod sends;
mod settings_ui;
mod strip;
mod studio_click;
mod tempo;
mod tip_panels;
mod tooltips;
mod track_input;
mod track_output;
mod track_typed;
mod tracks;
mod unassigned;
mod zone_clicks;
use crate::studio::{
    demo_state, draw_studio, nav_geometry, MeterState, StudioState, TRACK_ZOOM_STEP, ZOOM_STEP,
};
use crate::toolbar::TOOL_BUTTONS;
use crate::tracklist::HEADER_W;
pub use arr::Overlay;
use arr::{ArrDrag, Popup, PopupKind, Prompt};
pub use audio_edit::{AudioHostResult, AudioRequest, EditorKey};
pub(crate) use history::*;
pub use menu_ui::WindowCaps;
pub use notes_ui::NotesKey;
pub use piano_edit::PianoKey;
pub use piano_extra::AuditionNote;
pub use settings_ui::LiveMidi;
use yamaar_gfx::{Canvas, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Studio,
    Dashboard,
}

/// A live note from the computer keyboard, for the host to hand to the instrument path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveNote {
    pub pitch: u8,
    pub velocity: u8,
    pub on: bool,
}

/// What the user asked of a hosted plug-in insert; the host (which owns the plug-in registry) carries it out.
#[derive(Clone, Debug, PartialEq)]
pub enum PluginRequest {
    /// Open the plug-in's own editor window: track row, effect id, window title.
    OpenEditor {
        row: usize,
        effect_id: i64,
        title: String,
    },
    /// Put a faulted or lost plug-in back into the signal path.
    Reactivate { row: usize, effect_id: i64 },
    /// Set one parameter of a hosted plug-in (generic panel): track row, effect id, parameter id, normalised value.
    SetParam {
        row: usize,
        effect_id: i64,
        id: u32,
        value: f64,
    },
    /// Put an installed plug-in (class id `key`) on a track from the Device tab's "+ Add Effect" menu. The host checks the
    /// plug-in with its registry before the insert is made.
    Add {
        row: usize,
        key: String,
        name: String,
        vendor: String,
        instrument: bool,
    },
    /// The same request about a plug-in of stand-alone Mixer Insert `insert`; the `row` of `request` is not used.
    OnInsert {
        insert: i64,
        request: Box<PluginRequest>,
    },
    /// The same request about the instrument plug-in of Beat Station channel `channel`; `Add` makes a new channel for it.
    OnChannel {
        channel: i64,
        request: Box<PluginRequest>,
    },
}

/// How the Studio is read from and written into the project; the host (which knows both sides) installs it.
#[derive(Clone, Copy)]
pub struct ProjectBridge {
    /// A Studio showing the project.
    pub from_project: fn(&yamaar_model::Project) -> StudioState,
    /// Writes what the Studio shows into the project; true when the project changed.
    pub sync: fn(&mut StudioState, &mut yamaar_model::Project) -> bool,
}

pub struct StudioApp {
    pub screen: Screen,
    pub studio: StudioState,
    pub dashboard: DashboardState,
    pub theme: ThemeState,
    drag: Option<Drag>,
    /// BPM read-out being edited: the text before editing, restored on Escape / invalid input.
    bpm_edit: Option<String>,
    /// SIGNATURE read-out being edited (JUCE `SigField` parity): the text before editing, restored on Escape / invalid input.
    sig_edit: Option<String>,
    /// PAT mode: the pattern id the host was last told to play (None = the host plays the song).
    pattern_sent: Option<i64>,
    /// Requests for the audio engine, drained by the host.
    pub requests: Vec<TransportRequest>,
    /// Requests about hosted plug-in inserts, drained by the host (`take_plugin_requests`).
    pub plugin_requests: Vec<PluginRequest>,
    /// What the host knows about the loaded plug-ins, by engine strip and effect id (see `yamaar_model::reorder`).
    pub plugin_traits: std::collections::HashMap<(i64, i64), yamaar_model::reorder::PluginTraits>,
    /// A plug-in was moved while playing and the audio side has not yet said that the new order is heard.
    pub reorder_under_way: bool,
    move_confirmed: bool,
    /// True when an engine drives the playhead (then `tick` does nothing; the host calls `set_playhead`).
    pub external_clock: bool,
    /// Live notes played on the computer keyboard, drained by the host (`take_live_notes`).
    live_notes: Vec<LiveNote>,
    /// Notes of the MIDI Editor's audition (keys and notes it plays), drained by the host (`take_audition_notes`).
    audition_notes: Vec<AuditionNote>,
    /// What the host's window can do (Minimize / Maximize in the Window menu).
    pub window_caps: WindowCaps,
    /// Set by the host while a live instrument path (a running audio stream) exists. Without it no note is accepted.
    pub live_notes_ready: bool,
    /// Set by Save (button or Ctrl+S); the host writes the project and clears it.
    pub save_requested: bool,
    /// Undo / redo of the demo state (no project open). With a project open the history is the manager's.
    undo: Vec<Mix>,
    /// Memory the stand-alone demo's undo / redo lists may use (estimated); they are bounded by it, not by a step count.
    undo_budget: usize,
    redo: Vec<Mix>,
    /// The demo's saved state (a signature of its editable state), for the no-project history. The open project's saved state is
    /// the manager's own (`ProjectManager::is_modified`).
    legacy_saved: Option<(Vec<history::TrackSig>, Vec<history::ClipSig>, String)>,
    /// The open project and its history (ADR-0007): the single owner of the project state. The Studio below is a view of it.
    pub manager: Option<yamaar_edit::manager::ProjectManager>,
    /// How the Studio is read from and written into the project (installed by the host).
    pub bridge: Option<ProjectBridge>,
    /// The project as the view last showed or wrote it (ADR-0012, ADR-0029).
    shown: Option<history::Shown>,
    /// Gestures that closed with a change since the last write into the model.
    committed: u32,
    /// The project's revision as the held drag left it, once that drag's undo step is recorded: while nothing else moves
    /// the revision, the drag's further changes belong to that step.
    drag_mark: Option<u64>,
    /// Mix state at the last mouse press and whether an undo entry was already made for the gesture.
    gesture: Option<(Mix, bool)>,
    /// The pattern chip being dragged: name, colour, pointer (drawn as a ghost under the pointer).
    pattern_ghost: Option<(String, u32, f32, f32)>,
    /// Where the Browser row now being dragged would land (see `drop_target.rs`): the placement indicator the arrangement
    /// and the Mixer draw, and what the drop then does. `None` while nothing is dragged or the pointer is over nothing
    /// that takes the row.
    drop_hint: Option<drop_target::DropTarget>,
    /// Clips copied / cut in the Playlist (see `clip_clipboard.rs`).
    clip_clipboard: Vec<crate::arrangement::ArrClip>,
    /// The tooltip state: the control under the pointer, the tip showing and its timing (`crate::tooltip`).
    tips: crate::tooltip::TipState,
    /// Whether the tooltip was showing at the last `tick` (to report the change).
    tip_shown: bool,
    /// The floating editor window's layout size (logical) while the pointer is in that window: tips resolve and are
    /// checked under that layout, including on the frame tick, which runs outside the window's pointer events.
    tip_floating: Option<(f32, f32)>,
    /// Show tooltips (the Dashboard preference `showTooltips`; the original's default is on).
    pub tooltips_on: bool,
    /// A Dashboard preference changed and is not saved yet (see `take_prefs_changed`).
    prefs_changed: bool,
    /// Controls being recorded by Automation Write.
    auto_takes: Vec<automation_write::AutoTake>,
    /// Stand-alone Insert faders / pans being recorded by Automation Write (separate from `auto_takes`, see
    /// `insert_automation.rs`).
    insert_auto_takes: Vec<insert_automation::InsertAutoTake>,
    /// MIDI learn: the control that waits for a knob of the controller.
    learning: Option<yamaar_model::fx::AutoTarget>,
    /// A hardware knob is moving something: when its movement is over (`clock` seconds).
    knob_until: Option<f64>,
    /// The automation being written by controls that have no take of their own (`controls.rs`).
    control_takes: Vec<controls::ControlTake>,
    /// The project (epoch, revision) `studio.song` was read from.
    song_rev: Option<(u64, u64)>,
    id_floor: i64,
    /// Shift / Ctrl held (the host sets these from key and mouse events).
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Rubber band / lasso / range / stretch preview drawn over the arrangement.
    pub overlay: Overlay,
    popup: Option<Popup>,
    /// The open menu was opened from the floating editor window (drawn and closed there, not in the main window).
    popup_in_floating: bool,
    /// Title of the menu bar the pointer is over.
    menu_hover: Option<usize>,
    /// Window control under the pointer / being pressed in the custom title bar.
    window_button_over: Option<crate::lookandfeel::WindowButton>,
    window_button_down: Option<crate::lookandfeel::WindowButton>,
    /// What the menu asked the window shell to do.
    menu_requests: Vec<crate::appmenu::MenuRequest>,
    /// "Import audio file..." asked for a file chooser: (row, beat) where the clip goes. The host shows the chooser.
    audio_import_requests: Vec<(usize, f64)>,
    /// File dialogs the Dashboard asked for (the host shows them and answers through the same action).
    pub dashboard_dialogs: Vec<crate::dashboard::DashDialog>,
    /// The message box of Help > Keyboard Shortcuts / About.
    info: Option<menu_ui::InfoBox>,
    prompt: Option<Prompt>,
    track_id_floor: i64,
    icon_panel: Option<tracks::IconPanel>,
    /// The Mixer Graph overlay (View > Mixer Graph).
    mixer_graph: Option<mixer_graph_ui::GraphUi>,
    /// The open Sends editor and the last press on a send slider (for the double click).
    sends_panel: Option<sends::SendsPanel>,
    sends_clicked: Option<(f64, i64, f32)>,
    browser_source: Option<Box<dyn crate::browser::BrowserSource>>,
    /// The saved colour themes (the application's folder of `.yamtheme` files).
    theme_store: Option<Box<dyn crate::theme_files::ThemeStore>>,
    /// Preview Player requests for the host to carry out.
    pub preview_requests: Vec<crate::browser::PreviewRequest>,
    /// What the Audio Editor asks the host for (decoded audio is needed).
    pub audio_requests: Vec<audio_edit::AudioRequest>,
    /// Freeze / Bounce requests from the track menu; the host renders and drains them.
    pub track_render_requests: Vec<TrackRenderRequest>,
    /// Whole-project requests from the Browser (new project from a template); the host drains them.
    pub project_requests: Vec<crate::browser::ProjectRequest>,
    /// Paths of export results the Dashboard asked to show in their folder (the shell opens them, see `reveal_in_folder`).
    pub reveal_requests: Vec<String>,
    slider_drag: bool,
    clock: f64,
    last_click: Option<(f64, f32, f32)>,
}

/// Track menu > Freeze / Unfreeze / Bounce in place / Cancel render (`TrackHeader::showMenu` of the original). Track ids.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackRenderRequest {
    Freeze(i64),
    Unfreeze(i64),
    /// Bounce in place: `replace` swaps the track's clips for the rendered clip, otherwise a new track gets it.
    Bounce {
        track: i64,
        replace: bool,
    },
    Cancel,
}

/// The message of the original when an edit touches a frozen track.
pub fn frozen_message(name: &str) -> String {
    format!("'{name}' is frozen. Unfreeze it (track menu) to edit its clips and plugins.")
}

/// What the UI asks the audio engine to do; the host (yamaar-app) forwards these. Beats are project beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransportRequest {
    Play,
    Pause,
    Stop,
    /// The Record button went on: the host starts recording armed tracks (it stops when `header.recording` goes off).
    Record,
    Seek(f64),
    /// PAT / SONG: `Some(pattern id)` = the transport plays that pattern in a loop (PAT), `None` = it plays the
    /// project (SONG). The host stops whatever plays, swaps what the engine renders and keeps the song's loop and position.
    PatternMode(Option<i64>),
    /// Record menu > "Show the recordings folder": the host opens the folder (not an engine command).
    ShowRecordings,
    Loop {
        on: bool,
        start: f64,
        end: f64,
    },
}

/// Keys the app logic understands (the window shell maps its own key type onto this).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKey {
    Char(char),
    Backspace,
    Enter,
    Escape,
    Space,
    Undo,
    Redo,
    Save,
    Delete,
    Split,
    Duplicate,
    /// Ctrl+C / Ctrl+X / Ctrl+V on the Playlist's selected clips.
    Copy,
    Cut,
    Paste,
    /// Home: return to start (`ShortcutCommand::ReturnToStart`); in a text field the caret goes to the start.
    Home,
    /// Caret keys of a text field.
    End,
    Left,
    Right,
}

#[derive(Clone)]
enum Drag {
    /// The side panel's splitter (JUCE `browserSplitter`): the press x and the width it started from.
    SideSplit {
        x0: f32,
        w0: f32,
    },
    /// The docked editor panel's splitter (JUCE `lowerSplitter`): the press y and the height it started from.
    LowerSplit {
        y0: f32,
        h0: f32,
    },
    /// Range selection in the Audio Editor's waveform.
    AudioSel(audio_edit::AudioSelDrag),
    /// MIDI Editor note gesture (see `piano_edit.rs`).
    Piano(piano_edit::PianoDrag),
    /// A held `-` / `+` button of the recording offset: direction, time of the next step, seconds between steps.
    SettingsStep {
        dir: i32,
        next: f64,
        interval: f64,
    },
    /// Dragging the playhead along the ruler.
    RulerScrub,
    /// An arrangement marker on the ruler: where the press was and where the marker stood; `moved` past the click slop.
    Marker {
        id: i64,
        x0: f32,
        beat0: f64,
        moved: bool,
    },
    /// A tempo change on the ruler: the beat it stood at and where it is dragged to; `moved` past the click slop.
    Tempo {
        from: f64,
        to: f64,
        x0: f32,
        moved: bool,
    },
    /// The strip under the tracks: a point of the curve or a part of a take.
    Strip(strip::StripDrag),
    /// Dragging an edge of the loop range along the ruler (false = start, true = end).
    LoopEdge(bool),
    /// Horizontal thumb: pointer x at press, scroll_x at press.
    H(f32, f64),
    V(f32, f32),
    /// An end of the timeline bar was dragged: the timeline zooms (`navzoom::zoom_from_handle`). `left` = the left end;
    /// the visible range at press was `start_beat..end_beat`, the dragged edge `edge0` (px at `ppb0`), pointer x at
    /// press `x0`, `unit` = px of the timeline per bar px.
    NavZoomH {
        left: bool,
        start_beat: f64,
        end_beat: f64,
        ppb0: f64,
        edge0: f64,
        x0: f32,
        unit: f64,
    },
    /// An end of the vertical bar was dragged: the track height zooms (`navzoom::track_zoom_from_handle`).
    NavZoomV {
        top: bool,
        start: f64,
        end: f64,
        zoom0: f64,
        edge0: f64,
        y0: f32,
        unit: f64,
    },
    /// Mixer fader of track index, following the pointer.
    Fader(usize, Rect),
    /// Level slider of a send in the Sends editor: track row, send id, slider rectangle.
    SendLevel(usize, i64, Rect),
    /// Mixer pan knob of track index: pointer x/y and pan at press.
    Pan(usize, f32, f32, f32),
    /// The header BPM field, armed at press (`BpmField::mouseDown`): the value and anchor Y when the drag last reset
    /// (on press, and again whenever Shift is pressed / released mid-drag), whether Shift ("fine") is held, which part
    /// of the number is being dragged, and whether the press has moved past the 4 px threshold yet. A press that never
    /// crosses it is a click (the field starts text-editing instead, at `mouse_up`), as in the original.
    HeaderBpm {
        start: f64,
        anchor_y: f32,
        fine: bool,
        part: crate::studio::BpmPart,
        moved: bool,
    },
    /// The header SIGNATURE field, armed at press (`SigField::mouseDown`): the numerator / denominator and anchor Y
    /// when the drag last reset, whether Shift ("denominator mode") is held, and whether the 4 px threshold was
    /// crossed yet (see `HeaderBpm`).
    HeaderSig {
        start_num: i64,
        start_den: i64,
        anchor_y: f32,
        den_mode: bool,
        moved: bool,
    },
    /// A Mixer Insert strip control or the strip row's scroll thumb.
    Insert(insert_strips::InsertDrag),
    /// Arrangement canvas gesture (see `arr.rs`).
    Arr(ArrDrag),
    /// Track header bottom edge: row, height at press, pointer y at press.
    HeaderEdge(usize, f32, f32),
    /// Browser list row being dragged: row index, press position.
    BrowserRow(usize, f32, f32),
    /// Beat Station pattern chip being dragged onto the arrangement: pattern id, press position.
    PatternChip(i64, f32, f32),
    /// Effect knob: track row, slot, parameter, pointer x/y and value at press.
    FxKnob(usize, usize, usize, f32, f32, f32),
    /// A connection being dragged in the Mixer Graph overlay.
    Graph,
    /// EQ band node: track row, slot, band, graph rect.
    EqNode(usize, usize, usize, Rect),
    /// A control of an Insert's effect editor (Plugins tab).
    InsertFx(insert_fx::InsertFxDrag),
    /// Generic parameter panel slider: track row, effect id, parameter index, slider track.
    HostedParam(usize, i64, usize, Rect),
    /// Beat Station: painting steps of a channel on / off, the velocity lane, a volume / pan knob (row, is pan, x, y, value).
    RackPaint(i64, bool),
    RackVel(Rect),
    RackKnob(usize, bool, f32, f32, f32),
    /// Settings page slider (UI scale, octave, velocity) and its rectangle.
    SettingsSlider(crate::settings::Ctl, Rect),
    /// A toolbar action button (`toolbar::ACTION_BUTTONS`: Delete / Reverse / Automation) held down: its index and
    /// its hit rect at press time (`studio_click::action_button_rect`). The actual command fires on release only if
    /// the pointer is still over that same rect, matching the original's `Button` (mouse-down just arms the press;
    /// dragging off before release cancels it without acting). `StudioState::action_press` mirrors this index so the
    /// painter can show the pressed state while it is held and hovered.
    ActionButton(usize, Rect),
    /// The Studio Mixer's own scroll-bar thumb (not the Inserts view's `Drag::Insert(InsertDrag::Scroll)`, a separate scroll
    /// position — see `StudioState::mixer_scroll`): the x offset of the press inside the thumb, so dragging keeps the
    /// same grab point rather than snapping the thumb's left edge to the pointer.
    MixerScroll(f32),
}

impl Default for StudioApp {
    fn default() -> Self {
        Self::new()
    }
}

fn hit(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

impl StudioApp {
    /// Requests about hosted plug-in inserts, oldest first.
    /// True while a pointer drag is in progress.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The cursor to show for the pointer at `(x, y)` (logical pixels), beyond the workspace's default arrow: the
    /// sidebar splitter, the editor-bar splitter, a track-height resize edge, a navigation-bar grip (horizontal or
    /// vertical), the arrangement's Knife/Pencil crosshair and clip resize edge, the
    /// MIDI Editor's Draw/Chord crosshair, note resize edge and per-tool note cursors, the Audio Editor's waveform
    /// fade/marker/I-beam cursors and Overview scrub hand, the Insert selector field (Audio Editor and Beat
    /// Station alike), the header/panel controls, or (above everything, while it is open) the Track Icon Picker's
    /// cells. `None` where none of these apply, so the caller keeps
    /// whatever cursor otherwise applies there (the
    /// arrow, or a window-frame resize cursor). While the editor is Full, the track list, navigation bars and
    /// arrangement are covered by it and take no presses (`arrangement_hidden_at`), so none of them get a special
    /// cursor either; the sidebar splitter is unaffected (it is never inside that region). The name is historical
    /// (it started out covering only resize edges) but the method now covers cursor feedback more broadly.
    pub fn resize_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        if self.screen != Screen::Studio {
            return None; // the Dashboard covers everything that can be resized
        }
        if let Some(c) = self.icon_panel_hover_cursor(x, y) {
            return Some(c);
        }
        if self.arrangement_hidden_at(x, y) {
            return None;
        }
        layout_split::splitter_hover_cursor(x, y)
            .or_else(|| {
                self.track_resize_hover(x, y)
                    .then_some(crate::input::Cursor::ResizeV)
            })
            .or_else(|| self.nav_resize_hover(x, y))
            .or_else(|| self.header_hover_cursor(x, y))
            .or_else(|| self.arr_hover_cursor(x, y))
            .or_else(|| self.piano_hover_cursor(x, y))
            .or_else(|| self.audio_hover_cursor(x, y))
            .or_else(|| self.rack_hover_cursor(x, y))
    }

    pub fn take_plugin_requests(&mut self) -> Vec<PluginRequest> {
        std::mem::take(&mut self.plugin_requests)
    }

    pub fn new() -> StudioApp {
        let mut app = StudioApp {
            screen: Screen::Studio,
            studio: demo_state(),
            dashboard: DashboardState::default(),
            theme: ThemeState::default(),
            drag: None,
            bpm_edit: None,
            sig_edit: None,
            pattern_sent: None,
            requests: Vec::new(),
            plugin_requests: Vec::new(),
            plugin_traits: Default::default(),
            reorder_under_way: false,
            move_confirmed: false,
            external_clock: false,
            live_notes: Vec::new(),
            audition_notes: Vec::new(),
            window_caps: WindowCaps::default(),
            live_notes_ready: false,
            save_requested: false,
            undo: Vec::new(),
            undo_budget: yamaar_core::capacity::history_budget_bytes(),
            redo: Vec::new(),
            legacy_saved: None,
            manager: None,
            bridge: None,
            shown: None,
            committed: 0,
            drag_mark: None,
            gesture: None,
            pattern_ghost: None,
            drop_hint: None,
            clip_clipboard: Vec::new(),
            tips: crate::tooltip::TipState::new(),
            tip_shown: false,
            tip_floating: None,
            tooltips_on: true,
            prefs_changed: false,
            auto_takes: Vec::new(),
            insert_auto_takes: Vec::new(),
            learning: None,
            knob_until: None,
            control_takes: Vec::new(),
            song_rev: None,
            id_floor: 1,
            shift: false,
            ctrl: false,
            alt: false,
            overlay: Overlay::default(),
            popup: None,
            popup_in_floating: false,
            menu_hover: None,
            window_button_over: None,
            window_button_down: None,
            menu_requests: Vec::new(),
            info: None,
            prompt: None,
            track_id_floor: 0,
            icon_panel: None,
            mixer_graph: None,
            sends_panel: None,
            sends_clicked: None,
            browser_source: None,
            theme_store: None,
            preview_requests: Vec::new(),
            audio_requests: Vec::new(),
            track_render_requests: Vec::new(),
            project_requests: Vec::new(),
            reveal_requests: Vec::new(),
            audio_import_requests: Vec::new(),
            dashboard_dialogs: Vec::new(),
            slider_drag: false,
            clock: 0.0,
            last_click: None,
        };
        app.legacy_saved = Some(app.mix().sig());
        app
    }

    /// Paints the current screen at the original's 1480 x 900 logical size.
    pub fn draw(&self, c: &mut Canvas, f: &UiFonts) {
        match self.screen {
            Screen::Studio => {
                draw_studio(c, self.theme.palette(), &self.theme, f, &self.studio);
                if self.render_open() {
                    crate::render_page::draw::draw_render_window(
                        c,
                        self.theme.palette(),
                        f,
                        crate::studio::vw(),
                        crate::studio::vh(),
                        &self.studio.render,
                        self.studio.hover_pos,
                    );
                }
                self.draw_overlays(c, f);
                self.draw_notes(c, f);
                // painted last so the tip is never hidden behind the Mixer Graph, the sends panel, the Notes panel, or
                // any other overlay; a prompt or an open menu already blocks tips, so there is nothing to layer over
                self.draw_tooltip(c, self.theme.palette(), f);
            }
            Screen::Dashboard => {
                let (s, ox, oy) = dashboard_surface();
                let base = c.scale();
                c.save();
                c.set_scale(base * s);
                c.translate(ox, oy);
                draw_dashboard(c, self.theme.palette(), f, &self.dashboard);
                if self.dashboard.page == crate::dashboard_pages::SETTINGS_PAGE {
                    // the Studio's settings panel, embedded in the Dashboard's Settings page
                    crate::settings::draw::draw_settings_panel(
                        c,
                        self.theme.palette(),
                        f,
                        crate::dashboard::settings_panel(),
                        &self.studio.settings,
                        self.theme.preset(),
                        self.dashboard.hover,
                    );
                }
                c.restore();
                c.set_scale(base);
                // painted in window coordinates, above the scaled surface
                self.draw_dashboard_overlays(c, f);
                self.draw_tooltip(c, self.theme.palette(), f);
            }
        }
    }

    fn next_clip_id(&mut self) -> i64 {
        let id = self
            .id_floor
            .max(self.studio.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1);
        self.id_floor = id + 1;
        id
    }

    /// Runs an edit as one undo step; returns whether it changed anything.
    fn edit(&mut self, f: impl FnOnce(&mut StudioApp) -> bool) -> bool {
        self.gesture = Some((self.mix(), false));
        let changed = f(self);
        self.commit_gesture();
        self.gesture = None;
        self.refresh_history_flags();
        self.reveal_selected_insert();
        if self.studio.browser.open == Some(0) {
            self.refresh_browser(); // the Unassigned Content Area follows the clips
        }
        changed
    }

    /// Copies each selected clip to just after its end (the copy becomes the selection).
    fn duplicate_selected(&mut self) -> bool {
        let sel: Vec<_> = self
            .studio
            .clips
            .iter()
            .filter(|c| c.selected)
            .cloned()
            .collect();
        if sel.is_empty() {
            return false;
        }
        for c in &mut self.studio.clips {
            c.selected = false;
        }
        for c in sel {
            let mut d = c.clone();
            d.id = self.next_clip_id();
            d.origin = c.id;
            d.start = c.start + c.length;
            d.selected = true;
            self.studio.clips.push(d);
        }
        true
    }

    fn cancel_bpm_edit(&mut self) {
        if let Some(old) = self.bpm_edit.take() {
            self.studio.header.bpm = old;
        }
    }

    fn cancel_sig_edit(&mut self) {
        if let Some(old) = self.sig_edit.take() {
            self.studio.header.signature = old;
        }
    }

    /// Cancels any unfinished header LCD edit (BPM or time signature); every click outside the field being edited does this.
    fn cancel_header_edits(&mut self) {
        self.cancel_bpm_edit();
        self.cancel_sig_edit();
    }

    /// True once after a Dashboard preference changed (the shell saves `dashboard-preferences.json`).
    pub fn take_prefs_changed(&mut self) -> bool {
        std::mem::take(&mut self.prefs_changed)
    }

    /// Applies the saved `showTooltips`.
    pub fn set_show_tooltips(&mut self, on: bool) {
        self.dashboard.tooltips = on;
        self.tooltips_on = on;
        self.studio.settings.show_tooltips = on;
    }

    /// Applies the saved `editorOpenOnStart`: the switch's value; it takes effect at the next start.
    pub fn set_editor_open_on_start(&mut self, on: bool) {
        self.dashboard.editor_on_start = on;
    }

    /// Applies the saved `keepBackups`.
    pub fn set_auto_save(&mut self, on: bool, secs: u32) {
        self.studio.settings.auto_save = on;
        self.studio.settings.auto_save_secs = secs;
    }

    pub fn set_keep_backups(&mut self, on: bool) {
        self.studio.settings.keep_backups = on;
    }

    /// Advances the transport by `dt` seconds. Returns true when the picture changed (only while playing).
    pub fn tick(&mut self, dt: f64) -> bool {
        let moved = self.tick_inner(dt);
        let slid = self.tick_panel(dt);
        // the hint line shows a new status message for a few seconds, then the saved / unsaved text again
        let hint = crate::header::update_hint(
            &mut self.studio.header,
            &self.studio.status_message,
            self.clock,
        );
        self.tip_tick() | moved | slid | hint
    }

    fn tick_inner(&mut self, dt: f64) -> bool {
        self.clock += dt;
        self.tick_automation(dt);
        self.tick_insert_automation(dt);
        self.tick_controls(dt);
        // a held offset button repeats after 300 ms, every 100 ms, getting faster down to 20 ms (JUCE `setRepeatSpeed`)
        if let Some(Drag::SettingsStep {
            dir,
            mut next,
            mut interval,
        }) = self.drag
        {
            while self.clock >= next {
                Self::step_offset(&mut self.studio.settings, dir);
                next += interval;
                interval = (interval * 0.9).max(0.02);
            }
            self.drag = Some(Drag::SettingsStep {
                dir,
                next,
                interval,
            });
        }
        let st = &mut self.studio;
        if self.external_clock || self.screen != Screen::Studio || !st.header.playing {
            return false;
        }
        let clock = st.clock();
        st.view.playhead_beats = clock.beat(clock.seconds(st.view.playhead_beats) + dt);
        if st.header.loop_on
            && st.view.loop_end > st.view.loop_start
            && st.view.playhead_beats >= st.view.loop_end
        {
            st.view.playhead_beats =
                st.view.loop_start + (st.view.playhead_beats - st.view.loop_end);
        }
        if st.view.playhead_beats >= st.view.extent_beats {
            st.view.playhead_beats = st.view.extent_beats;
            st.header.playing = false;
            st.header.recording = false;
        }
        st.refresh_position();
        true
    }
}

fn tr_height(st: &StudioState, i: usize) -> f32 {
    st.tracks[i].height
}

/// Placement of the Dashboard in the current viewport: its scale (1 in a window of the usual size, see
/// `dashboard::surface`) and its offset, which is always 0. Drawing and hit-testing both use it.
pub fn dashboard_surface() -> (f32, f32, f32) {
    (crate::dashboard::surface::scale(), 0.0, 0.0)
}
