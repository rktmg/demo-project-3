//! LookAndFeel controls (original `YamAarLookAndFeel` / `UiWidgets.h`): compact knob, labelled surface button.
//! STATUS: MiniKnob and text IconButton PAINTERS only. Input handling, menus, tooltips,
//! sliders and combo boxes are built where the state lives (`app/*.rs`, `fxeditor`, `settings/`), not in this module.

use crate::glyphs::{draw as draw_glyph, push_poly, stroke_outline, Glyph, Look};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{self, Depth, Style, Surface};
use crate::palette::{dim, icon, radius, space, state, type_scale, Palette};
use yamaar_gfx::{Canvas, Color, Path, Point, Rect};

const PI: f32 = std::f32::consts::PI;

/// JUCE arc (angle 0 = 12 o'clock, clockwise) as a polyline.
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() * r).ceil() as usize).clamp(6, 96);
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (cx + r * a.sin(), cy - r * a.cos())
        })
        .collect()
}

/// `value` is the proportion 0..1 of the range; `bipolar` when the range includes negative numbers (pan).
pub fn draw_mini_knob(
    c: &mut Canvas,
    p: &Palette,
    b: Rect,
    value: f32,
    bipolar: bool,
    enabled: bool,
) {
    let side = b.w.min(b.h) - 2.0;
    if side < 6.0 {
        return;
    }
    let cc = b.center();
    let (cx, cy) = (cc.x, cc.y);
    let r = side * 0.5;
    let arc_r = r - 1.0;
    let stroke = if side >= 16.0 { 2.0 } else { 1.5 };
    let (start, end) = (PI * 1.25, PI * 2.75);
    let angle = start + value * (end - start);
    let mid = start + 0.5 * (end - start);
    let accent = if enabled { p.accent } else { p.text_dim };

    let track = stroke_outline(&arc(cx, cy, arc_r, start, end), stroke * 0.5, false);
    c.fill_path(&track, p.border.interpolated_with(p.text_dim, 0.25));
    let (v0, v1) = if bipolar {
        (mid.min(angle), mid.max(angle))
    } else {
        (start, angle)
    };
    let val = stroke_outline(&arc(cx, cy, arc_r, v0, v1), stroke * 0.5, false);
    c.fill_path(&val, accent);

    let body_r = (r - stroke - 1.5).max(2.0);
    c.fill_circle(Point::new(cx, cy), body_r, p.panel_raised);
    let col = if enabled { p.text } else { p.text_dim };
    let (s, co) = angle.sin_cos();
    c.draw_line(
        Point::new(cx + s * body_r * 0.25, cy - co * body_r * 0.25),
        Point::new(cx + s * body_r * 0.95, cy - co * body_r * 0.95),
        1.4,
        col,
    );
    if bipolar {
        c.fill_rect_aa(Rect::new(cx - 0.5, cy - r, 1.0, 1.5), p.text_dim);
    }
}

/// The original's text IconButton (non-flat): raised surface + bold 12.5 label; `hue` is the on-colour (role colour).
pub fn draw_text_button(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    on: bool,
    hue: Color,
    hover: bool,
    down: bool,
    enabled: bool,
) {
    draw_text_button_sized(
        c,
        p,
        f,
        b,
        label,
        on,
        hue,
        hover,
        down,
        enabled,
        type_scale::BODY,
    );
}

/// `draw_text_button` with an explicit label size.
pub fn draw_text_button_sized(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    on: bool,
    hue: Color,
    hover: bool,
    down: bool,
    enabled: bool,
    size: f32,
) {
    let side = b.w.min(b.h);
    if !enabled {
        c.save();
    }
    material::draw_surface(
        c,
        p,
        b,
        Style {
            selected: on,
            enabled,
        },
        Depth::for_size(side),
        Surface {
            hover,
            pressed: down,
            flat: false,
            hue: if on { Some(hue) } else { None },
            corner: None,
        },
    );
    let fg = if !enabled {
        p.text_dim.with_alpha_f(state::DISABLED)
    } else if on {
        material::on_text_colour(p, hue)
    } else if label.len() == 1 {
        // R, M, S: a row of them on every track, quiet until one is on
        p.text_soft()
    } else {
        p.text
    };
    let inner = b.inflate(-1.0);
    let area = Rect::new(
        inner.x,
        inner.y + if down { 1.0 } else { 0.0 },
        inner.w,
        inner.h,
    );
    draw_text(c, &f.bold, label, area, size, Justify::Centre, fg);
    if !enabled {
        c.restore();
    }
}

/// Three stacked dots (the track-menu icon), centred in `b`.
pub fn draw_menu_dots(c: &mut Canvas, p: &Palette, b: Rect) {
    let cc = b.center();
    for k in [-1.0f32, 0.0, 1.0] {
        c.fill_circle(Point::new(cc.x, cc.y + k * 4.2), 1.4, p.text_soft());
    }
}

/// Combo box: a recessed field with its edge (the accent while it has the focus), a chevron, 16 px (at most 0.85 h) text.
pub fn draw_combo(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    text: &str,
    focused: bool,
    enabled: bool,
) {
    let border = if focused { p.accent } else { p.border };
    let r = b.inflate(-0.5);
    let corner = radius::of(b.h);
    c.fill_rounded_rect(r, corner, p.panel_sunken);
    c.stroke_rounded_rect(r.inflate(0.5), corner, 1.0, border);
    let (ax, ay) = (b.x + b.w - 16.5, b.y + b.h * 0.5);
    let ccol = if enabled {
        p.text_soft()
    } else {
        p.text.with_alpha_f(0.4)
    };
    c.draw_line(
        Point::new(ax - 5.0, ay - 1.5),
        Point::new(ax, ay + 4.0),
        1.7,
        ccol,
    );
    c.draw_line(
        Point::new(ax, ay + 4.0),
        Point::new(ax + 5.0, ay - 1.5),
        1.7,
        ccol,
    );
    let size = (b.h * 0.85).min(16.0);
    let col = if enabled {
        p.text
    } else {
        p.text.with_alpha_f(0.5)
    };
    draw_text(
        c,
        &f.regular,
        text,
        Rect::new(
            b.x + 1.0 + COMBO_TEXT_INSET,
            b.y + 1.0,
            b.w - b.h - 1.0,
            b.h - 2.0,
        ),
        size,
        Justify::Left,
        col,
    );
}
const COMBO_TEXT_INSET: f32 = 6.0;

/// `PropertyField`: dim 10.5 caption, sunken box (r 3) with border, centred 12 px value (half alpha when disabled).
pub fn draw_property_field(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    caption: &str,
    caption_w: f32,
    value: &str,
    enabled: bool,
) {
    let bb = Rect::new(b.x, b.y + 4.0, b.w, b.h - 8.0);
    draw_text(
        c,
        &f.regular,
        caption,
        Rect::new(bb.x, bb.y, caption_w, bb.h),
        type_scale::CAPTION,
        Justify::Left,
        p.text_dim,
    );
    let boxr = Rect::new(bb.x + caption_w, bb.y, bb.w - caption_w, bb.h);
    c.fill_rounded_rect(boxr, radius::SMALL, p.panel_sunken);
    c.stroke_rounded_rect(boxr, radius::SMALL, 1.0, p.line());
    let v = Rect::new(
        b.x + caption_w + 2.0,
        b.y + 4.0,
        b.w - caption_w - 4.0,
        b.h - 8.0,
    );
    draw_text(
        c,
        &f.regular,
        value,
        v,
        12.0,
        Justify::Centre,
        if enabled {
            p.text
        } else {
            p.text.with_alpha_f(0.5)
        },
    );
}

// ---- shared by the workspace and the Dashboard ----

/// The logo tile: "Y" on the accent.
pub fn draw_logo(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect) {
    let u = r.w / 28.0;
    c.fill_rounded_rect(r, radius::CARD * u, p.accent);
    let t = Rect::new(r.x - u, r.y - 2.0 * u, r.w + 2.0 * u, r.h + 4.0 * u);
    draw_text(
        c,
        &f.bold,
        "Y",
        t,
        type_scale::DIALOG * u,
        Justify::Centre,
        p.ink_on(p.accent),
    );
}

/// A plate in one colour: used for the one main button of a page.
pub fn draw_lit_pill(c: &mut Canvas, r: Rect, col: Color) {
    c.fill_rounded_rect(r.inflate(0.5), radius::CONTROL, col);
}

/// A recessed field and its edge.
pub fn draw_well(c: &mut Canvas, p: &Palette, b: Rect, edge: Color) {
    c.fill_rounded_rect(b.inflate(-0.5), radius::FIELD, p.panel_sunken);
    c.stroke_rounded_rect(b, radius::FIELD, 1.0, edge);
}

/// A small square key inside a recessed card (Play, Stop, Loop of the players, the lists of a page).
pub fn draw_key(c: &mut Canvas, p: &Palette, r: Rect, on: bool) {
    draw_key_hover(c, p, r, on, false);
}
pub fn draw_key_hover(c: &mut Canvas, p: &Palette, r: Rect, on: bool, hover: bool) {
    let corner = radius::of(r.h);
    let (fill, edge) = if on {
        (
            p.surface().interpolated_with(p.accent, 0.24),
            p.accent.with_alpha_f(0.62),
        )
    } else {
        (p.surface(), p.line())
    };
    c.fill_rounded_rect(r.inflate(-0.5), corner, fill);
    if hover {
        c.fill_rounded_rect(r.inflate(-0.5), corner, p.text.with_alpha_f(state::HOVER));
    }
    c.stroke_rounded_rect(r, corner, 1.0, edge);
}

/// The track of a small volume slider, filled up to its thumb at `x`, and the thumb.
pub fn draw_small_slider(c: &mut Canvas, p: &Palette, track: Rect, x: f32, thumb: f32) {
    let corner = track.h * 0.5;
    c.fill_rounded_rect(track, corner, p.border);
    c.fill_rounded_rect(
        Rect::new(track.x, track.y, (x - track.x).clamp(0.0, track.w), track.h),
        corner,
        p.accent,
    );
    c.fill_circle(
        Point::new(x, track.y + track.h * 0.5),
        thumb,
        p.accent_text(),
    );
}

/// The magnifier of a search field: a ring around `at`, and its handle.
pub fn draw_magnifier(c: &mut Canvas, p: &Palette, at: Point) {
    let col = p.text_dim;
    c.stroke_circle(at, 4.2, 1.5, col);
    c.draw_line(
        Point::new(at.x + 3.2, at.y + 3.2),
        Point::new(at.x + 6.4, at.y + 6.4),
        1.7,
        col,
    );
}

/// A filled five-point star `h` high.
pub fn draw_star(c: &mut Canvas, cen: Point, h: f32, col: Color) {
    c.fill_path(&star_path(cen, h), col);
}
pub fn star_path(cen: Point, h: f32) -> Path {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { h * 0.5 } else { h * 0.2 };
            let a = -std::f32::consts::FRAC_PI_2 + k as f32 * PI / 5.0;
            (cen.x + r * a.cos(), cen.y + r * a.sin())
        })
        .collect();
    let mut path = Path::new();
    push_poly(&mut path, &pts);
    path
}

/// The title strip at the top of a panel, and the line under it.
pub fn draw_strip(c: &mut Canvas, p: &Palette, f: &UiFonts, panel: Rect, title: &str) {
    let h = dim::STRIP as f32;
    draw_text(
        c,
        &f.bold,
        title,
        Rect::new(panel.x + space::M, panel.y, panel.w - 2.0 * space::M, h),
        type_scale::ROW,
        Justify::Left,
        p.text,
    );
    c.fill_rect(Rect::new(panel.x, panel.y + h, panel.w, 1.0), p.line());
}

/// One row of a sidebar (30 px high), of the Browser as of the Dashboard: the wash of the chosen one, the glyph (a star without
/// one) and the label. The chosen row is in the accent, the others in the quiet colour of a label.
pub fn draw_side_row(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    glyph: Option<Glyph>,
    label: &str,
    selected: bool,
    hover: bool,
) {
    if selected || hover {
        c.fill_rounded_rect(
            Rect::new(b.x + 2.0, b.y + 1.0, b.w - 4.0, b.h - 2.0),
            radius::CONTROL,
            if selected {
                p.accent.with_alpha_f(state::SELECTED)
            } else {
                p.text.with_alpha_f(state::HOVER)
            },
        );
    }
    let col = if selected {
        p.accent_text()
    } else {
        p.text_soft()
    };
    let side = icon::ROW;
    let ic = Rect::new(b.x + 10.0 + 1.0, b.y + (b.h - side) * 0.5, side, side);
    match glyph {
        None => draw_star(c, Point::new(ic.x + 9.0, ic.y + 9.0), side, col),
        Some(g) => {
            let gs = side.min(icon::SMALL).max(side * 0.74);
            let cc = ic.center();
            draw_glyph(
                c,
                p,
                g,
                Rect::new(cc.x - gs * 0.5, cc.y - gs * 0.5, gs, gs),
                Look {
                    style: Style::default(),
                    hue: None,
                    mono: Some(col),
                    depth: Depth::for_size(side).glyph_depth,
                },
            );
        }
    }
    let font = if selected { &f.bold } else { &f.regular };
    draw_text(
        c,
        font,
        label,
        Rect::new(b.x + 10.0 + 20.0 + 8.0, b.y, b.w - 38.0, b.h),
        type_scale::ROW,
        Justify::Left,
        if selected || hover {
            p.text
        } else {
            p.text_soft()
        },
    );
}
