//! The piano roll's velocity / controller lane: which lane is shown, the chips above it, the controller drawing
//! (`PianoRoll/ControllerLane.h::paintControls`, `PianoRollView::LaneHeader`). Display only: drawing, moving and deleting
//! events in the lane is in `app/piano_lane.rs` (add, move, delete; no multi-select or ramps).

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::Palette;
use yamaar_gfx::{Canvas, Point, Rect};

/// `ControlKind` as the project file holds it, plus the two lane markers of the original's chips.
pub const CC: i64 = 0;
pub const PITCH_BEND: i64 = 1;
pub const CHANNEL_PRESSURE: i64 = 2;
pub const POLY_PRESSURE: i64 = 3;
/// The lane shows note velocities.
pub const VELOCITY: i64 = -1;
/// The "+ Lane" chip (it opens a menu, it is no lane).
pub const ADD: i64 = -2;

/// A controller event of the shown clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdControl {
    pub kind: i64,
    pub number: i64,
    pub beat: f64,
    pub value: i64,
    pub selected: bool,
}

/// Which lane is shown and what it can show.
#[derive(Clone, Debug)]
pub struct LaneState {
    pub kind: i64,
    pub number: i64,
    /// The lane chosen from "+ Lane" (shown as its own chip).
    pub custom: Option<(i64, i64)>,
    pub controls: Vec<EdControl>,
}

impl Default for LaneState {
    fn default() -> Self {
        LaneState {
            kind: VELOCITY,
            number: 0,
            custom: None,
            controls: Vec::new(),
        }
    }
}

pub fn min_value(kind: i64) -> i64 {
    match kind {
        VELOCITY => 1,
        PITCH_BEND => -8192,
        _ => 0,
    }
}

pub fn max_value(kind: i64) -> i64 {
    if kind == PITCH_BEND {
        8191
    } else {
        127
    }
}

/// `midi::controlDefault`: where the line stands before the first event.
pub fn default_value(kind: i64, number: i64) -> i64 {
    match (kind, number) {
        (CC, 7) => 100,
        (CC, 10) => 64,
        (CC, 11) => 127,
        _ => 0,
    }
}

/// `midi::controlName`.
pub fn control_name(kind: i64, number: i64) -> String {
    match kind {
        PITCH_BEND => "Pitch Bend".into(),
        CHANNEL_PRESSURE => "Channel Pressure".into(),
        POLY_PRESSURE => "Poly Pressure".into(),
        _ => match number {
            1 => "Mod Wheel (CC1)".into(),
            7 => "Volume (CC7)".into(),
            10 => "Pan (CC10)".into(),
            11 => "Expression (CC11)".into(),
            64 => "Sustain (CC64)".into(),
            n => format!("CC{n}"),
        },
    }
}

/// `midi::sameLane`.
pub fn same_lane(e: &EdControl, kind: i64, number: i64) -> bool {
    e.kind == kind && (!(kind == CC || kind == POLY_PRESSURE) || e.number == number)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub text: String,
    pub kind: i64,
    pub number: i64,
}

/// The chips in order: Velocity, Mod, Expression, Sustain, Pitch Bend, the lane picked from "+ Lane", "+ Lane".
pub fn chips(l: &LaneState) -> Vec<Chip> {
    let chip = |t: &str, kind, number| Chip {
        text: t.into(),
        kind,
        number,
    };
    let mut c = vec![
        chip("Velocity", VELOCITY, 0),
        chip("Mod CC1", CC, 1),
        chip("Expression CC11", CC, 11),
        chip("Sustain CC64", CC, 64),
        chip("Pitch Bend", PITCH_BEND, 0),
    ];
    if let Some((k, n)) = l.custom.filter(|(k, _)| *k >= 0) {
        c.push(chip(&control_name(k, n), k, n));
    }
    c.push(chip("+ Lane", ADD, 0));
    c
}

/// A chip is lit when it is the shown lane (`LaneHeader::paint`).
pub fn chip_on(c: &Chip, l: &LaneState) -> bool {
    c.kind != ADD
        && c.kind == l.kind
        && (c.kind < 0
            || c.number == l.number
            || c.kind == PITCH_BEND
            || c.kind == CHANNEL_PRESSURE)
}

/// Chip rectangles inside the header `r` (text width + 18, 4 px apart, starting 8 px in).
pub fn chip_rects(f: &UiFonts, chips: &[Chip], r: Rect) -> Vec<Rect> {
    let mut x = 8.0;
    chips
        .iter()
        .map(|c| {
            let w = f.bold.text_width(&c.text, 11.0) + 18.0;
            let a = Rect::new(r.x + x, r.y, w, r.h);
            x += w + 4.0;
            a
        })
        .collect()
}

/// The shown lane's name for the caption beside it (upper case) and the labels at its top and bottom.
pub fn caption(l: &LaneState) -> (String, &'static str, &'static str) {
    let bend = l.kind == PITCH_BEND;
    let name = if l.kind < 0 {
        "VELOCITY".to_string()
    } else {
        control_name(l.kind, l.number).to_uppercase()
    };
    (
        name,
        if bend { "+8191" } else { "127" },
        if bend {
            "-8192"
        } else if l.kind < 0 {
            "1"
        } else {
            "0"
        },
    )
}

pub fn value_to_y(r: Rect, kind: i64, v: f64) -> f32 {
    let (top, bottom) = (6.0f32, r.h - 4.0);
    let (lo, hi) = (min_value(kind) as f64, max_value(kind) as f64);
    let t = ((v - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0) as f32;
    r.y + bottom - t * (bottom - top)
}

/// The controller value at pixel row `y` of the lane `r` (the inverse of the drawing's mapping), rounded and kept in range.
pub fn y_to_value(r: Rect, kind: i64, y: f32) -> i64 {
    let (top, bottom) = (6.0f32, r.h - 4.0);
    let (lo, hi) = (min_value(kind), max_value(kind));
    let t = ((r.y + bottom - y) / (bottom - top).max(1.0)).clamp(0.0, 1.0) as f64;
    (lo as f64 + t * (hi - lo) as f64).round() as i64
}

/// `ControllerLane::paintControls`: the default line before the first event, then steps (value held until the next event or
/// the clip end), their fill and the points. `r` = the lane in canvas coordinates, `ppb` pixels per beat, `clip_len` beats.
pub fn draw_controls(
    c: &mut Canvas,
    p: &Palette,
    r: Rect,
    l: &LaneState,
    ppb: f64,
    scroll_x: f32,
    clip_len: f64,
) {
    let mut pts: Vec<(f64, i64, bool)> = l
        .controls
        .iter()
        .filter(|e| same_lane(e, l.kind, l.number))
        .map(|e| (e.beat, e.value, e.selected))
        .collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let bx = |b: f64| r.x + (b * ppb) as f32 - scroll_x;
    let clip_end = bx(clip_len).min(r.x + r.w);
    let col = p.cyan();
    let y_of = |v: i64| value_to_y(r, l.kind, v as f64);
    let base = y_of(if l.kind == PITCH_BEND {
        0
    } else {
        min_value(l.kind)
    });

    let y0 = y_of(default_value(l.kind, l.number)).floor();
    let x0 = r.x;
    let end0 = pts.first().map_or(clip_end, |p| bx(p.0)).max(x0);
    c.fill_rect(
        Rect::new(x0, y0, (end0 - x0).max(0.0), 1.0),
        p.text_dim.with_alpha_f(0.35),
    );
    for k in 0..pts.len() {
        let xa = bx(pts[k].0);
        let xb = pts.get(k + 1).map_or(clip_end, |n| bx(n.0));
        let yv = y_of(pts[k].1);
        if xb < r.x || xa > r.x + r.w {
            continue;
        }
        let xe = xb.max(xa);
        c.fill_rect(
            Rect::new(xa, yv.min(base), xe - xa, yv.max(base) - yv.min(base)),
            col.with_alpha_f(0.18),
        );
        c.draw_line(Point::new(xa, yv), Point::new(xe, yv), 1.5, col);
        if k > 0 {
            c.draw_line(
                Point::new(xa, y_of(pts[k - 1].1)),
                Point::new(xa, yv),
                1.0,
                col,
            );
        }
    }
    for (beat, v, sel) in &pts {
        let (x, y) = (bx(*beat), y_of(*v));
        if x < r.x - 5.0 || x > r.x + r.w + 5.0 {
            continue;
        }
        c.fill_circle(Point::new(x, y), 3.5, if *sel { p.text } else { col });
    }
    if l.kind == PITCH_BEND {
        let y = y_of(0).floor();
        c.fill_rect(Rect::new(r.x, y, r.w, 1.0), p.text_dim.with_alpha_f(0.4));
    }
}

/// The lane-header caption on the keyboard side.
pub fn draw_caption(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    top: f32,
    lane_h: f32,
    kw: f32,
    l: &LaneState,
) {
    let (name, hi, lo) = caption(l);
    draw_text(
        c,
        &f.bold,
        &name,
        Rect::new(4.0, top + 3.0, kw - 8.0, 14.0),
        10.0,
        Justify::Left,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        hi,
        Rect::new(4.0, top + 18.0, kw - 8.0, 12.0),
        9.0,
        Justify::Right,
        p.text_dim,
    );
    draw_text(
        c,
        &f.regular,
        lo,
        Rect::new(4.0, top + lane_h - 14.0, kw - 8.0, 12.0),
        9.0,
        Justify::Right,
        p.text_dim,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: i64, number: i64, beat: f64, value: i64) -> EdControl {
        EdControl {
            kind,
            number,
            beat,
            value,
            selected: false,
        }
    }

    #[test]
    fn names_and_defaults_follow_the_original() {
        assert_eq!(control_name(CC, 1), "Mod Wheel (CC1)");
        assert_eq!(control_name(CC, 74), "CC74");
        assert_eq!(control_name(PITCH_BEND, 0), "Pitch Bend");
        assert_eq!(control_name(POLY_PRESSURE, 60), "Poly Pressure");
        assert_eq!(default_value(CC, 7), 100);
        assert_eq!(default_value(CC, 10), 64);
        assert_eq!(default_value(CC, 11), 127);
        assert_eq!(default_value(CC, 64), 0);
        assert_eq!(
            (min_value(PITCH_BEND), max_value(PITCH_BEND)),
            (-8192, 8191)
        );
        assert_eq!((min_value(VELOCITY), max_value(VELOCITY)), (1, 127));
    }

    #[test]
    fn a_cc_lane_only_takes_its_own_number() {
        assert!(same_lane(&ev(CC, 1, 0.0, 5), CC, 1));
        assert!(!same_lane(&ev(CC, 2, 0.0, 5), CC, 1));
        assert!(same_lane(&ev(PITCH_BEND, 0, 0.0, 5), PITCH_BEND, 0));
        assert!(
            same_lane(&ev(CHANNEL_PRESSURE, 9, 0.0, 5), CHANNEL_PRESSURE, 0),
            "the number is not part of this lane"
        );
        assert!(!same_lane(
            &ev(POLY_PRESSURE, 61, 0.0, 5),
            POLY_PRESSURE,
            60
        ));
    }

    #[test]
    fn the_chip_row_has_the_custom_lane_before_add() {
        let mut l = LaneState::default();
        let texts: Vec<_> = chips(&l).into_iter().map(|c| c.text).collect();
        assert_eq!(
            texts,
            [
                "Velocity",
                "Mod CC1",
                "Expression CC11",
                "Sustain CC64",
                "Pitch Bend",
                "+ Lane"
            ]
        );
        l.custom = Some((CC, 7));
        let c = chips(&l);
        assert_eq!(c[5].text, "Volume (CC7)");
        assert_eq!(c.last().unwrap().kind, ADD);
        assert!(chip_on(&c[0], &l));
        l.kind = CC;
        l.number = 7;
        assert!(chip_on(&c[5], &l) && !chip_on(&c[0], &l) && !chip_on(&c[1], &l));
        assert!(!chip_on(c.last().unwrap(), &l), "+ Lane is never lit");
    }

    #[test]
    fn the_caption_labels_follow_the_lane() {
        let mut l = LaneState::default();
        assert_eq!(caption(&l), ("VELOCITY".to_string(), "127", "1"));
        l.kind = PITCH_BEND;
        assert_eq!(caption(&l), ("PITCH BEND".to_string(), "+8191", "-8192"));
        l.kind = CC;
        l.number = 64;
        assert_eq!(caption(&l), ("SUSTAIN (CC64)".to_string(), "127", "0"));
    }
}
