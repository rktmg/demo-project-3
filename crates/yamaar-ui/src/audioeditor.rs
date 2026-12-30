//! Audio Editor tab of the lower zone (original `AudioEditorView`, `AudioEditor/AudioEditorLayout.h`, Aurora colours):
//! toolbar, wave area (`audiowave`: ruler with bars and hover time, waveform or spectral view, fades, markers), overview strip
//! and the inspector pages (`audiopages`). Input lives in `app/audio_edit.rs`; what needs the decoded audio (Normalize,
//! tempo detection, play / loop, the spectrum) is asked of the host (`AudioRequest`).
//! The geometry comes from `audiolayout` (the original's `AudioEditorLayout.h`): the toolbar folds at narrow widths and the
//! settings pages open as pop-overs where the column does not fit.

use crate::arrangement::AudioEdit;
use crate::audiolayout::{self, IRect, LItem, Layout};

use crate::controls::draw_text_button;
use crate::glyphs::{draw as draw_glyph, draw_icon_button, Glyph, IconButtonState, Look};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{self, Depth, Style, Surface};
use crate::navbar::thumb_colour;
use crate::palette::{radius, Palette};
use std::sync::Arc;
use yamaar_gfx::{Canvas, Color, Rect};

pub const TOOLBAR_H: f32 = 34.0;
pub const SCROLL_H: f32 = 12.0;
pub const INSPECTOR_W: f32 = 248.0;
pub const INSPECTOR_TABS_H: f32 = 26.0;
const PAGE_PAD: f32 = 8.0;
const ROW_H: f32 = 24.0;
const ROW_GAP: f32 = 6.0;

/// Decoded waveform of a clip's file: its length and `(min, max)` slices over the whole file.
#[derive(Clone, Debug)]
pub struct FileWave {
    pub duration: f64,
    pub peaks: Arc<Vec<(f32, f32)>>,
    pub sample_rate: u32,
    pub channels: usize,
    /// File name for the Info page.
    pub name: String,
    /// Loudest sample of the file (linear), for the Info page.
    pub peak: f32,
    /// Peaks of the first two channels (left, right) for the two-lane view; empty = only the mixed `peaks`.
    pub lanes: Vec<Arc<Vec<(f32, f32)>>>,
}

impl FileWave {
    pub fn new(duration: f64, peaks: Arc<Vec<(f32, f32)>>) -> Self {
        let peak = peaks
            .iter()
            .fold(0.0f32, |m, &(a, b)| m.max(a.abs()).max(b.abs()));
        FileWave {
            duration,
            peaks,
            sample_rate: 44100,
            channels: 2,
            name: String::new(),
            peak,
            lanes: Vec::new(),
        }
    }
}

/// The Spectral view's image data of what the clip plays: `rows` log-frequency rows (top = Nyquist) per column, each a
/// colour index 0..=255 (see [`spectrum_colour`]). Made by the host from the clip's processed audio.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    pub sample_rate: f64,
    pub hop: i32,
    pub columns: usize,
    pub rows: usize,
    /// `levels[column * rows + row]`
    pub levels: Vec<u8>,
}

pub const SPECTRAL_MIN_HZ: f64 = 30.0;
pub const SPECTRAL_RANGE_DB: f32 = 96.0;
pub const SPECTRAL_ROWS: usize = 192;

/// `aestyle::spectrumColour(t)`: piecewise-linear through the original's colour stops.
pub fn spectrum_colour(t: f32) -> Color {
    const STOPS: [(f32, u32); 6] = [
        (0.0, 0x101218),
        (0.30, 0x1b2a6b),
        (0.55, 0x6d48cc),
        (0.75, 0x3cc8e6),
        (0.90, 0xf2d58a),
        (1.0, 0xffffff),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t <= t1 {
            let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            let ch = |sh: u32| {
                let (a, b) = (((c0 >> sh) & 255) as f32, ((c1 >> sh) & 255) as f32);
                (a + (b - a) * f).round() as u32
            };
            return Color::argb(0xff00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0));
        }
    }
    Color::argb(0xffff_ffff)
}

/// `engine::fadeShape`: fade position 0..1 -> gain 0..1; `curve` in -1..1 (0 linear, > 0 slow start, < 0 fast start).
pub fn fade_shape(x: f64, curve: f64) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = if curve.is_finite() {
        curve.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let k = 1.0 + 3.0 * c.abs();
    let g = if c >= 0.0 {
        x.powf(k)
    } else {
        1.0 - (1.0 - x).powf(k)
    };
    g.clamp(0.0, 1.0) as f32
}

/// Horizontal view of the waveform: `pixelsPerSecond` and `scrollSeconds` of the original (`minPps` 2 .. `maxPps` 20000).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pps: f64,
    pub scroll: f64,
}

pub const MIN_PPS: f64 = 2.0;
pub const MAX_PPS: f64 = 20000.0;

impl Default for View {
    fn default() -> Self {
        View {
            pps: 100.0,
            scroll: 0.0,
        }
    }
}

impl View {
    /// `fitToWidth`: the whole audio across `width` pixels (at least 100).
    pub fn fit(len: f64, width: f32) -> View {
        let w = f64::from(width.max(100.0));
        View {
            pps: if len > 0.0 {
                (w / len).clamp(MIN_PPS, MAX_PPS)
            } else {
                100.0
            },
            scroll: 0.0,
        }
    }
    fn visible(&self, width: f32) -> f64 {
        f64::from(width.max(1.0)) / self.pps
    }
    /// `updateScrollRange`.
    pub fn clamp_scroll(&mut self, len: f64, width: f32) {
        let vis = self.visible(width);
        let total = len.max(vis);
        self.scroll = self.scroll.clamp(0.0, (total - vis * 0.5).max(0.0));
    }
    /// `setScroll`.
    pub fn set_scroll(&mut self, seconds: f64, len: f64, width: f32) {
        let vis = self.visible(width);
        self.scroll = seconds.clamp(0.0, (len - vis * 0.5).max(0.0));
    }
    /// `setZoom`: keeps the time `anchor` where it is on screen.
    pub fn set_zoom(&mut self, pps: f64, anchor: f64, len: f64, width: f32) {
        let old = self.pps;
        self.pps = pps.clamp(MIN_PPS, MAX_PPS);
        let anchor_x = (anchor - self.scroll) * old;
        self.scroll = anchor - anchor_x / self.pps;
        self.clamp_scroll(len, width);
    }
}

/// What the Audio Editor remembers between frames (lives in the studio state).
#[derive(Clone, Debug)]
pub struct AudioEd {
    /// Waveform of the clip with this project clip id (delivered by the host).
    pub wave: Option<(i64, FileWave)>,
    /// Why the waveform is not there (decoding failed / unsupported), for the hint.
    pub wave_note: String,
    /// The clip `wave_note` is about.
    pub note_clip: i64,
    /// Selection in seconds of playing time: a range, or a caret when both are equal.
    pub sel: Option<(f64, f64)>,
    /// Pieces of the last Copy / Cut (file seconds).
    pub clipboard: Vec<(f64, f64)>,
    pub focused: bool,
    pub view: View,
    /// Pieces of the clipboard come from the file with these peaks (paste only into clips of the same file).
    pub clipboard_file: Option<Arc<Vec<(f32, f32)>>>,
    pub inspector_tab: usize,
    pub inspector_shown: bool,
    /// Spectral instead of waveform view.
    pub spectral: bool,
    /// The spectrum of the clip's audio for the edit it was made for (the host makes it).
    pub spectrum: Option<SpectrumEntry>,
    /// The host is making a spectrum.
    pub spectrum_busy: bool,
    /// Selected warp marker.
    pub marker: Option<usize>,
    /// Pointer x over the wave area (zone-local), for the hover line and the ruler's time read-out.
    pub hover: Option<f32>,
    /// A fade handle / marker / slider being dragged.
    pub gesture: Option<Gesture>,
    /// The host is detecting the tempo.
    pub detecting: bool,
    /// The clip's audio playing from here: (from, to, position) in seconds of playing time.
    pub playing: Option<(f64, f64, f64)>,
    pub looping: bool,
    /// A value being typed into an inspector field.
    pub field: Option<FieldEdit>,
    pub pop: Option<Pop>,
    /// A smaller zone than the lower zone gives (an editor hosted in a window of its own; also how the narrow layouts are tried).
    pub zone_override: Option<(f32, f32)>,
    /// A clip the toolbar's "Reverse Selected Clip" asked to reverse before its waveform (and so its real duration) was
    /// known. Set by `StudioApp::reverse_selected`, applied and cleared by `StudioApp::set_audio_wave` once the wave
    /// arrives, even while the Audio Editor itself is not the open page.
    pub pending_reverse: Option<i64>,
}

/// A pop-over open over the Audio Editor (`CallOutBox`): the settings pages, the Trim actions, or the View menu. The number is
/// the zone-local x of the toolbar button it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pop {
    Settings(f32),
    Trim(f32),
    View(f32),
}

/// Text typed into an inspector value box (`fresh`: the first key replaces the old text).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldEdit {
    pub ctl: crate::audiopages::Ctl,
    pub text: String,
    pub fresh: bool,
}

/// A spectrum with the edit and tempo it belongs to.
#[derive(Clone, Debug)]
pub struct SpectrumEntry {
    pub clip: i64,
    pub edit: AudioEdit,
    pub bpm: f64,
    pub data: Arc<Spectrum>,
}

/// What a drag in the editor is changing; `value` is the value so far (committed as one undo step on release).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture {
    pub kind: GestureKind,
    pub value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureKind {
    FadeIn,
    FadeOut,
    /// Warp marker `i`; `value` = its new time (seconds of playing time).
    Marker(usize),
    Slider(crate::audiopages::Ctl),
}

impl Default for AudioEd {
    fn default() -> Self {
        Self {
            wave: None,
            wave_note: String::new(),
            note_clip: 0,
            sel: None,
            clipboard: Vec::new(),
            focused: false,
            view: View::default(),
            clipboard_file: None,
            inspector_tab: 1,
            inspector_shown: true,
            spectral: false,
            spectrum: None,
            spectrum_busy: false,
            marker: None,
            hover: None,
            gesture: None,
            detecting: false,
            playing: None,
            looping: false,
            field: None,
            pop: None,
            zone_override: None,
            pending_reverse: None,
        }
    }
}

/// `timeText` of the original.
pub fn time_text(s: f64) -> String {
    format!("{s:.3} s")
}

/// Everything the painter needs for one frame.
#[derive(Clone, Debug)]
pub struct AudioEditorState {
    pub clip_name: Option<String>,
    /// 0 Selection, 1 Processing, 2 Fades, 3 Tempo, 4 Markers, 5 Info.
    pub inspector_tab: usize,
    pub inspector_shown: bool,
    /// The pieces the clip plays (its own edit, or the whole played part of the file).
    pub edit: Option<AudioEdit>,
    pub wave: Option<FileWave>,
    pub wave_note: String,
    pub sel: Option<(f64, f64)>,
    pub view: View,
    pub can_paste: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub bpm: f64,
    /// Beats per bar.
    pub sig: i64,
    pub spectral: bool,
    pub spectrum: Option<Arc<Spectrum>>,
    pub spectrum_busy: bool,
    pub marker: Option<usize>,
    pub hover: Option<f32>,
    pub gesture: Option<Gesture>,
    pub detecting: bool,
    pub playing: Option<(f64, f64, f64)>,
    pub looping: bool,
    pub field: Option<FieldEdit>,
    pub pop: Option<Pop>,
    /// Size of the editor zone (the layout depends on it).
    pub zone: (f32, f32),
    /// The arrangement playhead inside the clip, in seconds of playing time, and whether the transport runs.
    pub arrange_playhead: Option<(f64, bool)>,
    /// The toolbar has the clip's Mixer Insert selector; its value and the text being typed into it.
    pub insert_slot: bool,
    pub insert_value: i64,
    pub insert_editing: Option<String>,
}

impl Default for AudioEditorState {
    fn default() -> Self {
        Self {
            clip_name: None,
            inspector_tab: 1,
            inspector_shown: true,
            edit: None,
            wave: None,
            wave_note: String::new(),
            sel: None,
            view: View::default(),
            can_paste: false,
            can_undo: false,
            can_redo: false,
            bpm: 120.0,
            sig: 4,
            spectral: false,
            spectrum: None,
            spectrum_busy: false,
            marker: None,
            hover: None,
            gesture: None,
            detecting: false,
            playing: None,
            looping: false,
            field: None,
            pop: None,
            zone: (1057.0, 290.0),
            arrange_playhead: None,
            insert_slot: false,
            insert_value: 0,
            insert_editing: None,
        }
    }
}

/// Where the settings pages are: in the column beside the waveform, or in a pop-over below their toolbar menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    /// Zone-local x of the left edge of the pages.
    pub x0: f32,
    pub popover: bool,
}

impl Host {
    /// The "zone width" the page functions of `audiopages` expect: they put the pages at `w - INSPECTOR_W`.
    pub fn page_w(&self) -> f32 {
        self.x0 + INSPECTOR_W
    }
}

/// Width of the Trim pop-over and of the View menu.
pub const TRIM_POP_W: f32 = 280.0;
pub const TRIM_POP_H: f32 = 70.0;
pub const VIEW_MENU_W: f32 = 176.0;
pub const VIEW_ROW_H: f32 = 24.0;
/// Height of a settings pop-over: the tab strip and the tallest page.
pub const SETTINGS_POP_H: f32 = INSPECTOR_TABS_H + audiolayout::TALLEST_PAGE_H as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewItem {
    ZoomIn,
    ZoomOut,
    Whole,
    Waveform,
    Spectral,
}

impl AudioEditorState {
    /// The layout of the editor zone (`aelayout::compute`).
    pub fn layout(&self) -> Layout {
        audiolayout::compute_with(
            self.zone.0 as i32,
            self.zone.1 as i32,
            self.inspector_shown,
            self.insert_slot,
        )
    }

    /// Where the settings pages are right now (`None` = not shown).
    pub fn host(&self) -> Option<Host> {
        let w = self.zone.0;
        if self.layout().inspector_column {
            return Some(Host {
                x0: w - INSPECTOR_W,
                popover: false,
            });
        }
        match self.pop {
            Some(Pop::Settings(a)) => Some(Host {
                x0: (a - INSPECTOR_W * 0.5).clamp(0.0, (w - INSPECTOR_W).max(0.0)),
                popover: true,
            }),
            _ => None,
        }
    }

    /// The rectangle of the open pop-over (zone-local), below the toolbar.
    /// The Insert selector of the toolbar (zone-local), when it is shown and the size has room.
    pub fn insert_rect(&self) -> Option<Rect> {
        let l = self.layout();
        (self.insert_slot && l.shown(LItem::InsertSel)).then(|| fr(l.item(LItem::InsertSel)))
    }

    pub fn pop_rect(&self) -> Option<Rect> {
        let w = self.zone.0;
        let clamp = |a: f32, pw: f32| (a - pw * 0.5).clamp(0.0, (w - pw).max(0.0));
        match self.pop? {
            Pop::Settings(_) => {
                let h = self.host()?;
                h.popover
                    .then(|| Rect::new(h.x0, TOOLBAR_H, INSPECTOR_W, SETTINGS_POP_H))
            }
            Pop::Trim(a) => Some(Rect::new(
                clamp(a, TRIM_POP_W),
                TOOLBAR_H,
                TRIM_POP_W,
                TRIM_POP_H,
            )),
            Pop::View(a) => Some(Rect::new(
                (a - VIEW_MENU_W * 0.5).clamp(0.0, (w - VIEW_MENU_W).max(0.0)),
                TOOLBAR_H,
                VIEW_MENU_W,
                VIEW_ROW_H * 5.0 + 10.0,
            )),
        }
    }

    /// The four buttons of the Trim pop-over, in the original's order: Trim Start, Trim End, Trim to Selection, New Clip.
    pub fn trim_buttons(&self) -> Option<[Rect; 4]> {
        let Pop::Trim(_) = self.pop? else {
            return None;
        };
        let r = self.pop_rect()?;
        let (pad, row, gap) = (PAGE_PAD, ROW_H, ROW_GAP);
        let half = (r.w - 2.0 * pad - gap) / 2.0;
        let (x0, y0) = (r.x + pad, r.y + pad);
        Some([
            Rect::new(x0, y0, half, row),
            Rect::new(x0 + half + gap, y0, half, row),
            Rect::new(x0, y0 + row + gap, half, row),
            Rect::new(x0 + half + gap, y0 + row + gap, half, row),
        ])
    }

    /// The rows of the View menu.
    pub fn view_items(&self) -> Vec<(ViewItem, Rect)> {
        let Some(r) = self
            .pop_rect()
            .filter(|_| matches!(self.pop, Some(Pop::View(_))))
        else {
            return Vec::new();
        };
        [
            ViewItem::ZoomIn,
            ViewItem::ZoomOut,
            ViewItem::Whole,
            ViewItem::Waveform,
            ViewItem::Spectral,
        ]
        .iter()
        .enumerate()
        .map(|(i, it)| {
            // a separator sits between "Show the whole clip" and the two views
            let extra = if i >= 3 { 4.0 } else { 0.0 };
            (
                *it,
                Rect::new(
                    r.x + 2.0,
                    r.y + 3.0 + i as f32 * VIEW_ROW_H + extra,
                    r.w - 4.0,
                    VIEW_ROW_H,
                ),
            )
        })
        .collect()
    }

    fn editable(&self) -> bool {
        self.ready()
    }
    /// An audio clip with its waveform is shown (gain, fades, tempo ... can be changed, also on tempo-synced clips).
    pub fn ready(&self) -> bool {
        self.edit.is_some() && self.wave.is_some()
    }
    /// Length of what the clip plays at the project tempo (the time axis).
    pub fn len(&self) -> f64 {
        self.edit
            .as_ref()
            .map_or(0.0, |e| e.output_length(self.bpm))
    }
    pub fn has_range(&self) -> bool {
        self.sel.is_some_and(|(a, b)| b - a > 1.0e-6)
    }
}

/// Toolbar commands (indices of the left group).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Knife,
    Trim,
    Fades,
    Process,
    Tempo,
    /// The folded settings menu (the three menus above in one).
    Edit,
    Play,
    Loop,
}

pub const RULER_H: f32 = 18.0;
pub const MARKER_H: f32 = 14.0;
pub const FADE_HANDLE: f32 = 10.0;

fn fr(r: IRect) -> Rect {
    Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// The layout of a zone of this size (`aelayout::compute`); `inspector` = the settings column is wanted.
pub fn lay(w: f32, h: f32, inspector: bool) -> Layout {
    audiolayout::compute(w as i32, h as i32, inspector)
}

/// The wave area of a zone of this size (zone-local).
pub fn wave_rect(w: f32, h: f32, inspector: bool) -> Rect {
    fr(lay(w, h, inspector).wave)
}

/// Height of the ruler of this wave area (the Minimum size class has a lower one; its toolbar is 30 px, others 34).
pub fn ruler_h(wave: Rect) -> f32 {
    if wave.y < 32.0 {
        14.0
    } else {
        RULER_H
    }
}

/// Height of the marker strip (none in the Minimum size class: the handles sit at the bottom of the lanes).
pub fn marker_h(wave: Rect) -> f32 {
    if wave.y < 32.0 {
        0.0
    } else {
        MARKER_H
    }
}

/// Where the waveform itself is drawn inside the wave area (below the ruler).
pub fn wave_inner(wave: Rect) -> Rect {
    let (r, m) = (ruler_h(wave), marker_h(wave));
    Rect::new(wave.x, wave.y + r, wave.w, (wave.h - r - m).max(1.0))
}

/// The overview strip under the wave area (zone-local).
pub fn overview_rect(w: f32, h: f32, inspector: bool) -> Rect {
    fr(lay(w, h, inspector).scroll_bar)
}

/// `xToTime` (clamped to the audio) for a zone-local x.
pub fn time_at(inner: Rect, v: View, len: f64, x: f32) -> f64 {
    (v.scroll + f64::from(x - inner.x) / v.pps).clamp(0.0, len)
}

/// `timeToX`.
pub fn x_at(inner: Rect, v: View, t: f64) -> f32 {
    inner.x + ((t - v.scroll) * v.pps) as f32
}

/// Zone-local rectangles of the view buttons that are shown at this size: zoom out / in, Fit, the Waveform / Spectral switch,
/// the View menu (when the zoom buttons are folded away) and the settings-column toggle.
pub fn zoom_rects(st: &AudioEditorState) -> Vec<(ViewCmd, Rect)> {
    let l = st.layout();
    [
        (ViewCmd::ZoomOut, LItem::ZoomOut),
        (ViewCmd::ZoomIn, LItem::ZoomIn),
        (ViewCmd::Fit, LItem::Fit),
        (ViewCmd::Spectral, LItem::ViewToggle),
        (ViewCmd::Menu, LItem::ZoomMenu),
        (ViewCmd::Inspector, LItem::InspectorToggle),
    ]
    .into_iter()
    .filter(|(_, it)| l.shown(*it))
    .map(|(c, it)| (c, fr(l.item(it))))
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewCmd {
    ZoomOut,
    ZoomIn,
    Fit,
    /// Waveform / Spectral view.
    Spectral,
    /// The View menu (zoom and Waveform / Spectral), shown when the zoom buttons are folded away.
    Menu,
    /// Shows / hides the settings column.
    Inspector,
}

/// The toolbar buttons with their slot in the layout and their look; `en` = enabled.
fn left_items(st: &AudioEditorState) -> Vec<(Tool, LItem, Item)> {
    let ed = st.editable();
    let range = ed && st.has_range();
    let l = st.layout();
    let names = l.menu_names;
    // a settings menu is lit while its page shows in the column
    let page = |pages: &[usize]| l.inspector_column && pages.contains(&st.inspector_tab);
    let menu = |g, n, on, en| Item::Menu(g, n, on, en, names);
    vec![
        (
            Tool::Undo,
            LItem::Undo,
            Item::Icon(Glyph::Undo, st.can_undo),
        ),
        (
            Tool::Redo,
            LItem::Redo,
            Item::Icon(Glyph::Redo, st.can_redo),
        ),
        (Tool::Cut, LItem::Cut, Item::Icon(Glyph::Cut, range)),
        (Tool::Copy, LItem::Copy, Item::Icon(Glyph::Copy, range)),
        (
            Tool::Paste,
            LItem::Paste,
            Item::Icon(Glyph::Paste, ed && st.can_paste),
        ),
        (Tool::Delete, LItem::Delete, Item::Icon(Glyph::Trash, range)),
        (
            Tool::Knife,
            LItem::Split,
            Item::Icon(
                Glyph::Knife,
                st.ready()
                    && st
                        .sel
                        .is_some_and(|s| s.0 > 0.001 && s.0 < st.len() - 0.001),
            ),
        ),
        (
            Tool::Trim,
            LItem::TrimMenu,
            menu(
                Glyph::Range,
                "Trim",
                matches!(st.pop, Some(Pop::Trim(_))),
                st.ready(),
            ),
        ),
        (
            Tool::Fades,
            LItem::FadesMenu,
            menu(Glyph::Fade, "Fades", page(&[2]), st.ready()),
        ),
        (
            Tool::Process,
            LItem::ProcessMenu,
            menu(Glyph::Gain, "Process", page(&[1]), st.ready()),
        ),
        (
            Tool::Tempo,
            LItem::TempoMenu,
            menu(Glyph::Metronome, "Tempo", page(&[3, 4]), st.ready()),
        ),
        (
            Tool::Edit,
            LItem::EditMenu,
            Item::Menu(Glyph::Settings, "Edit", false, st.ready(), true),
        ),
        (
            Tool::Play,
            LItem::Play,
            Item::Toggle(Glyph::Play, st.ready(), st.playing.is_some()),
        ),
        (
            Tool::Loop,
            LItem::Loop,
            Item::Toggle(Glyph::Loop, st.ready(), st.looping),
        ),
    ]
}

/// Zone-local rectangles of the left toolbar buttons that are shown (same layout the painter uses).
pub fn audio_editor_state_rects(st: &AudioEditorState) -> Vec<(Tool, Rect)> {
    let l = st.layout();
    left_items(st)
        .into_iter()
        .filter(|(_, it, _)| l.shown(*it))
        .map(|(t, it, _)| (t, fr(l.item(it))))
        .collect()
}

/// The Reverse button of the Processing page (zone-local).
pub fn reverse_button(w: f32) -> Rect {
    let ix = w - INSPECTOR_W;
    let half = ((INSPECTOR_W - 2.0 * PAGE_PAD) - ROW_GAP) / 2.0;
    let y = TOOLBAR_H + INSPECTOR_TABS_H + PAGE_PAD + 2.0 * (ROW_H + ROW_GAP);
    Rect::new(ix + PAGE_PAD + half + ROW_GAP, y, half, ROW_H)
}

/// The six inspector tab buttons (zone-local).
pub fn inspector_tab_rect(w: f32, i: usize) -> Rect {
    let tw = INSPECTOR_W / 6.0;
    Rect::new(
        w - INSPECTOR_W + i as f32 * tw,
        TOOLBAR_H,
        tw,
        INSPECTOR_TABS_H - 1.0,
    )
}

/// `area` = the editor zone below the tab strip.
pub fn draw_audio_editor(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &AudioEditorState,
) {
    draw_audio_editor_ex(c, p, f, area, st, None);
}

/// `draw_audio_editor` with the pointer's window-space position, for hover feedback on the toolbar, the inspector
/// tabs and the pop-over's buttons.
pub fn draw_audio_editor_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &AudioEditorState,
    hover_pos: Option<(f32, f32)>,
) {
    // the layout follows the area that is drawn into
    let owned;
    let st = if st.zone == (area.w, area.h) {
        st
    } else {
        owned = AudioEditorState {
            zone: (area.w, area.h),
            ..st.clone()
        };
        &owned
    };
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, 0.0, area.w, area.h));
    let (w, h) = (area.w, area.h);
    let l = st.layout();
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.panel);
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let local_hover = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    draw_toolbar(c, p, f, w, st, local_hover);
    // wave area (sunken) with its hint and the scroll bar below
    let wave = fr(l.wave);
    c.fill_rect(wave, p.panel_sunken);
    match (&st.clip_name, &st.edit, &st.wave) {
        (None, _, _) => draw_text(
            c,
            &f.regular,
            "Double-click an audio clip in the arrangement to edit it here.",
            wave,
            13.0,
            Justify::Centre,
            p.text_dim,
        ),
        (Some(_), Some(e), Some(fw)) => crate::audiowave::draw_wave_area(c, p, f, wave, st, e, fw),
        (Some(_), _, _) => draw_text(
            c,
            &f.regular,
            if st.wave_note.is_empty() {
                "Decoding the audio\u{2026}"
            } else {
                &st.wave_note
            },
            wave,
            13.0,
            Justify::Centre,
            p.text_dim,
        ),
    }
    let sb = fr(l.scroll_bar);
    draw_overview(
        c,
        p,
        sb,
        st.edit.as_ref().zip(st.wave.as_ref()),
        st.sel,
        st.view,
        st.bpm,
    );
    let _ = thumb_colour;
    if l.inspector_column {
        draw_inspector(c, p, f, fr(l.inspector), st, local_hover);
    }
    draw_pop(c, p, f, st, local_hover);
    c.restore();
}

/// The overview strip: the whole clip in miniature, the selection, the caret and the part in view framed.
fn draw_overview(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    e: Option<(&AudioEdit, &FileWave)>,
    sel: Option<(f64, f64)>,
    v: View,
    bpm: f64,
) {
    c.fill_rect(r, p.panel_sunken);
    c.fill_rect(Rect::new(r.x, r.y, r.w, 1.0), p.line());
    let Some((e, fw)) = e else {
        return;
    };
    let len = e.output_length(bpm);
    let visible = f64::from(r.w.max(1.0)) / v.pps;
    let total = len.max(visible);
    if total <= 0.0 || fw.peaks.is_empty() || fw.duration <= 0.0 {
        return;
    }
    let to_x = |t: f64| r.x + (t / total) as f32 * r.w;
    let (mid, h) = (r.y + r.h * 0.5 + 0.5, r.h);
    let n = fw.peaks.len();
    for px in 0..to_x(len).floor().max(0.0) as usize {
        let (t0, t1) = (
            px as f64 / f64::from(r.w) * total,
            (px + 1) as f64 / f64::from(r.w) * total,
        );
        let (f0, f1) = (
            e.file_at(e.assembled_at(t0, bpm)),
            e.file_at(e.assembled_at(t1.min(len), bpm)),
        );
        let (f0, f1) = (f0.min(f1), f0.max(f1));
        let s0 = ((f0 / fw.duration) * n as f64)
            .floor()
            .clamp(0.0, (n - 1) as f64) as usize;
        let s1 = ((f1 / fw.duration) * n as f64)
            .ceil()
            .clamp((s0 + 1) as f64, n as f64) as usize;
        let m = fw.peaks[s0..s1]
            .iter()
            .fold(0.0f32, |m, &(a, b)| m.max(a.abs()).max(b.abs()));
        let a = m.min(1.0) * (h - 3.0) * 0.5;
        c.fill_rect(
            Rect::new(r.x + px as f32, mid - a, 1.0, (2.0 * a).max(1.0)),
            p.accent.with_alpha_f(0.5),
        );
    }
    if let Some((a, b)) = sel {
        if b - a > 1.0e-6 {
            c.fill_rect(
                Rect::new(to_x(a), r.y + 1.0, (to_x(b) - to_x(a)).max(1.0), h - 1.0),
                p.accent.with_alpha_f(0.3),
            );
        } else {
            c.fill_rect(
                Rect::new(to_x(a), r.y + 1.0, 1.0, h - 1.0),
                p.text.with_alpha_f(0.8),
            );
        }
    }
    let view = Rect::new(
        to_x(v.scroll),
        r.y + 1.0,
        (to_x(v.scroll + visible) - to_x(v.scroll)).max(6.0),
        h - 1.5,
    );
    c.fill_rect(view, p.text.with_alpha_f(0.08));
    c.stroke_rounded_rect(view, radius::TINY, 1.0, p.accent.with_alpha_f(0.8));
}

#[derive(Clone, Copy)]
enum Item {
    Icon(Glyph, bool),
    Toggle(Glyph, bool, bool),
    /// glyph, name, lit, enabled, show the name
    Menu(Glyph, &'static str, bool, bool, bool),
    Text(&'static str),
}

fn draw_toolbar(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    st: &AudioEditorState,
    hover_pos: Option<(f32, f32)>,
) {
    let l = st.layout();
    let th = l.toolbar.h as f32;
    c.fill_rect(Rect::new(0.0, 0.0, w, th), p.panel);
    c.fill_rect(Rect::new(0.0, th - 1.0, w, 1.0), p.line());
    if l.shown(LItem::ClipLabel) {
        let r = fr(l.item(LItem::ClipLabel));
        draw_text(
            c,
            &f.regular,
            st.clip_name.as_deref().unwrap_or("No audio clip"),
            Rect::new(r.x + 5.0, 0.0, r.w - 10.0, th),
            12.5,
            Justify::Left,
            p.accent,
        );
    }
    for (_, it, item) in left_items(st) {
        if l.shown(it) {
            draw_item(c, p, f, fr(l.item(it)), item, hover_pos);
        }
    }
    if let Some(r) = st.insert_rect() {
        crate::insert_selector::draw_selector(
            c,
            p,
            f,
            r,
            st.insert_value,
            st.insert_editing.as_deref(),
            st.clip_name.is_some(),
        );
    }
    // the right side: Waveform / Spectral, zoom, Fit, the settings column
    let wave_on = st.wave.is_some() && st.edit.is_some();
    let col_on = l.inspector_column;
    for (it, item) in [
        (
            LItem::ViewToggle,
            Item::Toggle(Glyph::Spectrum, wave_on, st.spectral),
        ),
        (LItem::ZoomOut, Item::Text("\u{2212}")),
        (LItem::ZoomIn, Item::Text("+")),
        (
            LItem::ZoomMenu,
            Item::Menu(
                Glyph::Search,
                "View",
                matches!(st.pop, Some(Pop::View(_))),
                wave_on,
                false,
            ),
        ),
        (LItem::Fit, Item::Icon(Glyph::Fit, wave_on)),
        (
            LItem::InspectorToggle,
            Item::Toggle(Glyph::Inspector, true, col_on),
        ),
    ] {
        if !l.shown(it) {
            continue;
        }
        let r = fr(l.item(it));
        match item {
            Item::Text(t) => draw_text(
                c,
                &f.bold,
                t,
                r,
                15.0,
                Justify::Centre,
                p.text_dim.with_alpha_f(if wave_on { 1.0 } else { 0.5 }),
            ),
            other => draw_item(c, p, f, r, other, hover_pos),
        }
    }
    // thin dividers between the toolbar groups
    for it in [
        LItem::Cut,
        LItem::Split,
        LItem::FadesMenu,
        LItem::EditMenu,
        LItem::Play,
    ] {
        if l.shown(it) {
            let r = l.item(it);
            let off = if l.fold_level < 4 { 5 } else { 2 };
            c.fill_rect(
                Rect::new((r.x - off) as f32, (r.y + 5) as f32, 1.0, (r.h - 10) as f32),
                p.line(),
            );
        }
    }
}

fn draw_item(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    it: Item,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::glyphs::point_hovers;
    match it {
        Item::Icon(g, en) => draw_icon_button(
            c,
            p,
            b,
            g,
            IconButtonState {
                enabled: en,
                flat: true,
                hover: point_hovers(hover_pos, b, en),
                ..Default::default()
            },
        ),
        Item::Toggle(g, en, on) => draw_icon_button(
            c,
            p,
            b,
            g,
            IconButtonState {
                on,
                enabled: en,
                flat: true,
                on_hue: if on { Some(p.accent) } else { None },
                hover: point_hovers(hover_pos, b, en),
                ..Default::default()
            },
        ),
        Item::Menu(g, name, on, en, names) => {
            if on {
                material::draw_surface(
                    c,
                    p,
                    b,
                    Style {
                        selected: true,
                        enabled: en,
                    },
                    Depth::for_size(b.h),
                    Surface {
                        hover: point_hovers(hover_pos, b, en),
                        pressed: false,
                        flat: false,
                        hue: Some(p.accent),
                        corner: None,
                    },
                );
            }
            let r = b.inflate(-1.0);
            let inner = Rect::new(r.x + 4.0, r.y, r.w - 8.0, r.h);
            let s = inner.h.min(22.0);
            let gs = s.min(14.0).max(s * 0.74);
            let ga = Rect::new(
                inner.x + (s - gs) * 0.5,
                inner.y + (inner.h - gs) * 0.5,
                gs,
                gs,
            );
            draw_glyph(
                c,
                p,
                g,
                ga,
                Look {
                    style: Style {
                        selected: false,
                        enabled: en,
                    },
                    hue: None,
                    mono: None,
                    depth: Depth::for_size(b.h).glyph_depth * 0.4,
                },
            );
            let a = Rect::new(inner.x + inner.w - 9.0, inner.y, 9.0, inner.h);
            let (cx, cy) = (a.x + a.w * 0.5, a.y + a.h * 0.5);
            c.fill_polygon(
                &[
                    (a.x + 1.0, cy - 2.0),
                    (a.x + a.w - 1.0, cy - 2.0),
                    (cx, cy + 2.5),
                ],
                p.text_dim,
            );
            if names {
                draw_text(
                    c,
                    &f.bold,
                    name,
                    Rect::new(inner.x + s + 3.0, inner.y, inner.w - s - 12.0, inner.h),
                    11.0,
                    Justify::Left,
                    p.text_dim.with_alpha_f(0.5),
                );
            }
        }
        Item::Text(_) => {}
    }
}

fn draw_inspector(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    st: &AudioEditorState,
    hover_pos: Option<(f32, f32)>,
) {
    // the canvas is translated by `r`'s origin below, so the hover test needs the same point in that local space
    let hover_pos = hover_pos.map(|(x, y)| (x - r.x, y - r.y));
    c.save();
    c.translate(r.x, r.y);
    c.fill_rect(Rect::new(0.0, 0.0, r.w, r.h), p.panel);
    // tab strip
    c.fill_rect(Rect::new(0.0, 0.0, r.w, INSPECTOR_TABS_H), p.panel_sunken);
    c.fill_rect(Rect::new(0.0, INSPECTOR_TABS_H - 1.0, r.w, 1.0), p.line());
    c.fill_rect(Rect::new(0.0, 0.0, 1.0, r.h), p.line());
    let tabs: [(Glyph, Color); 6] = [
        (Glyph::Range, p.accent),
        (Glyph::Gain, p.accent),
        (Glyph::Fade, p.accent),
        (Glyph::Metronome, p.accent),
        (Glyph::Marker, p.warn),
        (Glyph::Info, p.text),
    ];
    let tw = r.w / 6.0;
    for (i, (g, tint)) in tabs.iter().enumerate() {
        let tb = Rect::new(i as f32 * tw, 0.0, tw, INSPECTOR_TABS_H - 1.0);
        let on = i == st.inspector_tab;
        let hover = crate::glyphs::point_hovers(hover_pos, tb, true);
        if on {
            material::draw_surface(
                c,
                p,
                tb.inflate(-2.0),
                Style {
                    selected: true,
                    enabled: true,
                },
                Depth::for_size(tb.h),
                Surface {
                    hover,
                    pressed: false,
                    flat: false,
                    hue: Some(*tint),
                    corner: None,
                },
            );
        } else if hover {
            // not selected: no plate is drawn at all (see below), so a bare hover wash is the only feedback
            c.fill_rounded_rect(tb.inflate(-2.0), radius::CONTROL, p.text.with_alpha_f(0.07));
        }
        let cen = tb.center();
        draw_glyph(
            c,
            p,
            *g,
            Rect::new(cen.x - 8.0, cen.y - 8.0, 16.0, 16.0),
            Look {
                style: Style {
                    selected: on,
                    enabled: true,
                },
                hue: if on { Some(*tint) } else { None },
                mono: None,
                depth: 0.5,
            },
        );
    }
    crate::audiopages::draw_page(c, p, f, r.x + r.w, st.inspector_tab, st, hover_pos);
    c.restore();
}

/// The open pop-over, drawn over the editor (the original's `CallOutBox`).
fn draw_pop(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &AudioEditorState,
    hover_pos: Option<(f32, f32)>,
) {
    let (Some(pop), Some(r)) = (st.pop, st.pop_rect()) else {
        return;
    };
    // a soft shadow, then the panel and its outline
    for i in 1..=3 {
        let g = i as f32 * 1.5;
        c.fill_rect(
            Rect::new(r.x - g, r.y, r.w + 2.0 * g, r.h + g + 1.0),
            Color::argb(0x10000000),
        );
    }
    c.fill_rect(r, p.panel);
    match pop {
        Pop::Settings(_) => draw_inspector(c, p, f, r, st, hover_pos),
        Pop::Trim(_) => {
            let ready = st.ready();
            let range = ready && st.has_range();
            if let Some(b) = st.trim_buttons() {
                let items = [
                    ("Trim Start", ready),
                    ("Trim End", ready),
                    ("Trim to Selection", range),
                    ("New Clip", range),
                ];
                for (rect, (label, en)) in b.iter().zip(items) {
                    draw_text_button(
                        c,
                        p,
                        f,
                        *rect,
                        label,
                        false,
                        p.accent,
                        crate::glyphs::point_hovers(hover_pos, *rect, en),
                        false,
                        en,
                    );
                }
            }
        }
        Pop::View(_) => {
            // the original's "View" menu is a real PopupMenu (`AudioEditorView.cpp`'s `showMenuAsync`), drawn
            // by the framework's default `LookAndFeel_V4::drawPopupMenuItem` (only `drawPopupMenuBackground` is overridden),
            // which highlights the row under the pointer; this list reproduces that with the same accent wash the
            // real popup system (`app/arr.rs`'s `draw_popup`) uses for its own rows.
            for (it, row) in st.view_items() {
                let (label, checked) = match it {
                    ViewItem::ZoomIn => ("Zoom in", None),
                    ViewItem::ZoomOut => ("Zoom out", None),
                    ViewItem::Whole => ("Show the whole clip", None),
                    ViewItem::Waveform => ("Waveform", Some(!st.spectral)),
                    ViewItem::Spectral => ("Spectral", Some(st.spectral)),
                };
                if it == ViewItem::Waveform {
                    c.fill_rect(Rect::new(r.x + 6.0, row.y - 3.0, r.w - 12.0, 1.0), p.line());
                }
                if crate::glyphs::point_hovers(hover_pos, row, true) {
                    c.fill_rect(row, p.accent.with_alpha_f(0.35));
                }
                if checked == Some(true) {
                    c.fill_rect(Rect::new(row.x + 8.0, row.y + 10.0, 5.0, 5.0), p.accent);
                }
                draw_text(
                    c,
                    &f.regular,
                    label,
                    Rect::new(row.x + 22.0, row.y, row.w - 24.0, row.h),
                    12.5,
                    Justify::Left,
                    p.text,
                );
            }
        }
    }
    c.fill_rect(Rect::new(r.x, r.y + r.h - 1.0, r.w, 1.0), p.line());
    c.fill_rect(Rect::new(r.x, r.y, 1.0, r.h), p.line());
    c.fill_rect(Rect::new(r.x + r.w - 1.0, r.y, 1.0, r.h), p.line());
}
