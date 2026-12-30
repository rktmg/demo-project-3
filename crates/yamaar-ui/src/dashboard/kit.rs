//! What the Dashboard's pages are made of. It has no look of its own: colours come from the active `Palette`, sizes from the
//! design tokens beside it, and the controls are the workspace's (`controls`, `material`, `lookandfeel`, `lcd`). This
//! file only puts them together for a page: a panel with its title strip, a card with the colour band of a mixer strip, a
//! project drawn as a small arrangement.

use super::summary::ProjectSummary;
use crate::controls;
use crate::glyphs::{draw as draw_glyph, Glyph, Look};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::lookandfeel;
use crate::material::{self, Depth, Style};
use crate::palette::{dim, icon, radius, space, state, type_scale, Palette, TRACK_COLOURS};
use yamaar_gfx::{Canvas, Color, Point, Rect, SystemFont};

pub const R_CARD: f32 = radius::CARD;
pub const R_CONTROL: f32 = radius::CONTROL;
pub const T_DISPLAY: f32 = type_scale::DISPLAY;
pub const T_PAGE: f32 = type_scale::DIALOG;
pub const T_TITLE: f32 = type_scale::TITLE;
pub const T_BODY: f32 = type_scale::ROW;
pub const T_SMALL: f32 = type_scale::CONTROL;
pub const T_CAPTION: f32 = type_scale::CAPTION;
/// The title strip of a panel with its line.
pub const STRIP: f32 = dim::STRIP as f32 + 1.0;
const BAND: f32 = dim::BAND as f32;
/// The workspace's buttons are narrower than this; a wider one is lit evenly.
const WIDE: f32 = 100.0;
/// Between panels.
pub const GAP: f32 = space::M;
/// From a panel's edge to what is in it.
pub const PAD: f32 = space::L;

/// The glyph of each quick action, in the order of `QUICK_IDS`.
pub const ACTION_GLYPHS: [Glyph; 7] = [
    Glyph::Instruments,
    Glyph::Record,
    Glyph::Midi,
    Glyph::Audio,
    Glyph::AddMidi,
    Glyph::Master,
    Glyph::Spectrum,
];

/// The colour of a project's band, one of the track colours. It is chosen by name, so a project keeps it.
pub fn project_colour(name: &str) -> Color {
    // FNV-1a: the same name has the same colour on every system and in every version
    let h = name.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    TRACK_COLOURS[(h >> 7) as usize % TRACK_COLOURS.len()]
}

pub struct Kit<'a> {
    pub c: &'a mut Canvas,
    pub p: &'a Palette,
    pub f: &'a UiFonts,
    /// The pointer in the coordinates the page is drawn in.
    pub hover: Option<(f32, f32)>,
}

impl Kit<'_> {
    pub fn over(&self, r: Rect) -> bool {
        self.hover
            .is_some_and(|(x, y)| r.contains(Point::new(x, y)))
    }

    // ---- colours with a meaning ----

    /// The colour of a quick action's card: red for recording, the accent for the others.
    pub fn action_hue(&self, i: usize) -> Color {
        if i == 1 {
            self.p.danger
        } else {
            self.p.accent
        }
    }

    // ---- text ----

    pub fn text(&mut self, bold: bool, s: &str, r: Rect, h: f32, j: Justify, col: Color) {
        let font = if bold { &self.f.bold } else { &self.f.regular };
        let shown = crate::i18n::tr(s);
        let shown = ellipsis(font, &shown, r.w, h);
        draw_text(self.c, font, &shown, r, h, j, col);
    }
    pub fn left(&mut self, bold: bool, s: &str, x: f32, y: f32, w: f32, h: f32, col: Color) {
        self.text(bold, s, Rect::new(x, y, w, h * 1.4), h, Justify::Left, col);
    }
    pub fn width(&self, bold: bool, s: &str, h: f32) -> f32 {
        let font = if bold { &self.f.bold } else { &self.f.regular };
        font.text_width(&crate::i18n::tr(s), h)
    }
    /// Wrapped text; returns the y under the last line. Text that needs more than `max` lines ends with "...".
    pub fn para(&mut self, s: &str, r: Rect, h: f32, max: usize, col: Color) -> f32 {
        let lines = wrap(&self.f.regular, &crate::i18n::tr(s), r.w, h);
        let step = h * 1.42;
        let n = lines.len().min(max);
        for (i, l) in lines.iter().take(n).enumerate() {
            let cut = i + 1 == n && lines.len() > n;
            let l = if cut {
                format!("{l} {}", lines[n])
            } else {
                l.clone()
            };
            let at = Rect::new(r.x, r.y + i as f32 * step, r.w, step);
            self.text(false, &l, at, h, Justify::Left, col);
        }
        r.y + n as f32 * step
    }

    // ---- surfaces ----

    /// A panel of the page.
    pub fn card(&mut self, r: Rect) {
        self.c.fill_rounded_rect(r, R_CARD, self.p.panel);
        self.c.stroke_rounded_rect(r, R_CARD, 1.0, self.p.line());
    }

    /// The title strip of a panel, as the workspace's panels have it.
    pub fn title(&mut self, r: Rect, t: &str) {
        let t = crate::i18n::tr(t).to_uppercase();
        let t = ellipsis(&self.f.bold, &t, r.w - 2.0 * space::M, type_scale::ROW);
        controls::draw_strip(self.c, self.p, self.f, r, &t);
    }

    /// A card that can be pressed: raised, with the colour band of a mixer strip on top; `on` for the chosen one.
    pub fn strip_card(&mut self, r: Rect, band: Color, on: bool) {
        let p = self.p;
        let hot = self.over(r);
        self.c.fill_rounded_rect(r, R_CARD, p.surface());
        if hot && !on {
            self.c.fill_rounded_rect(r, R_CARD, p.hover);
        }
        if on {
            self.c
                .fill_rounded_rect(r, R_CARD, p.accent.with_alpha_f(state::SELECTED));
        }
        // the band follows the rounded corners
        self.c.save();
        self.c.clip_rect(Rect::new(r.x, r.y, r.w, BAND));
        self.c.fill_rounded_rect(r, R_CARD, band);
        self.c.restore();
        let (w, edge) = match (on, hot) {
            (true, _) => (1.5, p.accent),
            (_, true) => (1.0, p.text_dim),
            _ => (1.0, p.line()),
        };
        self.c.stroke_rounded_rect(r, R_CARD, w, edge);
    }

    /// A field or list sunk into a panel.
    pub fn well(&mut self, r: Rect) {
        self.c.fill_rounded_rect(r, R_CONTROL, self.p.panel_sunken);
        self.c.stroke_rounded_rect(r, R_CONTROL, 1.0, self.p.line());
    }

    /// The chosen or hovered row of a list, washed like a row of the sidebar.
    pub fn row_wash(&mut self, r: Rect, on: bool) {
        let col = self.p.accent;
        if on {
            self.c
                .fill_rounded_rect(r, R_CONTROL, col.with_alpha_f(state::SELECTED));
        } else if self.over(r) {
            self.c.fill_rounded_rect(r, R_CONTROL, self.p.hover);
        }
    }

    /// The raised plate of the workspace's rail with a glyph in `hue`.
    pub fn plate(&mut self, r: Rect, g: Glyph, hue: Color) {
        let (o, u) =
            material::draw_plate(self.c, self.p, r, Style::default(), Depth::for_size(r.w));
        // glyphs are drawn a little smaller than the plate's own grid, which the rail's symbols fill
        let side = u * 24.0 * 0.84;
        let off = (u * 24.0 - side) * 0.5;
        self.glyph(g, Rect::new(o.x + off, o.y + off, side, side), hue);
    }

    pub fn glyph(&mut self, g: Glyph, r: Rect, col: Color) {
        let look = Look {
            mono: Some(col),
            depth: 0.0,
            ..Look::default()
        };
        draw_glyph(self.c, self.p, g, r, look);
    }

    // ---- controls ----

    /// The one main button of a page or panel.
    pub fn primary(&mut self, r: Rect, label: &str, enabled: bool) {
        if !enabled {
            self.button(r, label, false, false);
            return;
        }
        let col = if self.over(r) {
            self.p.accent.interpolated_with(self.p.text, 0.16)
        } else {
            self.p.accent
        };
        controls::draw_lit_pill(self.c, r.inflate(-0.5), col);
        let t = r.inflate(-space::XS);
        self.text(
            true,
            label,
            t,
            type_scale::BODY,
            Justify::Centre,
            self.p.ink_on(col),
        );
    }

    /// The workspace's raised button; `on` for a chosen option.
    pub fn button(&mut self, r: Rect, label: &str, on: bool, enabled: bool) {
        let hot = enabled && self.over(r);
        let t = crate::i18n::tr(label);
        let t = ellipsis(&self.f.bold, &t, r.w - 2.0 * space::XS, type_scale::BODY);
        if r.w <= WIDE {
            controls::draw_text_button(
                self.c,
                self.p,
                self.f,
                r,
                &t,
                on,
                self.p.accent,
                hot,
                false,
                enabled,
            );
            return;
        }
        let style = Style {
            selected: on,
            enabled,
        };
        material::draw_wide_surface(self.c, self.p, r, style, R_CONTROL, hot);
        let col = if !enabled {
            self.p.text_dim.with_alpha_f(state::DISABLED)
        } else if on {
            material::on_text_colour(self.p, self.p.accent)
        } else {
            self.p.text
        };
        draw_text(
            self.c,
            &self.f.bold,
            &t,
            r,
            type_scale::BODY,
            Justify::Centre,
            col,
        );
    }
    /// The workspace's box with a tick, and its label.
    pub fn toggle(&mut self, r: Rect, label: &str, on: bool) {
        let hot = self.over(r);
        let t = crate::i18n::tr(label);
        let t = ellipsis(&self.f.regular, &t, r.w - 26.0, type_scale::BODY);
        lookandfeel::draw_toggle_button(self.c, self.p, self.f, r, &t, on, true, hot);
    }

    pub fn field(&mut self, r: Rect, text: &str, hint: &str, focus: bool, g: Option<Glyph>) {
        let p = self.p;
        let edge = if focus {
            p.accent
        } else if self.over(r) {
            p.text_dim
        } else {
            p.border
        };
        controls::draw_well(self.c, p, r, edge);
        let mut x = r.x + space::M;
        if let Some(g) = g {
            let cy = r.y + r.h * 0.5;
            if g == Glyph::Search {
                controls::draw_magnifier(self.c, p, Point::new(r.x + 15.0, cy - 1.0));
            } else {
                let side = icon::SMALL;
                let at = Rect::new(r.x + 9.0, cy - side * 0.5, side, side);
                self.glyph(g, at, p.text_dim);
            }
            x = r.x + 31.0;
        }
        let area = Rect::new(x, r.y, r.right() - 10.0 - x, r.h);
        if text.is_empty() && !focus {
            self.text(false, hint, area, T_BODY, Justify::Left, p.text_dim);
            return;
        }
        // the end of a long text stays visible while typing
        let mut shown = text.to_string();
        while self.f.regular.text_width(&shown, T_BODY) > area.w - 6.0 {
            shown.remove(0);
        }
        draw_text(
            self.c,
            &self.f.regular,
            &shown,
            area,
            T_BODY,
            Justify::Left,
            p.text,
        );
        if focus {
            let cx = area.x + self.f.regular.text_width(&shown, T_BODY) + 1.0;
            self.c
                .fill_rect_aa(Rect::new(cx, r.y + 6.0, 1.0, r.h - 12.0), p.text);
        }
    }

    /// A field with an arrow: a press shows the next value.
    pub fn combo(&mut self, r: Rect, text: &str, on: bool) {
        let t = crate::i18n::tr(text);
        let t = ellipsis(&self.f.regular, &t, r.w - r.h - 8.0, type_scale::ROW);
        let p = self.p;
        controls::draw_well(self.c, p, r, if on { p.accent } else { p.border });
        if self.over(r) {
            self.c.fill_rounded_rect(r, radius::FIELD, p.hover);
        }
        let at = Rect::new(r.x + space::M, r.y, r.w - 38.0, r.h);
        self.text(false, &t, at, T_BODY, Justify::Left, p.text);
        let g = Rect::new(r.right() - 22.0, r.y + (r.h - 10.0) * 0.5, 10.0, 10.0);
        self.glyph(Glyph::Down, g, p.text_dim);
    }

    /// A small label in a sunken box; returns its width.
    pub fn tag(&mut self, x: f32, y: f32, t: &str, col: Color) -> f32 {
        let w = self.width(true, t, T_CAPTION) + space::L;
        let r = Rect::new(x, y, w, 18.0);
        self.c
            .fill_rounded_rect(r, radius::SMALL, self.p.panel_sunken);
        self.c
            .stroke_rounded_rect(r, radius::SMALL, 1.0, self.p.line());
        self.text(true, t, r, T_CAPTION, Justify::Centre, col);
        w
    }

    /// The favourite star.
    pub fn star(&mut self, cx: f32, cy: f32, on: bool) {
        let at = Point::new(cx, cy);
        if on {
            controls::draw_star(self.c, at, 16.0, self.p.accent_text());
        } else {
            let path = controls::star_path(at, 15.0);
            self.c
                .stroke_path(&path, 1.2, self.p.text_dim.with_alpha_f(0.7));
        }
    }

    /// The workspace's scroll bar for a scrolled list or page.
    pub fn scrollbar(&mut self, track: Rect, first: f32, shown: f32, total: f32) {
        if total <= shown || total <= 0.0 {
            return;
        }
        let h = (track.h * shown / total).max(24.0);
        let y = (track.h - h) * (first / (total - shown)).clamp(0.0, 1.0);
        let over = self.over(track);
        lookandfeel::draw_scrollbar(self.c, self.p, track, true, y, h, over, false);
    }

    /// A bar for a part of a whole (0..=1), in the colour of a warning when it is nearly full.
    pub fn meter(&mut self, r: Rect, part: f32, warn: bool) {
        self.c.fill_rounded_rect(r, r.h * 0.5, self.p.panel_sunken);
        let w = (r.w * part.clamp(0.0, 1.0)).max(r.h);
        let col = if warn { self.p.warn } else { self.p.accent };
        self.c
            .fill_rounded_rect(Rect::new(r.x, r.y, w, r.h), r.h * 0.5, col);
    }

    /// A display of the workspace's header.
    pub fn lcd(&mut self, r: Rect, caption: &str, value: &str) {
        crate::lcd::draw_lcd(self.c, self.p, self.f, r, caption, value);
    }

    /// The bar at the top of a page: what it is, and a line about it.
    pub fn header(&mut self, r: Rect, x: f32, g: Glyph, title: &str, intro: &str) {
        self.bar(r);
        let hue = self.p.accent_text();
        let side = icon::PLATE;
        self.plate(
            Rect::new(x, r.y + (r.h - 1.0 - side) * 0.5, side, side),
            g,
            hue,
        );
        let tx = x + side + space::M;
        let w = r.right() - tx - space::L;
        self.left(true, title, tx, r.y + 6.0, w, T_PAGE, self.p.text);
        self.left(false, intro, tx, r.y + 29.0, w, T_SMALL, self.p.text_dim);
    }
    /// The surface of a bar that is docked at the top.
    pub fn bar(&mut self, r: Rect) {
        self.c.fill_rect(r, self.p.panel);
        self.c
            .fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), self.p.line());
    }

    /// A project as a small arrangement, or its symbol while its file could not be read.
    pub fn cover(&mut self, r: Rect, sum: Option<&ProjectSummary>) {
        self.well(r);
        match sum {
            Some(sum) if sum.tracks > 0 => self.preview(r.inflate(-2.0), sum),
            _ => {
                let side = (r.h * 0.40).min(28.0);
                let c = r.center();
                let at = Rect::new(c.x - side * 0.5, c.y - side * 0.5, side, side);
                self.glyph(Glyph::Projects, at, self.p.text_dim.with_alpha_f(0.6));
            }
        }
    }

    /// The arrangement in small: one lane per track in the track's colour, and the steps of the first pattern.
    fn preview(&mut self, r: Rect, sum: &ProjectSummary) {
        let r = r.inflate(-(r.h * 0.07).clamp(1.0, 6.0));
        let grid = !sum.grid.is_empty() && r.h > 40.0;
        let lanes_h = if grid { r.h * 0.44 } else { r.h };
        let n = sum.lanes.len().max(1) as f32;
        let pitch = (lanes_h / n).min(13.0);
        let top = r.y
            + if grid {
                0.0
            } else {
                (lanes_h - pitch * n) * 0.5
            };
        for (i, l) in sum.lanes.iter().enumerate() {
            let col = Color::argb(l.colour | 0xff00_0000);
            let dx = if l.child { 6.0 } else { 0.0 };
            let y = top + i as f32 * pitch;
            let h = (pitch - 2.0).max(1.0);
            let lane = Rect::new(r.x + dx, y, r.w - dx, h);
            let rad = (h * 0.4).min(1.5);
            // an empty lane is the grid of the arrangement; its colour is at its head, like a track's
            self.c.fill_rounded_rect(lane, rad, self.p.grid);
            self.c
                .fill_rounded_rect(Rect::new(lane.x, y, 3.0, h), rad, col);
            let (x0, w) = (lane.x + 5.0, lane.w - 5.0);
            if l.bus {
                let line = Rect::new(x0, y + h * 0.5 - 0.5, w, 1.0);
                self.c.fill_rect_aa(line, col.with_alpha_f(0.6));
            }
            for (start, len) in &l.clips {
                let x = x0 + start.min(1.0) * w;
                let cw = (len * w - 1.0).max(2.0).min(lane.right() - x);
                self.c
                    .fill_rounded_rect(Rect::new(x, y, cw, h), rad, col.with_alpha_f(0.85));
            }
        }
        if grid {
            let y0 = r.y + lanes_h + 4.0;
            let (rows, cw) = (sum.grid.len() as f32, r.w / 16.0);
            let rh = ((r.bottom() - y0) / rows).min(12.0);
            for (j, row) in sum.grid.iter().enumerate() {
                for k in 0..16 {
                    let cell = Rect::new(
                        r.x + k as f32 * cw + 0.8,
                        y0 + j as f32 * rh + 0.8,
                        cw - 1.6,
                        rh - 1.6,
                    );
                    let col = if row.steps >> k & 1 == 1 {
                        Color::argb(row.colour | 0xff00_0000).with_alpha_f(0.85)
                    } else if k / 4 % 2 == 0 {
                        self.p.panel_raised
                    } else {
                        self.p.grid
                    };
                    self.c.fill_rounded_rect(cell, 1.0, col);
                }
            }
        }
    }

    /// The raised surface of a wide button; the caller draws what is on it.
    pub fn surface(&mut self, r: Rect) {
        let hot = self.over(r);
        material::draw_wide_surface(self.c, self.p, r, Style::default(), R_CARD, hot);
    }
}

pub fn ellipsis(font: &SystemFont, s: &str, width: f32, h: f32) -> String {
    if font.text_width(s, h) <= width + 0.5 {
        return s.to_string();
    }
    let mut t: Vec<char> = s.chars().collect();
    while t.pop().is_some() {
        let cand = t.iter().collect::<String>().trim_end().to_string() + "...";
        if font.text_width(&cand, h) <= width {
            return cand;
        }
    }
    String::new()
}

/// Breaks `s` at spaces (and at its own line ends) into lines of at most `width`.
pub fn wrap(font: &SystemFont, s: &str, width: f32, h: f32) -> Vec<String> {
    let mut out = Vec::new();
    for line in s.split('\n') {
        let mut cur = String::new();
        for word in line.split(' ') {
            let next = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && font.text_width(&next, h) > width {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = next;
            }
        }
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_keeps_its_colour_and_names_differ() {
        assert_eq!(project_colour("Saffron"), project_colour("Saffron"));
        let all: std::collections::HashSet<_> = (0..40)
            .map(|i| {
                let c = project_colour(&format!("Song {i}"));
                (c.r, c.g, c.b)
            })
            .collect();
        assert!(all.len() >= 6, "{} colours of 8 are used", all.len());
    }

    #[test]
    fn long_text_ends_with_dots_and_wrapping_keeps_every_word() {
        let Some(f) = UiFonts::load() else { return };
        let long = "a name that is far too long for the place it has";
        let cut = ellipsis(&f.regular, long, 90.0, 13.0);
        assert!(cut.ends_with("...") && f.regular.text_width(&cut, 13.0) <= 90.0);
        assert_eq!(ellipsis(&f.regular, "ok", 90.0, 13.0), "ok");
        let lines = wrap(&f.regular, long, 90.0, 13.0);
        assert!(lines.len() > 2);
        assert_eq!(lines.join(" "), long);
    }
}
