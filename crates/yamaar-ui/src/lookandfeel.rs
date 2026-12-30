//! The original's `YamAarLookAndFeel` controls (Theme/YamAarLookAndFeel.cpp): rotary and linear sliders, toggle button,
//! scroll bar, pop-up menu background, tooltip, in-window menu bar and the title bar with its three window buttons.
//! STATUS: painters transcribed from the JUCE source. There is no original capture of a stand-alone instance of these
//! controls, so they are NOT pixel-measured (the combo box and the raised buttons are in `controls`, which follow the
//! captures). Text uses the OS font at the source's nominal sizes. No input, no pop-up menu items / layout logic.

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{self, Depth, Style, Surface};
use crate::palette::{radius, type_scale, Palette};
use yamaar_gfx::{Canvas, Color, Path, Point, Rect};

pub const SCROLLBAR_W: f32 = 10.0;
pub const TITLE_BAR_H: f32 = 28.0;
pub const WINDOW_BUTTON_W: f32 = 46.0;
pub const MENU_NAMES: [&str; 6] = ["File", "Edit", "View", "Options", "Window", "Help"];
pub const BRANDING: &str = "YamAarStudio";

/// JUCE `addCentredArc` convention: 0 = up, clockwise.
fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Path {
    let n = (((to - from).abs() * r / 1.2).ceil() as usize).clamp(4, 120);
    let mut p = Path::new();
    for i in 0..=n {
        let a = from + (to - from) * i as f32 / n as f32;
        let (x, y) = (cx + r * a.sin(), cy - r * a.cos());
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    p
}

/// `pos` 0..1 inside `start..end` (JUCE's default rotary range is 1.2 pi .. 2.8 pi).
pub fn draw_rotary_slider(
    c: &mut Canvas,
    p: &Palette,
    b: Rect,
    pos: f32,
    start: f32,
    end: f32,
    bipolar: bool,
    enabled: bool,
) {
    let b = b.inflate(-2.0);
    let radius = b.w.min(b.h) * 0.5;
    let cen = b.center();
    let angle = start + pos * (end - start);
    let accent = if enabled { p.accent } else { p.text_dim };
    let arc_r = radius - 2.0;
    c.stroke_path(&arc(cen.x, cen.y, arc_r, start, end), 2.5, p.border);
    let mid = start + 0.5 * (end - start);
    let (a0, a1) = if bipolar {
        (mid.min(angle), mid.max(angle))
    } else {
        (start, angle)
    };
    c.stroke_path(&arc(cen.x, cen.y, arc_r, a0, a1), 2.5, accent);
    let body_r = radius - 5.0;
    c.fill_circle(
        Point::new(cen.x, cen.y + 1.2),
        body_r,
        Color::BLACK.with_alpha_f(0.2),
    );
    c.fill_circle(cen, body_r, p.panel_raised);
    let (s, co) = angle.sin_cos();
    let pt = |x: f32, y: f32| (cen.x + x * co - y * s, cen.y + x * s + y * co);
    let top = -body_r + 1.5;
    let bot = top + body_r * 0.55;
    c.fill_polygon(
        &[pt(-1.1, top), pt(1.1, top), pt(1.1, bot), pt(-1.1, bot)],
        p.text,
    );
}

/// Horizontal slider: `b` is the slider area, `pos` the thumb x.
pub fn draw_linear_slider_h(
    c: &mut Canvas,
    p: &Palette,
    b: Rect,
    pos: f32,
    bipolar: bool,
    enabled: bool,
) {
    let accent = if enabled { p.accent } else { p.text_dim };
    let cy = b.y + b.h * 0.5;
    c.fill_rounded_rect(Rect::new(b.x, cy - 2.0, b.w, 4.0), radius::TINY, p.border);
    let zero = if bipolar { b.x + b.w * 0.5 } else { b.x };
    c.fill_rounded_rect(
        Rect::new(pos.min(zero), cy - 2.0, (pos - zero).abs(), 4.0),
        radius::TINY,
        accent,
    );
    if bipolar {
        c.fill_rect(Rect::new(zero - 0.5, cy - 5.0, 1.0, 10.0), p.line());
    }
    let thumb = if enabled { p.text } else { p.text_dim };
    c.fill_circle(Point::new(pos, cy), 5.0, thumb);
}

/// Vertical slider: `pos` is the thumb y.
pub fn draw_linear_slider_v(c: &mut Canvas, p: &Palette, b: Rect, pos: f32, enabled: bool) {
    let accent = if enabled { p.accent } else { p.text_dim };
    let cx = b.x + b.w * 0.5;
    let groove = Rect::new(cx - 2.0, b.y, 4.0, b.h);
    c.fill_rounded_rect(groove, radius::TINY, p.panel_sunken);
    c.stroke_rounded_rect(groove, radius::TINY, 1.0, p.line());
    c.fill_rounded_rect(
        Rect::new(groove.x, pos, groove.w, groove.bottom() - pos),
        radius::TINY,
        accent,
    );
    let tw = (b.w - 2.0).min(26.0);
    let thumb = Rect::new(cx - tw * 0.5, pos - 6.0, tw, 12.0);
    material::draw_surface(
        c,
        p,
        thumb,
        Style {
            selected: false,
            enabled,
        },
        Depth::LIGHT,
        Surface {
            hover: false,
            pressed: false,
            flat: false,
            hue: None,
            corner: None,
        },
    );
    c.fill_rect(
        Rect::new(
            thumb.x + 3.0,
            thumb.y + thumb.h * 0.5 - 0.75,
            thumb.w - 6.0,
            1.5,
        ),
        accent,
    );
}

pub fn draw_toggle_button(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    text: &str,
    on: bool,
    enabled: bool,
    highlighted: bool,
) {
    let bx = Rect::new(b.x + 2.0, b.y + b.h * 0.5 - 8.0, 16.0, 16.0);
    // on: a filled box with its tick; off: a recessed one
    let (fill, edge) = match (on, enabled) {
        (true, true) if highlighted => (p.accent_text(), p.accent_text()),
        (true, true) => (p.accent, p.accent),
        (true, false) => (p.text_dim, p.text_dim),
        (false, _) if highlighted => (p.surface(), p.text_dim),
        (false, _) => (p.panel_sunken, p.border),
    };
    c.fill_rounded_rect(bx, radius::SMALL, fill);
    c.stroke_rounded_rect(bx, radius::SMALL, 1.0, edge);
    if on {
        let mut tick = Path::new();
        tick.move_to(bx.x + 3.5, bx.y + bx.h * 0.5);
        tick.line_to(bx.x + bx.w * 0.5 - 1.0, bx.bottom() - 4.5);
        tick.line_to(bx.right() - 3.0, bx.y + 4.0);
        c.stroke_path(&tick, 2.0, p.ink_on(fill));
    }
    draw_text(
        c,
        &f.regular,
        text,
        Rect::new(b.x + 24.0, b.y, b.w - 24.0, b.h),
        type_scale::BODY,
        Justify::Left,
        if enabled { p.text } else { p.text_dim },
    );
}

/// Scroll bar track plus thumb; `thumb_start` / `thumb_size` along the bar's axis.
pub fn draw_scrollbar(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    vertical: bool,
    thumb_start: f32,
    thumb_size: f32,
    over: bool,
    down: bool,
) {
    c.fill_rect(r, p.panel_sunken.with_alpha_f(0.5));
    let thumb = if vertical {
        Rect::new(r.x + 2.0, r.y + thumb_start, r.w - 4.0, thumb_size)
    } else {
        Rect::new(r.x + thumb_start, r.y + 2.0, thumb_size, r.h - 4.0)
    };
    let col = if over || down { p.text_dim } else { p.border };
    c.fill_rounded_rect(thumb, radius::for_rect(thumb), col);
}

pub fn draw_popup_menu_background(c: &mut Canvas, p: &Palette, w: f32, h: f32) {
    let r = Rect::new(0.0, 0.0, w, h);
    let corner = radius::for_rect(r);
    // a soft shadow lifts the menu off the screen
    for (grow, alpha) in [(4.0, 0.10), (2.0, 0.16), (0.5, 0.22)] {
        c.fill_rounded_rect(
            r.inflate(grow).translate(0.0, 2.0),
            corner + grow,
            Color::BLACK.with_alpha_f(alpha),
        );
    }
    c.fill_rounded_rect(r, corner, p.overlay());
    c.stroke_rounded_rect(r, corner, 1.0, p.border);
}

/// One pop-up menu row (highlighted = hovered).
pub fn draw_popup_menu_item(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    text: &str,
    highlighted: bool,
    enabled: bool,
) {
    if highlighted {
        let row = Rect::new(r.x + 4.0, r.y + 1.0, r.w - 8.0, r.h - 2.0);
        c.fill_rounded_rect(row, radius::CONTROL, p.accent.with_alpha_f(0.24));
    }
    draw_text(
        c,
        &f.regular,
        text,
        Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h),
        13.0,
        Justify::Left,
        if enabled { p.text } else { p.text_dim },
    );
}

/// The original's tooltip plate (`YamAarLookAndFeel::drawTooltip`) filling `b`: a raised gradient with a 4 px corner and a
/// fading highlight outline. Shared by every tooltip (see `crate::tooltip`).
pub fn draw_tooltip_box(c: &mut Canvas, p: &Palette, b: Rect) {
    let r = Rect::new(b.x + 0.5, b.y + 0.5, b.w - 1.0, b.h - 1.0);
    c.fill_rounded_rect(r, radius::CONTROL, p.overlay());
    c.stroke_rounded_rect(r, radius::CONTROL, 1.0, p.border);
}

/// A one-line tooltip of `w` x `h` at the origin (the look-and-feel gallery). The DAW's tips use `crate::tooltip::draw`.
pub fn draw_tooltip(c: &mut Canvas, p: &Palette, f: &UiFonts, text: &str, w: f32, h: f32) {
    draw_tooltip_box(c, p, Rect::new(0.0, 0.0, w, h));
    draw_text(
        c,
        &f.regular,
        text,
        Rect::new(6.0, 3.0, w - 12.0, h - 6.0),
        12.0,
        Justify::Left,
        p.text,
    );
}

/// Width of one menu-bar title: the upper-case text plus 28 px.
pub fn menu_item_width(f: &UiFonts, name: &str) -> f32 {
    f.bold.text_width(&name.to_uppercase(), 14.0) + 28.0
}

/// Where each menu title sits in the bar (x from 4, each `menu_item_width` wide, the full bar height).
pub fn menu_title_rects(f: &UiFonts) -> [Rect; 6] {
    let mut x = 4.0;
    let mut out = [Rect::ZERO; 6];
    for (i, name) in MENU_NAMES.iter().enumerate() {
        let iw = menu_item_width(f, name);
        out[i] = Rect::new(x, 0.0, iw, TITLE_BAR_H - 1.0);
        x += iw;
    }
    out
}

/// The menu bar: panel strip with a thin bottom border and the six titles (`open` / `hover` index the lit title).
fn draw_menu_titles(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    open: Option<usize>,
    hover: Option<usize>,
) {
    c.fill_rect(Rect::new(0.0, 0.0, w, TITLE_BAR_H), p.panel);
    c.fill_rect(Rect::new(0.0, TITLE_BAR_H - 1.0, w, 1.0), p.border);
    for (i, (name, t)) in MENU_NAMES.iter().zip(menu_title_rects(f)).enumerate() {
        let r = Rect::new(t.x + 1.0, 2.0, t.w - 2.0, TITLE_BAR_H - 1.0 - 4.0);
        if open == Some(i) {
            c.fill_rounded_rect(r, radius::for_rect(r), p.accent.with_alpha_f(0.35));
        } else if hover == Some(i) {
            c.fill_rounded_rect(r, radius::for_rect(r), p.hover);
        }
        draw_text(
            c,
            &f.bold,
            &name.to_uppercase(),
            t,
            14.0,
            Justify::Centre,
            p.text,
        );
    }
}

/// The menu bar and the branding, without window buttons: the strip the Studio window draws above its workspace while
/// the operating system draws the window frame.
pub fn draw_menu_strip(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    open: Option<usize>,
    hover: Option<usize>,
) {
    draw_menu_titles(c, p, f, w, open, hover);
    draw_branding(c, p, f, w, w);
}

fn draw_branding(c: &mut Canvas, p: &Palette, f: &UiFonts, w: f32, right_limit: f32) {
    // the box keeps the width it had when the name was written with two spaces, so the name stays centred on the same
    // point and is shown in the same window widths
    let text_w = f.bold.text_width(BRANDING, 16.0) + f.bold.text_width("  ", 16.0) + 8.0;
    let menu_end = 4.0 + 6.0 * 70.0;
    let bx = (w * 0.5 - text_w * 0.5).max(menu_end + 12.0);
    if bx + text_w + 12.0 <= right_limit {
        draw_text(
            c,
            &f.bold,
            BRANDING,
            Rect::new(bx, 0.0, text_w, TITLE_BAR_H - 1.0),
            16.0,
            Justify::Centre,
            p.accent.interpolated_with(p.text, 0.55),
        );
    }
}

/// The title bar row: the in-window menu bar at the left (`open` / `hover` index the lit title), the branding in the
/// middle where it fits, and the three 46 px window buttons at the right.
pub fn draw_title_bar(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    open: Option<usize>,
    hover: Option<usize>,
    maximised: bool,
) {
    draw_title_bar_states(c, p, f, w, open, hover, maximised, None, None, &|_| true);
}

/// `draw_title_bar` with the window controls' pointer state: `over` is the control under the pointer, `down` the one being
/// pressed (lit only while the pointer is still over it). The same drawing on every platform.
pub fn draw_title_bar_states(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    open: Option<usize>,
    hover: Option<usize>,
    maximised: bool,
    over: Option<WindowButton>,
    down: Option<WindowButton>,
    enabled: &dyn Fn(WindowButton) -> bool,
) {
    draw_menu_titles(c, p, f, w, open, hover);
    draw_branding(c, p, f, w, w - 3.0 * WINDOW_BUTTON_W);
    for kind in WINDOW_BUTTONS {
        let on = enabled(kind);
        // a disabled control never lights, whatever the pointer does
        let lit = on && over == Some(kind);
        let pressed = on && down == Some(kind) && lit;
        draw_window_button_state(
            c,
            p,
            title_bar_button_rect(w, kind),
            kind,
            lit,
            pressed,
            maximised,
            on,
        );
    }
}

/// The three window controls, left to right.
pub const WINDOW_BUTTONS: [WindowButton; 3] = [
    WindowButton::Minimise,
    WindowButton::Maximise,
    WindowButton::Close,
];

/// The rectangle of a window control in a title row `w` wide (logical pixels): the single layout used by the painter and the
/// hit test, so they cannot disagree.
pub fn title_bar_button_rect(w: f32, kind: WindowButton) -> Rect {
    let i = WINDOW_BUTTONS.iter().position(|k| *k == kind).unwrap_or(0);
    Rect::new(
        w - (3 - i) as f32 * WINDOW_BUTTON_W,
        0.0,
        WINDOW_BUTTON_W,
        TITLE_BAR_H - 1.0,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
    Minimise,
    Maximise,
    Close,
}

/// The window control under logical x `x` of a title row `w` wide (the three `WINDOW_BUTTON_W` buttons at the right edge).
pub fn title_bar_button_at(w: f32, x: f32) -> Option<WindowButton> {
    let r = title_bar_button_rect(w, WindowButton::Minimise);
    if x < r.x || x >= w {
        return None;
    }
    match ((x - r.x) / WINDOW_BUTTON_W) as usize {
        0 => Some(WindowButton::Minimise),
        1 => Some(WindowButton::Maximise),
        _ => Some(WindowButton::Close),
    }
}

pub fn draw_window_button(
    c: &mut Canvas,
    p: &Palette,
    b: Rect,
    kind: WindowButton,
    over: bool,
    down: bool,
    maximised: bool,
) {
    draw_window_button_state(c, p, b, kind, over, down, maximised, true);
}

/// One window control. A disabled one (`enabled` false, e.g. Minimise in full screen) draws its glyph dimmed and never
/// shows a hover or pressed fill, the same dimming as a disabled menu entry.
pub fn draw_window_button_state(
    c: &mut Canvas,
    p: &Palette,
    b: Rect,
    kind: WindowButton,
    over: bool,
    down: bool,
    maximised: bool,
    enabled: bool,
) {
    let close = kind == WindowButton::Close;
    if enabled && (over || down) {
        let col = if close {
            p.cat_record.with_alpha_f(if down { 0.75 } else { 1.0 })
        } else {
            p.hover.with_alpha_f(if down { 1.0 } else { 0.8 })
        };
        c.fill_rect(b, col);
    }
    let fg = if !enabled {
        p.text_dim.with_alpha_f(0.5)
    } else if close && over {
        Color::WHITE
    } else {
        p.text
    };
    let cen = b.center();
    let r = Rect::new((cen.x - 5.0).round(), (cen.y - 5.0).round(), 10.0, 10.0);
    let hline =
        |c: &mut Canvas, x0: f32, x1: f32, y: f32| c.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), fg);
    let vline =
        |c: &mut Canvas, x: f32, y0: f32, y1: f32| c.fill_rect(Rect::new(x, y0, 1.0, y1 - y0), fg);
    let frame = |c: &mut Canvas, q: Rect| {
        hline(c, q.x, q.right(), q.y);
        hline(c, q.x, q.right(), q.bottom() - 1.0);
        vline(c, q.x, q.y, q.bottom());
        vline(c, q.right() - 1.0, q.y, q.bottom());
    };
    match kind {
        WindowButton::Minimise => hline(c, r.x, r.right(), r.bottom() - 1.0),
        WindowButton::Maximise => {
            if !maximised {
                frame(c, r);
            } else {
                frame(c, Rect::new(r.x, r.y + 2.0, r.w - 2.0, r.h - 2.0));
                hline(c, r.x + 2.0, r.right(), r.y);
                vline(c, r.right() - 1.0, r.y, r.bottom() - 2.0);
            }
        }
        WindowButton::Close => {
            c.draw_line(
                Point::new(r.x, r.y),
                Point::new(r.right(), r.bottom()),
                1.2,
                fg,
            );
            c.draw_line(
                Point::new(r.x, r.bottom()),
                Point::new(r.right(), r.y),
                1.2,
                fg,
            );
        }
    }
}
