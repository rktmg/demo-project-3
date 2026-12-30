//! The Sends editor (`SendsEditor` in `MixerView.cpp`, shown by `showSendsEditor`): for a track one row per send (On, the
//! return's name, a level slider, its dB, Pre, M, x) and "+ Add send"; for a return the list of what sends into it. This
//! file is geometry and painting only; what a press does is in `app/sends.rs`.

use crate::controls::draw_text_button_sized;
use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::mixer::fader_db_text;
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

pub const W: f32 = 400.0;
/// `automationVolumeMax`: the top of the level slider.
pub const LEVEL_MAX: f32 = 1.25;

/// What the editor shows (a snapshot built by the caller each time it paints or is pressed).
pub struct Content {
    pub title: String,
    pub is_return: bool,
    pub rows: Vec<RowInfo>,
    /// Returns only: (sender name, colour, text after the name) per incoming send.
    pub incoming: Vec<(String, Color, String)>,
    pub can_add: bool,
}

pub struct RowInfo {
    pub send: i64,
    pub name: String,
    pub level: f32,
    pub enabled: bool,
    pub muted: bool,
    pub pre: bool,
    pub automated: bool,
}

/// The rectangles of one send row.
#[derive(Clone, Copy, Debug)]
pub struct RowRects {
    pub on: Rect,
    pub name: Rect,
    pub level: Rect,
    pub db: Rect,
    pub pre: Rect,
    pub mute: Rect,
    pub remove: Rect,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub panel: Rect,
    pub rows: Vec<RowRects>,
    pub add: Option<Rect>,
}

fn reduced(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::new(
        r.x + dx,
        r.y + dy,
        (r.w - 2.0 * dx).max(0.0),
        (r.h - 2.0 * dy).max(0.0),
    )
}

/// The panel (at `x, y`) for `c`: 28 px title, 28 px per send row (22 px per incoming line of a return), then the button.
pub fn layout(x: f32, y: f32, c: &Content) -> Layout {
    let lines = if c.is_return {
        c.incoming.len().max(1)
    } else {
        c.rows.len().max(1)
    } as f32;
    let h = 28.0
        + lines * if c.is_return { 22.0 } else { 28.0 }
        + if c.is_return { 12.0 } else { 44.0 };
    let panel = Rect::new(x, y, W, h);
    let mut rows = Vec::new();
    if !c.is_return {
        for i in 0..c.rows.len() {
            let r = Rect::new(x + 6.0, y + 28.0 + 28.0 * i as f32, W - 12.0, 24.0);
            let (mut left, mut right) = (r.x, r.x + r.w);
            let on = Rect::new(left, r.y, 30.0, r.h);
            left += 30.0;
            let name = Rect::new(left, r.y, 84.0, r.h);
            left += 84.0;
            let remove = Rect::new(right - 26.0, r.y, 26.0, r.h);
            right -= 26.0;
            let mute = Rect::new(right - 28.0, r.y, 28.0, r.h);
            right -= 28.0;
            let pre = Rect::new(right - 38.0, r.y, 38.0, r.h);
            right -= 38.0;
            let db = Rect::new(right - 62.0, r.y, 62.0, r.h);
            right -= 62.0;
            rows.push(RowRects {
                on: reduced(on, 1.0, 2.0),
                name,
                level: Rect::new(left, r.y, (right - left).max(0.0), r.h),
                db,
                pre: reduced(pre, 1.0, 2.0),
                mute: reduced(mute, 1.0, 2.0),
                remove: reduced(remove, 1.0, 2.0),
            });
        }
    }
    let add = (c.can_add && !c.is_return).then(|| Rect::new(x + 10.0, y + h - 32.0, 140.0, 24.0));
    Layout { panel, rows, add }
}

/// The level (0..1.25) under pointer x on a slider.
pub fn level_at(slider: Rect, x: f32) -> f32 {
    let inner = Rect::new(
        slider.x + 6.0,
        slider.y,
        (slider.w - 12.0).max(1.0),
        slider.h,
    );
    (((x - inner.x) / inner.w).clamp(0.0, 1.0) * LEVEL_MAX * 1000.0).round() / 1000.0
}

pub fn draw(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    l: &Layout,
    content: &Content,
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rounded_rect(l.panel, radius::for_rect(l.panel), p.panel);
    c.stroke_rounded_rect(l.panel, radius::for_rect(l.panel), 1.0, p.border);
    let r = l.panel;
    draw_text(
        c,
        &f.bold,
        &content.title,
        Rect::new(r.x + 10.0, r.y + 6.0, r.w - 20.0, 18.0),
        12.0,
        Justify::Left,
        p.text,
    );
    if content.is_return {
        if content.incoming.is_empty() {
            draw_text(
                c,
                &f.regular,
                "No track sends here yet. Add a send from a track's Sends.",
                Rect::new(r.x + 10.0, r.y + 28.0, r.w - 20.0, 18.0),
                10.5,
                Justify::Left,
                p.text_dim,
            );
        }
        for (i, (name, colour, rest)) in content.incoming.iter().enumerate() {
            let y = r.y + 28.0 + 22.0 * i as f32;
            c.fill_rect(Rect::new(r.x + 10.0, y + 5.0, 4.0, 10.0), *colour);
            draw_text(
                c,
                &f.regular,
                &format!("{name}   {rest}"),
                Rect::new(r.x + 20.0, y, r.w - 30.0, 20.0),
                10.5,
                Justify::Left,
                p.text,
            );
        }
        return;
    }
    if content.rows.is_empty() {
        draw_text(
            c,
            &f.regular,
            "No sends. Add one to feed a return track (reverb, delay ...).",
            Rect::new(r.x + 10.0, r.y + 28.0, r.w - 20.0, 18.0),
            10.5,
            Justify::Left,
            p.text_dim,
        );
    }
    for (row, g) in content.rows.iter().zip(&l.rows) {
        let live = row.enabled && !row.muted;
        let btn = |c: &mut Canvas, b: Rect, t: &str, on: bool| {
            draw_text_button_sized(
                c,
                p,
                f,
                b,
                t,
                on,
                p.accent,
                point_hovers(hover_pos, b, true),
                false,
                true,
                10.5,
            );
        };
        btn(c, g.on, "On", row.enabled);
        draw_text(c, &f.bold, &row.name, g.name, 11.0, Justify::Left, p.text);
        // the slider: a groove with the filled part and a thumb
        let groove = Rect::new(
            g.level.x + 6.0,
            g.level.y + g.level.h * 0.5 - 2.0,
            (g.level.w - 12.0).max(0.0),
            4.0,
        );
        let alpha = if live { 1.0 } else { 0.5 };
        c.fill_rounded_rect(groove, radius::TINY, p.panel_sunken);
        let t = (row.level / LEVEL_MAX).clamp(0.0, 1.0);
        c.fill_rounded_rect(
            Rect::new(groove.x, groove.y, groove.w * t, groove.h),
            2.0,
            p.accent.with_alpha_f(alpha),
        );
        c.fill_rounded_rect(
            Rect::new(
                groove.x + groove.w * t - 5.0,
                g.level.y + g.level.h * 0.5 - 7.0,
                10.0,
                14.0,
            ),
            radius::SMALL,
            p.text.with_alpha_f(alpha),
        );
        let text = format!(
            "{}{}",
            fader_db_text(row.level),
            if row.automated { " A" } else { "" }
        );
        draw_text(c, &f.regular, &text, g.db, 10.5, Justify::Right, p.text);
        btn(c, g.pre, "Pre", row.pre);
        btn(c, g.mute, "M", row.muted);
        btn(c, g.remove, "x", false);
    }
    if let Some(a) = l.add {
        draw_text_button_sized(
            c,
            p,
            f,
            a,
            "+ Add send",
            false,
            p.accent,
            point_hovers(hover_pos, a, true),
            false,
            true,
            11.5,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(n: usize, is_return: bool) -> Content {
        Content {
            title: "t".into(),
            is_return,
            rows: (0..n)
                .map(|i| RowInfo {
                    send: i as i64,
                    name: "R".into(),
                    level: 1.0,
                    enabled: true,
                    muted: false,
                    pre: false,
                    automated: false,
                })
                .collect(),
            incoming: (0..n)
                .map(|_| ("A".into(), Color::BLACK, "0.0 dB".into()))
                .collect(),
            can_add: true,
        }
    }

    #[test]
    fn the_panel_grows_with_its_rows_like_the_original() {
        assert_eq!(
            layout(0.0, 0.0, &content(0, false)).panel.h,
            28.0 + 28.0 + 44.0
        );
        assert_eq!(
            layout(0.0, 0.0, &content(3, false)).panel.h,
            28.0 + 84.0 + 44.0
        );
        assert_eq!(
            layout(0.0, 0.0, &content(2, true)).panel.h,
            28.0 + 44.0 + 12.0
        );
        assert!(
            layout(0.0, 0.0, &content(2, true)).add.is_none(),
            "a return cannot send"
        );
    }

    #[test]
    fn the_row_parts_do_not_overlap_and_stay_inside_the_panel() {
        let l = layout(10.0, 20.0, &content(1, false));
        let g = l.rows[0];
        let parts = [g.on, g.name, g.level, g.db, g.pre, g.mute, g.remove];
        for (i, a) in parts.iter().enumerate() {
            assert!(
                a.x >= l.panel.x && a.x + a.w <= l.panel.x + l.panel.w + 0.01,
                "{i}"
            );
            for b in &parts[i + 1..] {
                assert!(
                    a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01,
                    "overlap {a:?} {b:?}"
                );
            }
        }
        assert!(g.level.w > 100.0);
    }

    #[test]
    fn the_slider_maps_the_ends_and_stays_on_the_grid() {
        let s = Rect::new(100.0, 0.0, 112.0, 24.0);
        assert_eq!(level_at(s, 0.0), 0.0);
        assert_eq!(level_at(s, 1000.0), LEVEL_MAX);
        assert_eq!(level_at(s, 106.0 + 50.0), 0.625);
    }
}
