//! Plugins tab of the lower zone (original `PluginChainView` empty state): chain list on the left with its title and the
//! "+ Add Plugin" button, the effect editor card on the right. Geometry measured on the Graphite capture (zone-local:
//! list 0..271, divider at 271, card x 286..1140 / y 86..307 in a 1155 x 320 zone).
//! STATUS: empty-chain state plus the chain cards (`draw_plugins_chain`) and the effect editor card
//! (`fxeditor`). Hosted plug-in rows and parameters are `hostparams` and `app/browser_ui/`; drag and drop of plug-ins onto
//! the chain is not built.

use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

pub const LIST_W: f32 = 271.0;

/// `area` is the zone below the tab strip (x = 325, y = 586 at 1480 x 900).
pub fn draw_plugins_page(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    track: &str,
    chain_len: usize,
) {
    draw_plugins_page_ex(c, p, f, area, track, chain_len, None);
}

/// `draw_plugins_page` with the pointer's window-space position, for hover feedback on "+ Add Plugin".
pub fn draw_plugins_page_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    track: &str,
    chain_len: usize,
    hover_pos: Option<(f32, f32)>,
) {
    c.save();
    c.clip_rect(area);
    c.fill_rect(area, p.panel);
    let list = Rect::new(area.x, area.y, LIST_W, area.h);
    c.fill_rect(list, p.panel_sunken);
    c.fill_rect(Rect::new(area.x + LIST_W, area.y, 1.0, area.h), p.line());
    // title + Add Plugin button
    draw_text(
        c,
        &f.bold,
        &format!("Chain - {track}"),
        Rect::new(area.x + 13.0, area.y + 2.0, 140.0, 32.0),
        13.0,
        Justify::Left,
        p.text,
    );
    let btn = Rect::new(area.x + 160.0, area.y + 5.0, 104.0, 26.0);
    // this painter is not translated (unlike `draw_plugins_chain`): `area` is already in `hover_pos`'s coordinate space
    crate::controls::draw_key_hover(c, p, btn, false, point_hovers(hover_pos, btn, true));
    draw_text(
        c,
        &f.regular,
        "+ Add Plugin",
        btn,
        17.0,
        Justify::Centre,
        p.text,
    );
    if chain_len == 0 {
        let cx = area.x;
        for (i, line) in [
            "No effects on this track.",
            "Use + Add Plugin, or drag one from the Effects or",
            "Instruments browser.",
        ]
        .iter()
        .enumerate()
        {
            draw_text(
                c,
                &f.regular,
                line,
                Rect::new(cx, area.y + 60.0 + 12.0 * i as f32, LIST_W, 12.0),
                12.1,
                Justify::Centre,
                p.text_dim,
            );
        }
    }
    // effect editor card
    let card = Rect::new(
        area.x + 286.0,
        area.y + 56.0,
        area.w - 286.0 - 14.0,
        area.h - 56.0 - 12.0,
    );
    c.fill_rounded_rect(card, radius::for_rect(card), p.panel_sunken);
    c.stroke_rounded_rect(card, radius::for_rect(card), 1.0, p.border);
    draw_wrapped_centred(
        c,
        &f.regular,
        "Select an effect in the chain, or add one with + Add Plugin.",
        card,
        13.2,
        p.text_dim,
    );
    c.restore();
}

/// Draws `text` centred in `area`, word-wrapped to as many lines as `area`'s width needs (one, at the card's usual
/// 854 px width; two at the floating editor's 480 px floor) rather than overflowing it on one line. A detached
/// Plugins editor at 480 px was previously clipping this placeholder mid-word at the window edge, since the single
/// `draw_text` call measured the whole sentence at once and `Justify::Centre` does not clip to `area.w` (the Step 5
/// small-window-layout clipping bug); wrapping keeps every word of the message, which a truncating ellipsis would not.
/// Greedily word-wraps `text` into lines that each fit `max_w` at `size`, splitting on spaces; a lone word wider
/// than `max_w` is still kept whole on its own line rather than split mid-word. A pure function (no `Canvas`) so a
/// test can assert the wrapping directly - e.g. that no line it returns ever measures wider than `max_w`.
pub fn wrap_lines(font: &yamaar_gfx::SystemFont, text: &str, size: f32, max_w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if line.is_empty() || font.text_width(&candidate, size) <= max_w {
            line = candidate;
        } else {
            lines.push(std::mem::take(&mut line));
            line = word.to_string();
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn draw_wrapped_centred(
    c: &mut Canvas,
    font: &yamaar_gfx::SystemFont,
    text: &str,
    area: Rect,
    size: f32,
    colour: Color,
) {
    let pad = 16.0; // breathing room so a wrapped line never touches the card's rounded border
    let max_w = (area.w - pad * 2.0).max(10.0);
    let lines = wrap_lines(font, text, size, max_w);
    let line_h = size + 6.0;
    let start_y = area.y + (area.h - line_h * lines.len() as f32) * 0.5;
    for (i, line) in lines.iter().enumerate() {
        draw_text(
            c,
            font,
            line,
            Rect::new(area.x + pad, start_y + line_h * i as f32, max_w, line_h),
            size,
            Justify::Centre,
            colour,
        );
    }
}

/// One chain card.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainCard {
    pub name: String,
    pub sub: String,
    pub tag: String,
    pub power: bool,
    pub bypassed: bool,
    pub processing: bool,
    pub selected: bool,
}

pub const CARD_H: f32 = 70.0;

/// Zone-local rectangles of one card's parts.
#[derive(Clone, Copy, Debug)]
pub struct CardRects {
    pub card: Rect,
    pub power: Rect,
    pub bypass: Rect,
    pub up: Rect,
    pub down: Rect,
    pub remove: Rect,
}

/// Cards stack under the 36 px title row, 74 px apart.
pub fn card_rects(n: usize) -> Vec<CardRects> {
    (0..n)
        .map(|i| {
            let card = Rect::new(
                4.0,
                36.0 + 4.0 + i as f32 * (CARD_H + 4.0),
                LIST_W + 1.0 - 8.0,
                CARD_H,
            );
            let y = card.bottom() - 6.0 - 22.0;
            let mut x = card.right() - 8.0;
            let mut next = || {
                x -= 24.0;
                let r = Rect::new(x, y, 24.0, 22.0);
                x -= 3.0;
                r
            };
            let remove = next();
            let down = next();
            let up = next();
            let bypass = next();
            let power = next();
            CardRects {
                card,
                power,
                bypass,
                up,
                down,
                remove,
            }
        })
        .collect()
}

/// [`card_rects`] scrolled up by `scroll` pixels.
pub fn card_rects_at(n: usize, scroll: f32) -> Vec<CardRects> {
    let m = |r: Rect| Rect::new(r.x, r.y - scroll, r.w, r.h);
    card_rects(n)
        .into_iter()
        .map(|g| CardRects {
            card: m(g.card),
            power: m(g.power),
            bypass: m(g.bypass),
            up: m(g.up),
            down: m(g.down),
            remove: m(g.remove),
        })
        .collect()
}

/// Zone-local top of the chain list (under the title row).
pub const LIST_TOP: f32 = 36.0;

/// The most the chain list of `n` cards can be scrolled by in a zone `h` high.
pub fn max_chain_scroll(h: f32, n: usize) -> f32 {
    (LIST_TOP + 4.0 + n as f32 * (CARD_H + 4.0) - h).max(0.0)
}

/// The scroll that shows card `i` completely (the current `scroll` when it is in view already).
pub fn reveal_card(h: f32, n: usize, i: usize, scroll: f32) -> f32 {
    let top = LIST_TOP + 4.0 + i as f32 * (CARD_H + 4.0);
    let mut s = scroll;
    if top + CARD_H + 4.0 - s > h {
        s = top + CARD_H + 4.0 - h;
    }
    if top - 4.0 - s < LIST_TOP {
        s = top - 4.0 - LIST_TOP;
    }
    s.clamp(0.0, max_chain_scroll(h, n))
}

/// "+ Add Plugin" button (zone-local).
pub fn add_button() -> Rect {
    Rect::new(160.0, 5.0, 104.0, 26.0)
}

/// The effect editor card (zone-local).
pub fn editor_rect(w: f32, h: f32) -> Rect {
    Rect::new(286.0, 56.0, w - 286.0 - 14.0, h - 56.0 - 12.0)
}

/// Draws the chain cards and the editor header over [`draw_plugins_page`]; `editor_header` = (name, sub, tag).
pub fn draw_plugins_chain(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    cards: &[ChainCard],
    editor_header: Option<&(String, String, String)>,
    scroll: f32,
) {
    draw_plugins_chain_ex(c, p, f, area, cards, editor_header, scroll, None);
}

/// `draw_plugins_chain` with the pointer's window-space position, for hover feedback on each card's controls.
#[allow(clippy::too_many_arguments)]
pub fn draw_plugins_chain_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    cards: &[ChainCard],
    editor_header: Option<&(String, String, String)>,
    scroll: f32,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::fxeditor::effect_colours;
    use crate::glyphs::{draw as draw_glyph, draw_icon_button, Glyph, IconButtonState, Look};
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, 0.0, area.w, area.h));
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let hover_pos = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    c.save();
    // the cards scroll under the title row, never over it
    c.clip_rect(Rect::new(0.0, LIST_TOP, LIST_W, area.h - LIST_TOP));
    for (card, g) in cards.iter().zip(card_rects_at(cards.len(), scroll)) {
        let col = effect_colours(p, &card.tag);
        let active = card.power && !card.bypassed;
        let b = g.card.inflate(-2.0);
        c.fill_rounded_rect(
            b,
            radius::for_rect(b),
            if card.selected {
                p.panel.interpolated_with(col.main, 0.14)
            } else {
                p.surface()
            },
        );
        c.stroke_rounded_rect(
            b,
            radius::for_rect(b),
            if card.selected { 1.5 } else { 1.0 },
            if card.selected { col.main } else { p.line() },
        );
        c.fill_rounded_rect(
            Rect::new(b.x, b.y + 4.0, 3.0, b.h - 8.0),
            1.5,
            col.main.with_alpha(if active { 255 } else { 77 }),
        );
        let icon = Rect::new(b.x + 10.0, b.y + 8.0, 32.0, 32.0);
        c.fill_rounded_rect(
            icon,
            radius::CONTROL,
            col.main.with_alpha(if active { 64 } else { 18 }),
        );
        draw_glyph(
            c,
            p,
            Glyph::Effects,
            Rect::new(icon.x + 6.0, icon.y + 6.0, 20.0, 20.0),
            Look {
                mono: Some(if active {
                    p.readable(col.main)
                } else {
                    p.text_dim
                }),
                ..Default::default()
            },
        );
        let tx = icon.right() + 8.0;
        let tw = g.card.w - 76.0;
        draw_text(
            c,
            &f.bold,
            &card.name,
            Rect::new(tx, g.card.y + 8.0, tw, 18.0),
            12.5,
            Justify::Left,
            if active { p.text } else { p.text_dim },
        );
        let mut sub = card.sub.clone();
        if !card.power {
            sub.push_str("  -  off");
        } else if card.bypassed {
            sub.push_str("  -  bypassed");
        }
        draw_text(
            c,
            &f.regular,
            &sub,
            Rect::new(tx, g.card.y + 25.0, tw, 16.0),
            10.5,
            Justify::Left,
            p.text_dim,
        );
        let led = Rect::new(b.right() - 16.0, b.y + 10.0, 8.0, 8.0);
        let lit = card.processing && active;
        if lit {
            c.fill_circle(
                yamaar_gfx::Point::new(led.x + 4.0, led.y + 4.0),
                7.0,
                col.main.with_alpha(77),
            );
        }
        c.fill_circle(
            yamaar_gfx::Point::new(led.x + 4.0, led.y + 4.0),
            4.0,
            if lit { col.main } else { p.border },
        );
        let flat = |rc: Rect, on: bool, enabled: bool| IconButtonState {
            on,
            enabled,
            flat: true,
            hover: point_hovers(hover_pos, rc, enabled),
            ..Default::default()
        };
        let i = cards
            .iter()
            .position(|q| std::ptr::eq(q, card))
            .unwrap_or(0);
        draw_icon_button(c, p, g.power, Glyph::Power, flat(g.power, card.power, true));
        draw_icon_button(
            c,
            p,
            g.bypass,
            Glyph::Bypass,
            flat(g.bypass, card.bypassed, true),
        );
        draw_icon_button(c, p, g.up, Glyph::Up, flat(g.up, false, i > 0));
        draw_icon_button(
            c,
            p,
            g.down,
            Glyph::Down,
            flat(g.down, false, i + 1 < cards.len()),
        );
        draw_icon_button(c, p, g.remove, Glyph::Close, flat(g.remove, false, true));
    }
    // a thin scroll bar when the chain is longer than the list
    let max = max_chain_scroll(area.h, cards.len());
    if max > 0.0 {
        let track = Rect::new(LIST_W - 5.0, LIST_TOP + 2.0, 3.0, area.h - LIST_TOP - 4.0);
        c.fill_rounded_rect(track, 1.5, p.border);
        let content = LIST_TOP + 4.0 + cards.len() as f32 * (CARD_H + 4.0);
        let thumb = (track.h * area.h / content).clamp(12.0, track.h);
        c.fill_rounded_rect(
            Rect::new(
                track.x,
                track.y + (track.h - thumb) * scroll.min(max) / max,
                track.w,
                thumb,
            ),
            1.5,
            p.accent,
        );
    }
    c.restore();
    if let Some((name, sub, tag)) = editor_header {
        let col = effect_colours(p, tag);
        let x = LIST_W + 17.0;
        c.fill_circle(yamaar_gfx::Point::new(x + 4.0, 19.0), 4.0, col.main);
        draw_text(
            c,
            &f.bold,
            name,
            Rect::new(x + 14.0, 8.0, area.w - x - 32.0, 22.0),
            14.0,
            Justify::Left,
            p.text,
        );
        draw_text(
            c,
            &f.regular,
            sub,
            Rect::new(x + 14.0, 28.0, area.w - x - 32.0, 16.0),
            11.0,
            Justify::Left,
            p.text_dim,
        );
        // the editor card background (the empty-state text of draw_plugins_page is covered)
        let er = editor_rect(area.w, area.h);
        c.fill_rounded_rect(er, radius::for_rect(er), p.panel_sunken);
        c.stroke_rounded_rect(er, radius::for_rect(er), 1.0, p.line());
    }
    c.restore();
}
