//! Painter of the Render page. Uses the shared painters so the controls look like every other control.

use super::layout::{compute, window_rect, Item, Placed, RCtl, RenderLayout, TITLE_H};
use super::state::{RenderState, FORMATS, MAX_TAILS, RANGE_NAMES, RATES};
use crate::controls::{draw_combo, draw_text_button};
use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::lookandfeel::{draw_scrollbar, draw_toggle_button};
use crate::palette::{radius, Palette};
use crate::settings::draw::draw_wrapped;
use crate::settings::layout::SCROLLBAR_W;
use yamaar_gfx::{Canvas, Color, Rect};

/// Texts of the combo boxes, in the order of their popup items.
pub fn rate_names() -> Vec<String> {
    RATES
        .iter()
        .map(|r| {
            let k = *r as f64 / 1000.0;
            if (k - k.round()).abs() < 1e-9 {
                format!("{} kHz", k as i64)
            } else {
                format!("{k} kHz")
            }
        })
        .collect()
}

pub fn tail_names() -> Vec<String> {
    MAX_TAILS.iter().map(|s| format!("{s} s")).collect()
}

pub fn format_names() -> Vec<&'static str> {
    FORMATS.iter().map(|f| f.0).collect()
}

pub const CHANNEL_NAMES: [&str; 2] = ["Stereo", "Mono"];

fn draw_field(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    field: &super::TextField,
    focused: bool,
    enabled: bool,
) {
    c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
    c.stroke_rounded_rect(
        r,
        radius::for_rect(r),
        if focused { 1.5 } else { 1.0 },
        if focused { p.accent } else { p.border },
    );
    let inner = Rect::new(r.x + 8.0, r.y, r.w - 16.0, r.h);
    let col = if enabled { p.text } else { p.text_dim };
    c.save();
    c.clip_rect(inner);
    // keep the caret in view: draw the text shifted left when it is wider than the field
    let before = f.regular.text_width(field.before_caret(), 12.0);
    let shift = (before - (inner.w - 4.0)).max(0.0);
    let text_rect = Rect::new(inner.x - shift, inner.y, 4000.0, inner.h);
    draw_text(
        c,
        &f.regular,
        field.text(),
        text_rect,
        12.0,
        Justify::Left,
        col,
    );
    if focused {
        let x = (inner.x - shift + before).round() + 0.5;
        c.fill_rect(Rect::new(x, r.y + 5.0, 1.0, r.h - 10.0), p.accent);
    }
    c.restore();
}

fn draw_item(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &RenderState,
    it: &Placed,
    hover_pos: Option<(f32, f32)>,
) {
    let r = it.rect;
    let idle = !st.running;
    match &it.item {
        Item::Card => {
            c.fill_rounded_rect(r, radius::for_rect(r), p.panel);
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
        }
        Item::Heading(t) => draw_text(
            c,
            &f.bold,
            &t.to_uppercase(),
            r,
            11.0,
            Justify::Left,
            p.accent,
        ),
        Item::Label(t) => draw_text(c, &f.regular, t, r, 12.0, Justify::Left, p.text_dim),
        Item::Text(t, size) => draw_wrapped(c, f, t, r, *size, p.text_dim),
        Item::Progress => {
            c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
            let fraction = st.progress.clamp(0.0, 1.0);
            let w = (r.w - 2.0) * fraction;
            if w >= 1.0 {
                c.fill_rounded_rect(
                    Rect::new(r.x + 1.0, r.y + 1.0, w, r.h - 2.0),
                    radius::SMALL,
                    p.accent,
                );
            }
            if st.running || fraction > 0.0 {
                draw_text(
                    c,
                    &f.bold,
                    &format!("{:.0}%", fraction * 100.0),
                    r,
                    11.0,
                    Justify::Centre,
                    p.text,
                );
            }
        }
        Item::State => {
            let col = if st.state_error { p.danger } else { p.text_dim };
            draw_wrapped(c, f, &st.state_text, r, 12.0, col);
        }
        Item::Summary => {
            c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.border);
            c.save();
            c.clip_rect(r.inflate(-2.0));
            draw_wrapped(c, f, &st.summary, r.inflate(-5.0), 11.0, p.text);
            c.restore();
        }
        Item::Control(ctl) => match ctl {
            RCtl::Filename => draw_field(
                c,
                p,
                f,
                r,
                &st.filename,
                st.focus == Some(super::state::Field::Filename),
                idle,
            ),
            RCtl::Destination => draw_field(
                c,
                p,
                f,
                r,
                &st.destination,
                st.focus == Some(super::state::Field::Destination),
                idle,
            ),
            RCtl::Start => draw_field(
                c,
                p,
                f,
                r,
                &st.start,
                st.focus == Some(super::state::Field::Start),
                idle && st.custom_range(),
            ),
            RCtl::End => draw_field(
                c,
                p,
                f,
                r,
                &st.end,
                st.focus == Some(super::state::Field::End),
                idle && st.custom_range(),
            ),
            RCtl::Format => draw_combo(c, p, f, r, FORMATS[st.format].0, false, idle),
            RCtl::Rate => draw_combo(c, p, f, r, &rate_names()[st.rate], false, idle),
            RCtl::Depth => draw_combo(c, p, f, r, st.depth_names()[st.depth], false, idle),
            RCtl::Channels => draw_combo(c, p, f, r, CHANNEL_NAMES[st.mono as usize], false, idle),
            RCtl::Range => draw_combo(
                c,
                p,
                f,
                r,
                RANGE_NAMES[super::state::RangeKind::ALL
                    .iter()
                    .position(|k| *k == st.range)
                    .unwrap_or(0)],
                false,
                idle,
            ),
            RCtl::MaxTail => draw_combo(
                c,
                p,
                f,
                r,
                &tail_names()[st.max_tail],
                false,
                idle && st.tail,
            ),
            RCtl::Normalise => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Normalise (peak to -0.1 dBFS)",
                st.normalise,
                idle,
                point_hovers(hover_pos, r, idle),
            ),
            RCtl::Dither => {
                let enabled = idle && st.depth_is_16();
                draw_toggle_button(
                    c,
                    p,
                    f,
                    r,
                    "Dither (16-bit only)",
                    st.dither,
                    enabled,
                    point_hovers(hover_pos, r, enabled),
                )
            }
            RCtl::Tail => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Include effect tail",
                st.tail,
                idle,
                point_hovers(hover_pos, r, idle),
            ),
            RCtl::Stems => draw_toggle_button(
                c,
                p,
                f,
                r,
                "One file per track (stems)",
                st.stems,
                idle,
                point_hovers(hover_pos, r, idle),
            ),
            RCtl::Browse => draw_text_button(
                c,
                p,
                f,
                r,
                "Browse...",
                false,
                p.accent,
                point_hovers(hover_pos, r, idle),
                false,
                idle,
            ),
            RCtl::Close => draw_text_button(
                c,
                p,
                f,
                r,
                "Close",
                false,
                p.text_dim,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
            RCtl::Render => draw_text_button(
                c,
                p,
                f,
                r,
                "Render",
                false,
                p.accent,
                point_hovers(hover_pos, r, idle),
                false,
                idle,
            ),
            RCtl::Cancel => draw_text_button(
                c,
                p,
                f,
                r,
                "Cancel",
                false,
                p.accent,
                point_hovers(hover_pos, r, st.running),
                false,
                st.running,
            ),
            RCtl::Replace => draw_text_button(
                c,
                p,
                f,
                r,
                "Replace",
                false,
                p.accent,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
            RCtl::Keep => draw_text_button(
                c,
                p,
                f,
                r,
                "Cancel",
                false,
                p.accent,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
        },
    }
}

/// The Render window, centred over the whole Studio window (`vw` x `vh`): a dimmed backdrop, the dialog with its title
/// bar, the scrolling sections and the footer. `hover_pos` is `StudioState::hover_pos` (window-space; `None` while the
/// pointer is outside the window).
pub fn draw_render_window(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    vw: f32,
    vh: f32,
    st: &RenderState,
    hover_pos: Option<(f32, f32)>,
) -> RenderLayout {
    c.fill_rect(Rect::new(0.0, 0.0, vw, vh), Color::BLACK.with_alpha_f(0.45));
    let win = window_rect(vw, vh);
    c.fill_rounded_rect(
        win.translate(0.0, 6.0).inflate(4.0),
        radius::DIALOG + 4.0,
        Color::BLACK.with_alpha_f(0.35),
    );
    c.fill_rounded_rect(win, radius::for_rect(win), p.panel);
    c.stroke_rounded_rect(win, radius::for_rect(win), 1.0, p.border);

    let title = Rect::new(win.x + 16.0, win.y, win.w - 32.0, TITLE_H);
    draw_text(c, &f.bold, "Render", title, 14.0, Justify::Left, p.text);
    draw_text(
        c,
        &f.regular,
        "Export the project to an audio file",
        title,
        11.0,
        Justify::Right,
        p.text_dim,
    );
    c.fill_rect(
        Rect::new(win.x, win.y + TITLE_H - 1.0, win.w, 1.0),
        p.line(),
    );

    let lay = compute(win, st);
    c.save();
    c.clip_rect(lay.body);
    for it in lay.items.iter().filter(|it| !is_footer_item(it)) {
        if it.rect.bottom() < lay.body.y || it.rect.y > lay.body.bottom() {
            continue;
        }
        draw_item(c, p, f, st, it, hover_pos);
    }
    c.restore();

    let max = lay.max_scroll();
    if max > 0.0 {
        let bar = Rect::new(
            lay.body.right() - SCROLLBAR_W - 4.0,
            lay.body.y + 4.0,
            SCROLLBAR_W,
            lay.body.h - 8.0,
        );
        let size = (bar.h * lay.body.h / lay.content_h).clamp(24.0, bar.h);
        let start = (bar.h - size) * (st.scroll / max);
        draw_scrollbar(
            c,
            p,
            bar,
            true,
            start,
            size,
            point_hovers(hover_pos, bar, true),
            false,
        );
    }

    c.save();
    c.clip_rect(lay.footer);
    c.fill_rounded_rect(win.inflate(-1.0), radius::for_rect(win), p.bg);
    c.restore();
    c.fill_rect(
        Rect::new(lay.footer.x, lay.footer.y, lay.footer.w, 1.0),
        p.line(),
    );
    for it in lay.items.iter().filter(|it| is_footer_item(it)) {
        draw_item(c, p, f, st, it, hover_pos);
    }
    lay
}

fn is_footer_item(it: &Placed) -> bool {
    matches!(it.item, Item::Control(c) if c.in_footer())
}
