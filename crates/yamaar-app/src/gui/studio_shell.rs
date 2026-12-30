//! The real-window shell of the faithful Studio UI (`yamaar_ui::app::StudioApp`): opens a native window, scales the
//! original's fixed 1480 x 900 layout to fit it (centred), forwards left clicks to the app logic and repaints.
//! `--studio-selftest` drives it with synthetic input through the window system's own event queue (X11 only).

use std::time::{Duration, Instant};

use crate::project_view::{studio_from_project, sync_ui_to_project, EngineBridge};
use yamaar_gfx::{png, Canvas};
use yamaar_ui::app::{AppKey, Screen, StudioApp};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::{menu_title_rects, title_bar_button_at, WindowButton, TITLE_BAR_H};
use yamaar_ui::studio::{nav_geometry, set_viewport, MIN_VIEWPORT, WINDOW_H, WINDOW_W};
use yamaar_ui::viewport::UiLayout;
use yamaar_window as w;

/// Smallest Studio window in logical points: 80 % of the layout's minimum viewport, so the window can still be
/// made a little smaller than the layout (the UI then shrinks uniformly as a last resort; text stays >= ~80 %).
pub const MIN_STUDIO_WINDOW: (u32, u32) = (1184, 576);
/// Width (logical px) of the resize border on each side of a window with no operating-system frame.
const FRAME_BORDER: f32 = 4.0;

mod audio_ed;
mod clip_waves;
mod dashboard_files;
mod devices;
mod engine_drive;
mod floating;
mod freeze;
mod keys;
mod monitoring;
mod plugin_host;
mod pointer;
mod prefs;
mod preview_ui;
mod project_io;
mod recording;
mod render;
mod status_page;

/// The result of a waveform decode: min/max peaks, or why there are none.
type AudioWaveRx = std::sync::mpsc::Receiver<
    Result<
        (
            yamaar_ui::audioeditor::FileWave,
            std::sync::Arc<yamaar_media::AudioBuffer>,
        ),
        String,
    >,
>;
type WaveRx = std::sync::mpsc::Receiver<Result<Vec<(f32, f32)>, String>>;

pub struct StudioShell {
    pub app: StudioApp,
    fonts: UiFonts,
    /// Time, place and count of the last left press (double / triple click in the Notes editor).
    notes_click: Option<(Instant, f32, f32, u32)>,
    /// Outcome of the last write of the project file (the Notes panel reads it after asking for a save).
    save_result: Option<Result<(), String>>,
    /// ADR-0006: the path of a legacy (pre-v21) project whose upgrade the user was told about; the NEXT Save of it confirms.
    upgrade_armed: Option<String>,
    /// True while a save is made by the program itself (the notes panel's pause-save), not by the user: it never arms or confirms the v21 upgrade.
    save_is_automatic: bool,
    pub canvas: Canvas,
    pub window: Option<w::Window>,
    /// When the window system was last asked what the window can do (see `sync_window_caps`).
    caps_at: Option<Instant>,
    /// Last press on the empty title row (time and logical x): a second one within 400 ms maximises or restores.
    bar_click: Option<(Instant, f32)>,
    /// The resize cursor the frameless window last set (`None` = the default arrow).
    frame_cursor: Option<w::CursorIcon>,
    /// The resize cursor last set for hovering a workspace splitter or a track-height edge (`None` = unset; see
    /// `pointer::update_workspace_cursor`). Tracked separately from `frame_cursor` so the two never fight over
    /// which one last called `Window::set_cursor`.
    workspace_cursor: Option<w::CursorIcon>,
    dirty: bool,
    quit: bool,
    events: Vec<w::WindowEvent>,
    last_tick: Instant,
    /// When the visible parameter values of the generic panel were last read from the plug-in.
    last_param_read: Instant,
    /// Parameter values sent to a plug-in's processor that its controller has not been told yet (track id, effect id,
    /// parameter id) -> value; flushed when no pointer drag is going on.
    param_sync: std::collections::HashMap<(i64, i64, u32), f64>,
    engine: Option<EngineBridge>,
    engine_playing: bool,
    /// The last stream attempt was for the open project (so a retry after a device loss brings the project's engine back, not
    /// only the notes-only stream).
    stream_wants_engine: bool,
    /// When the next try to open the stream is due after an attempt failed (a device that is listed but could not be opened,
    /// or one that was lost): retried every couple of seconds until it opens, independent of any device-list change.
    stream_retry_at: Option<std::time::Instant>,
    /// How long after a failed attempt the next one is made.
    stream_retry: std::time::Duration,
    /// A PAT / SONG switch was handed to the engine and its old playback is still fading out: the playhead and the Play
    /// button do not follow the engine until it has been seen stopped.
    mode_settling: bool,
    last_meter: Instant,
    /// Scratch for the per-track peaks read from the engine each frame.
    track_peaks: Vec<(i64, f32, f32)>,
    fx_peaks: Vec<(i64, usize, f32, f32, f32)>,
    spectra: Vec<(i64, usize, Vec<f32>)>,
    project_path: Option<String>,
    pub notice: Option<String>,
    preview: Option<crate::preview::Preview>,
    /// Waveform decoding runs on its own thread: (file, receiver).
    wave_rx: Option<(String, WaveRx)>,
    /// Audio Editor: decoded waveforms by asset id, and the one being decoded (clip id, asset id, receiver).
    audio_waves: std::collections::HashMap<String, yamaar_ui::audioeditor::FileWave>,
    audio_wave_rx: Option<(i64, String, AudioWaveRx)>,
    /// The waveforms drawn in the arrangement's audio clips.
    clip_waves: clip_waves::ClipWaveHost,
    /// The decoded file of the clip the Audio Editor shows (asset id), for Normalize, tempo detection, play and the spectrum.
    audio_buf: Option<(String, std::sync::Arc<yamaar_media::AudioBuffer>)>,
    /// Tempo detection running on a thread: (clip id, receiver).
    audio_job_rx: Option<(
        i64,
        std::sync::mpsc::Receiver<yamaar_ui::app::AudioHostResult>,
    )>,
    /// Spectrum being made: (clip id, its edit, tempo, receiver).
    audio_spec_rx: Option<audio_ed::SpecJob>,
    /// The clip playing from the Audio Editor.
    audio_play: Option<audio_ed::AudioPlay>,
    /// Display scale from the window system (1.0 = 100 %).
    dpi: f32,
    /// The user's interface zoom choice and the zoom applied (on top of the display scale).
    zoom_prefs: yamaar_ui::uiscale::Prefs,
    zoom: f64,
    layout: UiLayout,
    /// Where `shortcuts.json` and `ui-preferences.json` live (`None`: nothing is read or written: tests, screenshots).
    config_dir: Option<std::path::PathBuf>,
    /// Recovery copies of unsaved work (the Auto-save switch of Settings > General).
    autosave: crate::autosave::AutoSave,
    /// The menu bar row above the workspace (real windows; headless shells have none unless asked).
    menu_bar: bool,
    /// The real audio / MIDI devices (`None` in headless shells, which have no sound card to ask).
    devices: Option<crate::device_host::DeviceHost>,
    /// The export the Render page started, while it runs.
    export: Option<render::ExportJob>,
    track_job: Option<freeze::TrackJob>,
    /// The recording that is running (or being written to disk).
    recording: Option<crate::recording::Recording>,
    /// The MIDI notes of the running recording (armed MIDI tracks); audio and MIDI start and stop together.
    midi_recording: Option<crate::midi_recording::MidiRecording>,
    /// Input monitoring: the capture stream that feeds the playback engine while no recording owns the device, and
    /// the ring it was opened for.
    monitor: monitoring::MonitorCapture,
    /// The manager revision the audio engine was last given.
    engine_rev: u64,
    /// Shows a folder in the file manager (replaced by tests).
    folder_opener: crate::reveal::FolderOpener,
    /// The Dashboard's Plugin Manager page, connected to the plug-in manager back end (created when the page is first opened).
    plugin_manager: Option<crate::plugin_manager::PmHost>,
    /// Starts a native file dialog (replaced by tests).
    dialog_starter: DialogStarter,
    /// The file dialogs that are open, with what each one is for.
    dialogs: Vec<(DialogFor, crate::file_dialog::FileDialog)>,
    /// The project files the Dashboard shows, read in the background.
    summaries: dashboard_files::ProjectFiles,
    /// When the Studio Status page's device lines were last read (the page refreshes about every two seconds).
    status_refreshed: Option<std::time::Instant>,
    /// The last disk reading of the Studio Status page: when it was taken, for which folder, and what it found.
    status_disk: Option<(
        std::time::Instant,
        std::path::PathBuf,
        Option<crate::studio_status::DiskUsage>,
    )>,
    /// Where the audio file the chooser returns goes: (row, beat).
    pending_import: Option<(usize, f64)>,
    /// The floating editor's native window, when it is open (see `floating`).
    float: Option<floating::FloatingEditor>,
    /// Real windows let the editor float; headless shells only keep its state.
    float_enabled: bool,
    /// The bounds the floating window last had (kept across Dock and Hide).
    float_bounds: Option<floating::Bounds>,
    /// The bounds before Full was applied to the floating window, and whether Full is applied.
    float_saved: Option<floating::Bounds>,
    float_full_applied: bool,
    /// The title the floating window shows.
    float_title: String,
    /// The floating window needs a repaint.
    float_dirty: bool,
}

pub type DialogStarter =
    fn(&crate::file_dialog::Kind, &str) -> Result<crate::file_dialog::FileDialog, String>;

/// What an open file dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogFor {
    OpenProject,
    SaveProjectAs,
    RenderFolder,
    ImportAudio,
    ExportMidi,
    ImportMidi,
    AddSampleFolder,
    ImportTheme,
    ExportTheme,
    ChooseLibraryFolder,
}

/// The extension of project files.
pub(crate) const PROJECT_EXT: &str = "yamaarproject";

impl StudioShell {
    /// A shell with no window at 100 % display scale.
    pub fn headless(pw: u32, ph: u32) -> Option<StudioShell> {
        Self::headless_scaled(pw, ph, 1.0)
    }

    /// A shell with no window at the given display scale (1.25 = 125 %).
    pub fn headless_scaled(pw: u32, ph: u32, dpi: f32) -> Option<StudioShell> {
        let fonts = UiFonts::load()?;
        let layout = UiLayout::compute((pw, ph), dpi, MIN_VIEWPORT);
        let s = layout.scale;
        let mut app = StudioApp::new();
        app.set_browser_source(Box::new(crate::browser_source::FsSource::new()));
        app.dashboard.template_previews = dashboard_files::template_previews();
        app.bridge = Some(yamaar_ui::app::ProjectBridge {
            from_project: studio_from_project,
            sync: sync_ui_to_project,
        });
        Some(StudioShell {
            app,
            fonts,
            notes_click: None,
            save_result: None,
            upgrade_armed: None,
            save_is_automatic: false,
            canvas: Canvas::new(pw, ph, s),
            window: None,
            dirty: true,
            quit: false,
            caps_at: None,
            bar_click: None,
            frame_cursor: None,
            workspace_cursor: None,
            events: Vec::new(),
            last_tick: Instant::now(),
            last_param_read: Instant::now(),
            param_sync: Default::default(),
            engine: None,
            engine_playing: false,
            stream_wants_engine: false,
            stream_retry_at: None,
            stream_retry: std::time::Duration::from_secs(2),
            mode_settling: false,
            last_meter: Instant::now(),
            track_peaks: Vec::new(),
            fx_peaks: Vec::new(),
            spectra: Vec::new(),
            project_path: None,
            notice: None,
            preview: None,
            wave_rx: None,
            audio_waves: std::collections::HashMap::new(),
            audio_wave_rx: None,
            clip_waves: Default::default(),
            audio_buf: None,
            audio_job_rx: None,
            audio_spec_rx: None,
            audio_play: None,
            dpi,
            zoom_prefs: Default::default(),
            zoom: 1.0,
            layout,
            config_dir: None,
            autosave: crate::autosave::AutoSave::new(None),
            menu_bar: false,
            devices: None,
            export: None,
            track_job: None,
            recording: None,
            midi_recording: None,
            monitor: Default::default(),
            engine_rev: 0,
            folder_opener: crate::reveal::open_folder,
            plugin_manager: None,
            dialog_starter: crate::file_dialog::FileDialog::start,
            dialogs: Vec::new(),
            summaries: Default::default(),
            status_refreshed: None,
            status_disk: None,
            pending_import: None,
            float: None,
            float_enabled: false,
            float_bounds: None,
            float_saved: None,
            float_full_applied: false,
            float_title: String::new(),
            float_dirty: false,
        })
        .map(|mut sh| {
            sh.relayout();
            sh
        })
    }

    /// Recomputes the logical viewport from the physical canvas size and the display scale and makes it current for
    /// layout / hit-testing on this thread. Called after every size or scale change.
    fn relayout(&mut self) {
        let (pw, ph) = self.canvas.device_size();
        let guess = self.dpi * self.zoom as f32;
        let bar = if self.menu_bar {
            (TITLE_BAR_H * guess).round() as u32
        } else {
            0
        };
        self.layout = UiLayout::compute((pw, ph.saturating_sub(bar).max(1)), guess, MIN_VIEWPORT);
        yamaar_core::diag!(
            yamaar_core::diag::Level::Debug,
            "app.layout",
            "physical={pw}x{ph} dpi={} -> logical={}x{} scale={} shrunk={}",
            self.dpi,
            self.layout.logical.0,
            self.layout.logical.1,
            self.layout.scale,
            self.layout.shrunk
        );
        self.canvas.resize(pw, ph, self.layout.scale);
        self.enter();
        self.sync_resize_exclusions();
    }

    /// Tells a window whose system resizes its edges itself (macOS) where a press belongs to the application: the vertical
    /// navigation bar reaches the right window edge, so its column is not a resize area.
    fn sync_resize_exclusions(&mut self) {
        if self.window.is_none() {
            return;
        }
        let g = nav_geometry();
        let s = self.layout.scale;
        let (pw, _) = self.canvas.device_size();
        let top = (g.vbar.y + self.bar_h()) * s;
        let rect = (
            g.vbar.x * s,
            top,
            pw as f32,
            (g.hbar.y + g.hbar.h - g.vbar.y) * s,
        );
        if let Some(win) = self.window.as_mut() {
            win.set_resize_exclusions(&[rect]);
        }
    }

    /// Makes this shell's logical viewport the current one (layout helpers read it from a thread-local).
    fn enter(&self) {
        set_viewport(self.layout.logical.0, self.layout.logical.1);
        yamaar_ui::studio::set_shrink(self.layout.scale / (self.dpi * self.zoom as f32));
        yamaar_ui::studio::set_panel_state(self.app.studio.panel);
    }

    /// The current layout (display scale, logical viewport, physical size).
    pub fn layout(&self) -> UiLayout {
        self.layout
    }

    /// Sets the display scale (a monitor change); the logical viewport follows.
    pub fn set_dpi(&mut self, dpi: f32) {
        self.dpi = dpi;
        self.relayout();
        self.dirty = true;
    }

    /// Interface zoom in / out (Ctrl +, Ctrl -): the next preset, like the original's `ScaleController::zoomStep`.
    pub fn zoom_step(&mut self, direction: i32) {
        use yamaar_ui::uiscale as z;
        self.zoom_prefs = z::Prefs {
            automatic: false,
            zoom: z::step_zoom(self.zoom, direction),
        };
        self.apply_zoom();
    }

    /// Back to automatic zoom (Ctrl 0).
    pub fn zoom_automatic(&mut self) {
        self.zoom_prefs.automatic = true;
        self.apply_zoom();
    }

    /// Leaves automatic zoom and keeps the zoom in use (the Dashboard's Auto scale switch turned off).
    pub fn zoom_manual(&mut self) {
        self.zoom_prefs.automatic = false;
        self.apply_zoom();
    }

    /// The zoom now applied (1.0 = 100 %).
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    fn apply_zoom(&mut self) {
        use yamaar_ui::uiscale as z;
        self.apply_zoom_quietly();
        self.app.studio.status_message = z::status_text(&self.zoom_prefs, self.zoom);
        self.save_ui_prefs();
    }

    /// Applies the zoom without a status message and tells the Settings page what is applied.
    fn apply_zoom_quietly(&mut self) {
        use yamaar_ui::uiscale as z;
        // the screen size is unknown to the shell, so nothing limits the zoom (see KNOWN_LIMITATIONS)
        self.zoom = z::effective_zoom(&self.zoom_prefs, (0, 0));
        self.app
            .studio
            .settings
            .set_zoom_view(self.zoom_prefs.automatic, self.zoom, z::MAX_ZOOM);
        // the Dashboard's Interface controls show the zoom in use
        self.app.dashboard.zoom_percent = (self.zoom * 100.0).round() as i32;
        self.app.dashboard.zoom_automatic = self.zoom_prefs.automatic;
        self.relayout();
        self.dirty = true;
    }

    fn save_ui_prefs(&mut self) {
        if let Some(d) = &self.config_dir {
            if let Err(e) = crate::settings_io::save_ui_prefs(d, &self.zoom_prefs) {
                self.notice = Some(format!("ui-preferences.json: {e}"));
            }
        }
    }

    /// Resizes the physical canvas (a window size change); the logical viewport follows.
    pub fn resize_physical(&mut self, pw: u32, ph: u32) {
        self.canvas.resize(pw.max(1), ph.max(1), self.layout.scale);
        self.relayout();
        self.dirty = true;
    }

    pub fn with_window(cfg: &w::WindowConfig) -> Result<StudioShell, String> {
        let window = w::Window::open(cfg).map_err(|e| e.to_string())?;
        let (pw, ph) = window.size();
        let dpi = window.scale_factor();
        let mut sh = StudioShell::headless_scaled(pw, ph, dpi).ok_or("no system font found")?;
        sh.window = Some(window);
        sh.enable_floating_windows();
        sh.set_menu_bar(true);
        sh.use_config_dir(crate::settings_io::config_dir());
        let mut host = crate::device_host::DeviceHost::real(crate::settings_io::config_dir());
        if let Ok(d) = std::env::var("YAMAAR_AUDIO_DEVICE") {
            host.audio.wanted.device = Some(d);
            host.audio.refresh();
        }
        sh.install_devices(host);
        Ok(sh)
    }

    /// Reads the saved shortcuts and interface scale from `dir` and writes later changes there.
    pub fn use_config_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.config_dir = dir;
        if let Some(d) = self.config_dir.clone() {
            self.app.studio.settings.shortcuts = crate::settings_io::load_shortcuts(&d);
            self.zoom_prefs = crate::settings_io::load_ui_prefs(&d);
            self.app
                .set_show_tooltips(crate::settings_io::load_show_tooltips(&d));
            self.app.dashboard.show_on_startup = crate::settings_io::load_show_on_startup(&d);
            crate::settings_io::load_dashboard_state(&d, &mut self.app.dashboard);
            // JUCE MainComponent: a Browser that is not open at start starts collapsed to its rail. Set both ways, so a
            // start never inherits the panel state of an earlier start in the same process.
            let browser_open = self.app.dashboard.browser_open_on_start;
            self.app.set_side_collapsed(!browser_open);
            self.refresh_custom_templates();
            self.app
                .theme
                .set_high_contrast(self.app.dashboard.high_contrast);
            self.app
                .apply_theme_preset_quietly(crate::settings_io::load_theme_preset(&d));
            // the custom colours are set after the preset, which clears them
            let (custom_bg, custom_acc) = crate::settings_io::load_custom_colours(&d);
            self.app.apply_custom_colours_quietly(custom_bg, custom_acc);
            self.app
                .theme
                .set_theme_colours(crate::settings_io::load_theme_colours(&d));
            self.app
                .set_theme_store(Box::new(crate::theme_file::FsThemeStore::new(
                    d.join("themes"),
                )));
            self.app
                .restore_saved_theme(crate::settings_io::load_saved_theme(&d));
            // the splitters' saved sizes (JUCE keeps them for the session; here they are restored at start)
            if let Some(w) = crate::settings_io::load_sidebar_width(&d) {
                yamaar_ui::studio::set_side_width(w);
            }
            yamaar_ui::studio::set_lower_override(crate::settings_io::load_editor_total_height(&d));
            let open_on_start = crate::settings_io::load_editor_open_on_start(&d);
            self.app.set_editor_open_on_start(open_on_start);
            if !open_on_start {
                // the editor starts hidden: the Editor Bar's Show brings it back
                self.app.studio.panel.hide();
            }
            self.app
                .set_keep_backups(crate::settings_io::load_keep_backups(&d));
            let (on, secs) = crate::settings_io::load_auto_save(&d);
            self.app.set_auto_save(on, secs);
            self.autosave = crate::autosave::AutoSave::new(Some(&d));
            self.load_languages(&d);
            self.app.refresh_browser(); // the Projects page lists what an earlier run left behind
        } else {
            self.autosave = crate::autosave::AutoSave::new(None);
        }
        self.apply_zoom_quietly();
    }

    /// Logical (layout) position of a device-pixel position.
    /// True once the window or a menu asked the application to quit (the shell shuts down after its last frame).
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Test support: the clip id of the Audio Editor waveform decode currently running on a background thread, if
    /// any. Exposes `audio_wave_rx`'s occupancy so a test can prove a second request for an already-cached asset
    /// never starts a duplicate job, and that at most one decode runs at a time.
    #[doc(hidden)]
    pub fn wave_decode_in_flight_for_test(&self) -> Option<i64> {
        self.audio_wave_rx.as_ref().map(|(id, _, _)| *id)
    }

    /// The resize cursor currently shown for hovering a workspace splitter or a track-height edge (`None` off all
    /// three). Set by every `pointer_move`, including in a headless shell with no real window.
    pub fn workspace_cursor(&self) -> Option<w::CursorIcon> {
        self.workspace_cursor
    }
    /// Shows or hides the menu bar row above the workspace (File | Edit | View | Options | Window | Help).
    pub fn set_menu_bar(&mut self, on: bool) {
        self.menu_bar = on;
        self.relayout();
        self.dirty = true;
    }

    /// Workspace position (below the menu bar, when there is one) of a device-pixel position.
    pub fn to_logical(&self, x: f32, y: f32) -> (f32, f32) {
        let (lx, ly) = self.layout.to_logical(x, y);
        (lx, ly - self.bar_h())
    }

    /// Device-pixel position of a layout position.
    pub fn to_device(&self, x: f32, y: f32) -> (i32, i32) {
        let (px, py) = self.layout.to_physical(x, y + self.bar_h());
        (px.round() as i32, py.round() as i32)
    }

    pub fn render(&mut self) {
        self.enter();
        // the Dashboard names the project that is open (never the built-in demo's name)
        if self.app.dashboard.project_name != self.app.studio.project_name {
            self.app.dashboard.project_name = self.app.studio.project_name.clone();
        }
        self.canvas.begin_frame(None);
        let bg = self.app.theme.palette().bg;
        self.canvas.clear(bg);
        if self.menu_bar {
            self.canvas.save();
            self.canvas.translate(0.0, TITLE_BAR_H);
            self.app.draw(&mut self.canvas, &self.fonts);
            self.canvas.restore();
            self.app.draw_menu_bar(&mut self.canvas, &self.fonts);
        } else {
            self.app.draw(&mut self.canvas, &self.fonts);
        }
        self.dirty = false;
    }

    /// Tells the menu what the window can do (Minimize / Maximize) and whether it is maximised; asked of the window system at
    /// most four times a second.
    fn sync_window_caps(&mut self) {
        if self
            .caps_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.caps_at = Some(Instant::now());
        let custom_titlebar = self
            .window
            .as_ref()
            .is_some_and(|w| w.custom_titlebar_active());
        let caps = match self.window.as_ref() {
            Some(w) if w.can_minimize_maximize() => yamaar_ui::app::WindowCaps {
                minimize: true,
                maximize: true,
                maximised: w.is_maximized(),
                minimize_available: !w.is_fullscreen(),
                custom_titlebar,
            },
            _ => yamaar_ui::app::WindowCaps {
                custom_titlebar,
                ..yamaar_ui::app::WindowCaps::default()
            },
        };
        if caps != self.app.window_caps {
            self.app.window_caps = caps;
            self.dirty = true;
        }
    }

    /// Renders one frame for a given physical size and scale and returns it (used while the OS runs its own resize loop).
    pub fn live_redraw(&mut self, pw: u32, ph: u32, scale: f32) -> Option<w::LiveFrame> {
        if (scale - self.dpi).abs() > 0.01 {
            self.set_dpi(scale);
        }
        if self.canvas.device_size() != (pw, ph) {
            self.resize_physical(pw, ph);
        }
        self.render();
        let (width, height) = self.canvas.device_size();
        Some(w::LiveFrame {
            pixels: self.canvas.pixels().to_vec(),
            width,
            height,
        })
    }

    pub fn present(&mut self) {
        let (pw, ph) = self.canvas.device_size();
        if let Some(win) = self.window.as_mut() {
            win.present(self.canvas.pixels(), pw, ph, None);
        }
    }

    pub fn save_png(&self, path: &str) -> std::io::Result<()> {
        std::fs::write(path, png::encode_pixmap(self.canvas.pixmap()))
    }

    /// Handles pending window events; returns `false` when the window should close.
    pub fn pump(&mut self, wait: Option<Duration>) -> bool {
        self.enter();
        self.sync_window_caps();
        let mut evs = std::mem::take(&mut self.events);
        evs.clear();
        if let Some(mut win) = self.window.take() {
            // The window is taken out so the live-resize callback (macOS edge drag) can borrow `self` to render a frame.
            let mut redraw = |pw: u32, ph: u32, scale: f32| self.live_redraw(pw, ph, scale);
            win.events_live(&mut evs, wait, &mut redraw);
            self.window = Some(win);
        }
        for e in &evs {
            match e {
                w::WindowEvent::CloseRequested => self.quit = true,
                w::WindowEvent::Resized { width, height } => {
                    self.resize_physical(*width, *height);
                }
                w::WindowEvent::ScaleChanged { scale } => self.set_dpi(*scale),
                w::WindowEvent::Expose => self.dirty = true,
                w::WindowEvent::MouseDown {
                    x,
                    y,
                    button: w::MouseButton::Left,
                    mods,
                } => {
                    self.app.shift = mods.shift;
                    self.app.alt = mods.alt;
                    self.app.ctrl = mods.ctrl || mods.meta;
                    self.pointer_down(*x, *y);
                }
                w::WindowEvent::MouseDown {
                    x,
                    y,
                    button: w::MouseButton::Right,
                    ..
                } => {
                    if !self.on_bar(*y) {
                        let (lx, ly) = self.to_logical(*x, *y);
                        // a hidden arrangement (Full editor) takes no right-click
                        if !self.app.arrangement_hidden_at(lx, ly) && self.app.context_click(lx, ly)
                        {
                            self.dirty = true;
                        }
                    }
                }
                w::WindowEvent::Text(ch) => {
                    if self.handle_text(*ch) {
                        self.dirty = true;
                    }
                }
                w::WindowEvent::Wheel { x, y, dx, dy } => {
                    let (lx, ly) = self.to_logical(*x, *y);
                    if self.app.render_modal() {
                        if self.app.wheel(lx, ly, *dx, *dy) {
                            self.dirty = true;
                        }
                        continue;
                    }
                    // a hidden arrangement (Full editor) takes no wheel turns; the Notes column still scrolls
                    if self.app.notes_wheel(lx, ly, *dy, &self.fonts)
                        || (!self.app.arrangement_hidden_at(lx, ly)
                            && self.app.wheel(lx, ly, *dx, *dy))
                    {
                        self.dirty = true;
                    }
                }
                w::WindowEvent::MouseMove { x, y } => {
                    self.pointer_move(*x, *y);
                }
                w::WindowEvent::MouseUp { x, y, .. } => {
                    self.pointer_up(*x, *y);
                }
                w::WindowEvent::MouseLeave => {
                    // the pointer left the window: no tooltip may stay behind
                    self.app.tip_leave();
                    self.dirty = true;
                }
                w::WindowEvent::KeyDown {
                    key: w::Key::F(11), ..
                } => {
                    // F11: full-screen on / off (macOS also has the native Ctrl-Cmd-F and the green button).
                    if let Some(win) = self.window.as_mut() {
                        let on = !win.is_fullscreen();
                        if let Err(e) = win.set_fullscreen(on) {
                            self.notice = Some(format!("full-screen: {e}"));
                        }
                    }
                }
                w::WindowEvent::KeyDown { key, mods } => {
                    if self.handle_key_down(key, mods) {
                        self.dirty = true;
                    }
                }
                w::WindowEvent::KeyUp {
                    key: w::Key::Char(c),
                    mods,
                } => {
                    if self
                        .app
                        .computer_key(*c, false, mods.ctrl || mods.meta, mods.alt)
                    {
                        self.dirty = true;
                    }
                    // a note ended: the key map lights change
                    self.dirty = true;
                }
                w::WindowEvent::Focus(false) => {
                    self.app.focus_lost();
                    self.dirty = true;
                }
                _ => {}
            }
        }
        self.events = evs;
        self.drive_floating_events();
        self.sync_floating();
        self.drive_menu();
        if self.quit && !self.flush_notes_now() {
            // the notes could not be written: the program stays open so nothing is lost silently
            self.quit = false;
            self.app.studio.notes.open = true;
            self.app.studio.notes.focused = true;
            self.notice = Some(format!(
                "The notes could not be saved: {}",
                self.app.studio.notes.error
            ));
        }
        self.sync_edits();
        self.save_if_requested();
        self.drive_notes();
        self.save_dashboard_prefs(); // a change made by a menu pick or a key is saved this frame, not at the next click
        self.drive_autosave();
        self.drive_devices();
        self.drive_render();
        self.drive_track_render();
        self.drive_dialogs();
        self.drive_engine();
        self.follow_streams(); // an input opened or closed in this frame is shown in this frame
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;
        if self.app.tick(dt) {
            self.dirty = true;
        }
        let main_drawn = self.dirty;
        if self.dirty {
            self.render();
            self.present();
        }
        if self.float.is_some() && (main_drawn || self.float_dirty) {
            self.render_floating();
        }
        if self.quit {
            self.autosave.finish(); // a clean quit: the recovery copies are not needed
        }
        !self.quit
    }

    pub fn run(&mut self) {
        self.render();
        self.present();
        loop {
            // 60 Hz while the transport runs, otherwise sleep until an event arrives
            let wait = if self.app.studio.header.playing
                || self.engine_playing
                || self.export_running()
                || self.track_render_running()
                || self.dialog_open()
            {
                16
            } else if crate::plugins::existing().is_some_and(|r| r.any_editor_open()) {
                50 // what is changed in a plug-in's own window shows here as well
            } else if crate::plugins::existing().is_some_and(|r| r.has_instances()) {
                500 // a plug-in that ends or hangs while nothing plays is noticed
            } else if self.devices.is_some() {
                1500 // wake up to notice devices that were plugged in or out
            } else {
                3_600_000
            };
            // a floating editor's window is polled between waits, so it must not sleep for long
            let wait = if self.float.is_some() {
                wait.min(50)
            } else {
                wait
            };
            let wait = if self.app.studio.panel.anim.is_some() {
                wait.min(16)
            } else {
                wait
            };
            // the covers of the Dashboard appear as soon as their files are read; its status page is read every second
            let wait = if self.summaries.reading() {
                wait.min(30)
            } else if self.app.screen == Screen::Dashboard {
                wait.min(1000)
            } else {
                wait
            };
            if !self.pump(Some(Duration::from_millis(wait))) {
                break;
            }
        }
    }
}

pub fn window_config() -> w::WindowConfig {
    w::WindowConfig {
        title: "YamAarStudio".into(),
        width: WINDOW_W as u32,
        // the workspace plus the menu bar row
        height: (WINDOW_H + TITLE_BAR_H) as u32,
        // no operating-system title bar where the back-end supports it (X11 today): the menu row carries the controls
        custom_titlebar: true,
        // Responsive layout (no aspect lock): the smallest window is 85 % of the smallest layout, below which the whole UI
        // shrinks uniformly as a last resort (see `yamaar_ui::viewport::UiLayout`).
        min_width: MIN_STUDIO_WINDOW.0,
        min_height: MIN_STUDIO_WINDOW.1 + TITLE_BAR_H as u32,
        // Responsive layout: no aspect lock. The window opens at the design size, or smaller if the screen is.
        aspect: None,
        fit_to_screen: true,
        ..w::WindowConfig::default()
    }
}

/// `--studio-selftest [out.png]`: real window + synthetic clicks. Returns the process exit code.
pub fn selftest(out: Option<&str>) -> i32 {
    let mut failed = 0;
    let mut check = |ok: bool, what: &str| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failed += 1;
        }
    };
    let mut sh = match StudioShell::with_window(&window_config()) {
        Ok(s) => s,
        Err(e) => {
            println!("studio selftest: cannot open a window ({e})");
            return 1;
        }
    };
    sh.render();
    sh.present();
    let settle = |sh: &mut StudioShell, ms: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            sh.pump(None);
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    let click = |sh: &mut StudioShell, x: f32, y: f32| -> bool {
        let (px, py) = sh.to_device(x, y);
        let win = sh.window.as_mut().unwrap();
        let ok = win
            .synthesize(w::Synthetic::MouseMove { x: px, y: py })
            .is_ok()
            && win
                .synthesize(w::Synthetic::MouseDown {
                    x: px,
                    y: py,
                    button: w::MouseButton::Left,
                })
                .is_ok()
            && win
                .synthesize(w::Synthetic::MouseUp {
                    x: px,
                    y: py,
                    button: w::MouseButton::Left,
                })
                .is_ok();
        settle(sh, 80);
        ok
    };
    settle(&mut sh, 200);
    // lower tab "Plugins" (index 3): x 599..689, y 556..586
    check(click(&mut sh, 640.0, 571.0), "click delivered");
    check(
        sh.app.studio.open_page == 3,
        "clicking the Plugins tab opens the Plugins page",
    );
    click(&mut sh, 370.0, 571.0);
    check(
        sh.app.studio.open_page == 0,
        "clicking the Mixer tab returns to the Mixer",
    );
    // the menu bar row: View opens its menu under the title, Beat Station shows that tab
    let view_x = yamaar_ui::lookandfeel::menu_title_rects(&sh.fonts)[2].x + 20.0;
    let (bx, by) = sh.layout.to_physical(view_x, TITLE_BAR_H * 0.5);
    {
        let win = sh.window.as_mut().unwrap();
        let _ = win.synthesize(w::Synthetic::MouseMove {
            x: bx as i32,
            y: by as i32,
        });
        let _ = win.synthesize(w::Synthetic::MouseDown {
            x: bx as i32,
            y: by as i32,
            button: w::MouseButton::Left,
        });
        let _ = win.synthesize(w::Synthetic::MouseUp {
            x: bx as i32,
            y: by as i32,
            button: w::MouseButton::Left,
        });
    }
    settle(&mut sh, 80);
    check(
        sh.app.open_menu_index() == Some(2),
        "pressing View in the menu bar opens the View menu",
    );
    if let Some(r) = sh
        .app
        .menu_entries()
        .iter()
        .find(|e| e.0 == "Beat Station")
        .map(|e| e.2)
    {
        click(&mut sh, r.x + r.w * 0.5, r.y + r.h * 0.5);
    }
    check(
        sh.app.studio.open_page == 5 && sh.app.open_menu_index().is_none(),
        "View > Beat Station shows the Beat Station tab and closes the menu",
    );
    click(&mut sh, 370.0, 571.0);
    click(&mut sh, 22.0, 52.0 + 6.0 + 7.0 * 38.0 + 17.0);
    check(
        sh.app.screen == Screen::Dashboard,
        "the rail's Dashboard button opens the Dashboard",
    );
    sh.render();
    if let Some(p) = out {
        let _ = sh.save_png(p);
    }
    click(&mut sh, 110.0, 878.0);
    check(
        sh.app.screen == Screen::Studio,
        "Back to Workspace returns to the Studio",
    );
    println!("{} failed", failed);
    if failed == 0 {
        0
    } else {
        1
    }
}

/// The window layer's key as a bindable chord (`None` for a key it could not name).
fn chord_of(key: &w::Key, mods: &w::Modifiers) -> Option<yamaar_ui::settings::Chord> {
    use yamaar_ui::settings::{Chord, KeyCode as K};
    let code = match key {
        w::Key::Char(c) => K::Char(*c),
        w::Key::Space => K::Space,
        w::Key::Home => K::Home,
        w::Key::End => K::End,
        w::Key::PageUp => K::PageUp,
        w::Key::PageDown => K::PageDown,
        w::Key::F(n) => K::F(*n),
        w::Key::Escape => K::Escape,
        w::Key::Tab => K::Tab,
        w::Key::Enter => K::Enter,
        w::Key::Delete => K::Delete,
        w::Key::Backspace => K::Backspace,
        w::Key::Left => K::Left,
        w::Key::Right => K::Right,
        w::Key::Up => K::Up,
        w::Key::Down => K::Down,
        w::Key::Unknown => return None,
    };
    Some(Chord::new(
        code,
        mods.ctrl || mods.meta,
        mods.shift,
        mods.alt,
    ))
}

/// Writes a project file; with `keep_backup` the file that is replaced is first copied to `<path>.bak`.
pub(crate) fn write_project_file(path: &str, text: &str, keep_backup: bool) -> std::io::Result<()> {
    use yamaar_project::store::write_atomic;
    let target = std::path::Path::new(path);
    // a newer-version project is never written by this build (see `project_guard`)
    crate::project_guard::check_write(text, target).map_err(std::io::Error::other)?;
    // the previous file becomes `<path>.bak` only while it still parses, so a broken file never replaces a good backup
    if keep_backup {
        if let Ok(old) = std::fs::read(target) {
            if yamaar_project::read_project_bytes(&old).is_ok() {
                write_atomic(std::path::Path::new(&format!("{path}.bak")), &old)
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
            }
        }
    }
    // temp file -> flush to disk -> rename over the target: a crash leaves the old file or the new one, never half of one
    write_atomic(target, text.as_bytes()).map_err(|e| std::io::Error::other(e.to_string()))
}
