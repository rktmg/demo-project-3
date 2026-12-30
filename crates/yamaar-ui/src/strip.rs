//! The strip under the tracks, on the same time axis: the curve of one control (its lane or
//! an automation clip), the takes of one recording, or the clips without a track. Geometry and painting; the mouse is in `app/strip.rs`.

use crate::arrangement::{ArrClip, ArrView, ClipWave, ClipWaves};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use crate::studio::StudioState;
use yamaar_gfx::{Canvas, Color, Path, Rect};
use yamaar_model::autoclip::value_at;
use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
use yamaar_model::takes::{Take, TakeGroup};
use yamaar_model::unassigned::{Need, Unassigned};
use yamaar_model::ClipKind;

/// What the strip shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shows {
    /// The automation lane of a control.
    Lane(AutoTarget),
    /// The curve of an automation clip.
    Clip(i64),
    /// A take group.
    Takes(i64),
    /// The clips without a track.
    Unassigned,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub shows: Shows,
    pub title: String,
    /// The curve in beats of the song.
    pub points: Vec<AutoPoint>,
    /// The part of the song an automation clip covers.
    pub range: Option<(f64, f64)>,
    pub selected: Option<usize>,
    /// The part of a take being chosen: (take, from, to).
    pub choosing: Option<(i64, f64, f64)>,
    /// First take, or row of clips without a track, shown.
    pub first: usize,
}

const TITLE_H: f32 = 22.0;
const CURVE_H: f32 = 82.0;
pub const TAKE_H: f32 = 30.0;
/// Takes shown at once; more scroll.
pub const TAKES_SHOWN: usize = 4;
/// A row of clips without a track.
pub const LOOSE_H: f32 = 36.0;
pub const LOOSE_SHOWN: usize = 3;
/// The arrangement keeps at least this much of its height.
const KEEP: f32 = 80.0;

impl Strip {
    pub fn new(shows: Shows, title: String) -> Strip {
        Strip {
            shows,
            title,
            points: Vec::new(),
            range: None,
            selected: None,
            choosing: None,
            first: 0,
        }
    }
}

/// Where the strip and its parts are, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripRects {
    pub all: Rect,
    /// The part with the names, under the track headers.
    pub head: Rect,
    /// The part on the time axis.
    pub body: Rect,
    pub close: Rect,
}

/// The height the open strip takes from the arrangement (0 = closed).
pub fn height(st: &StudioState, room: f32) -> f32 {
    let Some(s) = &st.strip else {
        return 0.0;
    };
    let want = match s.shows {
        Shows::Takes(id) => {
            let n = group(st, id).map_or(1, |g| g.takes.len());
            TITLE_H + TAKE_H * n.min(TAKES_SHOWN) as f32 + 4.0
        }
        Shows::Unassigned => {
            let n = loose_rows(st).len().max(1);
            TITLE_H + LOOSE_H * n.min(LOOSE_SHOWN) as f32 + 4.0
        }
        _ => TITLE_H + CURVE_H,
    };
    want.min((room - KEEP).max(0.0))
}

pub fn group(st: &StudioState, id: i64) -> Option<&TakeGroup> {
    st.song.takes.iter().find(|g| g.id == id)
}

/// The strip under an arrangement whose rows end at `bottom` (window coordinates); `list_top` is where they begin.
pub fn rects(
    st: &StudioState,
    (x0, axis_x, axis_w): (f32, f32, f32),
    list_top: f32,
    bottom: f32,
) -> Option<StripRects> {
    let h = height(st, bottom - list_top);
    if h < TITLE_H {
        return None;
    }
    let all = Rect::new(x0, bottom - h, axis_x + axis_w - x0, h);
    Some(StripRects {
        all,
        head: Rect::new(x0, all.y + 1.0, axis_x - x0, h - 1.0),
        body: Rect::new(axis_x, all.y + 4.0, axis_w, h - 8.0),
        close: Rect::new(axis_x - 24.0, all.y + 4.0, 18.0, 16.0),
    })
}

/// Row `k` (from the first one shown) of the takes.
pub fn take_row(r: &StripRects, k: usize) -> Rect {
    let y = r.all.y + TITLE_H + k as f32 * TAKE_H;
    Rect::new(r.all.x, y, r.all.w, TAKE_H)
}

/// Clips without a track that belong together: of one deleted track, and in need of the same kind of track.
pub struct LooseRow<'a> {
    pub name: &'a str,
    pub need: Need,
    pub clips: Vec<&'a Unassigned>,
}

pub fn loose_rows(st: &StudioState) -> Vec<LooseRow<'_>> {
    let mut rows: Vec<(Option<i64>, LooseRow)> = Vec::new();
    for u in &st.song.unassigned {
        let (need, from) = (u.need(), u.from.as_ref());
        let key = from.map(|f| f.track);
        match rows.iter_mut().find(|(k, r)| *k == key && r.need == need) {
            Some((_, r)) => r.clips.push(u),
            None => {
                let name = from.map(|f| f.name.trim()).filter(|n| !n.is_empty());
                let name = name.unwrap_or("No track");
                let clips = vec![u];
                rows.push((key, LooseRow { name, need, clips }));
            }
        }
    }
    rows.into_iter().map(|(_, r)| r).collect()
}

/// Row `k` (from the first one shown) of the clips without a track.
pub fn loose_row(r: &StripRects, k: usize) -> Rect {
    let y = r.all.y + TITLE_H + k as f32 * LOOSE_H;
    Rect::new(r.all.x, y, r.all.w, LOOSE_H)
}

/// Where clip `u` of a row is drawn.
pub fn loose_rect(r: &StripRects, v: &ArrView, row: Rect, u: &Unassigned) -> Rect {
    let w = (u.length * v.ppb) as f32;
    Rect::new(
        x_of(r.body, v, u.start),
        row.y + 2.0,
        w.max(3.0),
        row.h - 4.0,
    )
}

pub fn x_of(body: Rect, v: &ArrView, beat: f64) -> f32 {
    body.x + (beat * v.ppb - v.scroll_x) as f32
}

fn y_of(body: Rect, value: f64) -> f32 {
    body.bottom() - 3.0 - value as f32 * (body.h - 6.0)
}

pub fn value_of(body: Rect, y: f32) -> f64 {
    f64::from((body.bottom() - 3.0 - y) / (body.h - 6.0)).clamp(0.0, 1.0)
}

/// Where point `i` of the curve is drawn.
pub fn point_pos(body: Rect, v: &ArrView, p: &AutoPoint) -> (f32, f32) {
    (x_of(body, v, p.beat), y_of(body, p.value))
}

/// The line of a curve between two window x, `x_of` giving the beat of a point. Smooth pieces are drawn in short steps.
fn line(
    points: &[AutoPoint],
    (from, to): (f32, f32),
    x_of: &dyn Fn(f64) -> f32,
    body: Rect,
) -> Path {
    let mut path = Path::new();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return path;
    };
    path.move_to(from.min(x_of(first.beat)), y_of(body, first.value));
    for (i, p) in points.iter().enumerate() {
        path.line_to(x_of(p.beat), y_of(body, p.value));
        let Some(n) = points.get(i + 1) else { break };
        match p.curve {
            Some(Curve::Hold) => {
                path.line_to(x_of(n.beat), y_of(body, p.value));
            }
            Some(Curve::Smooth) => {
                for k in 1..16 {
                    let beat = p.beat + (n.beat - p.beat) * f64::from(k) / 16.0;
                    let y = y_of(body, value_at(points, beat).unwrap_or(0.0));
                    path.line_to(x_of(beat), y);
                }
            }
            _ => {}
        }
    }
    path.line_to(to.max(x_of(last.beat)), y_of(body, last.value));
    path
}

/// The curve of an automation clip: its points, the beats trimmed off its start and the pixels of a beat.
pub struct ClipCurve<'a> {
    pub points: &'a [AutoPoint],
    pub trim: f64,
    pub ppb: f64,
}

/// The curve of an automation clip inside its body `r` (`r.x` is the clip's start).
pub fn draw_clip_curve(c: &mut Canvas, curve: &ClipCurve, r: Rect, col: Color) {
    let ClipCurve { points, trim, ppb } = *curve;
    let x = |beat: f64| r.x + ((beat - trim) * ppb) as f32;
    let path = line(points, (r.x, r.right()), &x, r);
    let mut fill = path.clone();
    fill.line_to(
        r.right().max(x(points.last().map_or(0.0, |p| p.beat))),
        r.bottom(),
    );
    fill.line_to(
        r.x.min(x(points.first().map_or(0.0, |p| p.beat))),
        r.bottom(),
    );
    fill.close();
    c.fill_path(&fill, col.with_alpha_f(0.22));
    c.stroke_path(&path, 1.5, col);
    for p in points.iter().filter(|p| p.beat >= trim) {
        let (px, py) = (x(p.beat), y_of(r, p.value));
        if px <= r.right() {
            c.fill_rounded_rect(Rect::new(px - 2.0, py - 2.0, 4.0, 4.0), 2.0, col);
        }
    }
}

/// The value of a point in the units of its control: level in dB, pan, or percent.
pub fn value_text(t: Option<AutoTarget>, v: f64) -> String {
    match t {
        Some(AutoTarget::Volume(_) | AutoTarget::Send { .. }) => match v * 1.25 {
            g if g <= 1e-4 => "-inf dB".into(),
            g => format!("{:.1} dB", 20.0 * g.log10()),
        },
        Some(AutoTarget::Pan(_)) => match ((v * 2.0 - 1.0) * 100.0).round() as i32 {
            0 => "C".into(),
            p if p < 0 => format!("L {}", -p),
            p => format!("R {p}"),
        },
        _ => format!("{} %", (v * 100.0).round() as i32),
    }
}

/// The control the curve in the strip belongs to.
pub fn target(st: &StudioState) -> Option<AutoTarget> {
    match st.strip.as_ref()?.shows {
        Shows::Lane(t) => Some(t),
        Shows::Clip(id) => st.song.auto_clips.get(&id)?.target,
        Shows::Takes(_) | Shows::Unassigned => None,
    }
}

pub fn draw(c: &mut Canvas, p: &Palette, f: &UiFonts, st: &StudioState, r: &StripRects) {
    let Some(s) = &st.strip else { return };
    c.save();
    c.clip_rect(r.all);
    c.fill_rect(r.all, p.panel);
    c.fill_rect(
        Rect::new(r.body.x, r.all.y, r.body.w, r.all.h),
        p.bg.interpolated_with(p.panel, 0.35),
    );
    let title = Rect::new(r.head.x + 10.0, r.head.y + 3.0, r.head.w - 38.0, 16.0);
    draw_text(c, &f.bold, &s.title, title, 11.0, Justify::Left, p.text);
    draw_text(c, &f.bold, "x", r.close, 11.0, Justify::Centre, p.text_dim);
    match s.shows {
        Shows::Takes(id) => draw_takes(c, p, f, st, r, s, id),
        Shows::Unassigned => draw_loose(c, p, f, st, r, s),
        _ => draw_curve(c, p, f, st, r, s),
    }
    let px = x_of(r.body, &st.view, st.view.playhead_beats);
    if px >= r.body.x {
        c.fill_rect_aa(Rect::new(px - 0.5, r.all.y, 1.0, r.all.h), p.cyan());
    }
    c.fill_rect(
        Rect::new(r.all.x, r.all.y, r.all.w, 1.0),
        p.accent.with_alpha_f(0.7),
    );
    c.restore();
}

fn draw_curve(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &StudioState,
    r: &StripRects,
    s: &Strip,
) {
    let v = &st.view;
    let t = target(st);
    let hint = |c: &mut Canvas, text: &str, y: f32| {
        let at = Rect::new(r.head.x + 10.0, r.head.y + y, r.head.w - 16.0, 14.0);
        draw_text(c, &f.regular, text, at, 10.0, Justify::Left, p.text_dim);
    };
    match s.selected.and_then(|i| s.points.get(i)) {
        Some(pt) => hint(c, &value_text(t, pt.value), 24.0),
        None if s.points.is_empty() => hint(c, "No automation yet", 24.0),
        None => {
            let now = value_at(&s.points, v.playhead_beats).unwrap_or(0.0);
            hint(c, &format!("{} now", value_text(t, now)), 24.0)
        }
    }
    hint(c, "Double-click adds a point", 42.0);
    hint(c, "Right-click for shapes", 56.0);
    c.save();
    c.clip_rect(Rect::new(r.body.x, r.all.y, r.body.w, r.all.h));
    let sig = v.sig_num.max(1);
    let first = (v.scroll_x / v.ppb).floor().max(0.0) as i64;
    let last = ((v.scroll_x + f64::from(r.body.w)) / v.ppb).ceil() as i64;
    for b in (first..=last).filter(|b| b % i64::from(sig) == 0) {
        let x = x_of(r.body, v, b as f64);
        c.fill_rect_aa(Rect::new(x, r.all.y, 1.0, r.all.h), p.grid_strong);
    }
    if matches!(t, Some(AutoTarget::Pan(_))) {
        let y = y_of(r.body, 0.5).floor();
        c.fill_rect(
            Rect::new(r.body.x, y, r.body.w, 1.0),
            p.text_dim.with_alpha_f(0.25),
        );
    }
    if let Some((a, b)) = s.range {
        let (xa, xb) = (x_of(r.body, v, a), x_of(r.body, v, b));
        let shade = p.bg.with_alpha_f(0.6);
        c.fill_rect_aa(
            Rect::new(r.body.x, r.all.y, (xa - r.body.x).max(0.0), r.all.h),
            shade,
        );
        c.fill_rect_aa(
            Rect::new(xb, r.all.y, (r.body.right() - xb).max(0.0), r.all.h),
            shade,
        );
    }
    if !s.points.is_empty() {
        let x = |beat: f64| x_of(r.body, v, beat);
        let path = line(&s.points, (r.body.x, r.body.right()), &x, r.body);
        c.stroke_path(&path, 1.6, p.violet());
        for (i, pt) in s.points.iter().enumerate() {
            let (px, py) = point_pos(r.body, v, pt);
            let on = s.selected == Some(i);
            let dot = Rect::new(px - 4.0, py - 4.0, 8.0, 8.0);
            c.fill_rounded_rect(
                dot,
                radius::for_rect(dot),
                if on { p.text } else { p.violet() },
            );
            c.stroke_rounded_rect(
                dot,
                radius::for_rect(dot),
                1.0,
                if on { p.violet() } else { p.bg },
            );
        }
    }
    c.restore();
}

fn draw_takes(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &StudioState,
    r: &StripRects,
    s: &Strip,
    id: i64,
) {
    let Some(g) = group(st, id) else { return };
    let v = &st.view;
    let note = Rect::new(r.body.x + 8.0, r.all.y + 4.0, r.body.w - 16.0, 14.0);
    let text = "Drag over a take to hear it there. Double-click plays it everywhere.";
    draw_text(c, &f.regular, text, note, 10.0, Justify::Left, p.text_dim);
    for (k, take) in g.takes.iter().enumerate().skip(s.first) {
        let row = take_row(r, k - s.first);
        if row.y >= r.all.bottom() {
            break;
        }
        c.fill_rect(Rect::new(row.x, row.y, row.w, 1.0), p.grid);
        let name = Rect::new(row.x + 10.0, row.y, r.head.w - 16.0, row.h);
        draw_text(c, &f.regular, &take.name, name, 11.0, Justify::Left, p.text);
        c.save();
        c.clip_rect(Rect::new(r.body.x, row.y, r.body.w, row.h));
        draw_take(c, p, st, r, row, g, take);
        if let Some((_, a, b)) = s.choosing.filter(|(t, ..)| *t == take.id) {
            let (xa, xb) = (x_of(r.body, v, a), x_of(r.body, v, b));
            c.fill_rect_aa(
                Rect::new(xa, row.y, xb - xa, row.h),
                p.accent.with_alpha_f(0.35),
            );
        }
        c.restore();
    }
}

fn draw_loose(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &StudioState,
    r: &StripRects,
    s: &Strip,
) {
    let v = &st.view;
    let note = Rect::new(r.body.x + 8.0, r.all.y + 4.0, r.body.w - 16.0, 14.0);
    let text = "Drag a clip onto a track, or right-click it. Nothing here is lost: these clips stay in the project.";
    draw_text(c, &f.regular, text, note, 10.0, Justify::Left, p.text_dim);
    let clips = st.clips.iter().chain(&st.parked_clips);
    let clips: std::collections::HashMap<i64, &ArrClip> = clips.map(|x| (x.id, x)).collect();
    let waves = ClipWaves {
        clock: &st.clock(),
        curves: &st.song.auto_clips,
        clips: &st.clip_waves,
    };
    for (k, g) in loose_rows(st).iter().enumerate().skip(s.first) {
        let row = loose_row(r, k - s.first);
        if row.y >= r.all.bottom() {
            break;
        }
        c.fill_rect(Rect::new(row.x, row.y, row.w, 1.0), p.grid);
        let name = Rect::new(row.x + 10.0, row.y + 3.0, r.head.w - 16.0, 15.0);
        draw_text(c, &f.regular, g.name, name, 11.0, Justify::Left, p.text);
        let plural = if g.clips.len() == 1 { "" } else { "s" };
        let what = match g.need {
            Need::Midi => format!(
                "{} MIDI clip{plural}, silent without a track",
                g.clips.len()
            ),
            _ if g.clips.iter().all(|u| u.kind == ClipKind::Automation) => {
                format!("{} automation clip{plural}", g.clips.len())
            }
            n => format!("{} {} clip{plural}, to the Master", g.clips.len(), n.word()),
        };
        let line = Rect::new(name.x, row.y + 18.0, name.w, 14.0);
        draw_text(c, &f.regular, &what, line, 10.0, Justify::Left, p.text_dim);
        let col = match g.need {
            Need::Audio => p.accent,
            Need::Midi => p.text_dim,
            Need::Pattern => p.violet(),
        };
        c.save();
        c.clip_rect(Rect::new(r.body.x, row.y + 1.0, r.body.w, row.h - 1.0));
        c.translate(r.body.x, 0.0); // the clip painter counts x from the start of the timeline
        for u in &g.clips {
            let mut at = loose_rect(r, v, row, u);
            at.x -= r.body.x;
            if at.right() < 0.0 || at.x > r.body.w {
                continue;
            }
            if let Some(clip) = clips.get(&u.clip) {
                let (rack, w) = (&st.rack, r.body.w);
                crate::arrangement::draw_clip(c, p, f, v, clip, rack, col, at, w, &waves);
            }
        }
        c.restore();
    }
}

fn draw_take(
    c: &mut Canvas,
    p: &Palette,
    st: &StudioState,
    r: &StripRects,
    row: Rect,
    g: &TakeGroup,
    take: &Take,
) {
    let v = &st.view;
    let track = st.tracks.iter().find(|t| t.id == g.track);
    let col = track.map_or(p.accent, |t| t.header.colour);
    let clock = st.clock();
    for clip in &take.clips {
        let (xa, xb) = (
            x_of(r.body, v, clip.start),
            x_of(r.body, v, clip.start + clip.length),
        );
        let body = Rect::new(xa, row.y + 2.0, xb - xa, row.h - 3.0);
        c.fill_rounded_rect(body, radius::TINY, p.bg.interpolated_with(col, 0.12));
        let wave = |c: &mut Canvas, from: f64, to: f64, ink: Color| {
            let a = x_of(r.body, v, from.max(clip.start)).max(r.body.x);
            let b = x_of(r.body, v, to.min(clip.start + clip.length)).min(r.body.right());
            if b <= a {
                return;
            }
            c.save();
            c.clip_rect(Rect::new(a, body.y, b - a, body.h));
            if let Some(ClipWave::Ready(file)) = st.asset_waves.get(&clip.asset_id) {
                if clip.raw.get("audioEdit").is_none() {
                    let shown = crate::arrangement::plain_audio_clip(clip, clock.base());
                    // the wave painter counts x from the start of the timeline
                    c.translate(r.body.x, 0.0);
                    let span = ((a - r.body.x) as i32, (b - r.body.x) as i32 + 1);
                    crate::arrangement::draw_file_wave(c, v, &shown, file, &clock, body, span, ink);
                }
            }
            c.restore();
        };
        wave(
            c,
            clip.start,
            clip.start + clip.length,
            p.text_dim.with_alpha_f(0.5),
        );
        for part in g.comp.iter().filter(|q| q.take == take.id) {
            let (a, b) = (
                part.from.max(clip.start),
                part.to.min(clip.start + clip.length),
            );
            if b <= a {
                continue;
            }
            let (pa, pb) = (x_of(r.body, v, a), x_of(r.body, v, b));
            let on = Rect::new(pa, body.y, pb - pa, body.h);
            c.fill_rounded_rect(on, radius::TINY, p.bg.interpolated_with(col, 0.45));
            wave(c, a, b, col.brighter(0.3));
            c.stroke_rounded_rect(on, radius::TINY, 1.0, col);
        }
    }
}
