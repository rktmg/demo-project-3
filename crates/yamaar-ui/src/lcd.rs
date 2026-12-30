//! Header LCD display: a recessed 36 px field with a 9 px caption and a 17 px bold accent value
//! (BPM / SIGNATURE / BAR . BEAT . TICK / TIME). Geometry and colours as in the original header.

use crate::palette::{radius, type_scale, Palette};
use std::borrow::Cow;
use yamaar_gfx::{Canvas, Color, Path, Rect, SystemFont};

/// Fonts the UI draws with: regular and bold (semibold where the family has it) system sans.
pub struct UiFonts {
    pub regular: SystemFont,
    pub bold: SystemFont,
}

impl UiFonts {
    pub fn load() -> Option<UiFonts> {
        Some(UiFonts {
            regular: SystemFont::load(yamaar_gfx::FontWeight::Regular)?,
            bold: SystemFont::load(yamaar_gfx::FontWeight::Bold)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Left,
    Centre,
    Right,
}

/// Draws one line of text, vertically centring its line box (height `h`) in `area` like the original's label drawing.
pub fn draw_text(
    c: &mut Canvas,
    font: &SystemFont,
    text: &str,
    area: Rect,
    h: f32,
    just: Justify,
    colour: Color,
) {
    // the active language's text; a translation longer than its box is made smaller (down to 70 %), then shortened
    let shown = crate::i18n::tr(text);
    let (text, h): (Cow<str>, f32) = if matches!(shown, Cow::Owned(_)) {
        let (t, h2) = fit(font, &shown, area.w, h);
        (Cow::Owned(t), h2)
    } else {
        (shown, h)
    };
    let text: &str = &text;
    let w = font.text_width(text, h);
    let x = match just {
        Justify::Left => area.x,
        Justify::Centre => area.x + (area.w - w) * 0.5,
        Justify::Right => area.right() - w,
    };
    let y = area.y + (area.h - h) * 0.5;
    let mut p = Path::new();
    font.text_path(text, x, y, h, &mut p);
    c.fill_path(&p, colour);
}

/// Fits `text` into `width`: smaller type first (down to 70 %), then "..." at the end.
pub(crate) fn fit(font: &SystemFont, text: &str, width: f32, h: f32) -> (String, f32) {
    if width <= 0.0 || font.text_width(text, h) <= width {
        return (text.to_string(), h);
    }
    let h2 = (h * width / font.text_width(text, h)).max(h * 0.7);
    if font.text_width(text, h2) <= width {
        return (text.to_string(), h2);
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 {
        chars.pop();
        let cand: String = chars.iter().collect::<String>() + "...";
        if font.text_width(&cand, h2) <= width {
            return (cand, h2);
        }
    }
    ("...".to_string(), h2)
}

/// One LCD display occupying `r` (the original uses 36 px high fields at 76 / 72 / 104 / 100 px width).
pub fn draw_lcd(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, caption: &str, value: &str) {
    c.fill_rounded_rect(r, radius::CONTROL, p.panel_sunken);
    c.stroke_rounded_rect_on_edge(r, radius::CONTROL, 1.0, p.border);
    let cap = Rect::new(r.x, r.y + 1.0, r.w, 12.0);
    draw_text(
        c,
        &f.regular,
        caption,
        cap,
        9.0,
        Justify::Centre,
        p.text_dim,
    );
    // the value label: rect trimmed 11 px at the top and 2 px at each side
    let val = Rect::new(r.x + 2.0, r.y + 11.0, r.w - 4.0, r.h - 11.0);
    draw_text(
        c,
        &f.bold,
        value,
        val,
        type_scale::DIALOG,
        Justify::Centre,
        // what runs while the song plays is cyan, what is set is plain
        if matches!(caption, "TIME" | "BAR . BEAT . TICK") {
            p.cyan()
        } else {
            p.text
        },
    );
}

/// Shortens `text` with a trailing "..." so that its width at `size` px never exceeds `width`; a non-positive `width` hides it
/// entirely. Unlike [`draw_text`]'s own fit this keeps the type size.
pub fn ellipsis(font: &yamaar_gfx::SystemFont, text: &str, size: f32, width: f32) -> String {
    if width <= 0.0 {
        return String::new();
    }
    if font.text_width(text, size) <= width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.pop().is_some() {
        let shown = chars.iter().collect::<String>() + "...";
        if font.text_width(&shown, size) <= width {
            return shown;
        }
    }
    String::new()
}
