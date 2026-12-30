//! Mixer channel strip (original `MixerStripParts.h` + `ChannelStrip::paint/resized` + `StripMeter.h`), painted from plain
//! values. Geometry follows the JUCE layout; fader / pan / combo looks follow the Graphite capture where it differs.
//! STATUS: PAINTER for Studio tracks (a Return strip says "Sends" where a track has its input, and has no record
//! arm) + Master + Insert strips. Input and the meters are driven from `app/zone_clicks.rs`, `app/insert_strips.rs`
//! and `app/meters.rs`.

use crate::controls::draw_text_button;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Point, Rect};

pub const STRIP_W: f32 = 86.0;
pub const MASTER_W: f32 = 104.0;
pub const MASTER_GAP: f32 = 10.0;
pub const HEADER_H: f32 = 24.0;
/// Insert rows a strip shows at a time; a longer chain scrolls (mouse wheel on the rows, a thin scroll bar at the right).
pub const SLOT_COUNT: usize = 3;
pub const SLOT_PITCH: f32 = 17.0;

/// Highest first-visible insert of a chain of `count` inserts.
pub fn max_insert_first(count: usize) -> usize {
    count.saturating_sub(SLOT_COUNT)
}

/// True when the strip-local `ly` is on the insert rows.
pub fn on_insert_rows(ly: f32) -> bool {
    (HEADER_H..HEADER_H + SLOT_COUNT as f32 * SLOT_PITCH).contains(&ly)
}
/// The visible insert row (0..3; add the strip's first visible insert for the chain position) under the strip-local point `(lx, ly)` of a strip `w` wide.
pub fn insert_slot_at(w: f32, lx: f32, ly: f32) -> Option<usize> {
    (0..SLOT_COUNT).find(|&i| {
        Rect::new(5.0, HEADER_H + i as f32 * SLOT_PITCH, w - 11.0, 15.0)
            .contains(yamaar_gfx::Point::new(lx, ly))
    })
}

pub const EFFECTS_BOTTOM: f32 = HEADER_H + SLOT_COUNT as f32 * SLOT_PITCH + 4.0;
pub const SENDS_H: f32 = 18.0;
const ROUTE_H: f32 = 14.0;
const PAN_H: f32 = 36.0;
const LAMP_H: f32 = 6.0;
const SEG_PITCH: f32 = 4.0;

#[derive(Clone, Debug, Default)]
pub struct StripState {
    pub name: String,
    pub colour: Color,
    pub selected: bool,
    pub master: bool,
    /// `None` = no sends row content (group strips keep the space, Master drops it).
    pub sends_text: Option<String>,
    /// The three visible insert rows: chain positions `insert_first ..`.
    pub inserts: [Option<String>; 3],
    /// Inserts in the whole chain and the chain position of the first visible row (a chain of more than three scrolls).
    pub insert_count: usize,
    pub insert_first: usize,
    pub in_text: String,
    pub out_text: String,
    pub pan: f32,
    /// 0..1.25, 1.0 = 0 dB.
    pub fader: f32,
    pub show_arm: bool,
    pub armed: bool,
    pub mute: bool,
    pub solo: bool,
    /// Meter levels on the 60 dB scale (0..1) and peak holds.
    pub level: (f32, f32),
    pub hold: (f32, f32),
    pub clip: bool,
    /// Mixer Insert: a "B" button in the header and no IN / OUT rows.
    pub insert: bool,
    /// Mixer Insert: R cannot be pressed (nothing plays into the Insert that can record).
    pub arm_disabled: bool,
    /// Mixer Insert: the chain bypass B is on / cannot be pressed (the Insert is the strip of a track).
    pub bypass_on: bool,
    pub bypass_disabled: bool,
    /// Stand-alone Insert: the fader / pan has its own automation (a small dot marks the control; there is no
    /// arrangement row to draw a full lane under, see `KNOWN_LIMITATIONS.md`).
    pub fader_auto: bool,
    pub pan_auto: bool,
}

pub fn fader_db_text(gain: f32) -> String {
    if gain < 0.003 {
        "-inf".to_string()
    } else {
        format!("{:.1} dB", 20.0 * gain.log10())
    }
}

fn dim(p: &Palette, a: f32) -> Color {
    p.text_dim.with_alpha_f(a)
}

/// One channel strip at `(x, y)` of size `w x h`.
pub fn draw_strip(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: &StripState,
    hover_pos: Option<(f32, f32)>,
) {
    // the strip's own buttons are drawn in strip-local coordinates (the `translate` below), so hover is tested in
    // that same local space, converted once here from the window-space position every caller passes in
    let hover_pos = hover_pos.map(|(hx, hy)| (hx - x, hy - y));
    c.save();
    c.translate(x, y);
    c.clip_rect(Rect::new(0.0, 0.0, w, h));
    // background + right separator
    c.fill_rect(
        Rect::new(0.0, 0.0, w, h),
        if s.selected { p.panel_raised } else { p.panel },
    );
    c.fill_rect(Rect::new(w - 1.0, 0.0, 1.0, h), p.line());
    // header
    c.fill_rect(Rect::new(0.0, 0.0, w - 1.0, 4.0), s.colour);
    draw_text(
        c,
        &f.bold,
        &s.name,
        Rect::new(4.0, 5.0, if s.insert { w - 25.0 } else { w - 9.0 }, 18.0),
        11.5,
        Justify::Centre,
        p.text,
    );
    if s.insert {
        let r = Rect::new(w - 21.0, 6.0, 15.0, 15.0);
        draw_text_button(
            c,
            p,
            f,
            r,
            "B",
            s.bypass_on,
            p.accent,
            crate::glyphs::point_hovers(hover_pos, r, !s.bypass_disabled),
            false,
            !s.bypass_disabled,
        );
    }
    // insert slots
    for i in 0..SLOT_COUNT {
        let slot = Rect::new(5.0, HEADER_H + i as f32 * SLOT_PITCH, w - 11.0, 15.0);
        c.fill_rounded_rect(slot, radius::for_rect(slot), p.panel_sunken);
        let inner = Rect::new(slot.x + 5.0, slot.y, slot.w - 10.0, slot.h);
        match &s.inserts[i] {
            Some(n) => {
                c.fill_rounded_rect(
                    Rect::new(slot.x + 1.0, slot.y + 2.0, 3.0, slot.h - 4.0),
                    1.5,
                    p.violet(),
                );
                draw_text(c, &f.regular, n, inner, 10.0, Justify::Left, p.text);
            }
            None => draw_text(
                c,
                &f.regular,
                "Insert",
                inner,
                10.0,
                Justify::Left,
                dim(p, 0.55),
            ),
        }
    }
    // scroll bar of a chain longer than the rows
    if s.insert_count > SLOT_COUNT {
        let track = Rect::new(
            w - 9.0,
            HEADER_H + 1.0,
            3.0,
            SLOT_COUNT as f32 * SLOT_PITCH - 3.0,
        );
        c.fill_rounded_rect(track, 1.5, p.border);
        let thumb_h = (track.h * SLOT_COUNT as f32 / s.insert_count as f32).max(8.0);
        let span = (track.h - thumb_h).max(0.0);
        let at = span * s.insert_first.min(max_insert_first(s.insert_count)) as f32
            / max_insert_first(s.insert_count) as f32;
        c.fill_rounded_rect(
            Rect::new(track.x, track.y + at, track.w, thumb_h),
            1.5,
            p.accent,
        );
    }
    // sends row
    if !s.master {
        if let Some(t) = &s.sends_text {
            let row = Rect::new(5.0, EFFECTS_BOTTOM, w - 11.0, SENDS_H - 3.0);
            c.fill_rounded_rect(row, radius::for_rect(row), p.panel_sunken);
            let col = if t.starts_with('+') {
                dim(p, 0.75)
            } else {
                p.text
            };
            draw_text(
                c,
                &f.regular,
                t,
                Rect::new(row.x + 5.0, row.y, row.w - 10.0, row.h),
                10.0,
                Justify::Left,
                col,
            );
        }
    }
    // IN / OUT selectors
    let mut ry = EFFECTS_BOTTOM + if s.master { 0.0 } else { SENDS_H };
    if !s.insert {
        draw_route(
            c,
            p,
            f,
            Rect::new(5.0, ry + 1.0, w - 10.0, ROUTE_H),
            "IN",
            &s.in_text,
        );
        ry += ROUTE_H + 2.0;
        draw_route(
            c,
            p,
            f,
            Rect::new(5.0, ry + 1.0, w - 10.0, ROUTE_H),
            "OUT",
            &s.out_text,
        );
        ry += ROUTE_H + 2.0;
    }
    // pan
    let pan = Rect::new(5.0 + 20.0, ry + 1.0, w - 10.0 - 40.0, PAN_H - 2.0);
    draw_pan(c, p, f, pan, s.pan);
    if s.pan_auto {
        c.fill_circle(Point::new(pan.x + pan.w - 4.0, pan.y + 3.5), 2.5, p.accent);
    }
    ry += PAN_H;
    // arm / mute / solo
    let row = Rect::new(5.0, ry + 1.0, w - 10.0, 22.0);
    let n = if s.show_arm { 3.0 } else { 2.0 };
    let bw = (row.w / n).floor();
    let mut bx = row.x;
    let arm_disabled = s.arm_disabled;
    let mut btn = |c: &mut Canvas, label: &str, on: bool, hue: Color| {
        let r = Rect::new(bx + 1.0, row.y, bw - 2.0, row.h);
        let enabled = !(arm_disabled && label == "R");
        draw_text_button(
            c,
            p,
            f,
            r,
            label,
            on,
            hue,
            crate::glyphs::point_hovers(hover_pos, r, enabled),
            false,
            enabled,
        );
        bx += bw;
    };
    if s.show_arm {
        btn(c, "R", s.armed, p.danger);
    }
    btn(c, "M", s.mute, p.warn);
    btn(c, "S", s.solo, p.cyan());
    ry += 24.0;
    // dB label
    let db = Rect::new(5.0, h - 18.0, w - 10.0, 18.0);
    draw_text(
        c,
        &f.regular,
        &fader_db_text(s.fader),
        db,
        12.0,
        Justify::Centre,
        p.text,
    );
    // meter + fader
    let area = Rect::new(5.0, ry, w - 10.0, db.y - ry);
    let fa = Rect::new(area.x, area.y + 6.0, area.w, area.h - 12.0);
    let mw = if s.master { 26.0 } else { 18.0 };
    let meter = Rect::new(fa.x + fa.w - mw + 2.0, fa.y, mw - 4.0, fa.h);
    let fader = Rect::new(fa.x + 10.0, fa.y, fa.w - mw - 10.0, fa.h);
    draw_meter(c, p, meter, s);
    draw_fader(c, p, fader, s.fader);
    if s.fader_auto {
        c.fill_circle(
            Point::new(fader.x + fader.w * 0.5, fader.y - 3.0),
            2.5,
            p.accent,
        );
    }
    // 0 dB tick + label
    let (_, ty) = fader_extent(fader);
    let y0 = ty + (fader_pos(fader, 1.0) - ty).round();
    c.fill_rect(Rect::new(fader.x - 4.0, y0, 4.0, 1.0), p.text_dim);
    draw_text(
        c,
        &f.regular,
        "0",
        Rect::new(fader.x - 14.0, y0 - 6.0, 10.0, 12.0),
        9.0,
        Justify::Right,
        p.text_dim,
    );
    if s.selected {
        c.fill_rect(
            Rect::new(0.0, h - 2.0, w - 1.0, 2.0),
            p.accent.with_alpha_f(0.8),
        );
    }
    c.restore();
}

/// Hit areas inside one strip (relative to the strip's top-left).
pub struct StripGeometry {
    /// The IN selector (not on inserts).
    pub input: Option<Rect>,
    /// The OUT box under the IN box (not on inserts).
    pub output: Option<Rect>,
    pub fader: Rect,
    /// The level meter beside the fader.
    pub meter: Rect,
    pub pan: Rect,
    pub arm: Option<Rect>,
    pub mute: Rect,
    pub solo: Rect,
}

/// The rectangles `draw_strip` lays out, for input handling. Keep in step with `draw_strip`.
pub fn strip_geometry(w: f32, h: f32, s: &StripState) -> StripGeometry {
    let mut ry = EFFECTS_BOTTOM + if s.master { 0.0 } else { SENDS_H };
    let input = (!s.insert).then(|| Rect::new(5.0, ry + 1.0, w - 10.0, ROUTE_H));
    let output = (!s.insert).then(|| Rect::new(5.0, ry + 1.0 + ROUTE_H + 2.0, w - 10.0, ROUTE_H));
    if !s.insert {
        ry += 2.0 * (ROUTE_H + 2.0);
    }
    let pan = Rect::new(5.0 + 20.0, ry + 1.0, w - 10.0 - 40.0, PAN_H - 2.0);
    ry += PAN_H;
    let row = Rect::new(5.0, ry + 1.0, w - 10.0, 22.0);
    let n = if s.show_arm { 3.0 } else { 2.0 };
    let bw = (row.w / n).floor();
    let mut bx = row.x;
    let mut next = || {
        let r = Rect::new(bx + 1.0, row.y, bw - 2.0, row.h);
        bx += bw;
        r
    };
    let arm = if s.show_arm { Some(next()) } else { None };
    let mute = next();
    let solo = next();
    ry += 24.0;
    let db_y = h - 18.0;
    let area = Rect::new(5.0, ry, w - 10.0, db_y - ry);
    let fa = Rect::new(area.x, area.y + 6.0, area.w, area.h - 12.0);
    let mw = if s.master { 26.0 } else { 18.0 };
    let fader = Rect::new(fa.x + 10.0, fa.y, fa.w - mw - 10.0, fa.h);
    let meter = Rect::new(fa.x + fa.w - mw + 2.0, fa.y, mw - 4.0, fa.h);
    StripGeometry {
        input,
        output,
        fader,
        meter,
        pan,
        arm,
        mute,
        solo,
    }
}

/// Fader value (0..1.25) for a pointer at `y` inside `fader` (inverse of the thumb position).
pub fn fader_value_at(fader: Rect, y: f32) -> f32 {
    let (top, bot) = fader_extent(fader);
    ((bot - y) / (bot - top)).clamp(0.0, 1.0) * 1.25
}

fn draw_route(c: &mut Canvas, p: &Palette, f: &UiFonts, b: Rect, tag: &str, value: &str) {
    let r = b.inflate(-0.5);
    c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
    c.stroke_rounded_rect(r.inflate(0.5), radius::for_rect(r), 1.0, p.line());
    let mut inner = Rect::new(r.x + 4.0, r.y, r.w - 8.0, r.h);
    // caret
    let cx = inner.x + inner.w - 4.0;
    let cy = r.y + r.h * 0.5;
    c.fill_polygon(
        &[(cx - 2.5, cy - 1.0), (cx + 2.5, cy - 1.0), (cx, cy + 2.0)],
        p.text_dim,
    );
    inner.w -= 8.0;
    let tag_w = if tag.len() > 2 { 17.0 } else { 12.0 };
    draw_text(
        c,
        &f.bold,
        tag,
        Rect::new(inner.x, inner.y, tag_w, inner.h),
        8.0,
        Justify::Left,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        value,
        Rect::new(inner.x + tag_w, inner.y, inner.w - tag_w, inner.h),
        9.5,
        Justify::Left,
        p.text,
    );
}

fn draw_pan(c: &mut Canvas, p: &Palette, f: &UiFonts, b: Rect, pan: f32) {
    let cc = b.center();
    // the same knob as in the track list
    let knob = Rect::new(cc.x - 10.0, cc.y - 10.5, 20.0, 20.0);
    crate::controls::draw_mini_knob(c, p, knob, (pan.clamp(-1.0, 1.0) + 1.0) * 0.5, true, true);
    // L / R letters
    let centred = pan.abs() < 0.005;
    let lc = if pan < -0.005 { p.text } else { dim(p, 0.7) };
    let rc = if pan > 0.005 { p.text } else { dim(p, 0.7) };
    draw_text(
        c,
        &f.bold,
        "L",
        Rect::new(b.x - 14.0, cc.y - 6.0, 12.0, 12.0),
        8.5,
        Justify::Right,
        lc,
    );
    draw_text(
        c,
        &f.bold,
        "R",
        Rect::new(b.x + b.w + 2.0, cc.y - 6.0, 12.0, 12.0),
        8.5,
        Justify::Left,
        rc,
    );
    let tick = if centred { p.accent } else { dim(p, 0.55) };
    c.fill_rect(
        Rect::new(
            cc.x - 1.0,
            b.y - 1.0 + 0.0,
            2.0,
            if centred { 4.0 } else { 3.0 },
        ),
        tick,
    );
}

/// (top, bottom) of the thumb's travel (centre positions).
fn fader_extent(b: Rect) -> (f32, f32) {
    (b.y + 11.0, b.y + b.h - 9.0)
}

fn fader_pos(b: Rect, v: f32) -> f32 {
    let (top, bot) = fader_extent(b);
    bot - (v / 1.25).clamp(0.0, 1.0) * (bot - top)
}

fn draw_fader(c: &mut Canvas, p: &Palette, b: Rect, v: f32) {
    let cx = (b.x + b.w * 0.5).round();
    let ty = fader_pos(b, v);
    let track = Rect::new(cx - 3.0, b.y + 9.0, 6.0, b.h - 9.0 - 8.0);
    c.fill_rounded_rect(track, radius::for_rect(track), p.panel_sunken);
    // the travel below the cap: how much is let through
    c.save();
    c.clip_rect(Rect::new(
        track.x,
        ty,
        track.w,
        (track.bottom() - ty).max(0.0),
    ));
    let inner = track.inflate(-1.0);
    let filled = p.border.interpolated_with(p.accent, 0.45);
    c.fill_rounded_rect(inner, radius::for_rect(inner), filled);
    c.restore();
    let cap = Rect::new(cx - 6.0, ty - 6.0, 12.0, 12.0);
    c.fill_rounded_rect(cap, radius::SMALL, p.text_soft());
    let grip = Rect::new(cap.x + 2.5, ty - 0.75, cap.w - 5.0, 1.5);
    c.fill_rect_aa(grip, p.panel_sunken);
}

fn draw_meter(c: &mut Canvas, p: &Palette, b: Rect, s: &StripState) {
    c.fill_rounded_rect(b, radius::TINY, p.panel_sunken);
    let lamp = Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, LAMP_H - 2.0);
    c.fill_rounded_rect(
        lamp,
        1.5,
        if s.clip {
            p.danger
        } else {
            p.danger.with_alpha_f(0.16)
        },
    );
    let n = (((b.h - LAMP_H - 2.0) / SEG_PITCH) as i32).max(4) as usize;
    let top = b.y + LAMP_H + 1.0;
    let bottom = b.y + b.h - 1.0;
    let pitch = (bottom - top) / n as f32;
    let gap = if pitch >= 3.0 { 1.0 } else { 0.5 };
    let col_w = (b.w - 3.0) * 0.5;
    let colour_at = |v: f32| {
        let db = v * 60.0 - 60.0;
        if db >= -3.0 {
            p.danger
        } else if db >= -12.0 {
            p.warn
        } else {
            p.ok
        }
    };
    let column = |c: &mut Canvas, x: f32, level: f32, hold: f32| {
        for i in 0..n {
            let seg_top = bottom - (i as f32 + 1.0) * pitch;
            let mid = (i as f32 + 0.5) / n as f32;
            let lit = level >= (i as f32 + 0.15) / n as f32 && level > 0.002;
            let col = colour_at(mid);
            c.fill_rect(
                Rect::new(x, seg_top + gap * 0.5, col_w, pitch - gap),
                if lit { col } else { col.with_alpha_f(0.12) },
            );
        }
        if hold > 0.01 {
            let i = ((hold * n as f32 - 0.0001) as i32).clamp(0, n as i32 - 1) as f32;
            let seg_top = bottom - (i + 1.0) * pitch;
            c.fill_rect(
                Rect::new(x, seg_top + gap * 0.5, col_w, (pitch - gap).max(1.5)),
                Color::WHITE.with_alpha_f(0.92),
            );
        }
    };
    column(c, b.x + 1.0, s.level.0, s.hold.0);
    column(c, b.x + 2.0 + col_w, s.level.1, s.hold.1);
}

/// The whole Mixer zone: strips from `x`, the Master strip pinned to the right edge of `x + width`.
pub fn draw_mixer(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    strips: &[StripState],
    master: &StripState,
) {
    draw_mixer_scroll(c, p, f, area, strips, master, None, None);
}

/// Height of the horizontal scroll bar shown under the strips when they do not fit.
pub const SCROLL_H: f32 = 8.0;

/// `scroll_thumb`: (x offset, width) of the scroll thumb in px when the strip bar is shown. `hover_pos` is
/// `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window).
#[allow(clippy::too_many_arguments)]
pub fn draw_mixer_scroll(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    strips: &[StripState],
    master: &StripState,
    scroll_thumb: Option<(f32, f32)>,
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rect(area, p.panel_sunken);
    c.save();
    c.clip_rect(area);
    let mx = area.x + area.w - MASTER_W;
    c.save();
    c.clip_rect(Rect::new(area.x, area.y, mx - MASTER_GAP - area.x, area.h));
    let sh = if scroll_thumb.is_some() {
        area.h - SCROLL_H
    } else {
        area.h
    };
    for (i, s) in strips.iter().enumerate() {
        draw_strip(
            c,
            p,
            f,
            area.x + i as f32 * STRIP_W,
            area.y,
            STRIP_W,
            sh,
            s,
            hover_pos,
        );
    }
    if let Some((tx, tw)) = scroll_thumb {
        c.fill_rect(
            Rect::new(area.x, area.y + sh, mx - MASTER_GAP - area.x, SCROLL_H),
            p.panel_sunken,
        );
        c.fill_rounded_rect(
            Rect::new(area.x + 1.0 + tx, area.y + sh + 1.0, tw, SCROLL_H - 3.0),
            radius::SMALL,
            crate::navbar::thumb_colour(p),
        );
    }
    c.restore();
    let gx = mx - MASTER_GAP;
    c.fill_rect(Rect::new(gx, area.y, MASTER_GAP, area.h), p.panel);
    c.fill_rect(Rect::new(gx, area.y, 1.0, area.h), p.line());
    c.fill_rect(
        Rect::new(gx + MASTER_GAP - 1.0, area.y, 1.0, area.h),
        p.line(),
    );
    c.fill_rect(
        Rect::new(
            gx + MASTER_GAP * 0.5 - 1.0,
            area.y + 6.0,
            2.0,
            (area.h - 12.0).max(0.0),
        ),
        p.accent.with_alpha_f(0.55),
    );
    draw_strip(c, p, f, mx, area.y, MASTER_W, area.h, master, hover_pos);
    c.restore();
}
