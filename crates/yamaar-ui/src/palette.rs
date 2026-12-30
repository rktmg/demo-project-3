//! The YamAarStudio palette system: five presets derived from a (background, accent) pair, custom colours, high
//! contrast, the semantic category hues, the 8 track colours and the browser / editor section hues. All values and
//! derivation formulas are those of the original application, which is the specification for this module.

use yamaar_gfx::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub panel_raised: Color,
    pub panel_sunken: Color,
    pub border: Color,
    pub text: Color,
    pub text_dim: Color,
    pub accent: Color,
    pub hover: Color,
    pub grid: Color,
    pub grid_strong: Color,
    pub playhead: Color,
    pub danger: Color,
    pub warn: Color,
    pub ok: Color,
    pub cat_record: Color,
    pub cat_mute: Color,
    pub cat_solo: Color,
    pub cat_transport: Color,
    pub cat_edit: Color,
    pub cat_audio: Color,
    pub cat_midi: Color,
    pub cat_fx: Color,
    pub cat_file: Color,
    /// See `surface()`, `violet()` and `cyan()`.
    face: Color,
    effects: Color,
    time: Color,
}

/// The colours a theme file may set beside the background and the accent (`None`: worked out from those two). They change
/// colours only; no size or place depends on them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeColours {
    pub panel: Option<Color>,
    /// The face of buttons and cards. What is raised above it follows.
    pub surface: Option<Color>,
    /// Takes the place of violet (effects, devices, automation). The place of cyan (time, playback) goes to the accent.
    pub secondary_accent: Option<Color>,
    pub text: Option<Color>,
    pub border: Option<Color>,
}

impl ThemeColours {
    fn apply(&self, p: &mut Palette) {
        if let Some(c) = self.panel {
            p.panel = c;
            p.face = p.face_of();
        }
        if let Some(c) = self.surface {
            p.panel_raised = p.raised_for(c);
            p.face = c;
        }
        if let Some(c) = self.secondary_accent {
            p.effects = c;
            p.time = p.accent;
        }
        if let Some(c) = self.text {
            p.text = c;
        }
        if let Some(c) = self.border {
            p.border = c;
        }
    }
}

pub const PRESET_COUNT: usize = 5;
pub const PRESET_NAMES: [&str; PRESET_COUNT] = [
    "YamAar Signature",
    "Midnight Blue",
    "Aurora Purple",
    "Emerald Studio",
    "Clean Light",
];
/// (background, accent, light)
const PRESETS: [(u32, u32, bool); PRESET_COUNT] = [
    (0xff16171a, 0xff4aa8ff, false),
    (0xff10151f, 0xff5b8cff, false),
    (0xff17141f, 0xff9b7cff, false),
    (0xff121a17, 0xff3fd08a, false),
    (0xffe9ebef, 0xff2f74e6, true),
];

/// A complete palette from a background, an accent and light / dark text.
pub fn make_palette(bg: Color, accent: Color, light: bool) -> Palette {
    let c = Color::argb;
    let danger = if light { c(0xffd23a40) } else { c(0xffe5484d) };
    let warn = if light { c(0xffc98a0a) } else { c(0xffe9b949) };
    let ok = if light { c(0xff1f9d68) } else { c(0xff3ecf8e) };
    let mut p = Palette {
        bg,
        panel: bg,
        panel_raised: bg,
        panel_sunken: bg,
        border: bg,
        text: bg,
        text_dim: bg,
        accent,
        hover: bg,
        grid: bg,
        grid_strong: bg,
        playhead: bg,
        danger,
        warn,
        ok,
        cat_record: danger,
        cat_mute: warn,
        cat_solo: ok,
        cat_transport: ok,
        cat_edit: accent,
        cat_audio: if light { c(0xff0e94a6) } else { c(0xff26c6da) },
        cat_midi: if light { c(0xff7a54d6) } else { c(0xffb18cff) },
        cat_fx: if light { c(0xffd0650a) } else { c(0xfff59e42) },
        cat_file: if light { c(0xff5a6f8f) } else { c(0xff8fa3c0) },
        face: bg,
        effects: if light { c(0xff6d4fd6) } else { c(0xffa78bff) },
        time: if light { c(0xff0e8fa0) } else { c(0xff35d3da) },
    };
    if !light {
        p.panel = bg.brighter(0.07);
        p.panel_raised = bg.brighter(0.20);
        p.panel_sunken = bg.darker(0.30);
        p.border = bg.brighter(0.32);
        p.text = c(0xffe8eaee);
        p.text_dim = c(0xff8d94a1);
        p.hover = Color::WHITE.with_alpha_f(0.07);
        p.grid = bg.brighter(0.12);
        p.grid_strong = bg.brighter(0.30);
        p.playhead = c(0xfff5f5f5);
    } else {
        p.panel = bg.interpolated_with(Color::WHITE, 0.45);
        p.panel_raised = bg.darker(0.05);
        p.panel_sunken = bg.darker(0.10);
        p.border = bg.darker(0.22);
        p.text = c(0xff1c1f26);
        p.text_dim = c(0xff5b6270);
        p.hover = Color::BLACK.with_alpha_f(0.06);
        p.grid = bg.darker(0.07);
        p.grid_strong = bg.darker(0.18);
        p.playhead = c(0xff1c1f26);
    }
    p.face = p.face_of();
    p
}

/// Palette of a built-in preset (index is clamped).
pub fn preset_palette(index: usize) -> Palette {
    let (bg, ac, light) = PRESETS[index.min(PRESET_COUNT - 1)];
    make_palette(Color::argb(bg), Color::argb(ac), light)
}

/// Theme selection state: preset, optional custom colours on top, the further colours of a theme file, high-contrast flag. `revision` grows on every change.
#[derive(Clone, Debug)]
pub struct ThemeState {
    preset: usize,
    custom_bg: Option<Color>,
    custom_accent: Option<Color>,
    colours: ThemeColours,
    /// The saved theme in use, by name; `None` for a built-in one, also with colours of the user's own.
    saved: Option<String>,
    high_contrast: bool,
    revision: u32,
    active: Palette,
}

impl Default for ThemeState {
    fn default() -> Self {
        let mut t = ThemeState {
            preset: 0,
            custom_bg: None,
            custom_accent: None,
            colours: ThemeColours::default(),
            saved: None,
            high_contrast: false,
            revision: 0,
            active: preset_palette(0),
        };
        t.rebuild();
        t
    }
}

impl ThemeState {
    fn rebuild(&mut self) {
        let (dbg, dac, dlight) = PRESETS[self.preset];
        let bg = self.custom_bg.unwrap_or(Color::argb(dbg));
        let accent = self.custom_accent.unwrap_or(Color::argb(dac));
        let light = if self.custom_bg.is_none() {
            dlight
        } else {
            bg.perceived_brightness() > 0.55
        };
        let mut p = make_palette(bg, accent, light);
        self.colours.apply(&mut p);
        if self.high_contrast {
            p.text = if light { Color::BLACK } else { Color::WHITE };
            p.text_dim = if light {
                Color::argb(0xff30343c)
            } else {
                Color::argb(0xffc9ced8)
            };
            p.border = if light {
                p.bg.darker(0.6)
            } else {
                p.bg.brighter(0.75)
            };
            p.grid_strong = p.border;
        }
        self.active = p;
        self.revision += 1;
    }
    pub fn palette(&self) -> &Palette {
        &self.active
    }
    pub fn preset(&self) -> usize {
        self.preset
    }
    pub fn revision(&self) -> u32 {
        self.revision
    }
    /// Selects a preset and clears custom colours.
    pub fn set_preset(&mut self, index: usize) {
        self.preset = index.min(PRESET_COUNT - 1);
        self.custom_bg = None;
        self.custom_accent = None;
        self.colours = ThemeColours::default();
        self.saved = None;
        self.rebuild();
    }
    /// A background of the user's own choice also decides the panels, the text and the borders again: those of a theme file
    /// were made for its own background.
    pub fn set_custom_colours(&mut self, bg: Option<Color>, accent: Option<Color>) {
        if bg != self.custom_bg {
            self.colours = ThemeColours {
                secondary_accent: self.colours.secondary_accent,
                ..ThemeColours::default()
            };
        }
        if (bg, accent) != (self.custom_bg, self.custom_accent) {
            // other colours than those of the saved theme
            self.saved = None;
        }
        self.custom_bg = bg;
        self.custom_accent = accent;
        self.rebuild();
    }
    /// The further colours of a theme file, set after the preset and the custom colours.
    pub fn set_theme_colours(&mut self, colours: ThemeColours) {
        self.colours = colours;
        self.rebuild();
    }
    pub fn theme_colours(&self) -> ThemeColours {
        self.colours
    }
    /// Says that the colours in use are those of the saved theme `name`; set after the colours.
    pub fn set_saved_theme(&mut self, name: Option<String>) {
        self.saved = name.filter(|n| !n.is_empty());
    }
    pub fn saved_theme(&self) -> Option<&str> {
        self.saved.as_deref()
    }
    /// Whether a colour in use is not the built-in theme's.
    pub fn has_own_colours(&self) -> bool {
        self.custom_bg.is_some()
            || self.custom_accent.is_some()
            || self.colours != ThemeColours::default()
    }
    /// The built-in theme that is the active one; none while a saved theme is.
    pub fn active_preset(&self) -> Option<usize> {
        self.saved.is_none().then_some(self.preset)
    }
    pub fn set_high_contrast(&mut self, on: bool) {
        if self.high_contrast != on {
            self.high_contrast = on;
            self.rebuild();
        }
    }
    pub fn is_high_contrast(&self) -> bool {
        self.high_contrast
    }
    /// The custom background and accent in use (`None`: the preset's own colour).
    pub fn custom_colours(&self) -> (Option<Color>, Option<Color>) {
        (self.custom_bg, self.custom_accent)
    }

    /// Browser section hue, `section` 0..=10.
    pub fn browser_colour(&self, section: usize) -> Color {
        self.active.browser_colour(section)
    }
    /// Editor-bar tab hue, `tab` 0..=4.
    pub fn editor_colour(&self, tab: usize) -> Color {
        self.active.editor_colour(tab)
    }
}

fn adapt(p: &Palette, argb: u32) -> Color {
    let (h, s, b) = Color::argb(argb).hsb();
    if p.bg.brightness() > 0.55 {
        Color::from_hsv(h, (s * 1.08 + 0.04).min(1.0), b * 0.74, 255)
    } else {
        Color::from_hsv(h, s, b.max(0.86), 255)
    }
}

/// The YamAar Signature: the roles every screen takes its colours from. They are worked out from the theme's own background
/// and accent, so that each theme, custom colours and high contrast get the same look. The accent (YamAar Blue) says "on" or
/// "chosen"; violet belongs to effects and automation, cyan to playing and time; the other hues only to what they mean:
/// red to recording and clipping, amber to mute and warnings, green to level and "fine".
impl Palette {
    fn is_light(&self) -> bool {
        self.bg.brightness() > 0.55
    }
    /// The face of a button that is off, between the panel it stands on and a raised one.
    pub fn surface(&self) -> Color {
        self.face
    }
    /// How far the face lies from the panel to `panel_raised`.
    fn face_share(&self) -> f32 {
        if self.is_light() {
            0.8
        } else {
            0.52
        }
    }
    fn face_of(&self) -> Color {
        self.panel
            .interpolated_with(self.panel_raised, self.face_share())
    }
    /// The raised tone that has `face` in its usual place between it and the panel.
    fn raised_for(&self, face: Color) -> Color {
        let share = self.face_share();
        let far = |from: u8, to: u8| {
            let v = from as f32 + (to as f32 - from as f32) / share;
            v.round().clamp(0.0, 255.0) as u8
        };
        Color::rgb(
            far(self.panel.r, face.r),
            far(self.panel.g, face.g),
            far(self.panel.b, face.b),
        )
    }
    /// What floats above the rest: menus, popups, dialogs. One step lighter than a card, so it is seen over one.
    pub fn overlay(&self) -> Color {
        self.panel.interpolated_with(self.panel_raised, 0.86)
    }
    /// The hairline between two parts of a panel and around a panel; `border` is the stronger edge of a field.
    pub fn line(&self) -> Color {
        self.panel.interpolated_with(self.border, 0.42)
    }
    /// Labels and icons at rest: between `text` and `text_dim`.
    pub fn text_soft(&self) -> Color {
        self.text.interpolated_with(self.text_dim, 0.55)
    }
    /// Text and icons in the accent, readable on a surface.
    pub fn accent_text(&self) -> Color {
        self.readable(self.accent)
    }
    /// `hue` as a text colour on a surface of this theme.
    pub fn readable(&self, hue: Color) -> Color {
        if self.is_light() {
            hue.darker(0.35)
        } else {
            hue.interpolated_with(self.text, 0.34)
        }
    }
    /// Text on a plate filled with `fill`.
    pub fn ink_on(&self, fill: Color) -> Color {
        match (fill.perceived_brightness() > 0.55, self.is_light()) {
            (true, true) => self.text,
            (true, false) => self.panel_sunken,
            (false, true) => Color::WHITE,
            (false, false) => self.text,
        }
    }
    /// Effects, devices, automation.
    pub fn violet(&self) -> Color {
        self.effects
    }
    /// The running transport, the playhead and the time.
    pub fn cyan(&self) -> Color {
        self.time
    }
}

impl Palette {
    /// Browser section hue, `section` 0..=10. The signature look does not use the hues of subjects; no screen reads them now.
    pub fn browser_colour(&self, section: usize) -> Color {
        const BASE: [u32; BROWSER_COUNT] = [
            0xff3d8bff, 0xfff2b51d, 0xffa66bff, 0xffff8a2b, 0xff3ecf5e, 0xff22cfe0, 0xff8bc34a,
            0xff1fb5a4, 0xfff0529c, 0xff5b6cf0, 0xffe9423d,
        ];
        adapt(self, BASE[section.min(BROWSER_COUNT - 1)])
    }
    /// Editor-bar tab hue, `tab` 0..=4.
    pub fn editor_colour(&self, tab: usize) -> Color {
        const BASE: [u32; EDITOR_COUNT] =
            [0xff3d8bff, 0xffa66bff, 0xffff8a2b, 0xff3ecf5e, 0xff1fb5a4];
        adapt(self, BASE[tab.min(EDITOR_COUNT - 1)])
    }
}

pub const BROWSER_COUNT: usize = 11;
pub const EDITOR_COUNT: usize = 5;

/// The 8 track colours.
pub const TRACK_COLOURS: [Color; 8] = [
    Color::argb(0xff4aa8ff),
    Color::argb(0xff3ecf8e),
    Color::argb(0xffe9b949),
    Color::argb(0xffff8a3d),
    Color::argb(0xffc678dd),
    Color::argb(0xfff06292),
    Color::argb(0xff26c6da),
    Color::argb(0xff9ccc65),
];

// The design tokens. The workspace (Studio) and the Dashboard take their sizes from here, and their colours from
// `Palette`; the values are the workspace's, which is the reference for the look of the whole application.

/// Heights of controls.
pub mod ctl {
    pub const XS: i32 = 18;
    pub const SM: i32 = 24;
    pub const MD: i32 = 28;
    pub const LG: i32 = 32;
    pub const RAIL: i32 = 34;
    pub const XL: i32 = 44;
}
/// The corners. Everything that is drawn with a surface takes its corner from here.
pub mod radius {
    /// Colour bars, meters, scroll thumbs, steps.
    pub const TINY: f32 = 2.0;
    /// Controls up to 22 px high, clips, chips.
    pub const SMALL: f32 = 4.0;
    pub const CONTROL: f32 = 6.0;
    /// The recessed search and text fields.
    pub const FIELD: f32 = 6.0;
    /// Panels, cards, menus.
    pub const CARD: f32 = 8.0;
    pub const DIALOG: f32 = 10.0;

    /// The corner of a control whose smaller side is `side`.
    pub fn of(side: f32) -> f32 {
        if side < 12.0 {
            (side * 0.5).min(3.0)
        } else if side <= 22.0 {
            SMALL
        } else {
            CONTROL
        }
    }
    /// The corner of a box of any size: a control, or a panel or card from 64 px up.
    pub fn for_rect(r: yamaar_gfx::Rect) -> f32 {
        let side = r.w.min(r.h);
        if side >= 64.0 {
            CARD
        } else {
            of(side)
        }
    }
}
pub mod type_scale {
    pub const CAPTION: f32 = 10.5;
    pub const CONTROL: f32 = 11.5;
    /// The label of a button, and running text.
    pub const BODY: f32 = 12.5;
    /// The rows of the sidebar and the titles of its strips.
    pub const ROW: f32 = 13.0;
    pub const TITLE: f32 = 14.0;
    pub const DIALOG: f32 = 17.0;
    pub const DISPLAY: f32 = 22.0;
}
/// Distances between and inside panels.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
}
/// Sides of glyphs and of the plates they sit on.
pub mod icon {
    pub const SMALL: f32 = 14.0;
    pub const ROW: f32 = 18.0;
    pub const PLATE: f32 = 34.0;
}
/// How strongly a hue shows in each state of a control.
pub mod state {
    /// The wash over a row under the pointer, and over the chosen one.
    pub const HOVER: f32 = 0.07;
    pub const SELECTED: f32 = 0.14;
    /// Text and glyph of a control that is off.
    pub const DISABLED: f32 = 0.5;
}
pub mod dim {
    pub const HEADER_H: i32 = 52;
    pub const RAIL_W: i32 = 44;
    /// The title strip of a panel, with the line under it.
    pub const STRIP: i32 = 30;
    /// The colour band on top of a mixer strip or a card.
    pub const BAND: i32 = 4;
    pub const RULER: i32 = 24;
    pub const TOOLBAR: i32 = 36;
    pub const FOOTER: i32 = 24;
    pub const TAB_BAR: i32 = 30;
    pub const TRACK_LIST_W: i32 = 224;
    pub const SPLITTER: i32 = 5;
}

/// An opaque colour from hue (degrees, any value; wrapped to 0..360), saturation and value (0..1). The colour picker
/// works in these units.
pub fn hsv_to_color(hue: f32, sat: f32, val: f32) -> Color {
    let h = hue.rem_euclid(360.0) / 60.0;
    let s = sat.clamp(0.0, 1.0);
    let v = val.clamp(0.0, 1.0);
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let byte = |x: f32| (x * 255.0).round() as u8;
    Color::rgb(byte(r), byte(g), byte(b))
}

/// Hue (0..360), saturation and value (0..1) of a colour. A grey has hue 0.
pub fn color_to_hsv(c: Color) -> (f32, f32, f32) {
    let r = c.r as f32 / 255.0;
    let g = c.g as f32 / 255.0;
    let b = c.b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let hue = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let sat = if max == 0.0 { 0.0 } else { d / max };
    (hue, sat, max)
}

/// The eight digits the theme files and the preferences keep a custom colour in: alpha, red, green, blue (`AARRGGBB`).
pub fn colour_text(c: Color) -> String {
    format!("{:02X}{:02X}{:02X}{:02X}", c.a, c.r, c.g, c.b)
}

/// Reads a colour written by `colour_text`. Only exactly eight hex digits are accepted; anything else is `None`.
pub fn parse_colour_text(text: &str) -> Option<Color> {
    let t = text.trim();
    if t.len() != 8 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(t, 16).ok()?;
    Some(Color::rgba(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
        (v >> 24) as u8,
    ))
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    #[test]
    fn hsv_primaries_and_grey_are_exact() {
        assert_eq!(hsv_to_color(0.0, 1.0, 1.0), Color::rgb(255, 0, 0));
        assert_eq!(hsv_to_color(120.0, 1.0, 1.0), Color::rgb(0, 255, 0));
        assert_eq!(hsv_to_color(240.0, 1.0, 1.0), Color::rgb(0, 0, 255));
        assert_eq!(hsv_to_color(0.0, 0.0, 0.5), Color::rgb(128, 128, 128));
        assert_eq!(
            hsv_to_color(-120.0, 1.0, 1.0),
            hsv_to_color(240.0, 1.0, 1.0),
            "hue wraps"
        );
    }

    #[test]
    fn colour_to_hsv_and_back_is_the_same_colour() {
        for c in [
            Color::rgb(12, 200, 90),
            Color::rgb(250, 10, 128),
            Color::rgb(33, 33, 40),
            Color::rgb(255, 255, 255),
        ] {
            let (h, s, v) = color_to_hsv(c);
            let back = hsv_to_color(h, s, v);
            assert!((back.r as i32 - c.r as i32).abs() <= 1, "{c:?} -> {back:?}");
            assert!((back.g as i32 - c.g as i32).abs() <= 1);
            assert!((back.b as i32 - c.b as i32).abs() <= 1);
        }
    }

    #[test]
    fn colour_text_is_eight_digits_alpha_first_and_strict() {
        let c = Color::rgba(0x1A, 0x2B, 0x3C, 0xFF);
        assert_eq!(colour_text(c), "FF1A2B3C");
        assert_eq!(parse_colour_text("FF1A2B3C"), Some(c));
        assert_eq!(parse_colour_text("ff1a2b3c"), Some(c), "either case");
        assert_eq!(
            parse_colour_text("  FF1A2B3C "),
            Some(c),
            "surrounding spaces"
        );
        assert_eq!(parse_colour_text(""), None);
        assert_eq!(
            parse_colour_text("1A2B3C"),
            None,
            "six digits are not a colour"
        );
        assert_eq!(parse_colour_text("#FF1A2B3C"), None, "no hash");
        assert_eq!(parse_colour_text("FF1A2B3G"), None, "not hex");
    }
}
