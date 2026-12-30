//! The YamAarStudio material: plates, surfaces and glyph forms, as shared drawing functions. The light still comes from the
//! top left and a control still stands a little above its panel, but only just: a few levels from corner to corner and a
//! faint shadow. Geometry and depth steps are those of the original application; edge strokes snap to whole device pixels.

use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, LinearGradient, Path, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub selected: bool,
    pub enabled: bool,
}
impl Default for Style {
    fn default() -> Self {
        Style {
            selected: false,
            enabled: true,
        }
    }
}

/// A glyph's material, lit from the top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub light: Color,
    pub base: Color,
    pub dark: Color,
    pub rim: Color,
}

fn tone_from(body: Color, s: Style) -> Tone {
    let base = if s.enabled {
        body
    } else {
        body.with_alpha_f(0.4)
    };
    Tone {
        light: base.brighter(0.55),
        base,
        dark: base.darker(0.55),
        rim: Color::WHITE.with_alpha_f(if s.selected { 0.75 } else { 0.45 }),
    }
}

/// The tone of a flat form in `colour`.
pub fn flat_tone(colour: Color, enabled: bool) -> Tone {
    tone_from(
        colour,
        Style {
            selected: false,
            enabled,
        },
    )
}

/// The neutral metal of the sidebar (text blended with the raised panel); the accent when selected.
pub fn tone_for(p: &Palette, s: Style) -> Tone {
    let body = if s.selected {
        p.accent.brighter(0.25)
    } else {
        p.text.interpolated_with(p.panel_raised, 0.45)
    };
    tone_from(body, s)
}

/// The same material in a category hue; a fully transparent hue gives [`tone_for`].
pub fn tone_for_hue(p: &Palette, s: Style, hue: Color) -> Tone {
    if hue.a == 0 {
        return tone_for(p, s);
    }
    let body = if s.selected {
        hue.brighter(0.25)
    } else {
        p.text
            .interpolated_with(p.panel_raised, 0.45)
            .interpolated_with(hue, 0.55)
    };
    tone_from(body, s)
}

/// How much depth a control of a given size gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depth {
    pub shadow: f32,
    pub rim: f32,
    pub glyph: f32,
    pub glyph_depth: f32,
}
impl Depth {
    pub const FULL: Depth = Depth {
        shadow: 1.0,
        rim: 1.0,
        glyph: 0.66,
        glyph_depth: 1.0,
    };
    pub const MEDIUM: Depth = Depth {
        shadow: 0.70,
        rim: 0.85,
        glyph: 0.66,
        glyph_depth: 0.75,
    };
    pub const LIGHT: Depth = Depth {
        shadow: 0.45,
        rim: 0.70,
        glyph: 0.70,
        glyph_depth: 0.50,
    };
    /// >= 36 px full, 24..36 medium, below light.
    pub fn for_size(side: f32) -> Depth {
        if side >= 36.0 {
            Depth::FULL
        } else if side >= 24.0 {
            Depth::MEDIUM
        } else {
            Depth::LIGHT
        }
    }
}

/// Surface options of [`draw_surface`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub hover: bool,
    pub pressed: bool,
    /// No shadow (a control that sits inside another one).
    pub flat: bool,
    /// `None`: the theme accent.
    pub hue: Option<Color>,
    /// `None`: `radius::of` the smaller side.
    pub corner: Option<f32>,
}

fn reduced(r: Rect, v: f32) -> Rect {
    r.inflate(-v)
}

/// A glyph form: almost one colour, a hair lighter at the lit edge, with a faint shadow below.
/// `u` is the glyph unit (glyph side / 24); `depth` scales the shadow offset.
pub fn solid(c: &mut Canvas, path: &Path, t: &Tone, u: f32, depth: f32) {
    let b = path.bounds();
    c.save();
    c.translate(0.0, 1.3 * u * depth);
    c.fill_path(path, Color::BLACK.with_alpha_f(0.16));
    c.restore();
    let from = Point::new(b.x, b.y);
    c.fill_path_linear(
        path,
        LinearGradient::new(
            from,
            t.base.interpolated_with(t.light, 0.16),
            Point::new(b.right(), b.bottom()),
            t.base.interpolated_with(t.dark, 0.16),
        ),
    );
    c.stroke_path_linear(
        path,
        0.7 * u,
        LinearGradient::new(
            from,
            t.base.with_alpha(t.base.a / 2),
            Point::new(b.x + b.w * 0.5, b.bottom()),
            t.base.with_alpha(0),
        ),
    );
}

/// The hairline of light along the lit edge of a plate.
fn lit_rim(plate: Rect, strength: f32) -> LinearGradient {
    LinearGradient::new(
        Point::new(plate.x, plate.y),
        Color::WHITE.with_alpha_f(0.07 * strength),
        Point::new(plate.x + plate.w * 0.5, plate.bottom()),
        Color::WHITE.with_alpha(0),
    )
}

/// Where the glyph of a square plate goes: the top-left of its 24 x 24 grid and the unit `u` (glyph side / 24).
pub fn plate_glyph(area: Rect, depth: Depth) -> (Point, f32) {
    let glyph = area.w.min(area.h) * depth.glyph;
    let cen = area.center();
    (
        Point::new(cen.x - glyph * 0.5, cen.y - glyph * 0.5),
        glyph / 24.0,
    )
}

/// The raised square plate. Returns the glyph origin (top-left of its 24 x 24 grid) and the unit `u` (glyph side / 24).
/// `hover` draws the same white wash `draw_surface` uses for an ordinary button (suppressed when selected or
/// disabled): the reference app's shared button LookAndFeel backs every button, plate-style sidebar rail buttons
/// included, so a plate is exactly as hover-aware as any other button there.
pub fn draw_plate(
    c: &mut Canvas,
    p: &Palette,
    area: Rect,
    style: Style,
    depth: Depth,
) -> (Point, f32) {
    draw_plate_ex(c, p, area, style, depth, false)
}

/// `draw_plate` with an explicit hover flag.
pub fn draw_plate_ex(
    c: &mut Canvas,
    p: &Palette,
    area: Rect,
    style: Style,
    depth: Depth,
    hover: bool,
) -> (Point, f32) {
    let at = plate_glyph(area, depth);
    let side = area.w.min(area.h);
    let cen = area.center();
    let area = Rect::new(cen.x - side * 0.5, cen.y - side * 0.5, side, side);
    let face = Face {
        plate: reduced(area, side * 0.04),
        drop: side * 0.04 * depth.shadow,
        corner: radius::of(side),
        depth,
        hue: p.accent,
        hover,
        pressed: false,
        shadow: true,
    };
    face.draw(c, p, style);
    at
}

/// Top left and bottom right of a face.
fn plate_colours(p: &Palette, selected: bool, hue: Color) -> (Color, Color) {
    let face = p.surface();
    if selected {
        (
            face.interpolated_with(hue, 0.27),
            face.interpolated_with(hue, 0.19),
        )
    } else {
        (face.brighter(0.035), face.darker(0.05))
    }
}

/// What every plate, button, tab and chip is made of.
struct Face {
    plate: Rect,
    /// How far the shadow lies below the plate.
    drop: f32,
    corner: f32,
    depth: Depth,
    hue: Color,
    hover: bool,
    pressed: bool,
    shadow: bool,
}

impl Face {
    fn draw(&self, c: &mut Canvas, p: &Palette, style: Style) {
        let (plate, corner) = (self.plate, self.corner);
        if self.shadow && !style.selected {
            let strength = 0.24 * self.depth.shadow * if self.pressed { 0.5 } else { 1.0 };
            c.fill_rounded_rect(
                plate.translate(0.0, self.drop),
                corner,
                Color::BLACK.with_alpha_f(strength),
            );
        }
        let (mut top, mut bottom) = plate_colours(p, style.selected, self.hue);
        if self.pressed {
            top = top.darker(0.18);
            bottom = bottom.darker(0.12);
        }
        if !style.enabled {
            top = top.interpolated_with(p.panel, 0.55);
            bottom = bottom.interpolated_with(p.panel, 0.55);
        }
        c.fill_rounded_rect_linear(
            plate,
            corner,
            LinearGradient::new(
                Point::new(plate.x, plate.y),
                top,
                Point::new(plate.right(), plate.bottom()),
                bottom,
            ),
        );
        if style.selected {
            c.stroke_rounded_rect(plate, corner, 1.0, self.hue.with_alpha_f(0.62));
        } else {
            c.stroke_rounded_rect_linear(plate, corner, 1.0, lit_rim(plate, self.depth.rim));
            if self.hover && style.enabled {
                let wash = if self.pressed { 0.03 } else { 0.07 };
                c.fill_rounded_rect(plate, corner, p.text.with_alpha_f(wash));
            }
        }
    }
}

/// The same raised material for a control of any shape (button, pill, tab); hover and pressed states are drawn here too.
pub fn draw_surface(
    c: &mut Canvas,
    p: &Palette,
    bounds: Rect,
    style: Style,
    depth: Depth,
    s: Surface,
) {
    let side = bounds.w.min(bounds.h);
    let face = Face {
        plate: reduced(bounds, (side * 0.04).min(1.0)),
        drop: if s.pressed {
            0.0
        } else {
            (side * 0.04).min(1.5) * depth.shadow
        },
        corner: s.corner.unwrap_or_else(|| radius::of(side)),
        depth,
        hue: s.hue.unwrap_or(p.accent),
        hover: s.hover,
        pressed: s.pressed,
        shadow: !s.flat,
    };
    face.draw(c, p, style);
}

/// The same material for a very wide control, one colour over its whole width.
pub fn draw_wide_surface(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    style: Style,
    corner: f32,
    hover: bool,
) {
    let (top, _) = plate_colours(p, style.selected, p.accent);
    c.fill_rounded_rect(r, corner, top);
    let edge = if style.selected {
        p.accent.with_alpha_f(0.62)
    } else {
        p.line()
    };
    c.stroke_rounded_rect(r, corner, 1.0, edge);
    if hover && style.enabled && !style.selected {
        c.fill_rounded_rect(r, corner, p.text.with_alpha_f(0.07));
    }
}

/// Rounds the corners of a panel that is already painted: what lies outside the curve is covered with `gap`, the colour
/// between the panels, and a hairline follows the edge. The panel keeps every pixel of its place.
pub fn round_panel(c: &mut Canvas, p: &Palette, r: Rect, gap: Color) {
    let q = radius::CARD;
    if r.w < 4.0 * q || r.h < 3.0 * q {
        return;
    }
    for (x, y, dx, dy) in [
        (r.x, r.y, 1.0, 1.0),
        (r.right(), r.y, -1.0, 1.0),
        (r.right(), r.bottom(), -1.0, -1.0),
        (r.x, r.bottom(), 1.0, -1.0),
    ] {
        let mut wedge = vec![(x, y)];
        wedge.extend((0..=8).map(|k| {
            let a = k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
            (x + dx * q * (1.0 - a.cos()), y + dy * q * (1.0 - a.sin()))
        }));
        c.fill_polygon(&wedge, gap);
    }
    // only the strips that hold the line: the canvas looks at every pixel of the shape, and a panel is most of the window
    let (o, i) = (r.inflate(1.0), q + 1.0);
    for strip in [
        Rect::new(o.x, o.y, o.w, i),
        Rect::new(o.x, o.bottom() - i, o.w, i),
        Rect::new(o.x, o.y + i, i, o.h - 2.0 * i),
        Rect::new(o.right() - i, o.y + i, i, o.h - 2.0 * i),
    ] {
        c.save();
        c.clip_rect(strip);
        c.stroke_rounded_rect(r, q, 1.0, p.line());
        c.restore();
    }
}

/// Readable text / glyph colour for a control that is on, in `hue`, on its selected surface.
pub fn on_text_colour(p: &Palette, hue: Color) -> Color {
    p.readable(hue)
}
