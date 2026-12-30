//! MIDI Editor tab of the lower zone (original `PianoRollView`, `PianoRoll/PianoRollLayout.h`, `ControllerLane.h`,
//! Aurora colours). Layout rules follow `prlayout::compute` for the default 1155 x 290 zone (toolbar 34, properties 30,
//! ruler 20, grid, lane header 22, lane 64, scroll bars 12).
//! STATUS: static painter. Toolbar shows names / combos only (its icon glyphs are NOT drawn yet), no folding for narrow
//! widths, no key / scale lighting, no ghost notes, no controller lanes other than the Velocity lane, no input. The
//! keyboard names use the regular UI font (the original uses a monospaced face).

use crate::controls::draw_combo;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::navbar::thumb_colour;
use crate::palette::{radius, Palette};
use crate::timeline::{draw_ruler, RulerView};
use yamaar_gfx::{Canvas, Color, Point, Rect};

pub const TOOLBAR_H: f32 = 34.0;
pub const PROPS_H: f32 = 30.0;
pub const RULER_H: f32 = 20.0;
pub const LANE_HEADER_H: f32 = 22.0;
pub const LANE_H: f32 = 64.0;
pub const SCROLL_H: f32 = 12.0;
pub const KEYBOARD_W: f32 = 72.0;
pub const KEY_H: f32 = 14.0;

#[derive(Clone, Copy, Debug)]
pub struct EdNote {
    pub pitch: i32,
    pub start: f64,
    pub length: f64,
    pub velocity: i32,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct PianoRollState {
    pub notes: Vec<EdNote>,
    pub key_name: String,
    pub ppb: f64,
    /// Highest pitch shown at the top of the grid.
    pub top_pitch: i32,
    pub playhead: f64,
    pub grid_label: String,
    pub insert_label: String,
    pub clip_len: f64,
    /// Pixels the first visible row is scrolled up (the original's scroll position is not a row multiple).
    pub scroll_off: f32,
    pub tool: usize,
    /// Rubber band of the Select tool (zone coordinates).
    pub marquee: Option<Rect>,
    /// The velocity / controller lane below the grid.
    pub lane: crate::pianoroll_lane::LaneState,
    /// Pixels the grid is scrolled to the right (`scrollX`).
    pub scroll_x: f32,
    /// Length the horizontal scroll bar covers (beats): the clip's length.
    pub content_beats: f64,
    /// The key in force (`None` = "No key": chromatic), written with flats when `flats`.
    pub key: Option<yamaar_midi::scales::Key>,
    pub key_root: i32,
    pub flats: bool,
    pub scale_snap: bool,
    /// Ghost notes of other tracks (clip-relative beats), their opacity, and whether the chip is lit.
    pub ghosts: Vec<EdGhost>,
    pub ghost_alpha: f32,
    pub ghost_on: bool,
    pub audition: bool,
    pub follow: bool,
    pub props: PropsView,
    /// Key under the pointer / key being played (lit).
    pub hover_pitch: Option<i32>,
    pub lit_pitch: Option<i32>,
    /// A MIDI clip is being edited.
    pub has_clip: bool,
}

/// A note of another track shown behind the edited clip.
#[derive(Clone, Copy, Debug)]
pub struct EdGhost {
    pub start: f64,
    pub pitch: i32,
    pub length: f64,
}

/// The properties row: Start, End, Length, Pitch, Velocity of the selection ("-" without one), the field being typed into
/// (index, text) and the status text on the right.
#[derive(Clone, Debug, Default)]
pub struct PropsView {
    pub values: [String; 5],
    pub editable: bool,
    pub editing: Option<(usize, String)>,
    pub status: String,
}

/// Toolbar items of the MIDI Editor (zone coordinates), shared by the painter and the input code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TbItem {
    Tool(usize),
    Grid,
    Key,
    ScaleSnap,
    Ghost,
    Quantize,
    Velocity,
    Chords,
    Tools,
    Audition,
    Follow,
    View,
    Insert,
}

pub fn toolbar_rect(it: TbItem) -> Rect {
    let (x, w) = match it {
        TbItem::Tool(i) => (6.0 + i as f32 * 30.0, 28.0),
        TbItem::Grid => (164.0, 88.0),
        TbItem::Key => (254.0, 132.0),
        TbItem::ScaleSnap => (388.0, 86.0),
        TbItem::Ghost => (484.0, 70.0),
        TbItem::Quantize => (556.0, 84.0),
        TbItem::Velocity => (642.0, 80.0),
        TbItem::Chords => (724.0, 74.0),
        TbItem::Tools => (800.0, 76.0),
        TbItem::Audition => (886.0, 28.0),
        TbItem::Follow => (916.0, 28.0),
        TbItem::View => (946.0, 64.0),
        TbItem::Insert => return Rect::new(699.0, TOOLBAR_H + 4.0, 78.0, 22.0),
    };
    Rect::new(x, 4.0, w, 26.0)
}

/// The property fields' boxes (zone coordinates): Start, End, Length, Pitch, Velocity.
pub fn prop_field_rect(i: usize) -> Rect {
    const X: [(f32, f32); 5] = [
        (46.0, 89.0),
        (170.0, 89.0),
        (310.0, 89.0),
        (442.0, 57.0),
        (558.0, 49.0),
    ];
    let (x, w) = X[i.min(4)];
    Rect::new(x, TOOLBAR_H + 7.0, w, 15.0)
}

/// The horizontal scroll bar's track (zone coordinates) and the thumb for a scroll position.
pub fn hbar_rect(zone: Rect) -> Rect {
    Rect::new(
        KEYBOARD_W,
        zone.h - SCROLL_H,
        zone.w - KEYBOARD_W - SCROLL_H,
        SCROLL_H,
    )
}

/// Width of the scrollable content in pixels (`contentBeats * ppb + 80`).
pub fn content_width(content_beats: f64, ppb: f64) -> f64 {
    content_beats * ppb + 80.0
}

/// Largest horizontal scroll for a view `view_w` wide.
pub fn max_scroll_x(content_beats: f64, ppb: f64, view_w: f32) -> f32 {
    (content_width(content_beats, ppb) as f32 - view_w).max(0.0)
}

pub fn hbar_thumb(track: Rect, scroll_x: f32, content_beats: f64, ppb: f64) -> Rect {
    let total = (content_width(content_beats, ppb) as f32)
        .max(track.w)
        .max(1.0);
    let len = (track.w * track.w / total).max(22.0).min(track.w);
    let pos = scroll_x / total * track.w;
    Rect::new(track.x + pos.min(track.w - len), track.y, len, track.h)
}

/// The piano roll's grid (`MockProject::noteGridNames` / `noteGridValues`): name and beats (0 = off).
pub const GRIDS: [(&str, f64); 14] = [
    ("Off", 0.0),
    ("1 bar", 4.0),
    ("1/2", 2.0),
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/16", 0.25),
    ("1/32", 0.125),
    ("1/4 T", 2.0 / 3.0),
    ("1/8 T", 1.0 / 3.0),
    ("1/16 T", 1.0 / 6.0),
    ("1/32 T", 1.0 / 12.0),
    ("1/8 dotted", 0.75),
    ("1/16 dotted", 0.375),
    ("1/64", 0.0625),
];

/// The notes the MIDI Editor edits: a MIDI clip (index into the arrangement's clips) or the notes that channel
/// `channel` plays in pattern `id` (the original's `noteClips`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditTarget {
    Clip(usize),
    Pattern { id: i64, channel: i64 },
}

/// What the MIDI Editor remembers between frames: tool, grid, insert length, selection, view, clipboard.
#[derive(Clone, Debug)]
pub struct PianoEdit {
    /// 0 Draw, 1 Select, 2 Erase, 3 Slice, 4 Chord
    pub tool: usize,
    pub grid_idx: usize,
    /// Length of a note drawn with one click (beats).
    pub insert: f64,
    /// Indices (into the edited clip's notes) of the selected notes.
    pub selected: Vec<usize>,
    /// What the selection belongs to: a MIDI clip, or the notes of a channel in a pattern.
    pub target: Option<EditTarget>,
    pub ppb: f64,
    /// Vertical scroll in pixels from the top of pitch 127.
    pub scroll_y: f32,
    /// The editor has the keyboard (the last press was inside it).
    pub focused: bool,
    /// Notes copied (pitch, start relative to the first one, length, velocity).
    pub clipboard: Vec<(i32, f64, f64, f32)>,
    /// Rubber band while dragging on empty space with the Select tool (zone coordinates).
    pub marquee: Option<Rect>,
    pub chord_preset: i32,
    pub chord_inversion: i32,
    /// Pixels scrolled to the right.
    pub scroll_x: f32,
    /// The key (`scaleRoot`, index into `yamaar_midi::scales::ALL_SCALES`; 14 = Chromatic = "No key"), Scale Snap, flats.
    pub key_root: i32,
    pub key_scale: usize,
    pub scale_snap: bool,
    pub prefer_flats: bool,
    /// Ghost notes (`ghostVisible`, `ghostTrackIds` as track rows, `ghostOpacity`).
    pub ghost_visible: bool,
    pub ghost_rows: Vec<usize>,
    pub ghost_opacity: f32,
    /// Clicking keys / notes plays them (`auditionNotes`); Follow keeps the playhead in view.
    pub audition: bool,
    pub follow: bool,
    /// The property field being typed into: (field index 0..5, text, text not yet touched).
    pub field: Option<(usize, String, bool)>,
    /// Key under the pointer, key / note being auditioned.
    pub hover_pitch: Option<i32>,
    pub aud_pitch: Option<i32>,
}

impl Default for PianoEdit {
    fn default() -> PianoEdit {
        PianoEdit {
            tool: 0,
            grid_idx: 5,
            insert: 0.5,
            selected: Vec::new(),
            target: None,
            ppb: 48.0,
            scroll_y: (127 - 40) as f32 * KEY_H + 3.0,
            focused: false,
            clipboard: Vec::new(),
            marquee: None,
            chord_preset: 0,
            chord_inversion: 0,
            scroll_x: 0.0,
            key_root: 0,
            key_scale: 14,
            scale_snap: false,
            prefer_flats: false,
            ghost_visible: true,
            ghost_rows: Vec::new(),
            ghost_opacity: 0.35,
            audition: true,
            follow: true,
            field: None,
            hover_pitch: None,
            aud_pitch: None,
        }
    }
}

impl PianoEdit {
    pub fn grid_beats(&self) -> f64 {
        GRIDS[self.grid_idx.min(GRIDS.len() - 1)].1
    }
    /// `MockProject::noteSnap`.
    pub fn snap(&self, beats: f64) -> f64 {
        let s = self.grid_beats();
        if s <= 0.0 {
            beats
        } else {
            (beats / s).round() * s
        }
    }
    /// `MockProject::pianoKey`.
    pub fn key(&self) -> yamaar_midi::scales::Key {
        yamaar_midi::scales::Key {
            root: self.key_root.clamp(0, 11),
            scale: yamaar_midi::scales::ALL_SCALES[self.key_scale.min(14)],
        }
    }
    /// `PianoRollView::scaleActive`.
    pub fn scale_active(&self) -> bool {
        self.key().scale != yamaar_midi::scales::ScaleType::Chromatic
    }
    /// `PianoRollView::snapPitch`.
    pub fn snap_pitch(&self, pitch: i32) -> i32 {
        if self.scale_snap && self.scale_active() {
            yamaar_midi::scales::snap_to_scale(&self.key(), pitch)
        } else {
            pitch.clamp(0, 127)
        }
    }
    /// `MockProject::flatNames`: the user's choice, else the key's own spelling.
    pub fn flat_names(&self) -> bool {
        self.prefer_flats
            || (self.scale_active() && yamaar_midi::scales::key_uses_flats(&self.key()))
    }
    pub fn top_pitch(&self) -> i32 {
        127 - (self.scroll_y / KEY_H).floor() as i32
    }
    pub fn scroll_off(&self) -> f32 {
        self.scroll_y.rem_euclid(KEY_H)
    }
    pub fn insert_label(&self) -> String {
        let beats = self.insert;
        GRIDS
            .iter()
            .skip(1)
            .find(|(_, b)| (b - beats).abs() < 1e-9)
            .map_or_else(|| format!("{beats:.2} beat"), |(n, _)| (*n).to_string())
    }
}

/// Zone-local rectangles of the editor (`draw_piano_roll`'s layout).
pub struct EditorGeometry {
    pub toolbar: Rect,
    pub grid: Rect,
    pub keyboard: Rect,
}

pub fn editor_geometry(area: Rect) -> EditorGeometry {
    let ry = TOOLBAR_H + PROPS_H;
    let grid_h = area.h - ry - RULER_H - SCROLL_H - LANE_HEADER_H - LANE_H;
    let gy = area.y + ry + RULER_H;
    EditorGeometry {
        toolbar: Rect::new(area.x, area.y, area.w, TOOLBAR_H),
        grid: Rect::new(
            area.x + KEYBOARD_W,
            gy,
            area.w - KEYBOARD_W - SCROLL_H,
            grid_h,
        ),
        keyboard: Rect::new(area.x, gy, KEYBOARD_W, grid_h),
    }
}

pub fn note_name(pitch: i32) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        N[pitch.rem_euclid(12) as usize],
        pitch.div_euclid(12) - 1
    )
}

fn is_black(pitch: i32) -> bool {
    matches!(pitch.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// The lane header's rectangle for an editor zone `area` (window coordinates).
pub fn lane_header_rect(area: Rect) -> Rect {
    Rect::new(
        area.x,
        area.y + area.h - SCROLL_H - LANE_H - LANE_HEADER_H,
        area.w,
        LANE_HEADER_H,
    )
}

/// `area` = the editor zone below the tab strip.
pub fn draw_piano_roll(c: &mut Canvas, p: &Palette, f: &UiFonts, area: Rect, st: &PianoRollState) {
    draw_piano_roll_ex(c, p, f, area, st, None);
}

/// `draw_piano_roll` with the pointer's window-space position, for hover feedback on the toolbar.
pub fn draw_piano_roll_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &PianoRollState,
    hover_pos: Option<(f32, f32)>,
) {
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, 0.0, area.w, area.h));
    let (w, h) = (area.w, area.h);
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.panel);
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let local_hover = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    draw_toolbar(c, p, f, w, st, local_hover);
    // properties row
    c.fill_rect(Rect::new(0.0, TOOLBAR_H, w, PROPS_H), p.panel);
    c.fill_rect(Rect::new(0.0, TOOLBAR_H + PROPS_H - 1.0, w, 1.0), p.line());
    draw_props(c, p, f, w, st);

    let ry = TOOLBAR_H + PROPS_H;
    let grid_h = h - ry - RULER_H - SCROLL_H - LANE_HEADER_H - LANE_H;
    let gx = KEYBOARD_W;
    let gw = w - KEYBOARD_W - SCROLL_H;
    // corners above the keyboard / scroll bar
    c.fill_rect(Rect::new(0.0, ry, KEYBOARD_W, RULER_H), p.panel);
    c.fill_rect(
        Rect::new(w - SCROLL_H, ry, SCROLL_H, RULER_H),
        p.panel_raised,
    );
    draw_text(
        c,
        &f.regular,
        &st.key_name,
        Rect::new(4.0, ry, KEYBOARD_W - 6.0, RULER_H),
        9.5,
        Justify::Left,
        p.text_dim,
    );
    draw_ruler(
        c,
        p,
        f,
        Rect::new(gx, ry, gw, RULER_H),
        &RulerView {
            ppb: st.ppb,
            scroll_x: f64::from(st.scroll_x),
            playhead_beats: st.playhead,
            ..Default::default()
        },
    );
    let gy = ry + RULER_H;
    draw_keyboard(c, p, f, Rect::new(0.0, gy, KEYBOARD_W, grid_h), st);
    draw_grid(c, p, f, Rect::new(gx, gy, gw, grid_h), st);
    // vertical scroll bar
    let vb = Rect::new(w - SCROLL_H, gy, SCROLL_H, grid_h);
    c.fill_rect(vb, p.panel);
    let content_h = 128.0 * KEY_H;
    let scroll_y = (127 - st.top_pitch) as f32 * KEY_H + st.scroll_off;
    let tl = (grid_h * grid_h / content_h).max(20.0);
    let tp = scroll_y / (content_h - grid_h) * (grid_h - tl);
    c.fill_rounded_rect(
        Rect::new(vb.x + 1.0, vb.y + tp + 1.0, vb.w - 2.0, tl - 2.0),
        radius::SMALL,
        thumb_colour(p),
    );
    // lane header
    let ly = gy + grid_h;
    draw_lane_header(c, p, f, Rect::new(0.0, ly, w, LANE_HEADER_H), st);
    let lb = ly + LANE_HEADER_H;
    c.fill_rect(Rect::new(0.0, lb, KEYBOARD_W, LANE_H), p.panel_sunken);
    crate::pianoroll_lane::draw_caption(c, p, f, lb, LANE_H, KEYBOARD_W, &st.lane);
    draw_lane(c, p, Rect::new(gx, lb, gw, LANE_H), st);
    // right-hand corner and horizontal bar
    c.fill_rect(Rect::new(w - SCROLL_H, lb, SCROLL_H, LANE_H), p.panel);
    let hb = Rect::new(gx, lb + LANE_H, gw, SCROLL_H);
    c.fill_rect(hb, p.panel);
    let th = hbar_thumb(hb, st.scroll_x, st.content_beats, st.ppb);
    c.fill_rounded_rect(
        Rect::new(th.x + 1.0, th.y + 1.0, th.w - 2.0, th.h - 2.0),
        radius::SMALL,
        thumb_colour(p),
    );
    c.restore();
}

fn draw_toolbar(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    st: &PianoRollState,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::glyphs::{
        draw as draw_glyph, draw_icon_button, point_hovers, Glyph, IconButtonState, Look,
    };
    use crate::material::{Depth, Style};
    c.fill_rect(Rect::new(0.0, 0.0, w, TOOLBAR_H), p.panel);
    c.fill_rect(Rect::new(0.0, TOOLBAR_H - 1.0, w, 1.0), p.line());
    let bh = 26.0;
    // tool buttons: Draw, Select, Erase, Slice, Chord
    for (i, g) in [
        Glyph::Pencil,
        Glyph::Pointer,
        Glyph::Eraser,
        Glyph::Knife,
        Glyph::Chord,
    ]
    .iter()
    .enumerate()
    {
        let r = toolbar_rect(TbItem::Tool(i));
        draw_icon_button(
            c,
            p,
            r,
            *g,
            IconButtonState {
                on: i == st.tool,
                enabled: true,
                flat: true,
                hover: point_hovers(hover_pos, r, true),
                ..Default::default()
            },
        );
    }
    draw_combo(
        c,
        p,
        f,
        toolbar_rect(TbItem::Grid),
        &st.grid_label,
        false,
        true,
    );
    let amber = p.accent;
    let key_label = match &st.key {
        Some(k) => yamaar_midi::scales::key_name(k, st.flats),
        None => "No key".to_string(),
    };
    // chips: (item, glyph, name, tint, menu arrow, lit). The original's `ToolbarMenu` (`PianoRollView.cpp`) is a real
    // Button subclass: `paintButton` draws `material::drawSurface` whenever `on || over || down`, so a hovered,
    // not-yet-on chip DOES light up there. These chips keep their own hand-drawn, per-chip-tinted "on" look rather
    // than switching to the generic accent-hued `draw_surface`, but add the matching hover feedback below.

    let chips: [(TbItem, Option<Glyph>, String, Color, bool, bool); 9] = [
        (TbItem::Key, None, key_label, amber, true, false),
        (
            TbItem::ScaleSnap,
            Some(Glyph::Magnet),
            "Scale Snap".into(),
            p.accent,
            false,
            st.scale_snap,
        ),
        (
            TbItem::Ghost,
            Some(Glyph::Ghost),
            "Ghost".into(),
            p.accent,
            true,
            st.ghost_on,
        ),
        (
            TbItem::Quantize,
            Some(Glyph::Quantize),
            "Quantize".into(),
            p.accent,
            true,
            false,
        ),
        (
            TbItem::Velocity,
            Some(Glyph::Gain),
            "Velocity".into(),
            p.accent,
            true,
            false,
        ),
        (
            TbItem::Chords,
            Some(Glyph::Chord),
            "Chords".into(),
            amber,
            true,
            false,
        ),
        (
            TbItem::Tools,
            Some(Glyph::Settings),
            "Tools".into(),
            p.text,
            true,
            false,
        ),
        (
            TbItem::View,
            Some(Glyph::Search),
            "View".into(),
            p.text,
            true,
            false,
        ),
        (TbItem::Insert, None, String::new(), p.text, false, false),
    ];
    for (item, g, name, tint, menu, on) in chips {
        if item == TbItem::Insert {
            continue; // the insert-length combo is part of the properties row
        }
        let full = toolbar_rect(item);
        let r = full.inflate(-1.0);
        let hover = point_hovers(hover_pos, full, true);
        if on {
            c.fill_rounded_rect(r, radius::for_rect(r), tint.with_alpha_f(0.18));
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, tint.with_alpha_f(0.75));
        } else if hover {
            // not on: the original still shows `drawSurface` while merely hovered, so a bare wash is this chip's own
            // feedback for that state (the tinted fill above is reserved for the "on" look).
            c.fill_rounded_rect(r, radius::for_rect(r), p.text.with_alpha_f(0.07));
        }
        let inner = Rect::new(r.x + 4.0, r.y, r.w - 8.0, r.h);
        let s = inner.h.min(22.0);
        let gs = s.min(14.0).max(s * 0.74);
        let ga = Rect::new(
            inner.x + (s - gs) * 0.5,
            inner.y + (inner.h - gs) * 0.5,
            gs,
            gs,
        );
        match g {
            Some(g) => draw_glyph(
                c,
                p,
                g,
                ga,
                Look {
                    style: Style {
                        selected: false,
                        enabled: true,
                    },
                    hue: None,
                    mono: None,
                    depth: Depth::for_size(bh).glyph_depth * 0.4,
                },
            ),
            None => c.fill_circle(
                Point::new(inner.x + s * 0.5, inner.y + inner.h * 0.5),
                4.5,
                if st.key.is_some() { amber } else { p.text_dim },
            ),
        }
        let mut text_r = Rect::new(inner.x + s, inner.y, inner.w - s, inner.h);
        if menu {
            let a = Rect::new(text_r.x + text_r.w - 9.0, text_r.y, 9.0, text_r.h);
            let (cx, cy) = (a.x + a.w * 0.5, a.y + a.h * 0.5);
            c.fill_polygon(
                &[
                    (a.x + 1.0, cy - 2.0),
                    (a.x + a.w - 1.0, cy - 2.0),
                    (cx, cy + 2.5),
                ],
                p.text_dim,
            );
            text_r.w -= 9.0;
        }
        draw_text(
            c,
            &f.bold,
            &name,
            Rect::new(text_r.x + 3.0, text_r.y, text_r.w - 3.0, text_r.h),
            10.5,
            Justify::Left,
            if on { tint } else { p.text },
        );
    }
    // Audition (speaker) and Follow switches
    for (item, g, on) in [
        (TbItem::Audition, Glyph::Speaker, st.audition),
        (TbItem::Follow, Glyph::Follow, st.follow),
    ] {
        let r = toolbar_rect(item);
        draw_icon_button(
            c,
            p,
            r,
            g,
            IconButtonState {
                on,
                enabled: true,
                hover: point_hovers(hover_pos, r, true),
                ..Default::default()
            },
        );
    }
}

fn draw_props(c: &mut Canvas, p: &Palette, f: &UiFonts, w: f32, st: &PianoRollState) {
    let y = TOOLBAR_H;
    let cap = |c: &mut Canvas, x: f32, t: &str| {
        draw_text(
            c,
            &f.regular,
            t,
            Rect::new(x, y, 60.0, PROPS_H),
            10.5,
            Justify::Left,
            p.text_dim,
        );
    };
    for (i, (x, name)) in [
        (8.0, "Start"),
        (142.0, "End"),
        (266.0, "Length"),
        (406.0, "Pitch"),
        (506.0, "Velocity"),
    ]
    .into_iter()
    .enumerate()
    {
        cap(c, x, name);
        let r = prop_field_rect(i);
        c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
        c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
        let editing = st.props.editing.as_ref().filter(|(k, _)| *k == i);
        if let Some((_, text)) = editing {
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.cyan());
            draw_text(
                c,
                &f.regular,
                &format!("{text}|"),
                r,
                11.0,
                Justify::Centre,
                p.text,
            );
        } else {
            draw_text(
                c,
                &f.regular,
                &st.props.values[i],
                r,
                11.0,
                Justify::Centre,
                if st.props.editable {
                    p.text
                } else {
                    p.text_dim
                },
            );
        }
    }
    draw_text(
        c,
        &f.regular,
        "Insert length",
        Rect::new(625.0, y, 80.0, PROPS_H),
        11.7,
        Justify::Left,
        p.text_dim,
    );
    draw_combo(
        c,
        p,
        f,
        toolbar_rect(TbItem::Insert),
        &st.insert_label,
        false,
        true,
    );
    draw_text(
        c,
        &f.regular,
        &st.props.status,
        Rect::new(790.0, y, (w - 802.0).max(0.0), PROPS_H),
        11.5,
        Justify::Right,
        p.text_dim,
    );
}

/// A fill that is `alpha` at the right edge and fades to nothing at the left (the lit key's glow).
fn fade_from_right(c: &mut Canvas, r: Rect, colour: Color, alpha: f32) {
    const STEPS: usize = 16;
    let w = r.w / STEPS as f32;
    for i in 0..STEPS {
        let t = (i as f32 + 0.5) / STEPS as f32;
        c.fill_rect(
            Rect::new(r.x + i as f32 * w, r.y, w + 0.5, r.h),
            colour.with_alpha_f(alpha * t),
        );
    }
}

/// A 1 px dashed outline (3 px on, 2 px off) along the rectangle's edges.
fn dashed_rounded(c: &mut Canvas, r: Rect, colour: Color) {
    let edges = [
        ((r.x, r.y), (r.x + r.w, r.y)),
        ((r.x + r.w, r.y), (r.x + r.w, r.y + r.h)),
        ((r.x + r.w, r.y + r.h), (r.x, r.y + r.h)),
        ((r.x, r.y + r.h), (r.x, r.y)),
    ];
    for ((x0, y0), (x1, y1)) in edges {
        let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        let (dx, dy) = ((x1 - x0) / len.max(1e-3), (y1 - y0) / len.max(1e-3));
        let mut t = 0.0;
        while t < len {
            let e = (t + 3.0).min(len);
            c.draw_line(
                Point::new(x0 + dx * t, y0 + dy * t),
                Point::new(x0 + dx * e, y0 + dy * e),
                1.0,
                colour,
            );
            t += 5.0;
        }
    }
}

fn draw_keyboard(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, st: &PianoRollState) {
    c.save();
    c.clip_rect(r);
    c.fill_rect(r, p.panel_sunken);
    let white = p.panel_raised.brighter(0.10);
    let black = p.panel_sunken.darker(0.15);
    let rows = (r.h / KEY_H).ceil() as i32 + 1;
    for i in 0..rows {
        let pitch = st.top_pitch - i;
        if pitch < 0 {
            break;
        }
        let y = r.y + i as f32 * KEY_H - st.scroll_off;
        let b = is_black(pitch);
        let row = Rect::new(r.x, y, r.w - 1.0, KEY_H);
        c.fill_rect(row, if b { black } else { white });
        if !b {
            c.fill_rect(
                Rect::new(row.x, row.y, row.w, 1.0),
                Color::WHITE.with_alpha_f(0.05),
            );
        }
        c.fill_rect(
            Rect::new(r.x, y + KEY_H - 1.0, r.w, 1.0),
            Color::BLACK.with_alpha_f(0.35),
        );
        let lit = st.lit_pitch == Some(pitch);
        let hov = st.hover_pitch == Some(pitch);
        if lit {
            fade_from_right(c, row, p.cyan(), 0.55);
        } else if hov {
            c.fill_rect(row, p.hover);
        }
        let key = st.key;
        let is_root_key = key.is_some_and(|k| yamaar_midi::scales::is_root(&k, pitch));
        if let Some(k) = key {
            if yamaar_midi::scales::in_scale(&k, pitch) {
                c.fill_rounded_rect(
                    Rect::new(r.x + r.w - 7.0, y + 2.0, 3.0, KEY_H - 4.0),
                    1.5,
                    if is_root_key {
                        p.warn
                    } else {
                        p.ok.with_alpha_f(0.85)
                    },
                );
            }
        }
        if lit {
            c.fill_rounded_rect(
                Rect::new(r.x + r.w - 7.0, y + 1.0, 3.0, KEY_H - 2.0),
                1.5,
                p.cyan(),
            );
        }
        let is_c = pitch % 12 == 0;
        let tc = if is_root_key {
            p.warn
        } else if is_c || lit || hov {
            p.text
        } else if b {
            p.text_dim.with_alpha_f(0.7)
        } else {
            p.text_dim
        };
        draw_text(
            c,
            if is_c || is_root_key {
                &f.bold
            } else {
                &f.regular
            },
            &yamaar_midi::names::note_name(pitch, st.flats),
            Rect::new(r.x + 6.0, y, r.w - 34.0, KEY_H),
            10.5,
            Justify::Left,
            tc,
        );
        if is_c || hov {
            draw_text(
                c,
                &f.regular,
                &pitch.to_string(),
                Rect::new(r.x + r.w - 34.0, y, 26.0, KEY_H),
                9.0,
                Justify::Right,
                p.text_dim.with_alpha_f(0.8),
            );
        }
    }
    c.restore();
}

fn draw_grid(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, st: &PianoRollState) {
    c.save();
    c.clip_rect(r);
    c.fill_rect(r, p.bg);
    let rows = (r.h / KEY_H).ceil() as i32 + 1;
    for i in 0..rows {
        let pitch = st.top_pitch - i;
        if pitch < 0 {
            break;
        }
        let y = r.y + i as f32 * KEY_H - st.scroll_off + 1.0;
        let mut row = if is_black(pitch) {
            p.panel_sunken
        } else {
            p.panel
        };
        if let Some(k) = st.key {
            row = if yamaar_midi::scales::in_scale(&k, pitch) {
                row.brighter(0.06)
            } else {
                row.darker(0.18)
            };
        }
        c.fill_rect(Rect::new(r.x, y, r.w, KEY_H), row);
        if st
            .key
            .is_some_and(|k| yamaar_midi::scales::is_root(&k, pitch))
        {
            c.fill_rect(Rect::new(r.x, y, r.w, KEY_H), p.warn.with_alpha_f(0.10));
        }
        c.fill_rect(
            Rect::new(r.x, y + KEY_H - 1.0, r.w, 1.0),
            if pitch % 12 == 0 {
                p.grid_strong
            } else {
                p.grid.with_alpha_f(0.30)
            },
        );
    }
    if !st.has_clip {
        draw_text(
            c,
            &f.regular,
            "Double-click a MIDI clip in the arrangement to edit its notes here.",
            r,
            13.0,
            Justify::Centre,
            p.text_dim,
        );
        c.restore();
        return;
    }
    let sub = 0.25f64;
    let bx = |b: f64| r.x + (b * st.ppb) as f32 - st.scroll_x;
    let sx = f64::from(st.scroll_x);
    let mut b = (sx / st.ppb / sub).floor().max(0.0) * sub;
    while bx(b) < r.x + r.w {
        c.fill_rect(Rect::new(bx(b), r.y, 1.0, r.h), p.grid.with_alpha_f(0.20));
        b += sub;
    }
    let first = (sx / st.ppb).floor().max(0.0) as i32;
    let last = ((sx + f64::from(r.w)) / st.ppb).ceil() as i32;
    for beat in first..=last {
        c.fill_rect(
            Rect::new(bx(beat as f64), r.y, 1.0, r.h),
            if beat % 4 == 0 {
                p.accent.with_alpha_f(0.40)
            } else {
                p.grid.with_alpha_f(0.55)
            },
        );
    }
    let end_x = bx(st.clip_len);
    if end_x < r.x + r.w {
        c.fill_rect(
            Rect::new(end_x, r.y, r.x + r.w - end_x, r.h),
            Color::BLACK.with_alpha_f(0.20),
        );
        c.fill_rect(Rect::new(end_x, r.y, 1.5, r.h), p.cyan().with_alpha_f(0.55));
    }
    let ga = st.ghost_alpha.clamp(0.1, 0.8);
    for g in &st.ghosts {
        let y = r.y + (st.top_pitch - g.pitch) as f32 * KEY_H + 1.0 - st.scroll_off;
        let gr = Rect::new(
            bx(g.start),
            y,
            ((g.length * st.ppb) as f32 - 1.0).max(3.0),
            KEY_H - 2.0,
        );
        if gr.x + gr.w < r.x || gr.x > r.x + r.w || gr.y + gr.h < r.y || gr.y > r.y + r.h {
            continue;
        }
        c.fill_rounded_rect(gr, radius::for_rect(gr), p.violet().with_alpha_f(ga * 0.45));
        c.stroke_rounded_rect(
            gr,
            radius::for_rect(gr),
            1.0,
            p.violet().with_alpha_f((ga + 0.15).min(1.0)),
        );
    }
    for n in &st.notes {
        let y = r.y + (st.top_pitch - n.pitch) as f32 * KEY_H + 2.0 - st.scroll_off;
        let nr = Rect::new(
            bx(n.start),
            y,
            ((n.length * st.ppb) as f32 - 1.0).max(3.0),
            KEY_H - 2.0,
        );
        if nr.x + nr.w < r.x || nr.x > r.x + r.w || nr.y + nr.h < r.y || nr.y > r.y + r.h {
            continue;
        }
        let out_of_key = st
            .key
            .is_some_and(|k| !yamaar_midi::scales::in_scale(&k, n.pitch));
        let root_note = st
            .key
            .is_some_and(|k| yamaar_midi::scales::is_root(&k, n.pitch));
        let base = if n.selected {
            p.cyan()
        } else if st.key.is_none() {
            p.ok
        } else if root_note {
            p.warn
        } else if out_of_key {
            p.text_dim
        } else {
            p.ok
        };
        let t = n.velocity as f32 / 127.0;
        c.fill_rounded_rect(nr, radius::for_rect(nr), base.with_alpha_f(0.45 + 0.45 * t));
        c.fill_rounded_rect(
            Rect::new(nr.x, nr.y, nr.w.min(5.0), nr.h),
            radius::SMALL,
            if root_note && !n.selected {
                p.warn
            } else {
                p.text
            }
            .with_alpha_f(0.55),
        );
        if out_of_key && !n.selected {
            // the dashed edge of a note outside the key
            dashed_rounded(c, nr, p.text_soft());
        } else {
            c.stroke_rounded_rect(
                nr,
                radius::for_rect(nr),
                if n.selected { 1.4 } else { 1.0 },
                if n.selected {
                    p.text
                } else {
                    base.with_alpha_f(0.95)
                },
            );
        }
    }
    if let Some(m) = st.marquee {
        c.fill_rect(m, p.cyan().with_alpha_f(0.15));
        c.stroke_rounded_rect(m, 0.0, 1.0, p.cyan().with_alpha_f(0.8));
    }
    // playhead
    if st.playhead >= 0.0 && st.playhead <= st.clip_len {
        c.fill_rect(Rect::new(bx(st.playhead) - 0.5, r.y, 1.5, r.h), p.cyan());
    }
    c.restore();
}

fn draw_lane_header(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, st: &PianoRollState) {
    use crate::pianoroll_lane as pl;
    c.fill_rect(r, p.panel);
    c.fill_rect(Rect::new(r.x, r.y, r.w, 1.0), p.line());
    let chips = pl::chips(&st.lane);
    let mut x = 8.0;
    for (chip, area) in chips.iter().zip(pl::chip_rects(f, &chips, r)) {
        let t = chip.text.as_str();
        let on = pl::chip_on(chip, &st.lane);
        if on {
            let pill = Rect::new(area.x, area.y + 3.0, area.w, area.h - 6.0);
            c.fill_rounded_rect(pill, pill.h * 0.5, p.cyan().with_alpha_f(0.16));
            c.stroke_rounded_rect(pill, pill.h * 0.5, 1.0, p.cyan().with_alpha_f(0.7));
        }
        draw_text(
            c,
            &f.bold,
            t,
            area,
            11.0,
            Justify::Centre,
            if on { p.cyan() } else { p.text_dim },
        );
        x = area.x - r.x + area.w + 4.0;
    }
    let hint_x = x + 16.0;
    if r.w - hint_x > 260.0 {
        draw_text(
            c,
            &f.regular,
            "Drag: draw   Alt-drag: line   Shift: selected only   Double-click: type a value   Right-click: delete",
            Rect::new(r.x + hint_x, r.y, r.w - hint_x - 8.0, r.h),
            11.0,
            Justify::Right,
            p.text_dim,
        );
    }
}

/// The lane: the common background (grid lines, the clip's end), then velocities or one controller.
fn draw_lane(c: &mut Canvas, p: &Palette, r: Rect, st: &PianoRollState) {
    if st.lane.kind < 0 {
        draw_velocity_lane(c, p, r, st);
        return;
    }
    c.save();
    c.clip_rect(r);
    draw_lane_back(c, p, r, st);
    crate::pianoroll_lane::draw_controls(c, p, r, &st.lane, st.ppb, st.scroll_x, st.clip_len);
    c.restore();
}

fn draw_velocity_lane(c: &mut Canvas, p: &Palette, r: Rect, st: &PianoRollState) {
    c.save();
    c.clip_rect(r);
    draw_lane_back(c, p, r, st);
    draw_velocity_bars(c, p, r, st);
    c.restore();
}

fn draw_lane_back(c: &mut Canvas, p: &Palette, r: Rect, st: &PianoRollState) {
    c.fill_rect(r, p.panel_sunken);
    for i in 1..4 {
        c.fill_rect(
            Rect::new(r.x, r.y + (r.h as i32 * i / 4) as f32, r.w, 1.0),
            p.grid.with_alpha_f(0.45),
        );
    }
    c.fill_rect(Rect::new(r.x, r.y, r.w, 1.0), p.line());
    let end_x = r.x + (st.clip_len * st.ppb) as f32 - st.scroll_x;
    if end_x < r.x + r.w {
        c.fill_rect(
            Rect::new(end_x, r.y + 1.0, r.x + r.w - end_x, r.h),
            Color::BLACK.with_alpha_f(0.25),
        );
    }
}

fn draw_velocity_bars(c: &mut Canvas, p: &Palette, r: Rect, st: &PianoRollState) {
    let (top, bottom) = (6.0f32, r.h - 4.0);
    for n in &st.notes {
        let x = r.x + (n.start * st.ppb) as f32 - st.scroll_x + 2.0;
        if x < r.x - 6.0 || x > r.x + r.w + 6.0 {
            continue;
        }
        let t = ((n.velocity as f32 - 1.0) / 126.0).clamp(0.0, 1.0);
        let y = r.y + bottom - t * (bottom - top);
        let base = if n.selected { p.cyan() } else { p.ok };
        c.fill_rect(
            Rect::new(x - 1.0, y, 3.0, (r.y + bottom - y).max(1.0)),
            base.with_alpha_f(0.55),
        );
        c.fill_circle(
            Point::new(x + 0.5, y + 0.5),
            3.5,
            if n.selected { p.text } else { base },
        );
    }
}
