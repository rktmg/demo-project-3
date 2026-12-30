//! YamAar Tune's editor (Plugins tab): header (name, Preset, Reset, Low Latency), Input Gain | key & scale panel with
//! mode pills and a keyboard that switches notes off | Retune Speed dial with Hard / Fast / Medium / Slow | seven knobs and
//! Formant Preserve | Output Gain. The live pitch display and level meters need engine data that is not published yet, so
//! they show their idle state.

use crate::fxeditor::{draw_knob, effect_colours};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_fxparams::tune as t;
use yamaar_gfx::{Canvas, Color, Point, Rect};

pub const SPEED_CHIPS: [(&str, f64); 4] = [
    ("Hard", 0.0),
    ("Fast", 15.0),
    ("Medium", 60.0),
    ("Slow", 200.0),
];
/// Knob parameters in grid order (the 8th cell is the Formant Preserve pill).
pub const KNOBS: [usize; 7] = [
    t::HUMANIZE,
    t::FLEX,
    t::FORMANT,
    t::TRACKING,
    t::MIX,
    t::NATURALIZE,
    t::AMOUNT,
];

#[derive(Clone, Debug)]
pub struct TuneLayout {
    pub header: Rect,
    pub preset: Rect,
    pub reset: Rect,
    pub low_latency: Rect,
    pub in_gain: Rect,
    pub out_gain: Rect,
    pub in_meter: Rect,
    pub out_meter: Rect,
    pub key: Rect,
    pub scale: Rect,
    pub modes: [Rect; 3],
    pub keyboard: Rect,
    pub dial: Rect,
    pub chips: [Rect; 4],
    pub knobs: [Rect; 7],
    pub preserve: Rect,
}

/// Geometry for the editor card `e` (same coordinate space as `e`).
pub fn tune_layout(e: Rect) -> TuneLayout {
    let x0 = e.x + 10.0;
    let right = e.right() - 10.0;
    let header = Rect::new(x0, e.y + 6.0, right - x0, 26.0);
    let low_latency = Rect::new(right - 104.0, header.y + 2.0, 104.0, 22.0);
    let reset = Rect::new(low_latency.x - 4.0 - 56.0, header.y + 2.0, 56.0, 22.0);
    let preset = Rect::new(reset.x - 4.0 - 150.0, header.y + 2.0, 150.0, 22.0);
    let by = e.y + 40.0;
    let bh = (e.h - 48.0).max(120.0);
    let col = 56.0;
    let gap = 8.0;
    let in_col = Rect::new(x0, by, col, bh);
    let out_col = Rect::new(right - col, by, col, bh);
    let in_gain = Rect::new(in_col.x, by, col, 74.0);
    let out_gain = Rect::new(out_col.x, by, col, 74.0);
    let in_meter = Rect::new(in_col.x + 20.0, by + 80.0, 16.0, bh - 80.0);
    let out_meter = Rect::new(out_col.x + 20.0, by + 80.0, 16.0, bh - 80.0);
    let kx = in_col.right() + gap;
    let key_w = 210.0;
    let key = Rect::new(kx, by, 98.0, 22.0);
    let scale = Rect::new(kx + 102.0, by, key_w - 102.0, 22.0);
    let mw = (key_w - 8.0) / 3.0;
    let modes = [0, 1, 2].map(|i| Rect::new(kx + i as f32 * (mw + 4.0), by + 27.0, mw, 22.0));
    let keyboard = Rect::new(kx, by + 54.0, key_w, (bh - 54.0).clamp(40.0, 70.0));
    let dx = kx + key_w + gap;
    let dial_w = 150.0;
    let dial = Rect::new(dx, by, dial_w, bh - 28.0);
    let cw = (dial_w - 6.0) / 4.0;
    let chips =
        [0, 1, 2, 3].map(|i| Rect::new(dx + i as f32 * (cw + 2.0), by + bh - 22.0, cw, 22.0));
    let nx = dx + dial_w + gap;
    let ncw = ((out_col.x - gap - nx) / 4.0).floor().clamp(50.0, 74.0);
    let nrh = ((bh - 4.0) / 2.0).floor().min(100.0);
    let cell = |i: usize| {
        Rect::new(
            nx + (i % 4) as f32 * ncw,
            by + (i / 4) as f32 * (nrh + 4.0),
            ncw - 2.0,
            nrh,
        )
    };
    let knobs = [0, 1, 2, 3, 4, 5, 6].map(cell);
    let p = cell(7);
    let preserve = Rect::new(p.x, p.y + p.h * 0.5 - 12.0, p.w, 24.0);
    TuneLayout {
        header,
        preset,
        reset,
        low_latency,
        in_gain,
        out_gain,
        in_meter,
        out_meter,
        key,
        scale,
        modes,
        keyboard,
        dial,
        chips,
        knobs,
        preserve,
    }
}

const WHITE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const BLACK: [(i32, f32); 5] = [(1, 0.7), (3, 1.7), (6, 3.7), (8, 4.7), (10, 5.7)];

/// Rectangle of a pitch class on the keyboard.
pub fn key_rect(area: Rect, pc: i32) -> Rect {
    let ww = area.w / 7.0;
    if let Some((_, pos)) = BLACK.iter().find(|(b, _)| *b == pc) {
        return Rect::new(area.x + pos * ww, area.y, ww * 0.6, area.h * 0.58);
    }
    let i = WHITE.iter().position(|w| *w == pc).unwrap_or(0) as f32;
    Rect::new(area.x + i * ww, area.y, ww - 1.0, area.h)
}

/// Pitch class under a point (black keys first).
pub fn key_at(area: Rect, x: f32, y: f32) -> Option<i32> {
    let inside = |r: Rect| x >= r.x && x < r.right() && y >= r.y && y < r.bottom();
    BLACK
        .iter()
        .map(|b| b.0)
        .chain(WHITE)
        .find(|pc| inside(key_rect(area, *pc)))
}

/// The Retune Speed chip that matches a speed value, if any.
pub fn speed_chip_of(speed_norm: f32) -> Option<usize> {
    let ms = t::param_value(t::SPEED, speed_norm);
    SPEED_CHIPS.iter().position(|(_, v)| (ms - v).abs() < 0.5)
}

fn pill(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    text: &str,
    on: bool,
    accent: Color,
    dropdown: bool,
) {
    c.fill_rounded_rect(
        r,
        11.0,
        if on {
            p.surface().interpolated_with(accent, 0.24)
        } else {
            p.panel_sunken
        },
    );
    c.stroke_rounded_rect(r, 11.0, 1.0, if on { accent } else { p.border });
    let tr = Rect::new(
        r.x + 6.0,
        r.y,
        r.w - if dropdown { 22.0 } else { 12.0 },
        r.h,
    );
    draw_text(
        c,
        &f.bold,
        text,
        tr,
        11.0,
        Justify::Centre,
        if on { p.text } else { p.text_soft() },
    );
    if dropdown {
        let (cx, cy) = (r.right() - 11.0, r.y + r.h * 0.5);
        c.draw_line(
            Point::new(cx - 3.5, cy - 1.5),
            Point::new(cx, cy + 2.0),
            1.6,
            p.text_dim,
        );
        c.draw_line(
            Point::new(cx, cy + 2.0),
            Point::new(cx + 3.5, cy - 1.5),
            1.6,
            p.text_dim,
        );
    }
}

pub struct TuneView<'a> {
    pub params: &'a [f32],
    pub power: bool,
    pub bypassed: bool,
    pub sample_rate: f64,
}

pub fn draw_tune_editor(c: &mut Canvas, p: &Palette, f: &UiFonts, e: Rect, v: &TuneView) {
    let col = effect_colours(p, "tune");
    let lay = tune_layout(e);
    let active = v.power && !v.bypassed;
    c.fill_rounded_rect(e, radius::for_rect(e), p.panel_sunken);
    c.stroke_rounded_rect(
        e,
        radius::for_rect(e),
        1.0,
        col.main.with_alpha(if active { 110 } else { 46 }),
    );
    let pr = v.params;
    // header: logo mark, name, subtitle, controls
    let logo = Rect::new(lay.header.x, lay.header.y + 1.0, 24.0, 24.0);
    c.fill_rounded_rect(logo, radius::CONTROL, col.main);
    let ink = p.ink_on(col.main);
    draw_text(c, &f.bold, "Y", logo, 14.0, Justify::Centre, ink);
    draw_text(
        c,
        &f.bold,
        "YamAar Tune",
        Rect::new(logo.right() + 8.0, lay.header.y - 2.0, 150.0, 16.0),
        14.0,
        Justify::Left,
        p.text,
    );
    draw_text(
        c,
        &f.regular,
        "Professional Automatic Pitch Correction",
        Rect::new(logo.right() + 8.0, lay.header.y + 13.0, 260.0, 12.0),
        9.5,
        Justify::Left,
        p.text_dim,
    );
    pill(c, p, f, lay.preset, "Preset", false, col.main, true);
    pill(c, p, f, lay.reset, "Reset", false, p.text_dim, false);
    let low = pr[t::LOW_LATENCY] >= 0.5;
    pill(
        c,
        p,
        f,
        lay.low_latency,
        "Low Latency",
        low,
        col.main,
        false,
    );
    let ms = t::latency_for(v.sample_rate, low) as f64 / v.sample_rate * 1000.0;
    draw_text(
        c,
        &f.regular,
        &format!("Latency {:.0} ms", ms),
        Rect::new(lay.preset.x - 100.0, lay.header.y + 4.0, 96.0, 18.0),
        10.0,
        Justify::Right,
        p.text_dim,
    );

    // input / output gain and (idle) meters
    for (r, name, i) in [
        (lay.in_gain, "Input", t::INPUT_GAIN),
        (lay.out_gain, "Output", t::OUTPUT_GAIN),
    ] {
        draw_knob(
            c,
            p,
            f,
            r,
            name,
            &t::format_param(i, pr[i]),
            pr[i],
            true,
            col,
            active,
        );
    }
    for (m, label) in [(lay.in_meter, "IN"), (lay.out_meter, "OUT")] {
        c.fill_rounded_rect(m, radius::for_rect(m), p.bg);
        draw_text(
            c,
            &f.regular,
            label,
            Rect::new(m.x - 12.0, m.bottom() + 1.0, m.w + 24.0, 11.0),
            8.5,
            Justify::Centre,
            p.text_dim,
        );
    }

    // key and scale panel
    let key = t::param_value(t::KEY, pr[t::KEY]) as usize;
    let scale = t::param_value(t::SCALE, pr[t::SCALE]) as usize;
    let mode = t::param_value(t::MODE, pr[t::MODE]) as usize;
    pill(
        c,
        p,
        f,
        lay.key,
        &format!(
            "Key  {}",
            t::pitch_class_name(key as i32, t::key_uses_flats(key, scale))
        ),
        false,
        col.main,
        true,
    );
    pill(
        c,
        p,
        f,
        lay.scale,
        t::scale_name(scale),
        false,
        col.main,
        true,
    );
    for (i, r) in lay.modes.iter().enumerate() {
        pill(c, p, f, *r, t::mode_name(i), mode == i, col.main, false);
    }
    let mask = t::scale_mask(key, scale);
    let off = t::param_value(t::NOTE_BYPASS, pr[t::NOTE_BYPASS]) as u32;
    let flats = t::key_uses_flats(key, scale);
    c.fill_rounded_rect(
        Rect::new(
            lay.keyboard.x - 2.0,
            lay.keyboard.y - 2.0,
            lay.keyboard.w + 4.0,
            lay.keyboard.h + 4.0,
        ),
        radius::SMALL,
        p.bg,
    );
    for pass in 0..2 {
        for pc in 0..12 {
            let black = BLACK.iter().any(|b| b.0 == pc);
            if black != (pass == 1) {
                continue;
            }
            let r = key_rect(lay.keyboard, pc);
            let in_scale = mask & (1 << pc) != 0;
            let is_off = off & (1 << pc) != 0;
            let base = if black {
                p.panel
            } else {
                Color::WHITE.interpolated_with(p.text_soft(), 0.35)
            };
            let fill = if is_off {
                base.with_alpha(110)
            } else if in_scale {
                base.interpolated_with(col.main, if black { 0.45 } else { 0.72 })
            } else {
                base
            };
            c.fill_rounded_rect(r, radius::TINY, fill);
            c.stroke_rounded_rect(r, radius::TINY, 1.0, Color::BLACK.with_alpha(110));
            if is_off {
                c.draw_line(
                    Point::new(r.x + 3.0, r.y + 3.0),
                    Point::new(r.right() - 3.0, r.y + 11.0),
                    1.4,
                    p.danger,
                );
            }
            if !black && in_scale {
                draw_text(
                    c,
                    &f.regular,
                    t::pitch_class_name(pc, flats),
                    Rect::new(r.x, r.bottom() - 13.0, r.w, 12.0),
                    8.5,
                    Justify::Centre,
                    p.ink_on(fill),
                );
            }
        }
    }

    // Retune Speed dial
    let dial_area = Rect::new(lay.dial.x, lay.dial.y, lay.dial.w, lay.dial.h);
    draw_knob(
        c,
        p,
        f,
        dial_area,
        "Retune Speed",
        &t::format_param(t::SPEED, pr[t::SPEED]),
        pr[t::SPEED],
        false,
        col,
        active,
    );
    let chip = speed_chip_of(pr[t::SPEED]);
    for (i, (name, _)) in SPEED_CHIPS.iter().enumerate() {
        pill(
            c,
            p,
            f,
            lay.chips[i],
            name,
            chip == Some(i),
            col.main,
            false,
        );
    }

    // knobs and Formant Preserve
    for (i, param) in KNOBS.iter().enumerate() {
        draw_knob(
            c,
            p,
            f,
            lay.knobs[i],
            t::param_name(*param),
            &t::format_param(*param, pr[*param]),
            pr[*param],
            *param == t::FORMANT,
            col,
            active,
        );
    }
    pill(
        c,
        p,
        f,
        lay.preserve,
        "Preserve",
        pr[t::FORMANT_PRESERVE] >= 0.5,
        col.main,
        false,
    );

    // live display (idle)
    let state = if !v.power {
        "OFF"
    } else if v.bypassed {
        "BYPASSED"
    } else {
        "No live signal data yet"
    };
    draw_text(
        c,
        &f.regular,
        state,
        Rect::new(lay.knobs[3].x - 10.0, e.bottom() - 16.0, 240.0, 12.0),
        9.0,
        Justify::Left,
        p.text_dim.faded(0.7),
    );
}
