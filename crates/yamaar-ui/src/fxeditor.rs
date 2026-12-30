//! Effect editor of the Plugins tab (original `EffectEditor` + `FxKnob`): a display drawn from the effect's real
//! parameters (EQ response with draggable band nodes, compression curve, reverb decay, echo pattern) and the knob row.
//! Parameters are normalised 0..1 as in the project file; real units come from `yamaar_dsp::params`.
//! STATUS: source-derived (no capture). Live: IN / OUT level meters, compressor gain reduction and the EQ spectrum (the host
//! feeds them; see `yamaar-tests/tests/eq_spectrum.rs`). Hosted plug-in parameters are drawn by `hostparams`; knob automation
//! is `app/lane_typed.rs` / `app/automation_write.rs`.

use crate::fxmath as dp;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_fxparams::kit;
use yamaar_gfx::{Canvas, Color, LinearGradient, Path, Point, Rect};

#[derive(Clone, Copy)]
pub struct FxColours {
    pub main: Color,
    pub second: Color,
}

/// Effects are violet. The second colour is for what has to be told apart from the first inside one display.
pub fn effect_colours(p: &Palette, tag: &str) -> FxColours {
    let main = p.violet();
    FxColours {
        main,
        second: match tag {
            "reverb" | "delay" => p.cyan(),
            _ => main,
        },
    }
}

/// "Built-in effect" type text of the cards.
pub fn kind_type(tag: &str) -> &'static str {
    match tag {
        "eq" => "EQ",
        "compressor" => "Dynamics",
        "reverb" => "Reverb",
        "delay" => "Delay",
        "tune" => "Pitch Correction",
        _ => kit::find(tag).map_or("Effect", |k| k.kind),
    }
}

pub fn param_count(tag: &str) -> usize {
    if tag == "tune" {
        return yamaar_fxparams::tune::COUNT;
    }
    match tag {
        "eq" => dp::EQ_PARAMS,
        "compressor" => dp::COMP_PARAMS,
        "reverb" => dp::REVERB_PARAMS,
        "delay" => dp::DELAY_PARAMS,
        _ => kit::find(tag).map_or(0, |k| k.params.len()),
    }
}

pub fn param_name(tag: &str, i: usize) -> &'static str {
    if tag == "tune" {
        return yamaar_fxparams::tune::param_name(i);
    }
    const EQ: [&str; 13] = [
        "Low Freq",
        "Low Gain",
        "Low Q",
        "Lo-Mid Freq",
        "Lo-Mid Gain",
        "Lo-Mid Q",
        "Hi-Mid Freq",
        "Hi-Mid Gain",
        "Hi-Mid Q",
        "High Freq",
        "High Gain",
        "High Q",
        "Output",
    ];
    const COMP: [&str; 6] = ["Threshold", "Ratio", "Attack", "Release", "Makeup", "Knee"];
    const VERB: [&str; 5] = ["Room Size", "Damping", "Wet", "Dry", "Width"];
    const DLY: [&str; 7] = ["Time", "Feedback", "Wet", "Dry", "Sync", "Note", "Tone"];
    match tag {
        "eq" => EQ.get(i).copied().unwrap_or(""),
        "compressor" => COMP.get(i).copied().unwrap_or(""),
        "reverb" => VERB.get(i).copied().unwrap_or(""),
        "delay" => DLY.get(i).copied().unwrap_or(""),
        _ => kit_param(tag, i).map_or("", |q| q.name),
    }
}

pub fn default_param(tag: &str, i: usize) -> f32 {
    if tag == "tune" {
        return yamaar_fxparams::tune::param_default(i);
    }
    dp::default_params(tag)
        .and_then(|v| v.get(i).copied())
        .unwrap_or(0.5)
}

/// Real-unit value of normalised `n` (Hz, dB, ms, ratio, 0..1, index).
pub fn param_value(tag: &str, i: usize, n: f32) -> f64 {
    if tag == "tune" {
        return yamaar_fxparams::tune::param_value(i, n);
    }
    match tag {
        "eq" => dp::eq_value(i, n),
        "compressor" => dp::comp_value(i, n),
        "delay" => dp::delay_value(i, n),
        _ => kit_param(tag, i).map_or((n as f64).clamp(0.0, 1.0), |q| q.value(n)),
    }
}

fn log_unmap(v: f64, lo: f64, hi: f64) -> f32 {
    if v > 0.0 {
        ((v / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}
fn lin_unmap(v: f64, lo: f64, hi: f64) -> f32 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
}

/// Inverse of [`param_value`] (clamped).
pub fn param_normalised(tag: &str, i: usize, v: f64) -> f32 {
    if tag == "tune" {
        return yamaar_fxparams::tune::param_normalised(i, v);
    }
    match tag {
        "eq" => {
            if i == dp::EQ_OUTPUT {
                lin_unmap(v, -12.0, 12.0)
            } else {
                match i % 3 {
                    0 => log_unmap(v, 20.0, 20000.0),
                    1 => lin_unmap(v, -18.0, 18.0),
                    _ => log_unmap(v, 0.3, 10.0),
                }
            }
        }
        _ => kit_param(tag, i).map_or(v.clamp(0.0, 1.0) as f32, |q| q.normalised(v)),
    }
}

/// Discrete parameters: number of values (Delay note value), else 0.
pub fn param_steps(tag: &str, i: usize) -> usize {
    if tag == "tune" {
        return yamaar_fxparams::tune::param_steps(i);
    }
    if tag == "delay" && i == dp::DELAY_DIVISION {
        13
    } else {
        kit_param(tag, i).map_or(0, |q| q.steps())
    }
}

const DIVISIONS: [&str; 13] = [
    "1/32", "1/16 T", "1/16", "1/16 D", "1/8 T", "1/8", "1/8 D", "1/4 T", "1/4", "1/4 D", "1/2",
    "1/2 D", "1/1",
];

fn hz(f: f64) -> String {
    if f >= 1000.0 {
        format!("{:.2} kHz", f / 1000.0)
    } else {
        format!("{:.0} Hz", f)
    }
}
fn db(d: f64) -> String {
    format!("{:+.1} dB", if d.abs() < 0.05 { 0.0 } else { d })
}
fn ms(t: f64) -> String {
    if t >= 1000.0 {
        format!("{:.2} s", t / 1000.0)
    } else if t < 10.0 {
        format!("{:.1} ms", t)
    } else {
        format!("{:.0} ms", t)
    }
}
fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

/// `formatParam`: "1.20 kHz", "-6.0 dB", "4.0:1", "35 ms", "40 %", "1/8 D".
pub fn format_param(tag: &str, i: usize, n: f32) -> String {
    if tag == "tune" {
        return yamaar_fxparams::tune::format_param(i, n);
    }
    let v = param_value(tag, i, n);
    match tag {
        "eq" => {
            if i == dp::EQ_OUTPUT || i % 3 == 1 {
                db(v)
            } else if i.is_multiple_of(3) {
                hz(v)
            } else {
                format!("Q {:.2}", v)
            }
        }
        "compressor" => match i {
            dp::COMP_THRESHOLD => format!("{:.1} dB", v),
            dp::COMP_RATIO => {
                if v >= 19.95 {
                    "20:1".into()
                } else {
                    format!("{:.1}:1", v)
                }
            }
            dp::COMP_ATTACK | dp::COMP_RELEASE => ms(v),
            dp::COMP_MAKEUP => format!("+{:.1} dB", v),
            _ => format!("{:.1} dB", v),
        },
        "reverb" => pct(v),
        "delay" => match i {
            dp::DELAY_TIME => ms(v),
            dp::DELAY_FEEDBACK => pct(v),
            dp::DELAY_SYNC => (if v > 0.5 { "On" } else { "Off" }).into(),
            dp::DELAY_DIVISION => DIVISIONS[(v as usize).min(12)].into(),
            dp::DELAY_TONE => hz(v),
            _ => pct(v),
        },
        _ => kit_param(tag, i).map_or_else(|| pct(v), |q| q.text(n)),
    }
}

/// The knob parameters shown (the EQ shows one band at a time plus Output).
pub fn knob_params(tag: &str, band: usize) -> Vec<usize> {
    match tag {
        "eq" => vec![band * 3, band * 3 + 1, band * 3 + 2, dp::EQ_OUTPUT],
        "compressor" => (0..6).collect(),
        "reverb" => (0..5).collect(),
        "delay" => vec![
            dp::DELAY_TIME,
            dp::DELAY_DIVISION,
            dp::DELAY_FEEDBACK,
            dp::DELAY_TONE,
            dp::DELAY_WET,
            dp::DELAY_DRY,
        ],
        _ => (0..param_count(tag)).filter(|_| tag != "tune").collect(),
    }
}

fn knob_label(tag: &str, i: usize) -> String {
    if tag == "eq" && i != dp::EQ_OUTPUT {
        return ["Freq", "Gain", "Q"][i % 3].to_string();
    }
    param_name(tag, i).to_string()
}

fn bipolar(tag: &str, i: usize) -> bool {
    match kit_param(tag, i).map(|q| q.range) {
        Some(kit::Range::Lin(lo, hi)) => lo == -hi,
        _ => tag == "eq" && (i == dp::EQ_OUTPUT || i % 3 == 1),
    }
}

/// Parameter `i` of an effect of the shared table.
fn kit_param(tag: &str, i: usize) -> Option<&'static kit::Param> {
    kit::find(tag)?.params.get(i)
}

/// Zone-local geometry of the editor parts for the editor card `e`.
#[derive(Clone, Debug)]
pub struct EditorLayout {
    pub display: Rect,
    pub knob_area: Rect,
    pub graph: Rect,
    pub meters: Rect,
    /// (parameter index, rect) of each knob.
    pub knobs: Vec<(usize, Rect)>,
    pub band_buttons: [Rect; 4],
    pub sync_button: Rect,
}

pub fn editor_layout(e: Rect, tag: &str, band: usize) -> EditorLayout {
    let r = Rect::new(e.x + 10.0, e.y + 8.0, e.w - 20.0, e.h - 16.0);
    let kh = ((r.h * 0.42).floor()).clamp(64.0, 88.0);
    let knob_area = Rect::new(r.x, r.bottom() - kh, r.w, kh);
    let display = Rect::new(r.x, r.y, r.w, r.h - kh - 6.0);
    let graph = Rect::new(
        display.x + 8.0,
        display.y + 8.0,
        display.w - 16.0 - 40.0,
        display.h - 16.0,
    );
    let meters = Rect::new(
        display.right() - 8.0 - 34.0,
        display.y + 8.0,
        34.0,
        display.h - 16.0,
    );
    let mut area = knob_area;
    let mut band_buttons = [Rect::new(0.0, 0.0, 0.0, 0.0); 4];
    let mut sync_button = Rect::new(0.0, 0.0, 0.0, 0.0);
    if tag == "eq" {
        let cw = 84.0f32.min((area.w / 4.0).floor());
        let col = Rect::new(area.x + 2.0, area.y + 4.0, cw - 4.0, area.h - 8.0);
        let h = (col.h / 4.0).floor();
        for (i, b) in band_buttons.iter_mut().enumerate() {
            *b = Rect::new(col.x, col.y + h * i as f32 + 1.0, col.w, h - 2.0);
        }
        area = Rect::new(area.x + cw + 6.0, area.y, area.w - cw - 6.0, area.h);
    }
    if tag == "compressor" {
        let cw = 110.0f32.min((area.w / 5.0).floor());
        sync_button = Rect::new(area.x + 2.0, area.y + (area.h - 26.0) * 0.5, cw - 4.0, 26.0);
        area = Rect::new(area.x + cw + 4.0, area.y, area.w - cw - 4.0, area.h);
    }
    if tag == "delay" {
        let cw = 64.0f32.min((area.w / 6.0).floor());
        sync_button = Rect::new(area.x + 2.0, area.y + (area.h - 26.0) * 0.5, cw - 4.0, 26.0);
        area = Rect::new(area.x + cw + 4.0, area.y, area.w - cw - 4.0, area.h);
    }
    let params = knob_params(tag, band);
    let mut knobs = Vec::new();
    if !params.is_empty() {
        let w = 92.0f32.min((area.w / params.len() as f32).floor());
        let total = w * params.len() as f32;
        let x0 = area.x + (area.w - total) * 0.5;
        for (k, &p) in params.iter().enumerate() {
            knobs.push((
                p,
                Rect::new(x0 + w * k as f32 + 3.0, area.y, w - 6.0, area.h),
            ));
        }
    }
    EditorLayout {
        display,
        knob_area,
        graph,
        meters,
        knobs,
        band_buttons,
        sync_button,
    }
}

// ---- EQ graph geometry ---------------------------------------------------------------------------------------------
pub const EQ_RANGE_DB: f64 = 18.0;
const MIN_F: f64 = 20.0;
const MAX_F: f64 = 20000.0;

pub fn freq_to_x(f: f64, r: Rect) -> f32 {
    r.x + r.w * ((f.clamp(MIN_F, MAX_F) / MIN_F).ln() / (MAX_F / MIN_F).ln()) as f32
}
pub fn x_to_freq(x: f32, r: Rect) -> f64 {
    MIN_F * (MAX_F / MIN_F).powf(((x - r.x) / r.w).clamp(0.0, 1.0) as f64)
}
pub fn db_to_y(d: f64, r: Rect) -> f32 {
    r.y + r.h * 0.5 - (d.clamp(-EQ_RANGE_DB, EQ_RANGE_DB) / EQ_RANGE_DB) as f32 * r.h * 0.46
}
pub fn y_to_db(y: f32, r: Rect) -> f64 {
    (((r.y + r.h * 0.5 - y) / (r.h * 0.46)) as f64 * EQ_RANGE_DB).clamp(-EQ_RANGE_DB, EQ_RANGE_DB)
}

/// Screen position of EQ band `b`'s node.
pub fn eq_node(graph: Rect, params: &[f32], b: usize) -> Point {
    Point::new(
        freq_to_x(dp::eq_value(b * 3, params[b * 3]), graph),
        db_to_y(dp::eq_value(b * 3 + 1, params[b * 3 + 1]), graph),
    )
}

/// The band whose node is within 14 px of `(x, y)`.
pub fn eq_band_at(graph: Rect, params: &[f32], x: f32, y: f32) -> Option<usize> {
    let mut best = None;
    let mut best_d = 14.0f32;
    for b in 0..dp::EQ_BANDS {
        let n = eq_node(graph, params, b);
        let d = ((n.x - x).powi(2) + (n.y - y).powi(2)).sqrt();
        if d < best_d {
            best_d = d;
            best = Some(b);
        }
    }
    best
}

fn reverb_decay_seconds(size: f32, damping: f32, freq: f64) -> f64 {
    let feedback = (size as f64).clamp(0.0, 1.0) * 0.28 + 0.7;
    let damp = (damping as f64).clamp(0.0, 1.0) * 0.4;
    let mean = [
        1116.0, 1188.0, 1277.0, 1356.0, 1422.0, 1491.0, 1557.0, 1617.0,
    ]
    .iter()
    .sum::<f64>()
        / 8.0
        / 44100.0;
    let w = 2.0 * std::f64::consts::PI * freq / 44100.0;
    let lp = (1.0 - damp) / (1.0 - 2.0 * damp * w.cos() + damp * damp).sqrt();
    let gain = (feedback * lp).min(0.9999);
    -3.0 * mean / gain.log10()
}

/// What the editor shows.
pub struct EditorView<'a> {
    pub tag: &'a str,
    pub params: &'a [f32],
    pub power: bool,
    pub bypassed: bool,
    pub processing: bool,
    pub band: usize,
    pub bpm: f64,
    pub sig_num: i64,
    pub beat: f64,
    pub playing: bool,
    /// Compressor only: text of the sidechain button.
    pub sidechain: String,
    /// Live input / output levels and compressor gain reduction from the engine.
    pub meter: crate::studio::FxMeterState,
    /// EQ only: live spectrum of the effect's output, 0..1 per log-spaced band from 20 Hz to 20 kHz (empty = none).
    pub spectrum: Vec<f32>,
}

fn lg(a: Point, ca: Color, b: Point, cb: Color) -> LinearGradient {
    LinearGradient::new(a, ca, b, cb)
}

/// One `FxKnob`: name on top, value below, rotary in between.
pub fn draw_knob(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    name: &str,
    text: &str,
    v: f32,
    bipolar: bool,
    col: FxColours,
    on: bool,
) {
    let alpha = if on { 1.0 } else { 0.38 };
    draw_text(
        c,
        &f.bold,
        &name.to_uppercase(),
        Rect::new(r.x, r.y, r.w, 13.0),
        10.0,
        Justify::Centre,
        p.text_soft().faded(alpha),
    );
    draw_text(
        c,
        &f.bold,
        text,
        Rect::new(r.x, r.bottom() - 14.0, r.w, 14.0),
        10.5,
        Justify::Centre,
        (if on { p.text } else { p.text_dim }).faded(if on { 1.0 } else { 0.6 }),
    );
    let area = Rect::new(r.x, r.y + 13.0, r.w, r.h - 27.0);
    let size = area.w.min(area.h) - 4.0;
    if size < 12.0 {
        return;
    }
    let bx = Rect::new(
        area.x + (area.w - size) * 0.5,
        area.y + (area.h - size) * 0.5,
        size,
        size,
    );
    let ctr = Point::new(bx.x + size * 0.5, bx.y + size * 0.5);
    let radius = size * 0.5;
    let pi = std::f32::consts::PI;
    // JUCE angles: 0 = 12 o'clock clockwise; Canvas arcs: 0 = +x clockwise, so subtract a quarter turn
    let (a0, a1) = (pi * 1.25 - pi * 0.5, pi * 2.75 - pi * 0.5);
    let ang = a0 + (a1 - a0) * v.clamp(0.0, 1.0);
    c.stroke_arc(ctr, radius - 2.0, a0, a1, 3.5, p.border.faded(alpha));
    let from = if bipolar { (a0 + a1) * 0.5 } else { a0 };
    if (ang - from).abs() > 0.01 {
        c.stroke_arc(
            ctr,
            radius - 2.0,
            from.min(ang),
            from.max(ang),
            3.5,
            col.main.faded(alpha),
        );
    }
    let body = Rect::new(
        bx.x + size * 0.17,
        bx.y + size * 0.17,
        size * 0.66,
        size * 0.66,
    );
    c.fill_circle(Point::new(ctr.x, ctr.y), body.w * 0.5, p.panel_raised);
    c.stroke_circle(
        Point::new(ctr.x, ctr.y),
        body.w * 0.5,
        1.0,
        Color::BLACK.with_alpha(40),
    );
    let pr = body.w * 0.5 - 3.0;
    let (s, co) = (ang + pi * 0.5).sin_cos();
    let tip = Point::new(ctr.x + pr * co, ctr.y + pr * s);
    let base = Point::new(ctr.x + pr * 0.35 * co, ctr.y + pr * 0.35 * s);
    c.draw_line(
        base,
        tip,
        2.2,
        (if on { p.text } else { p.text_dim }).faded(alpha),
    );
}

/// A small button of the effect's deck, in the effect's colour when on.
fn fx_key(c: &mut Canvas, p: &Palette, b: Rect, on: bool, hue: Color) {
    let corner = radius::for_rect(b);
    let (fill, edge) = if on {
        (p.surface().interpolated_with(hue, 0.22), hue)
    } else {
        (p.surface(), p.line())
    };
    c.fill_rounded_rect(b, corner, fill);
    c.stroke_rounded_rect(b, corner, 1.0, edge);
}

fn dashed_vline(c: &mut Canvas, x: f32, y0: f32, y1: f32, col: Color) {
    let mut y = y0;
    while y < y1 {
        c.fill_rect(Rect::new(x, y, 1.0, (4.0f32).min(y1 - y)), col);
        y += 7.0;
    }
}

/// Draws the editor card `e` (background, display, knob deck, knobs, state badge).
pub fn draw_effect_editor(c: &mut Canvas, p: &Palette, f: &UiFonts, e: Rect, v: &EditorView) {
    if v.tag == "tune" {
        return crate::tuneeditor::draw_tune_editor(
            c,
            p,
            f,
            e,
            &crate::tuneeditor::TuneView {
                params: v.params,
                power: v.power,
                bypassed: v.bypassed,
                sample_rate: 48000.0,
            },
        );
    }
    let col = effect_colours(p, v.tag);
    let lay = editor_layout(e, v.tag, v.band);
    let active = v.power && !v.bypassed;
    let d = lay.display;
    // panel background
    c.fill_rounded_rect(d, radius::for_rect(d), p.panel_sunken);
    c.stroke_rounded_rect(
        d,
        radius::for_rect(d),
        1.0,
        col.main.with_alpha(if active { 115 } else { 46 }),
    );
    // knob deck
    let deck = Rect::new(
        lay.knob_area.x - 4.0,
        lay.knob_area.y - 2.0,
        lay.knob_area.w + 8.0,
        lay.knob_area.h + 4.0,
    );
    c.fill_rounded_rect(deck, radius::for_rect(deck), p.bg);

    c.save();
    c.clip_rect(Rect::new(
        lay.graph.x - 8.0,
        lay.graph.y - 8.0,
        lay.graph.w + 16.0,
        lay.graph.h + 16.0,
    ));
    match v.tag {
        "eq" => paint_eq(c, p, f, lay.graph, v, col, active),
        "compressor" => paint_compressor(c, p, f, lay.graph, v, col, active),
        "reverb" => paint_reverb(c, p, f, lay.graph, v, col, active),
        "delay" => paint_delay(c, p, f, lay.graph, v, col, active),
        tag => {
            if let Some(k) = kit::find(tag) {
                paint_kit(c, p, lay.graph, k, v.params, col, active);
            }
        }
    }
    c.restore();
    // level meters (live from the engine while the effect processes)
    for (k, name) in ["IN", "OUT"].iter().enumerate() {
        let m = Rect::new(
            lay.meters.x + k as f32 * 18.0,
            lay.meters.y + 12.0,
            14.0,
            lay.meters.h - 12.0,
        );
        c.fill_rounded_rect(m, radius::for_rect(m), p.bg);
        let level = if k == 0 {
            v.meter.input
        } else {
            v.meter.output
        };
        if level > 0.0 {
            let h = (m.h - 2.0) * level;
            let col = if level >= 57.0 / 60.0 {
                p.danger
            } else if level >= 48.0 / 60.0 {
                p.warn
            } else {
                p.ok
            };
            c.fill_rect(
                Rect::new(m.x + 1.0, m.bottom() - 1.0 - h, m.w - 2.0, h),
                col,
            );
        }
        draw_text(
            c,
            &f.regular,
            name,
            Rect::new(m.x - 2.0, lay.meters.y, 18.0, 11.0),
            8.5,
            Justify::Centre,
            p.text_dim,
        );
    }
    // state badge
    let state = if !v.power {
        "OFF"
    } else if v.bypassed {
        "BYPASSED"
    } else if v.processing {
        "PROCESSING"
    } else {
        "IDLE"
    };
    let badge = Rect::new(d.right() - 112.0, d.y + 6.0, 76.0, 16.0);
    let live = v.processing && active;
    c.fill_rounded_rect(
        badge,
        radius::for_rect(badge),
        (if live { col.main } else { p.text_dim }).with_alpha(46),
    );
    draw_text(
        c,
        &f.bold,
        state,
        badge,
        10.0,
        Justify::Centre,
        if live { col.main } else { p.text_dim },
    );
    if live {
        c.fill_circle(Point::new(badge.x + 8.5, badge.y + 8.0), 2.5, col.main);
    }
    // EQ band buttons / Delay sync
    if v.tag == "eq" {
        for (i, (b, name)) in lay
            .band_buttons
            .iter()
            .zip(["LOW", "LO-MID", "HI-MID", "HIGH"])
            .enumerate()
        {
            let sel = i == v.band;
            fx_key(c, p, *b, sel, col.main);
            draw_text(c, &f.regular, name, *b, 11.0, Justify::Centre, p.text);
        }
    }
    if v.tag == "delay" {
        let on = v.params[dp::DELAY_SYNC] >= 0.5;
        let b = lay.sync_button;
        fx_key(c, p, b, on, col.main);
        draw_text(c, &f.regular, "SYNC", b, 12.0, Justify::Centre, p.text);
    }
    if v.tag == "compressor" {
        let b = lay.sync_button;
        let keyed = !v.sidechain.is_empty() && v.sidechain != "SC: Off";
        fx_key(c, p, b, keyed, col.main);
        draw_text(
            c,
            &f.regular,
            &v.sidechain,
            b,
            11.0,
            Justify::Centre,
            p.text,
        );
    }
    for (i, r) in &lay.knobs {
        let on = !(v.tag == "delay"
            && ((*i == dp::DELAY_TIME && v.params[dp::DELAY_SYNC] >= 0.5)
                || (*i == dp::DELAY_DIVISION && v.params[dp::DELAY_SYNC] < 0.5)));
        draw_knob(
            c,
            p,
            f,
            *r,
            &knob_label(v.tag, *i),
            &format_param(v.tag, *i, v.params[*i]),
            v.params[*i],
            bipolar(v.tag, *i),
            col,
            on,
        );
    }
}

/// The display of an effect of the shared table: its transfer curve, frequency response or modulation wave, from the parameters
/// as they are set.
fn paint_kit(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    k: &kit::Kit,
    params: &[f32],
    col: FxColours,
    active: bool,
) {
    for i in 1..4 {
        let t = i as f32 / 4.0;
        c.fill_rect(
            Rect::new(r.x + r.w * t, r.y, 1.0, r.h),
            p.grid.with_alpha(120),
        );
        c.fill_rect(
            Rect::new(r.x, r.y + r.h * t, r.w, 1.0),
            p.grid.with_alpha(120),
        );
    }
    let line = |c: &mut Canvas, y: &dyn Fn(f64) -> f64, colour: Color, width: f32| {
        const POINTS: usize = 240;
        let mut path = Path::new();
        for i in 0..=POINTS {
            let t = i as f64 / POINTS as f64;
            let at = Point::new(
                r.x + r.w * t as f32,
                r.bottom() - r.h * y(t).clamp(0.0, 1.0) as f32,
            );
            if i == 0 {
                path.move_to(at.x, at.y);
            } else {
                path.line_to(at.x, at.y);
            }
        }
        c.stroke_path(&path, width, colour);
    };
    let main = if active { col.main } else { p.text_dim };
    let v = |i| k.value(i, params);
    match k.display {
        kit::Display::Transfer => {
            // both axes -60 to 0 dB
            let db = |x: f64| (20.0 * x.max(1e-6).log10() + 60.0) / 60.0;
            line(c, &|t| t, p.grid, 1.0);
            line(
                c,
                &|t| {
                    db(kit::transfer(
                        k,
                        params,
                        10f64.powf((t * 60.0 - 60.0) / 20.0),
                    ))
                },
                main,
                2.0,
            );
        }
        kit::Display::Response => {
            use kit::filter as f;
            let (fc, q, mix) = (v(f::CUTOFF), v(f::RESONANCE), v(f::MIX));
            let gain = |hz: f64| {
                // the analogue prototype: H(jw) with s = j hz / fc
                let w = hz / fc;
                let (re, im) = (1.0 - w * w, w / q);
                let d = re * re + im * im;
                // numerator (real, imaginary) of each type, blended with the dry signal
                let (nr, ni) = match v(f::TYPE) as usize {
                    1 => (-w * w, 0.0),
                    2 => (0.0, w / q),
                    3 => (re, 0.0),
                    _ => (1.0, 0.0),
                };
                let (a, b) = (mix * nr + (1.0 - mix) * re, mix * ni + (1.0 - mix) * im);
                ((a * a + b * b) / d).sqrt()
            };
            line(
                c,
                &|t| (20.0 * gain(20.0 * 1000f64.powf(t)).max(1e-6).log10() + 36.0) / 60.0,
                main,
                2.0,
            );
        }
        kit::Display::Wave => {
            // two seconds of the wave; the second line is the right channel
            let (shape, depth, turn) = match k.tag {
                "tremolo" => (
                    v(kit::tremolo::SHAPE) as usize,
                    v(kit::tremolo::DEPTH),
                    0.5 * v(kit::tremolo::MODE),
                ),
                "chorus" => (0, v(1) / 10.0, 0.25 * v(kit::chorus::WIDTH)),
                "flanger" => (1, v(1) / 5.0, 0.25),
                _ => (0, v(1) / 3.0, 0.25),
            };
            let wave = |t: f64, turn: f64| {
                0.5 + 0.42 * depth * kit::lfo(shape, (t * 2.0 * v(0) + turn).fract())
            };
            line(c, &|t| wave(t, turn), main.with_alpha(110), 1.5);
            line(c, &|t| wave(t, 0.0), main, 2.0);
        }
    }
}

/// The EQ's live spectrum: filled bars under the response curve, one per band across 20 Hz to 20 kHz.
fn paint_spectrum(c: &mut Canvas, bands: &[f32], r: Rect, col: FxColours, active: bool) {
    if bands.is_empty() || !active {
        return;
    }
    let w = r.w / bands.len() as f32;
    for (i, v) in bands.iter().enumerate() {
        let h = (v.clamp(0.0, 1.0) * r.h * 0.9).round();
        if h >= 1.0 {
            c.fill_rect(
                Rect::new(r.x + i as f32 * w, r.bottom() - h, (w - 1.0).max(1.0), h),
                col.second.with_alpha(70),
            );
        }
    }
}

fn paint_eq(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &EditorView,
    col: FxColours,
    active: bool,
) {
    for fr in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0] {
        let x = freq_to_x(fr, r);
        c.fill_rect(Rect::new(x, r.y, 1.0, r.h), p.grid.with_alpha(140));
        let t = if fr >= 1000.0 {
            format!("{}k", (fr / 1000.0) as i32)
        } else {
            format!("{}", fr as i32)
        };
        draw_text(
            c,
            &f.regular,
            &t,
            Rect::new(x + 2.0, r.bottom() - 12.0, 30.0, 12.0),
            9.0,
            Justify::Left,
            p.text_dim.faded(0.7),
        );
    }
    for dbv in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = db_to_y(dbv, r);
        c.fill_rect(
            Rect::new(r.x, y, r.w, 1.0),
            (if dbv == 0.0 { p.grid_strong } else { p.grid }).with_alpha(150),
        );
        let t = format!("{}{}", if dbv > 0.0 { "+" } else { "" }, dbv as i32);
        draw_text(
            c,
            &f.regular,
            &t,
            Rect::new(r.x + 2.0, y - 11.0, 26.0, 11.0),
            9.0,
            Justify::Left,
            p.text_dim.faded(0.7),
        );
    }
    paint_spectrum(c, &v.spectrum, r, col, active);
    let n = ((r.w / 2.0) as usize).max(60);
    let mut curve = Path::new();
    let mut fill = Path::new();
    let cy = r.y + r.h * 0.5;
    for i in 0..=n {
        let x = r.x + r.w * i as f32 / n as f32;
        let y = db_to_y(dp::eq_response_db(v.params, x_to_freq(x, r), 48000.0), r);
        if i == 0 {
            curve.move_to(x, y);
            fill.move_to(x, cy);
            fill.line_to(x, y);
        } else {
            curve.line_to(x, y);
            fill.line_to(x, y);
        }
    }
    fill.line_to(r.right(), cy);
    fill.close();
    let (ca, cb) = if active {
        (col.main, col.second)
    } else {
        (p.text_dim, p.text_dim)
    };
    c.fill_path_linear(
        &fill,
        lg(
            Point::new(r.x, r.y),
            ca.with_alpha(if active { 71 } else { 20 }),
            Point::new(r.right(), r.bottom()),
            cb.with_alpha(if active { 56 } else { 15 }),
        ),
    );
    c.stroke_path(&curve, 5.0, ca.with_alpha(36));
    c.stroke_path_linear(
        &curve,
        2.0,
        lg(Point::new(r.x, 0.0), ca, Point::new(r.right(), 0.0), cb),
    );
    for b in 0..dp::EQ_BANDS {
        let colb = col.main.lerp(col.second, b as f32 / 3.0);
        let node = eq_node(r, v.params, b);
        let sel = b == v.band;
        if sel {
            c.fill_circle(node, 11.0, colb.with_alpha(64));
        }
        c.fill_circle(
            node,
            if sel { 6.0 } else { 5.0 },
            if active { colb } else { p.text_dim },
        );
        draw_text(
            c,
            &f.bold,
            &format!("{}", b + 1),
            Rect::new(node.x - 6.0, node.y - 6.0, 12.0, 12.0),
            8.0,
            Justify::Centre,
            p.ink_on(colb),
        );
    }
}

fn paint_compressor(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &EditorView,
    col: FxColours,
    active: bool,
) {
    let thr = dp::comp_value(dp::COMP_THRESHOLD, v.params[dp::COMP_THRESHOLD]);
    let ratio = dp::comp_value(dp::COMP_RATIO, v.params[dp::COMP_RATIO]);
    let makeup = dp::comp_value(dp::COMP_MAKEUP, v.params[dp::COMP_MAKEUP]);
    let knee = dp::comp_value(dp::COMP_KNEE, v.params[dp::COMP_KNEE]);
    let side = r.h.min(r.w * 0.5);
    let sq = Rect::new(r.x + 2.0, r.y + 2.0, side - 4.0, side - 4.0);
    let map = |i: f64, o: f64| {
        Point::new(
            sq.x + ((i + 60.0) / 60.0) as f32 * sq.w,
            sq.bottom() - ((o + 60.0) / 72.0).clamp(0.0, 1.0) as f32 * sq.h,
        )
    };
    c.fill_rounded_rect(
        sq,
        radius::for_rect(sq),
        p.panel_sunken.darker(0.2).with_alpha(180),
    );
    let mut dbv = -48.0;
    while dbv <= 0.0 {
        c.fill_rect(
            Rect::new(map(dbv, -60.0).x, sq.y, 1.0, sq.h),
            p.grid.with_alpha(150),
        );
        c.fill_rect(
            Rect::new(sq.x, map(-60.0, dbv).y, sq.w, 1.0),
            p.grid.with_alpha(150),
        );
        dbv += 12.0;
    }
    c.draw_line(
        map(-60.0, -60.0),
        map(12.0, 12.0),
        1.0,
        p.text_dim.with_alpha(90),
    );
    let mut curve = Path::new();
    for i in 0..=120 {
        let inp = -60.0 + 60.0 * i as f64 / 120.0;
        let out = inp - dp::gain_reduction_db(inp, thr, ratio, knee) + makeup;
        let pt = map(inp, out);
        if i == 0 {
            curve.move_to(pt.x, pt.y);
        } else {
            curve.line_to(pt.x, pt.y);
        }
    }
    let (ca, cb) = if active {
        (col.main, col.second)
    } else {
        (p.text_dim, p.text_dim)
    };
    c.stroke_path(&curve, 5.0, ca.with_alpha(36));
    c.stroke_path_linear(
        &curve,
        2.2,
        lg(
            Point::new(sq.x, sq.bottom()),
            ca,
            Point::new(sq.right(), sq.y),
            cb,
        ),
    );
    dashed_vline(
        c,
        map(thr, -60.0).x,
        sq.y,
        sq.bottom(),
        col.second.with_alpha(204),
    );
    draw_text(
        c,
        &f.regular,
        "IN",
        Rect::new(sq.x, sq.bottom() - 12.0, sq.w, 12.0),
        9.0,
        Justify::Right,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        "OUT",
        Rect::new(sq.x + 3.0, sq.y + 1.0, 40.0, 12.0),
        9.0,
        Justify::Left,
        p.text_dim,
    );
    // gain reduction meter (grows downward, 24 dB full scale) + readout
    let meter = Rect::new(sq.right() + 18.0, r.y, 30.0, r.h);
    c.fill_rounded_rect(meter, radius::for_rect(meter), p.bg);
    let gr = v.meter.gain_reduction.clamp(0.0, 24.0);
    if gr > 0.0 {
        c.fill_rect(
            Rect::new(
                meter.x + 1.0,
                meter.y + 1.0,
                meter.w - 2.0,
                (meter.h - 2.0) * gr / 24.0,
            ),
            col.main,
        );
    }
    for g in [6.0, 12.0, 18.0] {
        draw_text(
            c,
            &f.regular,
            &format!("{}", g as i32),
            Rect::new(
                meter.right() + 2.0,
                meter.y + meter.h * g / 24.0 - 5.0,
                16.0,
                10.0,
            ),
            8.5,
            Justify::Left,
            p.text_dim,
        );
    }
    let ix = meter.right() + 26.0;
    draw_text(
        c,
        &f.bold,
        &format!("{:.1}", v.meter.gain_reduction),
        Rect::new(ix, r.y, 100.0, 34.0),
        22.0,
        Justify::Left,
        if active { col.main } else { p.text_dim },
    );
    draw_text(
        c,
        &f.bold,
        "dB GAIN REDUCTION",
        Rect::new(ix, r.y + 34.0, 200.0, 16.0),
        10.0,
        Justify::Left,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        &format!(
            "{} above {:.1} dB",
            format_param("compressor", dp::COMP_RATIO, v.params[dp::COMP_RATIO]),
            thr
        ),
        Rect::new(ix, r.y + 56.0, 260.0, 15.0),
        10.5,
        Justify::Left,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        &format!("Knee {:.1} dB, makeup +{:.1} dB", knee, makeup),
        Rect::new(ix, r.y + 71.0, 260.0, 15.0),
        10.5,
        Justify::Left,
        p.text_dim,
    );
    let det = match v.sidechain.strip_prefix("SC: ") {
        Some(n) if n != "Off" && !n.ends_with("(off)") => format!("Detector: sidechain {n}"),
        _ => "Detector: own input".to_string(),
    };
    draw_text(
        c,
        &f.regular,
        &det,
        Rect::new(ix, r.y + 86.0, 260.0, 15.0),
        10.5,
        Justify::Left,
        p.text_dim,
    );
}

fn paint_reverb(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &EditorView,
    col: FxColours,
    active: bool,
) {
    let size = v.params[dp::REVERB_SIZE];
    let damp = v.params[dp::REVERB_DAMPING];
    let wet = v.params[dp::REVERB_WET];
    let dry = v.params[dp::REVERB_DRY];
    let rt_low = reverb_decay_seconds(size, damp, 250.0);
    let rt_high = reverb_decay_seconds(size, damp, 5000.0);
    let room_w = (r.h * 1.2).min(r.w * 0.32);
    let room = Rect::new(r.right() - room_w, r.y, room_w, r.h);
    for i in 0..4 {
        let s = (0.35 + 0.65 * size) * (1.0 - 0.2 * i as f32);
        let (w, h) = (room.w * s, room.h * s * 0.85);
        let b = Rect::new(
            room.x + (room.w - w) * 0.5,
            room.y + (room.h - 14.0 - h) * 0.5,
            w,
            h,
        );
        c.stroke_rounded_rect(
            b,
            radius::for_rect(b),
            1.5,
            (if active {
                col.main.lerp(col.second, i as f32 / 3.0)
            } else {
                p.text_dim
            })
            .with_alpha(64),
        );
    }
    draw_text(
        c,
        &f.bold,
        &format!("ROOM {}%", (size * 100.0).round() as i32),
        Rect::new(room.x, room.bottom() - 14.0, room.w, 14.0),
        10.0,
        Justify::Centre,
        p.text_dim,
    );
    let plot = Rect::new(r.x, r.y, r.w - room_w - 10.0, r.h - 14.0);
    let span = (rt_low * 1.25).max(1.0);
    let map = |t: f64, dbv: f64| {
        Point::new(
            plot.x + (t / span) as f32 * plot.w,
            plot.y + (-dbv / 66.0).clamp(0.0, 1.0) as f32 * plot.h,
        )
    };
    let mut g = -60.0;
    while g <= 0.0 {
        c.fill_rect(
            Rect::new(plot.x, map(0.0, g).y, plot.w, 1.0),
            p.grid.with_alpha(140),
        );
        g += 20.0;
    }
    let step = if span > 4.0 { 1.0 } else { 0.5 };
    let mut t = 0.5;
    while t < span {
        let x = map(t, 0.0).x;
        c.fill_rect(Rect::new(x, plot.y, 1.0, plot.h), p.grid.with_alpha(115));
        draw_text(
            c,
            &f.regular,
            &format!("{:.1}s", t),
            Rect::new(x - 14.0, plot.bottom() + 1.0, 28.0, 12.0),
            9.0,
            Justify::Centre,
            p.text_dim.faded(0.7),
        );
        t += step;
    }
    let decay = |rt: f64| {
        let mut path = Path::new();
        let a = map(0.0, 0.0);
        let b = map(span.min(rt * 66.0 / 60.0), -66.0);
        path.move_to(a.x, a.y);
        path.line_to(b.x, b.y);
        path
    };
    let mut fill = decay(rt_low);
    let z = map(0.0, -66.0);
    fill.line_to(z.x, z.y);
    fill.close();
    c.fill_path_linear(
        &fill,
        lg(
            Point::new(plot.x, plot.y),
            col.main.with_alpha(if active {
                (46.0 + 102.0 * wet) as u8
            } else {
                15
            }),
            Point::new(plot.x, plot.bottom()),
            col.second.with_alpha(5),
        ),
    );
    c.stroke_path(
        &decay(rt_low),
        2.2,
        if active { col.main } else { p.text_dim },
    );
    // lows are the solid line, highs the dashed one: dash by drawing short segments
    let (a, b) = (map(0.0, 0.0), map(span.min(rt_high * 66.0 / 60.0), -66.0));
    let n = 24;
    for i in 0..n {
        if i % 2 == 0 {
            let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            c.draw_line(
                Point::new(a.x + (b.x - a.x) * t0, a.y + (b.y - a.y) * t0),
                Point::new(a.x + (b.x - a.x) * t1, a.y + (b.y - a.y) * t1),
                1.6,
                (if active { col.second } else { p.text_dim }).with_alpha(217),
            );
        }
    }
    draw_text(
        c,
        &f.bold,
        &format!("Decay {:.1} s lows / {:.1} s highs", rt_low, rt_high),
        Rect::new(plot.x + 4.0, plot.y + 2.0, plot.w, 16.0),
        10.5,
        Justify::Left,
        p.text,
    );
    draw_text(
        c,
        &f.regular,
        &format!(
            "Wet {}%   Dry {}%",
            (wet * 100.0).round() as i32,
            (dry * 100.0).round() as i32
        ),
        Rect::new(plot.x + 4.0, plot.y + 18.0, plot.w, 14.0),
        10.0,
        Justify::Left,
        p.text_dim,
    );
}

/// Delay time in seconds (free time, or the note value at `bpm` when Sync is on), like `delayTimeSeconds`.
pub fn delay_seconds(params: &[f32], bpm: f64) -> f64 {
    dp::delay_time_seconds(params, bpm)
}

fn paint_delay(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &EditorView,
    col: FxColours,
    active: bool,
) {
    let seconds = delay_seconds(v.params, v.bpm);
    let feedback = dp::delay_value(dp::DELAY_FEEDBACK, v.params[dp::DELAY_FEEDBACK]);
    let (wet, dry) = (v.params[dp::DELAY_WET], v.params[dp::DELAY_DRY]);
    let synced = v.params[dp::DELAY_SYNC] >= 0.5;
    let sig = v.sig_num.max(1) as i32;
    let dots = sig.min(8);
    let beat_now = (v.beat.floor() as i32).rem_euclid(sig);
    for b in 0..dots {
        let lit = v.playing && b == beat_now;
        let ctr = Point::new(r.x + 8.0 + b as f32 * 16.0, r.y + 9.0);
        if lit {
            c.fill_circle(ctr, 7.0, col.second.with_alpha(77));
        }
        c.fill_circle(ctr, 5.0, if lit { col.second } else { p.border });
    }
    let time_text = if synced {
        format!(
            "{}  =  {} ms at {:.1} BPM",
            format_param("delay", dp::DELAY_DIVISION, v.params[dp::DELAY_DIVISION]),
            (seconds * 1000.0).round() as i64,
            v.bpm
        )
    } else {
        format!("{} ms (free time)", (seconds * 1000.0).round() as i64)
    };
    draw_text(
        c,
        &f.bold,
        &time_text,
        Rect::new(r.x + 16.0 * dots as f32 + 10.0, r.y, r.w, 18.0),
        11.0,
        Justify::Left,
        if active { col.main } else { p.text_dim },
    );
    let plot = Rect::new(r.x, r.y + 22.0, r.w, r.h - 22.0 - 4.0);
    let beat_s = 60.0 / v.bpm.max(1.0);
    let span = (seconds * 8.5).clamp(beat_s * 2.0, beat_s * 16.0);
    let x_of = |t: f64| plot.x + 8.0 + (t / span) as f32 * (plot.w - 16.0);
    let mut t = 0.0;
    while t <= span + 1e-9 {
        let bi = (t / beat_s).round() as i32;
        let bar = bi % sig == 0;
        c.fill_rect(
            Rect::new(x_of(t), plot.y, 1.0, plot.h),
            (if bar { p.grid_strong } else { p.grid }).with_alpha(150),
        );
        if bar {
            draw_text(
                c,
                &f.regular,
                &format!("{}", bi / sig + 1),
                Rect::new(x_of(t) + 2.0, plot.y, 20.0, 10.0),
                9.0,
                Justify::Left,
                p.text_dim.faded(0.7),
            );
        }
        t += beat_s;
    }
    let base = plot.bottom() - 2.0;
    let h = plot.h - 14.0;
    let tap = |c: &mut Canvas, t: f64, level: f32, colr: Color| {
        let x = x_of(t);
        let height = level.clamp(0.0, 1.0) * h;
        c.fill_rounded_rect(
            Rect::new(x - 3.0, base - height, 6.0, height),
            radius::TINY,
            colr,
        );
    };
    tap(c, 0.0, dry, p.text_soft());
    let mut level = wet as f64;
    let mut k = 1;
    while k <= 24 && seconds * k as f64 <= span {
        tap(
            c,
            seconds * k as f64,
            level as f32,
            if active {
                col.main.lerp(col.second, ((k - 1) as f32 / 6.0).min(1.0))
            } else {
                p.text_dim
            },
        );
        level *= feedback;
        if level < 0.003 {
            break;
        }
        k += 1;
    }
}
