//! Device tab of the lower zone (original `DeviceView.cpp`): header (title, subtitle, "+ Add Effect", output line),
//! scroll area with the instrument / effect rows, four quick-open buttons at the bottom.
//! STATUS: static painter of the NO-DEVICES state, built from the JUCE source only (there is no original capture of this
//! tab, so the numbers are NOT measured). Button text sizes follow the Plugins-tab capture rule (slate TextButton look).
//! Device rows (power / bypass / up / down / remove / expand / Edit) and the section caption are drawn by
//! [`draw_device_rows`] (row geometry follows `DeviceView::Row`); scrolling (wheel; a chain holds up to 32 inserts) is [`row_rects_at`] / [`max_scroll`] / [`reveal`]; instrument rows, the Output menu, the frozen state and the hosted plug-in status text are drawn by the callers in `app/`.

use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Rect};

pub const HEADER_H: f32 = 64.0;
pub const QUICK_H: f32 = 30.0;

fn slate_button(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    size: f32,
    enabled: bool,
    hover: bool,
) {
    c.save();
    if !enabled {
        c.multiply_opacity(0.5);
    }
    crate::controls::draw_key_hover(c, p, b, false, hover);
    draw_text(c, &f.regular, label, b, size, Justify::Centre, p.text);
    c.restore();
}

/// `area` = the editor zone below the tab strip; `track_type` is the original's channel type name ("MIDI track", ...).
pub fn draw_device(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    track: &str,
    track_type: &str,
    output: &str,
) {
    draw_device_ex(
        c,
        p,
        f,
        area,
        track,
        &format!("{track_type}  -  0 effects"),
        output,
    );
}

/// Like [`draw_device`] with the finished subtitle line. Kept with no hover for callers that have no live pointer
/// position (tests, examples, the Dashboard's static previews); the live Studio shell calls `draw_device_full`.
pub fn draw_device_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    track: &str,
    subtitle: &str,
    output: &str,
) {
    draw_device_full(c, p, f, area, track, subtitle, output, None);
}

/// `draw_device_ex` with the pointer's window-space position, for hover feedback on "+ Add Effect" and the
/// quick-open buttons.
#[allow(clippy::too_many_arguments)]
pub fn draw_device_full(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    track: &str,
    subtitle: &str,
    output: &str,
    hover_pos: Option<(f32, f32)>,
) {
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, 0.0, area.w, area.h));
    let (w, h) = (area.w, area.h);
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let hover_pos = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.panel);
    c.fill_rect(Rect::new(0.0, HEADER_H - 1.0, w, 1.0), p.line());
    // header: line 1 y 6..28, line 2 y 28..48, side padding 10
    let line1 = Rect::new(10.0, 6.0, w - 20.0, 22.0);
    let add = Rect::new(line1.right() - 110.0, line1.y, 110.0, 22.0);
    slate_button(
        c,
        p,
        f,
        add,
        "+ Add Effect",
        14.4,
        true,
        point_hovers(hover_pos, add, true),
    );
    draw_text(
        c,
        &f.bold,
        &format!("Device - {track}"),
        Rect::new(line1.x, line1.y, line1.w - 116.0, line1.h),
        13.0,
        Justify::Left,
        p.text,
    );
    let line2 = Rect::new(10.0, 28.0, w - 20.0, 20.0);
    draw_text(
        c,
        &f.regular,
        subtitle,
        Rect::new(line2.x, line2.y, line2.w, line2.h),
        11.5,
        Justify::Left,
        p.text_dim,
    );
    let ow = 320.0f32.min(line2.w * 0.5);
    draw_text(
        c,
        &f.regular,
        output,
        Rect::new(line2.right() - ow, line2.y, ow, line2.h),
        11.5,
        Justify::Right,
        p.text,
    );
    // empty message in the scroll area (viewport x 10, y 68 .. h - 30, reduced by 12)
    draw_text(
        c,
        &f.regular,
        "No devices yet. Use + Add Effect, or drop a plugin on the Plugins tab.",
        Rect::new(22.0, HEADER_H + 4.0 + 12.0, w - 44.0, 16.0),
        12.0,
        Justify::Centre,
        p.text_dim,
    );
    // quick-open buttons
    let qy = h - QUICK_H + 3.0;
    for (i, name) in ["MIDI Editor", "Plugins", "Audio Editor", "Beat Station"]
        .iter()
        .enumerate()
    {
        let r = Rect::new(10.0 + i as f32 * 110.0, qy, 104.0, QUICK_H - 6.0);
        slate_button(
            c,
            p,
            f,
            r,
            name,
            15.0,
            true,
            point_hovers(hover_pos, r, true),
        );
    }
    c.restore();
}

/// One device row as the Device tab shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub name: String,
    pub kind_text: String,
    pub power: bool,
    pub bypassed: bool,
    pub can_up: bool,
    pub can_down: bool,
    pub expanded: bool,
    pub detail: String,
    /// The engine is running audio through it (the processing light).
    pub processing: bool,
}

/// Zone-local rectangles of one row's parts.
#[derive(Clone, Copy, Debug)]
pub struct DeviceRowRects {
    pub row: Rect,
    pub power: Rect,
    pub bypass: Rect,
    pub up: Rect,
    pub down: Rect,
    pub remove: Rect,
    pub expand: Rect,
    pub edit: Rect,
}

pub const SECTION_GAP: f32 = 22.0;

/// "+ Add Effect" button (zone-local).
pub fn add_button(w: f32) -> Rect {
    Rect::new(w - 10.0 - 110.0, 6.0, 110.0, 22.0)
}

/// The four quick-open buttons (MIDI Editor, Plugins, Audio Editor, Beat Station), zone-local.
pub fn quick_buttons(h: f32) -> [Rect; 4] {
    let qy = h - QUICK_H + 3.0;
    [0, 1, 2, 3].map(|i| Rect::new(10.0 + i as f32 * 110.0, qy, 104.0, QUICK_H - 6.0))
}

/// Row geometry for rows with the given `expanded` flags (the effects section starts `SECTION_GAP` below the viewport top).
pub fn row_rects(w: f32, expanded: &[bool]) -> Vec<DeviceRowRects> {
    let rw = (w - 20.0 - 16.0).max(100.0);
    let mut y = HEADER_H + 4.0 + SECTION_GAP;
    let mut out = Vec::new();
    for &e in expanded {
        let h = if e { 78.0 } else { 40.0 };
        let row = Rect::new(10.0, y, rw, h);
        let by = row.y + 8.0;
        let at = |right: f32, bw: f32| Rect::new(right - bw, by, bw, 24.0);
        let mut right = row.right() - 8.0;
        let mut next = |bw: f32, gap: f32| {
            let r = at(right, bw);
            right -= bw + gap;
            r
        };
        let remove = next(24.0, 2.0);
        let down = next(24.0, 2.0);
        let up = next(24.0, 2.0);
        let bypass = next(24.0, 2.0);
        let power = next(24.0, 2.0 + 6.0);
        let expand = next(24.0, 4.0);
        let edit = next(44.0, 0.0);
        out.push(DeviceRowRects {
            row,
            power,
            bypass,
            up,
            down,
            remove,
            expand,
            edit,
        });
        y += h + 4.0;
    }
    out
}

fn shifted(g: DeviceRowRects, dy: f32) -> DeviceRowRects {
    let m = |r: Rect| Rect::new(r.x, r.y + dy, r.w, r.h);
    DeviceRowRects {
        row: m(g.row),
        power: m(g.power),
        bypass: m(g.bypass),
        up: m(g.up),
        down: m(g.down),
        remove: m(g.remove),
        expand: m(g.expand),
        edit: m(g.edit),
    }
}

/// [`row_rects`] scrolled up by `scroll` pixels.
pub fn row_rects_at(w: f32, expanded: &[bool], scroll: f32) -> Vec<DeviceRowRects> {
    row_rects(w, expanded)
        .into_iter()
        .map(|g| shifted(g, -scroll))
        .collect()
}

/// The zone-local y range the rows scroll in: from under the header to above the quick-open buttons of a zone `h` high.
pub fn viewport(h: f32) -> (f32, f32) {
    (HEADER_H, h - QUICK_H)
}

/// The most the rows can be scrolled by.
pub fn max_scroll(h: f32, expanded: &[bool]) -> f32 {
    match row_rects(100.0, expanded).last() {
        Some(g) => (g.row.bottom() + 6.0 - viewport(h).1).max(0.0),
        None => 0.0,
    }
}

/// The scroll that shows row `slot` completely (the current `scroll` when it is in view already).
pub fn reveal(h: f32, expanded: &[bool], slot: usize, scroll: f32) -> f32 {
    let Some(g) = row_rects(100.0, expanded).get(slot).copied() else {
        return scroll;
    };
    let (top, bottom) = viewport(h);
    let mut s = scroll;
    if g.row.bottom() + 4.0 - s > bottom {
        s = g.row.bottom() + 4.0 - bottom;
    }
    if g.row.y - 4.0 - s < top {
        s = g.row.y - 4.0 - top;
    }
    s.clamp(0.0, max_scroll(h, expanded))
}

/// Draws the rows and their section caption on top of [`draw_device`]'s header (call with the same zone `area`).
pub fn draw_device_rows(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    rows: &[DeviceRow],
    scroll: f32,
) {
    draw_device_rows_ex(c, p, f, area, rows, scroll, None);
}

/// `draw_device_rows` with the pointer's window-space position, for hover feedback on each row's controls.
pub fn draw_device_rows_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    rows: &[DeviceRow],
    scroll: f32,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::glyphs::{draw_icon_button, Glyph, IconButtonState};
    if rows.is_empty() {
        return;
    }
    c.save();
    c.translate(area.x, area.y);
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let hover_pos = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    // hide the empty-state text and paint the caption + rows over the scroll area
    c.fill_rect(
        Rect::new(0.0, HEADER_H, area.w, area.h - HEADER_H - QUICK_H),
        p.panel,
    );
    c.clip_rect(Rect::new(
        0.0,
        HEADER_H,
        area.w,
        area.h - HEADER_H - QUICK_H,
    ));
    draw_text(
        c,
        &f.bold,
        "EFFECTS - processed top to bottom",
        Rect::new(14.0, HEADER_H + 4.0 + 4.0 - scroll, 300.0, 14.0),
        10.5,
        Justify::Left,
        p.text_dim,
    );
    let flags: Vec<bool> = rows.iter().map(|r| r.expanded).collect();
    for (r, g) in rows.iter().zip(row_rects_at(area.w, &flags, scroll)) {
        let b = g.row.inflate(-1.0);
        c.fill_rounded_rect(b, radius::for_rect(b), p.surface());
        c.fill_rounded_rect(Rect::new(b.x, b.y, 4.0, b.h), 2.0, p.violet());
        c.stroke_rounded_rect(b, radius::for_rect(b), 1.0, p.line());
        let active = r.power && !r.bypassed;
        c.fill_circle(
            yamaar_gfx::Point::new(g.row.x + 18.0, g.row.y + 19.0),
            4.0,
            if r.processing && active {
                p.ok
            } else {
                p.text_dim.with_alpha_f(0.35)
            },
        );
        let name_right = g.edit.x - 8.0;
        draw_text(
            c,
            &f.bold,
            &r.name,
            Rect::new(
                g.row.x + 30.0,
                g.row.y + 4.0,
                name_right - g.row.x - 30.0,
                18.0,
            ),
            12.5,
            Justify::Left,
            if active { p.text } else { p.text_dim },
        );
        let mut sub = r.kind_text.clone();
        if !r.power {
            sub.push_str("  -  off");
        } else if r.bypassed {
            sub.push_str("  -  bypassed");
        }
        draw_text(
            c,
            &f.regular,
            &sub,
            Rect::new(
                g.row.x + 30.0,
                g.row.y + 21.0,
                name_right - g.row.x - 30.0,
                15.0,
            ),
            11.0,
            Justify::Left,
            p.text_dim,
        );
        if r.expanded {
            draw_text(
                c,
                &f.regular,
                &r.detail,
                Rect::new(g.row.x + 30.0, g.row.y + 42.0, g.row.w - 40.0, 32.0),
                11.0,
                Justify::Left,
                p.text_dim,
            );
        }
        let flat = |rc: Rect, on: bool, enabled: bool| IconButtonState {
            on,
            enabled,
            flat: true,
            hover: point_hovers(hover_pos, rc, enabled),
            ..Default::default()
        };
        draw_icon_button(c, p, g.power, Glyph::Power, flat(g.power, r.power, true));
        draw_icon_button(
            c,
            p,
            g.bypass,
            Glyph::Bypass,
            flat(g.bypass, r.bypassed, true),
        );
        draw_icon_button(c, p, g.up, Glyph::Up, flat(g.up, false, r.can_up));
        draw_icon_button(c, p, g.down, Glyph::Down, flat(g.down, false, r.can_down));
        draw_icon_button(c, p, g.remove, Glyph::Close, flat(g.remove, false, true));
        for (rc, label) in [
            (g.expand, if r.expanded { "-" } else { "+" }),
            (g.edit, "Edit"),
        ] {
            c.stroke_rounded_rect(rc, radius::for_rect(rc), 1.0, p.border);
            if point_hovers(hover_pos, rc, true) {
                c.fill_rounded_rect(
                    rc.inflate(-1.0),
                    radius::for_rect(rc),
                    p.text.with_alpha_f(0.07),
                );
            }
            draw_text(c, &f.regular, label, rc, 12.0, Justify::Centre, p.text);
        }
    }
    c.restore();
}
