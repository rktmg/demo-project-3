//! Track list header (original `TrackHeader`): colour stripe(s), name, R / M / S buttons, volume and pan knobs,
//! menu dots, idle level meter. STATUS: this module is the PAINTER of a Studio track header at the default height; it
//! holds no state and takes no input. The icon, the live meter levels, automation lanes, minimised rows,
//! drag and drop and every click are driven from `app/tracks.rs`, `app/zone_clicks.rs`, `app/beat_lane.rs`, `app/meters.rs`
//! and `studio/` (checked in Campaign 7; the earlier "NOT implemented" list described the first painter-only pass).

use crate::controls::{draw_menu_dots, draw_mini_knob, draw_text_button};
use crate::glyphs::{draw as draw_glyph, Glyph, Look};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{Depth, Style};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

#[derive(Clone, Debug)]
pub struct TrackHeaderState {
    pub name: String,
    pub colour: Color,
    pub parent_colour: Option<Color>,
    pub selected: bool,
    pub armed: bool,
    pub mute: bool,
    pub solo: bool,
    pub show_arm: bool,
    /// False on a pattern track: it has no Solo (its Mute silences its clips).
    pub show_solo: bool,
    pub volume: f32, // 0..1.25
    pub pan: f32,    // -1..1
    pub show_knobs: bool,
    /// The track-type glyph (Folder / Audio / Midi / Master), drawn in the track colour brightened by 0.3.
    pub icon: Option<Glyph>,
}

pub const HEADER_W: f32 = 224.0;

/// `base_h` below which the header switches to the single-row compact layout (icon, name, R/M/S only — no Volume/Pan
/// knobs, no menu dots): the original's `TrackHeader::resized` tests `base.getHeight() < 34` on the area already
/// reduced by the 3 px top/bottom padding (`base.reduce(4, 3)`), i.e. `base_h - 6 < 34`. This is reached by the
/// dedicated minimize toggle (`MINIMIZED_H` = 28), not by manually dragging the resize handle, whose own floor (44,
/// `TrackHeader::mouseDrag`'s `jlimit(44, 200, ...)`) stays above it; see `draw_track_header_ex` for how a manually
/// resized (but not minimized) header instead shrinks its R/M/S/Volume/Pan row to fit, exactly as the original does.
pub const COMPACT_BASE_H: f32 = 40.0;

/// Paints one header whose top-left is `(x, y)`, `base_h` high (the original's default track is 72 px).
pub fn draw_track_header(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    x: f32,
    y: f32,
    base_h: f32,
    st: &TrackHeaderState,
) {
    draw_track_header_ex(c, p, f, x, y, base_h, base_h, None, st, None);
}

/// Compact layout (`TrackHeader::resized` with `base_h` under `COMPACT_BASE_H`): one row with the icon, the name and R / M /
/// S on the right.
pub fn compact_layout(
    x: f32,
    base_h: f32,
    indent: f32,
    show_arm: bool,
    show_solo: bool,
) -> (Vec<(char, Rect)>, Rect) {
    let a = Rect::new(
        x + 5.0 + indent,
        0.0,
        HEADER_W - 5.0 - indent - 12.0,
        base_h,
    );
    let base = Rect::new(a.x + 4.0, 3.0, a.w - 8.0, base_h - 6.0);
    let mut right = base.right();
    let mut out = Vec::new();
    let mut place = |ch: char, right: &mut f32| {
        out.push((
            ch,
            Rect::new(*right - 20.0, base.y + (base.h - 20.0) * 0.5, 20.0, 20.0),
        ));
        *right -= 22.0;
    };
    if show_solo {
        place('S', &mut right);
    }
    place('M', &mut right);
    if show_arm {
        place('R', &mut right);
    }
    (
        out,
        Rect::new(base.x, base.y, (right + 2.0 - base.x).max(0.0), base.h),
    )
}

/// `draw_track_header` with the full row height (`total_h`, body + automation lane) and the lane caption. `hover_pos`
/// is `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window); `x` and `y` are
/// already window-space here, so it is compared against each button's rect with no coordinate conversion needed.
#[allow(clippy::too_many_arguments)]
pub fn draw_track_header_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    x: f32,
    y: f32,
    base_h: f32,
    total_h: f32,
    lane: Option<&str>,
    st: &TrackHeaderState,
    hover_pos: Option<(f32, f32)>,
) {
    if base_h < COMPACT_BASE_H {
        draw_compact_header(c, p, f, x, y, base_h, st, hover_pos);
        return;
    }
    if total_h > base_h {
        c.fill_rect(
            Rect::new(x, y + base_h, HEADER_W, total_h - base_h),
            p.panel_sunken,
        );
        let indent = if st.parent_colour.is_some() {
            10.0
        } else {
            0.0
        };
        if let Some(text) = lane {
            draw_text(
                c,
                &f.regular,
                text,
                Rect::new(
                    x + 18.0 + indent,
                    y + base_h,
                    HEADER_W - 24.0 - indent,
                    total_h - base_h,
                ),
                10.5,
                Justify::Left,
                p.text_dim,
            );
        }
        c.fill_rect(Rect::new(x, y + total_h - 1.0, HEADER_W, 1.0), p.line());
    }
    let indent = if st.parent_colour.is_some() {
        10.0
    } else {
        0.0
    };
    let full = Rect::new(x, y, HEADER_W, base_h);
    c.save();
    c.clip_rect(full);
    c.fill_rect(full, if st.selected { p.panel_raised } else { p.panel });
    if let Some(pc) = st.parent_colour {
        c.fill_rect(Rect::new(x, y, 3.0, base_h), pc);
    }
    c.fill_rect(Rect::new(x + indent, y, 5.0, base_h), st.colour);

    // layout (TrackHeader::resized)
    let mut a = Rect::new(x + 5.0 + indent, y, HEADER_W - 5.0 - indent, base_h);
    let meter = Rect::new(a.right() - 10.0 + 1.0, y + 5.0, 8.0, base_h - 10.0);
    a.w -= 12.0;
    let base = Rect::new(a.x + 4.0, a.y + 3.0, a.w - 8.0, a.h - 6.0);
    let row1 = Rect::new(base.x, base.y, base.w, 22.0);
    let menu = Rect::new(row1.right() - 18.0, row1.y + 2.0, 18.0, 18.0);
    // legacy lanes have no type icon: the name starts at the left edge and is a little larger
    let ni = if st.icon.is_some() { 25.0 } else { 5.0 };
    let name = Rect::new(row1.x + ni, row1.y, row1.w - ni - 18.0, 22.0);
    let mut rx = base.x;
    let row2y = base.y + 22.0 + 4.0;
    // `row2`'s height (`TrackHeader::resized`'s `base.removeFromTop(20)`, clamped to whatever is left of `base` below
    // row 1 and its 4 px gap): at the default/enlarged heights this is the full 20 px, same as before; resized down
    // toward the 44 px floor it shrinks instead of letting R/M/S and the knobs run past the header and get clipped.
    // `knob` mirrors the original's `jmin(20, row2.getHeight())` — here always equal to `row2_h` since that is itself
    // already capped at 20 — and Volume/Pan hide below 12 px exactly as `showKnobs = knob >= 12` does.
    let row2_h = (base.bottom() - row2y).clamp(0.0, 20.0);
    let btn = |c: &mut Canvas, label: &str, on: bool, hue: Color, rx: &mut f32| {
        let r = Rect::new(*rx, row2y, 22.0, row2_h);
        draw_text_button(
            c,
            p,
            f,
            r,
            label,
            on,
            hue,
            crate::glyphs::point_hovers(hover_pos, r, true),
            false,
            true,
        );
        *rx += 24.0;
    };
    if st.show_arm {
        btn(c, "R", st.armed, p.danger, &mut rx);
    }
    btn(c, "M", st.mute, p.warn, &mut rx);
    if st.show_solo {
        btn(c, "S", st.solo, p.cyan(), &mut rx);
    }
    rx += 4.0;
    if st.show_knobs && row2_h >= 12.0 {
        draw_mini_knob(
            c,
            p,
            Rect::new(rx, row2y, row2_h, row2_h),
            st.volume / 1.25,
            false,
            true,
        );
        rx += row2_h + 6.0;
        draw_mini_knob(
            c,
            p,
            Rect::new(rx, row2y, row2_h, row2_h),
            (st.pan + 1.0) * 0.5,
            true,
            true,
        );
    }
    if let Some(g) = st.icon {
        let cc = Rect::new(row1.x, row1.y, 20.0, 22.0).center();
        let side = 22.0f32;
        let glyph = side.min(14.0).max(side * 0.74);
        draw_glyph(
            c,
            p,
            g,
            Rect::new(cc.x - glyph * 0.5, cc.y - glyph * 0.5, glyph, glyph),
            Look {
                style: Style::default(),
                hue: None,
                mono: None,
                depth: Depth::for_size(side).glyph_depth,
            },
        );
    }
    draw_text(
        c,
        &f.bold,
        &st.name,
        name,
        if st.icon.is_some() { 12.5 } else { 13.5 },
        Justify::Left,
        p.text,
    );
    draw_menu_dots(c, p, menu);
    draw_meter_idle(c, p, meter);
    c.fill_rect(Rect::new(x, y + base_h - 1.0, HEADER_W, 1.0), p.line());
    c.restore();
}

/// The level meter as the original shows it at rest in the track list: a plain sunken rounded body (no lamp, no segments).
pub fn draw_meter_idle(c: &mut Canvas, p: &Palette, b: Rect) {
    c.fill_rounded_rect(b, radius::TINY, p.panel_sunken);
}

fn draw_compact_header(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    x: f32,
    y: f32,
    base_h: f32,
    st: &TrackHeaderState,
    hover_pos: Option<(f32, f32)>,
) {
    let indent = if st.parent_colour.is_some() {
        10.0
    } else {
        0.0
    };
    let full = Rect::new(x, y, HEADER_W, base_h);
    c.save();
    c.clip_rect(full);
    c.fill_rect(full, if st.selected { p.panel_raised } else { p.panel });
    if let Some(pc) = st.parent_colour {
        c.fill_rect(Rect::new(x, y, 3.0, base_h), pc);
    }
    c.fill_rect(Rect::new(x + indent, y, 5.0, base_h), st.colour);
    let (buttons, name_area) = compact_layout(x, base_h, indent, st.show_arm, st.show_solo);
    for (ch, r) in &buttons {
        let r = Rect::new(r.x, r.y + y, r.w, r.h);
        let (label, on, hue) = match ch {
            'R' => ("R", st.armed, p.danger),
            'M' => ("M", st.mute, p.warn),
            _ => ("S", st.solo, p.cyan()),
        };
        draw_text_button(
            c,
            p,
            f,
            r,
            label,
            on,
            hue,
            crate::glyphs::point_hovers(hover_pos, r, true),
            false,
            true,
        );
    }
    let ni = if st.icon.is_some() { 25.0 } else { 5.0 };
    if let Some(g) = st.icon {
        let cc = Rect::new(name_area.x, y + name_area.y, 20.0, name_area.h).center();
        let glyph = 14.0f32;
        draw_glyph(
            c,
            p,
            g,
            Rect::new(cc.x - glyph * 0.5, cc.y - glyph * 0.5, glyph, glyph),
            Look {
                style: Style::default(),
                hue: None,
                mono: None,
                depth: Depth::for_size(22.0).glyph_depth,
            },
        );
    }
    draw_text(
        c,
        &f.bold,
        &st.name,
        Rect::new(
            name_area.x + ni,
            y + name_area.y,
            (name_area.w - ni).max(0.0),
            name_area.h,
        ),
        if st.icon.is_some() { 12.5 } else { 13.5 },
        Justify::Left,
        p.text,
    );
    c.fill_rect(Rect::new(x, y + base_h - 1.0, HEADER_W, 1.0), p.line());
    c.restore();
}
