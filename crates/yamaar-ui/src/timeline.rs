//! Timeline ruler (original `TimelineRuler`): bar / beat / sub-beat ticks, bar numbers, loop range, playhead triangle.
//! Painter; the mouse interaction (click / drag the playhead, drag the loop edges) is in `app.rs` (`ruler_click`).

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::Palette;
use yamaar_core::time::TempoPoint;
use yamaar_gfx::{Canvas, Path, Rect};
use yamaar_model::markers::Marker;

#[derive(Clone, Copy, Debug)]
pub struct RulerView {
    /// Pixels per beat.
    pub ppb: f64,
    pub scroll_x: f64,
    pub sig_num: i32,
    /// Playhead position in beats (relative to the ruler origin).
    pub playhead_beats: f64,
    pub loop_on: bool,
    pub loop_start: f64,
    pub loop_end: f64,
}
impl Default for RulerView {
    fn default() -> Self {
        RulerView {
            ppb: 24.0,
            scroll_x: 0.0,
            sig_num: 4,
            playhead_beats: 0.0,
            loop_on: false,
            loop_start: 0.0,
            loop_end: 16.0,
        }
    }
}

/// Every how many bars a number is written, for bars of `bar_px` pixels.
fn label_every(bar_px: f64) -> i32 {
    match bar_px {
        w if w >= 48.0 => 1,
        w if w >= 24.0 => 2,
        w if w >= 12.0 => 4,
        _ => 8,
    }
}

/// The name tags of the arrangement markers on the ruler `r`: each begins at its marker (after the bar number, where one is
/// written) and ends before the next marker.
pub fn marker_tags(r: Rect, ppb: f64, scroll_x: f64, sig: i32, markers: &[Marker]) -> Vec<Rect> {
    let to_x = |beat: f64| r.x + (beat * ppb - scroll_x) as f32;
    let sig = f64::from(sig.max(1));
    markers
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let bar = m.beat / sig;
            let numbered = (bar - bar.round()).abs() < 1e-6
                && bar.round() as i32 % label_every(ppb * sig) == 0;
            let after = if numbered {
                let digits = (bar.round() as i32 + 1).to_string().len();
                6.0 + 6.5 * digits as f32
            } else {
                2.0
            };
            let next = markers.get(i + 1).map_or(f32::MAX, |n| to_x(n.beat) - 2.0);
            let x = to_x(m.beat) + after;
            let wide = (m.name.chars().count() as f32 * 6.0 + 12.0).min(140.0);
            Rect::new(x, r.y + 3.0, wide.min(next - x).max(6.0), 14.0)
        })
        .collect()
}

/// Paints the arrangement markers over the ruler: a line at the place and the name in a tag.
pub fn draw_markers(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &crate::arrangement::ArrView,
    markers: &[Marker],
) {
    c.save();
    c.clip_rect(r);
    let tags = marker_tags(r, v.ppb, v.scroll_x, v.sig_num, markers);
    for (m, tag) in markers.iter().zip(tags) {
        let x = r.x + (m.beat * v.ppb - v.scroll_x) as f32;
        if x > r.right() || tag.right() < r.x {
            continue;
        }
        c.fill_rect_aa(Rect::new(x - 0.5, r.y, 1.5, r.h - 1.0), p.accent);
        c.fill_rounded_rect(tag, crate::palette::radius::TINY, p.accent);
        if tag.w >= 16.0 {
            draw_text(
                c,
                &f.bold,
                &m.name,
                Rect::new(tag.x + 5.0, tag.y, tag.w - 8.0, tag.h),
                10.0,
                Justify::Left,
                p.ink_on(p.accent),
            );
        }
    }
    c.restore();
}

/// The tags of the tempo changes, each at its place, after the bar number and the tag of a marker that stands in the way.
pub fn tempo_tags(
    r: Rect,
    v: &crate::arrangement::ArrView,
    markers: &[Marker],
    changes: &[TempoPoint],
) -> Vec<Rect> {
    let taken = marker_tags(r, v.ppb, v.scroll_x, v.sig_num, markers);
    let as_marker = |(i, t): (usize, &TempoPoint)| Marker {
        id: i as i64,
        beat: t.beat,
        name: tempo_text(t.bpm),
    };
    let own: Vec<Marker> = changes.iter().enumerate().map(as_marker).collect();
    let mut tags = marker_tags(r, v.ppb, v.scroll_x, v.sig_num, &own);
    for t in &mut tags {
        t.w = t.w.max(14.0);
        for m in &taken {
            if t.x < m.right() + 2.0 && t.right() > m.x {
                t.x = m.right() + 2.0;
            }
        }
    }
    tags
}

/// "90" or "92.5".
fn tempo_text(bpm: f64) -> String {
    let t = format!("{bpm:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Paints the tempo changes over the ruler: a line at the place and the tempo in an outlined tag.
pub fn draw_tempo(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    v: &crate::arrangement::ArrView,
    markers: &[Marker],
    changes: &[TempoPoint],
) {
    c.save();
    c.clip_rect(r);
    for (t, tag) in changes.iter().zip(tempo_tags(r, v, markers, changes)) {
        let x = r.x + (t.beat * v.ppb - v.scroll_x) as f32;
        if x > r.right() || tag.right() < r.x {
            continue;
        }
        c.fill_rect_aa(Rect::new(x - 0.5, r.y, 1.5, r.h - 1.0), p.cyan());
        c.fill_rounded_rect(tag, crate::palette::radius::TINY, p.panel_sunken);
        c.stroke_rounded_rect(tag, crate::palette::radius::TINY, 1.0, p.cyan());
        let text = Rect::new(tag.x + 5.0, tag.y, tag.w - 6.0, tag.h);
        draw_text(
            c,
            &f.bold,
            &tempo_text(t.bpm),
            text,
            10.0,
            Justify::Left,
            p.cyan(),
        );
    }
    c.restore();
}

/// Paints the ruler into `r` (its top-left is the timeline origin; the original is 24 px high).
pub fn draw_ruler(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, v: &RulerView) {
    c.save();
    c.clip_rect(r);
    c.fill_rect(r, p.panel);
    let h = r.h;
    let sig = v.sig_num.max(1);
    let to_x = |beat: f64| r.x + (beat * v.ppb - v.scroll_x) as f32;
    let first = ((v.scroll_x / v.ppb).floor() as i32).max(0);
    let last = ((v.scroll_x + r.w as f64) / v.ppb).ceil() as i32;
    let label_every = label_every(v.ppb * sig as f64);
    for beat in first..=last {
        let x = to_x(beat as f64);
        if x >= r.right() {
            continue;
        }
        if beat % sig == 0 {
            c.fill_rect_aa(Rect::new(x, r.y + 4.0, 1.0, h - 4.0), p.grid_strong);
            let bar = beat / sig;
            if bar % label_every == 0 {
                let ty = r.y + if h >= 24.0 { 4.0 } else { 2.0 };
                draw_text(
                    c,
                    &f.regular,
                    &(bar + 1).to_string(),
                    Rect::new(x.floor() + 4.0, ty, 40.0, 14.0),
                    10.5,
                    Justify::Left,
                    p.text,
                );
            }
        } else if v.ppb >= 14.0 {
            c.fill_rect_aa(
                Rect::new(x, r.y + h * 0.62, 1.0, h * 0.38),
                p.grid.brighter(0.4),
            );
        }
        if v.ppb >= 60.0 {
            for s in 1..4 {
                c.fill_rect_aa(
                    Rect::new(
                        x + (v.ppb * s as f64 / 4.0) as f32,
                        r.y + h * 0.8,
                        1.0,
                        h * 0.2,
                    ),
                    p.grid,
                );
            }
        }
    }
    if v.loop_on {
        let (x1, x2) = (to_x(v.loop_start), to_x(v.loop_end));
        c.fill_rect_aa(Rect::new(x1, r.y, x2 - x1, h), p.accent.with_alpha_f(0.25));
        c.fill_rect_aa(Rect::new(x1, r.y + h - 5.0, x2 - x1, 5.0), p.accent);
        c.fill_rect_aa(Rect::new(x1 - 1.0, r.y, 3.0, h), p.accent);
        c.fill_rect_aa(Rect::new(x2 - 1.0, r.y, 3.0, h), p.accent);
    }
    c.fill_rect(Rect::new(r.x, r.y + h - 1.0, r.w, 1.0), p.line());
    let px = to_x(v.playhead_beats);
    let mut tri = Path::new();
    tri.move_to(px - 5.0, r.y + h - 9.0);
    tri.line_to(px + 5.0, r.y + h - 9.0);
    tri.line_to(px, r.y + h - 1.0);
    tri.close();
    c.fill_path(&tri, p.cyan());
    c.restore();
}
