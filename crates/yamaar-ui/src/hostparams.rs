//! Generic parameter panel of a hosted plug-in (CP09j): one slider row per parameter the plug-in reports, in the editor card
//! of the Plugins tab. It exists for plug-ins whose own editor is not open (or has none). The values are the plug-in's
//! *normalised* values (0..1) - the panel does not pretend to know the plug-in's unit text, so it says what it shows.
//! Pure state, geometry and drawing; the application reads the parameters from the plug-in and carries `SetParam` out.

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Rect};

pub const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 30.0;
const PAD: f32 = 14.0;
// Campaign 10: there is no panel limit on the number of parameters (the old 512 silently hid the rest of a large plug-in's
// parameters). The panel draws only the rows that fit (`rows`), reads only those values, and the host itself bounds what an
// untrusted plug-in may report (`yamaar_plugin_host::vst3::params::MAX_PARAMETERS`, 4096).

/// The "SC: ..." button of a plug-in that has a side-chain input: card-local rectangle in the card's header, right side.
pub fn key_button(e: Rect) -> Rect {
    Rect::new(e.x + e.w - PAD - 190.0, e.y + 4.0, 190.0, 22.0)
}

/// One parameter of a hosted plug-in as the panel shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostedParam {
    pub id: u32,
    pub name: String,
    pub units: String,
    /// Normalised value 0..1 as last read from the plug-in.
    pub value: f32,
    pub default: f32,
    /// 0 = continuous; n = n + 1 discrete values (a program list has one value per program).
    pub steps: i32,
    /// The plug-in marks this as its program-change parameter (`kIsProgramChange`): the panel shows a program selector.
    pub program: bool,
    /// The plug-in's own text for the current value ("" = it gives none). Read for program parameters only.
    pub text: String,
    /// The plug-in's own name for each program value 0..=steps (an entry is "" where it gave none). Empty = not read yet.
    pub names: Vec<String>,
}

impl HostedParam {
    /// True for a parameter the panel shows as a program selector (a program parameter with at least two values).
    pub fn is_selector(&self) -> bool {
        self.program && self.steps > 0
    }
    /// The selected program (0-based) of a selector.
    pub fn selected(&self) -> usize {
        ((self.value.clamp(0.0, 1.0) * self.steps.max(1) as f32).round() as usize)
            .min(self.steps.max(0) as usize)
    }
    /// The normalised value of program `index` (clamped to the list).
    pub fn value_of_program(&self, index: usize) -> f32 {
        index.min(self.steps.max(0) as usize) as f32 / self.steps.max(1) as f32
    }
    /// What the selector shows: the plug-in's name for the program when it gave one ("3: Bright"), else its text for the value,
    /// else only the position ("Program 3 of 5") - a name is never made up.
    pub fn program_label(&self) -> String {
        let i = self.selected();
        let name = self
            .names
            .get(i)
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .or_else(|| Some(self.text.trim()).filter(|t| !t.is_empty()));
        match name {
            Some(n) => format!("{}: {}", i + 1, n),
            None => format!("Program {} of {}", i + 1, self.steps + 1),
        }
    }
}

/// Where on a selector's track a pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectorHit {
    Previous,
    Next,
    Label,
}

/// Width of each arrow button of a selector.
pub const ARROW_W: f32 = 26.0;

/// Which part of the selector on `track` the pointer at `x` is on.
pub fn selector_hit(track: Rect, x: f32) -> SelectorHit {
    if x < track.x + ARROW_W {
        SelectorHit::Previous
    } else if x >= track.right() - ARROW_W {
        SelectorHit::Next
    } else {
        SelectorHit::Label
    }
}

/// One visible row: parameter index, label area, slider track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub index: usize,
    pub label: Rect,
    pub track: Rect,
    pub value: Rect,
}

/// Rows that fit in the editor card `e` (card-local coordinates), starting at parameter `first`.
pub fn rows(e: Rect, first: usize, count: usize) -> Vec<Row> {
    let top = e.y + HEAD_H;
    let fit = (((e.h - HEAD_H - 6.0) / ROW_H).floor().max(0.0)) as usize;
    let label_w = ((e.w - 2.0 * PAD) * 0.34).max(60.0);
    let value_w = 64.0;
    (first..count.min(first + fit))
        .enumerate()
        .map(|(k, index)| {
            let y = top + k as f32 * ROW_H;
            let x0 = e.x + PAD;
            let track_x = x0 + label_w + 8.0;
            let track_w = (e.w - 2.0 * PAD - label_w - value_w - 16.0).max(20.0);
            Row {
                index,
                label: Rect::new(x0, y, label_w, ROW_H),
                track: Rect::new(track_x, y + 8.0, track_w, 10.0),
                value: Rect::new(track_x + track_w + 8.0, y, value_w, ROW_H),
            }
        })
        .collect()
}

/// How many rows fit.
pub fn capacity(e: Rect) -> usize {
    (((e.h - HEAD_H - 6.0) / ROW_H).floor().max(0.0)) as usize
}

/// Largest valid `first` for `count` parameters.
pub fn max_first(e: Rect, count: usize) -> usize {
    count.saturating_sub(capacity(e).max(1))
}

/// The normalised value a pointer at `x` means on `track`.
pub fn value_at(track: Rect, x: f32) -> f32 {
    ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0)
}

/// The row whose label, slider or value area is hit.
pub fn row_at(e: Rect, first: usize, count: usize, x: f32, y: f32) -> Option<Row> {
    rows(e, first, count).into_iter().find(|r| {
        y >= r.label.y && y < r.label.y + ROW_H && x >= r.label.x && x < r.value.x + r.value.w
    })
}

/// The text beside a slider: the normalised value, as a percentage of the parameter's range.
pub fn value_text(v: f32) -> String {
    format!("{:.1} %", v.clamp(0.0, 1.0) * 100.0)
}

pub fn draw(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    e: Rect,
    title: &str,
    params: &[HostedParam],
    first: usize,
    active: bool,
    automated: &[u32],
    key: Option<&str>,
) {
    c.fill_rounded_rect(e, radius::for_rect(e), p.panel_sunken);
    c.stroke_rounded_rect(e, radius::for_rect(e), 1.0, p.border);
    let head = if params.is_empty() {
        format!("{title}  -  no parameters reported")
    } else {
        format!(
            "{title}  -  {} parameters (normalised; name = automation lane, wheel scrolls, right-click resets)",
            params.len()
        )
    };
    draw_text(
        c,
        &f.bold,
        &head,
        Rect::new(
            e.x + PAD,
            e.y + 6.0,
            e.w - 2.0 * PAD - if key.is_some() { 198.0 } else { 0.0 },
            18.0,
        ),
        13.0,
        Justify::Left,
        p.text,
    );
    if let Some(label) = key {
        let b = key_button(e);
        c.fill_rounded_rect(b, radius::for_rect(b), p.panel);
        c.stroke_rounded_rect(b, radius::for_rect(b), 1.0, p.border);
        draw_text(c, &f.regular, label, b, 12.0, Justify::Centre, p.text);
    }
    c.save();
    c.clip_rect(e);
    for r in rows(e, first, params.len()) {
        let prm = &params[r.index];
        let has_lane = automated.contains(&prm.id);
        let name = if prm.units.is_empty() {
            prm.name.clone()
        } else {
            format!("{} ({})", prm.name, prm.units)
        };
        if has_lane {
            c.fill_rounded_rect(
                Rect::new(r.label.x - 8.0, r.label.y + 10.0, 5.0, 5.0),
                2.5,
                p.accent,
            );
        }
        draw_text(
            c,
            &f.regular,
            &name,
            r.label,
            12.0,
            Justify::Left,
            if has_lane { p.accent } else { p.text },
        );
        if prm.is_selector() {
            // a program selector: [<] name [>]
            let i = prm.selected();
            let (can_prev, can_next) = (i > 0, i < prm.steps as usize);
            c.fill_rounded_rect(r.track, radius::for_rect(r.track), p.bg);
            for (arrow, ok, x) in [
                ("<", can_prev, r.track.x),
                (">", can_next, r.track.right() - ARROW_W),
            ] {
                let b = Rect::new(x, r.track.y - 4.0, ARROW_W, r.track.h + 8.0);
                c.fill_rounded_rect(b, radius::for_rect(b), p.panel);
                draw_text(
                    c,
                    &f.bold,
                    arrow,
                    b,
                    12.0,
                    Justify::Centre,
                    if ok { p.text } else { p.grid_strong },
                );
            }
            draw_text(
                c,
                &f.regular,
                &prm.program_label(),
                Rect::new(
                    r.track.x + ARROW_W,
                    r.track.y - 4.0,
                    r.track.w - 2.0 * ARROW_W,
                    r.track.h + 8.0,
                ),
                12.0,
                Justify::Centre,
                if active { p.accent } else { p.text },
            );
            draw_text(
                c,
                &f.regular,
                &format!("{}/{}", i + 1, prm.steps + 1),
                r.value,
                12.0,
                Justify::Right,
                p.text_dim,
            );
            continue;
        }
        c.fill_rounded_rect(r.track, radius::for_rect(r.track), p.bg);
        let w = r.track.w * prm.value.clamp(0.0, 1.0);
        if w > 0.5 {
            c.fill_rounded_rect(
                Rect::new(r.track.x, r.track.y, w, r.track.h),
                radius::SMALL,
                if active { p.accent } else { p.text_dim },
            );
        }
        let dx = r.track.x + r.track.w * prm.default.clamp(0.0, 1.0);
        c.fill_rect(
            Rect::new(dx, r.track.y - 2.0, 1.0, r.track.h + 4.0),
            p.grid_strong,
        );
        draw_text(
            c,
            &f.regular,
            &value_text(prm.value),
            r.value,
            12.0,
            Justify::Right,
            p.text_dim,
        );
    }
    c.restore();
    if params.len() > capacity(e) && capacity(e) > 0 {
        let cap = capacity(e) as f32;
        let n = params.len() as f32;
        let th = ((e.h - HEAD_H - 6.0) * cap / n).max(16.0);
        let travel = e.h - HEAD_H - 6.0 - th;
        let y = e.y + HEAD_H + travel * (first as f32 / (n - cap).max(1.0));
        c.fill_rounded_rect(Rect::new(e.x + e.w - 8.0, y, 4.0, th), 2.0, p.border);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn four_thousand_parameters_cost_only_the_rows_that_fit() {
        let card = Rect::new(0.0, 0.0, 600.0, 400.0);
        let r = rows(card, 3000, 4096);
        assert!(!r.is_empty() && r.len() <= capacity(card));
        assert_eq!(r[0].index, 3000);
        assert!(rows(card, 4090, 4096).len() == 6);
    }

    use super::*;

    fn card() -> Rect {
        Rect::new(0.0, 0.0, 800.0, 226.0)
    }

    #[test]
    fn rows_fit_and_start_at_first() {
        let r = rows(card(), 3, 100);
        assert_eq!(r.len(), capacity(card()));
        assert!(r.len() >= 6);
        assert_eq!(r[0].index, 3);
        assert!(r.last().unwrap().label.y + ROW_H <= card().h);
        // fewer parameters than rows: only those
        assert_eq!(rows(card(), 0, 2).len(), 2);
        assert_eq!(rows(card(), 5, 3).len(), 0);
    }

    #[test]
    fn value_follows_the_pointer_and_is_clamped() {
        let t = Rect::new(100.0, 0.0, 200.0, 10.0);
        assert_eq!(value_at(t, 100.0), 0.0);
        assert_eq!(value_at(t, 200.0), 0.5);
        assert_eq!(value_at(t, 900.0), 1.0);
        assert_eq!(value_at(t, -5.0), 0.0);
    }

    #[test]
    fn hit_testing_finds_the_row() {
        let r = rows(card(), 0, 10);
        let t = r[2].track;
        let hit = row_at(card(), 0, 10, t.x + 5.0, t.y + 2.0).unwrap();
        assert_eq!(hit.index, 2);
        assert!(row_at(card(), 0, 10, 5.0, 2.0).is_none()); // the header
        assert!(row_at(card(), 0, 10, t.x, 1000.0).is_none());
    }

    #[test]
    fn scroll_limit_keeps_the_last_page_full() {
        let cap = capacity(card());
        assert_eq!(max_first(card(), cap), 0);
        assert_eq!(max_first(card(), cap + 7), 7);
    }

    fn program(names: &[&str], value: f32) -> HostedParam {
        HostedParam {
            id: 303,
            name: "Program".into(),
            value,
            steps: 4,
            program: true,
            names: names.iter().map(|s| s.to_string()).collect(),
            ..HostedParam::default()
        }
    }

    #[test]
    fn a_program_selector_shows_the_plugins_names_and_never_makes_one_up() {
        let named = program(&["Init", "Warm", "Bright", "Bass", "Pad"], 0.5);
        assert!(named.is_selector());
        assert_eq!(named.selected(), 2);
        assert_eq!(named.program_label(), "3: Bright");
        // no names read: the plug-in's text for the value, else only the position
        let mut p = program(&[], 0.75);
        assert_eq!(p.program_label(), "Program 4 of 5");
        p.text = "Bass".into();
        assert_eq!(p.program_label(), "4: Bass");
        // an empty name in the list falls back the same way
        let gap = program(&["Init", "", "Bright", "Bass", "Pad"], 0.25);
        assert_eq!(gap.program_label(), "Program 2 of 5");
        // a continuous parameter, or a program parameter with a single value, is not a selector
        assert!(!HostedParam::default().is_selector());
        assert!(!HostedParam {
            program: true,
            steps: 0,
            ..HostedParam::default()
        }
        .is_selector());
        assert_eq!(named.value_of_program(3), 0.75);
        assert_eq!(named.value_of_program(99), 1.0);
    }

    #[test]
    fn the_selector_track_has_two_arrows_and_a_label() {
        let t = Rect::new(100.0, 0.0, 200.0, 10.0);
        assert_eq!(selector_hit(t, 101.0), SelectorHit::Previous);
        assert_eq!(selector_hit(t, 298.0), SelectorHit::Next);
        assert_eq!(selector_hit(t, 200.0), SelectorHit::Label);
    }

    #[test]
    fn text_is_honest_about_being_normalised() {
        assert_eq!(value_text(0.25), "25.0 %");
        assert_eq!(value_text(2.0), "100.0 %");
    }
}
