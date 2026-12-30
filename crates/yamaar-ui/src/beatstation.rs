//! Beat Station tab of the lower zone (original `ChannelRackView`): pattern picker bar, channel rows with volume / pan
//! knobs, M / S and routing button, the step grid and the velocity lane. Layout constants from `ChannelRackView.h`
//! (picker 36, row 28, lane 56, controls 304, cell 28).
//! Several pattern chips, 16 / 32 / 64 steps with horizontal scrolling, play head and selected step are drawn; the
//! geometry helpers at the bottom are shared with `app/rack_ui.rs` for hit testing. Editing (steps, velocity, channels,
//! their output Insert) goes through `app/rack_ui.rs` and `app/rack_typed.rs` as typed commands.

use crate::controls::{draw_mini_knob, draw_text_button};
use crate::glyphs::{draw_icon_button, point_hovers, Glyph, IconButtonState};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Color, Rect};

pub const PICKER_H: f32 = 36.0;
pub const ROW_H: f32 = 28.0;
pub const LANE_H: f32 = 56.0;
pub const CONTROLS_W: f32 = 304.0;
pub const CELL_W: f32 = 28.0;

#[derive(Clone, Debug)]
pub struct RackChannel {
    pub name: String,
    pub colour: Color,
    /// Per step: (on, velocity 1..127).
    pub steps: Vec<(bool, i32)>,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub route: String,
    /// The Mixer Insert the channel plays into (0 = none) and the text being typed into its selector.
    pub insert: i64,
    pub insert_editing: Option<String>,
    /// (start beat, length in beats, pitch, velocity 0..1) of the notes this channel plays in the pattern (measured from the
    /// pattern's start). Not empty: the row shows them as a compact piano-roll preview instead of the steps.
    pub notes: Vec<(f64, f64, i32, f32)>,
}

#[derive(Clone, Debug)]
pub struct BeatStationState {
    pub pattern_name: String,
    pub pattern_colour: Color,
    pub steps: usize,
    pub channels: Vec<RackChannel>,
    pub selected: usize,
    /// All pattern chips (name, colour); empty = only the one named by `pattern_name`.
    pub patterns: Vec<(String, Color)>,
    pub selected_pattern: usize,
    pub selected_step: Option<usize>,
    pub play_step: Option<usize>,
    /// The transport loops the selected pattern alone (the PAT button is lit).
    pub loop_pattern: bool,
    /// First visible step column.
    pub scroll_step: usize,
    /// Every row has the Mixer Insert selector left of the volume knob.
    pub insert_slot: bool,
    /// Pixels the channel rows are scrolled up by (0 = the first row at the top); see `max_scroll_y`.
    pub scroll_y: f32,
    /// Index of the first pattern chip shown in the picker strip; chips left of it are scrolled out.
    pub chip_scroll: usize,
}

pub fn draw_beat_station(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &BeatStationState,
) {
    draw_beat_station_ex(c, p, f, area, st, None);
}

/// `draw_beat_station` with the pointer's window-space position, for hover feedback on the picker's buttons, the
/// channel rows' M / S / routing controls and the add-channel button.
pub fn draw_beat_station_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &BeatStationState,
    hover_pos: Option<(f32, f32)>,
) {
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, 0.0, area.w, area.h));
    let (w, h) = (area.w, area.h);
    // the canvas is translated by `area`'s origin above, so the hover test needs the same point in that local space
    let local_hover = hover_pos.map(|(x, y)| (x - area.x, y - area.y));
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.panel);
    draw_picker(c, p, f, w, st, local_hover);
    // grid + rows: scrolled vertically inside the band between the picker and the velocity lane
    let rows_h = st.channels.len() as f32 * ROW_H;
    let band = rows_band(h);
    let sy = st.scroll_y.clamp(0.0, max_scroll_y(st.channels.len(), h));
    c.save();
    c.clip_rect(band);
    c.fill_rect(
        Rect::new(CONTROLS_W, PICKER_H, w - CONTROLS_W, rows_h),
        p.panel_sunken,
    );
    c.translate(0.0, -sy);
    // a further translate by the scroll offset above: convert once more into this inner space
    let scrolled_hover = local_hover.map(|(x, y)| (x, y + sy));
    // only the rows that intersect the band are drawn (a long rack costs the same as a short one)
    let first = (sy / ROW_H).floor() as usize;
    let last = (((sy + band.h) / ROW_H).ceil() as usize + 1).min(st.channels.len());
    for i in first..last {
        let ch = &st.channels[i];
        let y = PICKER_H + i as f32 * ROW_H;
        draw_row(
            c,
            p,
            f,
            y,
            ch,
            i == st.selected,
            st.insert_slot,
            scrolled_hover,
        );
        draw_steps(c, p, y, w, ch, st, i == st.selected);
        c.fill_rect(
            Rect::new(CONTROLS_W, y + ROW_H - 1.0, w - CONTROLS_W, 1.0),
            p.border.with_alpha_f(0.6),
        );
    }
    // add-channel button (scrolls with the rows, after the last one)
    let add_r = add_channel_btn(st.channels.len());
    draw_icon_button(
        c,
        p,
        add_r,
        Glyph::Plus,
        IconButtonState {
            enabled: true,
            flat: true,
            hover: point_hovers(scrolled_hover, add_r, true),
            ..Default::default()
        },
    );
    c.restore();
    // scroll bar: only when the rows do not all fit
    let max = max_scroll_y(st.channels.len(), h);
    if max > 0.0 {
        let track = Rect::new(w - 6.0, band.y, 5.0, band.h);
        c.fill_rounded_rect(track, 2.5, p.panel_sunken);
        let content = band.h + max;
        let th = (band.h * band.h / content).max(16.0).min(band.h);
        let ty = band.y + (band.h - th) * (sy / max);
        c.fill_rounded_rect(Rect::new(track.x, ty, track.w, th), 2.5, p.text_dim);
    }
    draw_lane(c, p, f, Rect::new(0.0, h - LANE_H, w, LANE_H), st);
    c.restore();
}

fn draw_picker(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    w: f32,
    st: &BeatStationState,
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rect(Rect::new(0.0, 0.0, w, PICKER_H), p.panel);
    c.fill_rect(Rect::new(0.0, PICKER_H - 1.0, w, 1.0), p.line());
    draw_text(
        c,
        &f.bold,
        "PATTERN",
        Rect::new(8.0, 0.0, 56.0, PICKER_H),
        10.5,
        Justify::Left,
        p.text_dim,
    );
    // arrows (disabled: one pattern)
    let dim = if st.patterns.len() > 1 {
        p.text_dim
    } else {
        p.text_dim.with_alpha_f(0.5)
    };
    for (cx, dir) in [(75.0f32, -1.0f32), (726.0, 1.0)] {
        let cy = PICKER_H * 0.5 - 1.0;
        c.draw_line(
            yamaar_gfx::Point::new(cx + 2.0 * -dir, cy - 3.5),
            yamaar_gfx::Point::new(cx + 2.0 * dir, cy),
            1.6,
            dim,
        );
        c.draw_line(
            yamaar_gfx::Point::new(cx + 2.0 * dir, cy),
            yamaar_gfx::Point::new(cx + 2.0 * -dir, cy + 3.5),
            1.6,
            dim,
        );
    }
    // chip area
    let chip_area = Rect::new(90.0, 5.0, 621.0, 26.0);
    c.fill_rounded_rect(chip_area, radius::for_rect(chip_area), p.panel_sunken);
    if st.patterns.len() <= 1 {
        let cw = (f
            .bold
            .text_width(&format!("{}  x00", st.pattern_name), 12.4)
            + 20.0)
            .clamp(64.0, 150.0);
        let chip = Rect::new(chip_area.x + 3.0, chip_area.y + 3.0, cw, chip_area.h - 6.0);
        draw_chip(
            c,
            p,
            f,
            chip,
            &st.pattern_name,
            st.pattern_colour,
            true,
            point_hovers(hover_pos, chip, true),
        );
    } else {
        c.save();
        c.clip_rect(chip_area);
        let names: Vec<String> = st.patterns.iter().map(|x| x.0.clone()).collect();
        for (i, r) in chip_rects_from(&names, st.chip_scroll)
            .into_iter()
            .enumerate()
        {
            if r.x + r.w < chip_area.x || r.x > chip_area.x + chip_area.w {
                continue;
            }
            draw_chip(
                c,
                p,
                f,
                r,
                &st.patterns[i].0,
                st.patterns[i].1,
                i == st.selected_pattern,
                point_hovers(hover_pos, r, true),
            );
        }
        c.restore();
        // chips hidden to the left / right of the strip: a small marker on the edge
        let rects = chip_rects_from(&names, st.chip_scroll);
        let hidden_right = rects
            .last()
            .is_some_and(|r| r.x + r.w > chip_area.x + chip_area.w);
        if st.chip_scroll > 0 {
            c.fill_rect(
                Rect::new(chip_area.x, chip_area.y + 4.0, 2.0, chip_area.h - 8.0),
                p.accent,
            );
        }
        if hidden_right {
            c.fill_rect(
                Rect::new(
                    chip_area.x + chip_area.w - 2.0,
                    chip_area.y + 4.0,
                    2.0,
                    chip_area.h - 8.0,
                ),
                p.accent,
            );
        }
    }
    // right-hand controls
    draw_text_button(
        c,
        p,
        f,
        PAT_BTN,
        "PAT",
        st.loop_pattern,
        p.accent,
        point_hovers(hover_pos, PAT_BTN, true),
        false,
        true,
    );
    let play_r = Rect::new(795.0, 5.0, 74.0, 26.0);
    draw_text_button(
        c,
        p,
        f,
        play_r,
        "Play",
        true,
        p.accent,
        point_hovers(hover_pos, play_r, false),
        false,
        false,
    );
    for (x, g) in [
        (875.0, Glyph::Plus),
        (901.0, Glyph::Duplicate),
        (927.0, Glyph::Pencil),
        (953.0, Glyph::Trash),
    ] {
        let r = Rect::new(x, 5.0, 26.0, 26.0);
        draw_icon_button(
            c,
            p,
            r,
            g,
            IconButtonState {
                enabled: true,
                flat: true,
                hover: point_hovers(hover_pos, r, true),
                ..Default::default()
            },
        );
    }
    for (x, t, on) in [
        (987.0, "16", st.steps == 16),
        (1017.0, "32", st.steps == 32),
        (1047.0, "64", st.steps == 64),
    ] {
        let r = Rect::new(x, 5.0, 30.0, 26.0);
        draw_text_button(
            c,
            p,
            f,
            r,
            t,
            on,
            p.accent,
            point_hovers(hover_pos, r, true),
            false,
            true,
        );
    }
    let place_r = Rect::new(1085.0, 5.0, 64.0, 26.0);
    draw_text_button(
        c,
        p,
        f,
        place_r,
        "Place",
        true,
        p.accent,
        point_hovers(hover_pos, place_r, true),
        false,
        true,
    );
}

/// Pattern chip. The original (`ChannelRackView.cpp`'s `Picker::paint`) hand-tracks `hoverChip` itself (`mouseMove` /
/// `mouseExit`) and brightens a non-selected chip's fill on hover (`pal.hover`, in place of the neutral
/// `pal.panelRaised` it otherwise uses). This port tints every chip with its own pattern colour rather than a neutral
/// fill, so the matching feedback here is a brighter version of that same tint rather than a generic hover colour.
fn draw_chip(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    chip: Rect,
    name: &str,
    colour: Color,
    selected: bool,
    hover: bool,
) {
    let fill = if selected {
        colour
    } else {
        p.surface()
            .interpolated_with(colour, if hover { 0.42 } else { 0.28 })
    };
    c.fill_rounded_rect(chip, radius::for_rect(chip), fill);
    if selected {
        c.stroke_rounded_rect(chip, radius::for_rect(chip), 1.5, p.text);
    }
    draw_text(
        c,
        &f.bold,
        name,
        Rect::new(chip.x + 8.0, chip.y, chip.w - 16.0, chip.h),
        11.5,
        Justify::Centre,
        if selected {
            Color::BLACK.with_alpha_f(0.85)
        } else {
            p.text
        },
    );
}

fn draw_row(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    y: f32,
    ch: &RackChannel,
    selected: bool,
    insert_slot: bool,
    hover_pos: Option<(f32, f32)>,
) {
    let row = Rect::new(0.0, y, CONTROLS_W, ROW_H);
    c.fill_rect(row, if selected { p.panel_raised } else { p.panel });
    c.fill_rect(Rect::new(0.0, y + 2.0, 4.0, ROW_H - 4.0), ch.colour);
    draw_text(
        c,
        &f.bold,
        &ch.name,
        Rect::new(
            8.0,
            y + 2.0,
            if insert_slot { 120.0 - INSERT_W } else { 120.0 },
            14.0,
        ),
        13.0,
        Justify::Left,
        p.text,
    );
    c.fill_rect(Rect::new(0.0, y + ROW_H - 1.0, CONTROLS_W, 1.0), p.line());
    draw_mini_knob(
        c,
        p,
        Rect::new(132.0, y + 3.0, 22.0, 22.0),
        ch.volume,
        false,
        true,
    );
    draw_mini_knob(
        c,
        p,
        Rect::new(157.0, y + 3.0, 22.0, 22.0),
        (ch.pan + 1.0) * 0.5,
        true,
        true,
    );
    let mute_r = Rect::new(186.0, y + 4.0, 20.0, 20.0);
    draw_text_button(
        c,
        p,
        f,
        mute_r,
        "M",
        ch.mute,
        p.warn,
        point_hovers(hover_pos, mute_r, true),
        false,
        true,
    );
    let solo_r = Rect::new(208.0, y + 4.0, 20.0, 20.0);
    draw_text_button(
        c,
        p,
        f,
        solo_r,
        "S",
        ch.solo,
        p.cyan(),
        point_hovers(hover_pos, solo_r, true),
        false,
        true,
    );
    if insert_slot {
        crate::insert_selector::draw_selector(
            c,
            p,
            f,
            Rect::new(130.0 - INSERT_W - 2.0, y + 4.0, INSERT_W, 20.0),
            ch.insert,
            ch.insert_editing.as_deref(),
            true,
        );
    }
    let route_r = Rect::new(234.0, y + 4.0, 64.0, 20.0);
    draw_text_button(
        c,
        p,
        f,
        route_r,
        &ch.route,
        false,
        p.accent,
        point_hovers(hover_pos, route_r, true),
        false,
        true,
    );
    if selected {
        c.stroke_rounded_rect(
            Rect::new(4.0, y, CONTROLS_W - 4.0, ROW_H),
            0.0,
            1.0,
            p.accent,
        );
    }
}

fn draw_steps(
    c: &mut Canvas,
    p: &Palette,
    y: f32,
    w: f32,
    ch: &RackChannel,
    st: &BeatStationState,
    selected: bool,
) {
    let vis = visible_steps(w);
    if !ch.notes.is_empty() {
        draw_notes_row(c, p, y, w, ch, st, selected);
        return;
    }
    for k in st.scroll_step..(st.scroll_step + vis).min(st.steps) {
        let x = CONTROLS_W + (k - st.scroll_step) as f32 * CELL_W;
        let cell = Rect::new(x + 2.0, y + 4.0, CELL_W - 4.0, ROW_H - 8.0);
        let (on, vel) = ch.steps.get(k).copied().unwrap_or((false, 100));
        if on {
            let v = vel as f32 / 127.0;
            let a = if ch.mute { 0.2 } else { 0.45 + 0.55 * v };
            c.fill_rounded_rect(cell, radius::for_rect(cell), ch.colour.with_alpha_f(a));
            let bh = (cell.h - 6.0) * v;
            c.fill_rect(
                Rect::new(cell.x + 3.0, cell.y + cell.h - 3.0 - bh, 2.0, bh),
                Color::WHITE.with_alpha_f(0.35),
            );
        } else {
            c.fill_rounded_rect(
                cell,
                radius::for_rect(cell),
                if (k / 4) % 2 == 0 {
                    p.panel_raised
                } else {
                    p.surface().interpolated_with(p.panel, 0.45)
                },
            );
        }
        if st.play_step == Some(k) {
            c.stroke_rounded_rect(cell, radius::for_rect(cell), 1.5, p.cyan());
        }
        if selected && st.selected_step == Some(k) {
            c.stroke_rounded_rect(cell.inflate(1.0), radius::for_rect(cell), 1.0, p.text);
        }
    }
}

/// A channel that plays notes: a compact piano-roll preview (time along the steps, pitch up the row) in place of the steps
/// (the original's `paintNotesRow`).
fn draw_notes_row(
    c: &mut Canvas,
    p: &Palette,
    y: f32,
    w: f32,
    ch: &RackChannel,
    st: &BeatStationState,
    selected: bool,
) {
    let area = Rect::new(CONTROLS_W, y + 2.0, (w - CONTROLS_W).max(0.0), ROW_H - 4.0);
    c.fill_rounded_rect(area, radius::for_rect(area), p.panel);
    let first = st.scroll_step;
    for step in (first..st.steps).step_by(4) {
        let x = area.x + ((step - first) as f32) * CELL_W;
        if x > area.right() {
            break;
        }
        let a = if step % 16 == 0 { 0.7 } else { 0.3 };
        c.fill_rect(Rect::new(x, area.y, 1.0, area.h), p.border.with_alpha_f(a));
    }
    let lo = ch.notes.iter().map(|n| n.2).min().unwrap_or(0);
    let hi = ch.notes.iter().map(|n| n.2).max().unwrap_or(0);
    let range = (hi - lo + 1).max(1) as f32;
    let lane = (area.h - 4.0) / range;
    let note_h = lane.clamp(2.0, 6.0);
    c.save();
    c.clip_rect(area);
    for &(start, len, pitch, vel) in &ch.notes {
        let x = area.x + (start / 0.25 - first as f64) as f32 * CELL_W;
        let nw = ((len / 0.25) as f32 * CELL_W - 1.0).max(2.0);
        if x + nw < area.x || x > area.right() {
            continue;
        }
        let ny = area.y + 2.0 + (hi - pitch) as f32 * lane + (lane - note_h) * 0.5;
        let a = if ch.mute { 0.3 } else { 0.45 + 0.55 * vel };
        c.fill_rounded_rect(Rect::new(x, ny, nw, note_h), 1.5, ch.colour.with_alpha_f(a));
    }
    c.restore();
    if selected {
        c.stroke_rounded_rect(area, radius::for_rect(area), 1.0, p.text.with_alpha_f(0.25));
    }
}

fn draw_lane(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, st: &BeatStationState) {
    c.save();
    c.translate(r.x, r.y);
    c.fill_rect(Rect::new(0.0, 0.0, r.w, r.h), p.panel);
    c.fill_rect(Rect::new(0.0, 0.0, r.w, 1.0), p.line());
    draw_text(
        c,
        &f.bold,
        "VELOCITY",
        Rect::new(10.0, 6.0, 120.0, 14.0),
        10.5,
        Justify::Left,
        p.text_dim,
    );
    let Some(ch) = st
        .channels
        .get(st.selected.min(st.channels.len().saturating_sub(1)))
    else {
        c.restore();
        return;
    };
    draw_text(
        c,
        &f.regular,
        &ch.name,
        Rect::new(10.0, 22.0, CONTROLS_W - 16.0, 16.0),
        11.5,
        Justify::Left,
        p.text,
    );
    draw_text(
        c,
        &f.regular,
        "Drag the bars; Up / Down change the selected step",
        Rect::new(10.0, 38.0, CONTROLS_W - 16.0, 14.0),
        10.0,
        Justify::Left,
        p.text_dim,
    );
    let area = Rect::new(CONTROLS_W, 6.0, r.w - CONTROLS_W - 10.0, r.h - 12.0);
    c.fill_rect(area, p.panel_sunken);
    for k in st.scroll_step..(st.scroll_step + visible_steps(r.w)).min(st.steps) {
        let (on, vel) = ch.steps.get(k).copied().unwrap_or((false, 100));
        let hh = area.h * vel as f32 / 127.0;
        c.fill_rect(
            Rect::new(
                area.x + (k - st.scroll_step) as f32 * CELL_W + 3.0,
                area.y + area.h - hh,
                (CELL_W - 6.0).max(2.0),
                hh,
            ),
            if on {
                ch.colour
            } else {
                p.text_dim.with_alpha_f(0.35)
            },
        );
    }
    c.restore();
}

// ---- geometry shared with the input code (all relative to the Beat Station area) ----

/// Loops the selected pattern alone (Play / Pause then follow it).
pub const PAT_BTN: Rect = Rect {
    x: 744.0,
    y: 5.0,
    w: 45.0,
    h: 26.0,
};
pub const PLAY_BTN: Rect = Rect {
    x: 795.0,
    y: 5.0,
    w: 74.0,
    h: 26.0,
};
pub const ADD_PATTERN_BTN: Rect = Rect {
    x: 875.0,
    y: 5.0,
    w: 26.0,
    h: 26.0,
};
pub const DUP_PATTERN_BTN: Rect = Rect {
    x: 901.0,
    y: 5.0,
    w: 26.0,
    h: 26.0,
};
pub const RENAME_PATTERN_BTN: Rect = Rect {
    x: 927.0,
    y: 5.0,
    w: 26.0,
    h: 26.0,
};
pub const DELETE_PATTERN_BTN: Rect = Rect {
    x: 953.0,
    y: 5.0,
    w: 26.0,
    h: 26.0,
};
pub const PLACE_BTN: Rect = Rect {
    x: 1085.0,
    y: 5.0,
    w: 64.0,
    h: 26.0,
};
pub const PREV_PATTERN_BTN: Rect = Rect {
    x: 65.0,
    y: 5.0,
    w: 20.0,
    h: 26.0,
};
pub const NEXT_PATTERN_BTN: Rect = Rect {
    x: 716.0,
    y: 5.0,
    w: 20.0,
    h: 26.0,
};

pub fn step_buttons() -> [(usize, Rect); 3] {
    [
        (16, Rect::new(987.0, 5.0, 30.0, 26.0)),
        (32, Rect::new(1017.0, 5.0, 30.0, 26.0)),
        (64, Rect::new(1047.0, 5.0, 30.0, 26.0)),
    ]
}

/// Width of a pattern chip without a font (used when more than one chip is shown and for hit tests).
pub fn approx_chip_w(name: &str) -> f32 {
    (name.chars().count() as f32 * 7.0 + 44.0).clamp(64.0, 150.0)
}

/// The pattern strip's rectangle in picker coordinates.
pub const CHIP_AREA: Rect = Rect {
    x: 90.0,
    y: 5.0,
    w: 621.0,
    h: 26.0,
};
/// Pattern chips in picker coordinates, scrolled to the start.
pub fn chip_rects(names: &[String]) -> Vec<Rect> {
    chip_rects_from(names, 0)
}
/// Pattern chips with chip `first` at the strip's left edge (chips before it have negative x and are outside the strip).
pub fn chip_rects_from(names: &[String], first: usize) -> Vec<Rect> {
    let first = first.min(names.len().saturating_sub(1));
    let mut x = 93.0
        - names[..first]
            .iter()
            .map(|n| approx_chip_w(n) + 4.0)
            .sum::<f32>();
    names
        .iter()
        .map(|n| {
            let w = approx_chip_w(n);
            let r = Rect::new(x, 8.0, w, 20.0);
            x += w + 4.0;
            r
        })
        .collect()
}

pub fn row_y(i: usize) -> f32 {
    PICKER_H + i as f32 * ROW_H
}
pub fn volume_knob(i: usize) -> Rect {
    Rect::new(132.0, row_y(i) + 3.0, 22.0, 22.0)
}
pub fn pan_knob(i: usize) -> Rect {
    Rect::new(157.0, row_y(i) + 3.0, 22.0, 22.0)
}
pub fn mute_btn(i: usize) -> Rect {
    Rect::new(186.0, row_y(i) + 4.0, 20.0, 20.0)
}
pub fn solo_btn(i: usize) -> Rect {
    Rect::new(208.0, row_y(i) + 4.0, 20.0, 20.0)
}
pub fn route_btn(i: usize) -> Rect {
    Rect::new(234.0, row_y(i) + 4.0, 64.0, 20.0)
}
/// Width of the Insert selector of a row.
pub const INSERT_W: f32 = 34.0;
/// The Insert selector of row `i`, left of the volume knob.
pub fn insert_selector(i: usize) -> Rect {
    Rect::new(130.0 - INSERT_W - 2.0, row_y(i) + 4.0, INSERT_W, 20.0)
}
pub fn name_area(i: usize) -> Rect {
    Rect::new(0.0, row_y(i), 130.0, ROW_H)
}
pub fn add_channel_btn(rows: usize) -> Rect {
    Rect::new(8.0, PICKER_H + rows as f32 * ROW_H + 3.0, 22.0, 22.0)
}
/// Number of step columns that fit next to the controls.
pub fn visible_steps(w: f32) -> usize {
    (((w - CONTROLS_W) / CELL_W).floor() as usize).max(1)
}
/// Step under x (area coordinates), if any.
pub fn step_at(x: f32, scroll: usize, steps: usize, w: f32) -> Option<usize> {
    if x < CONTROLS_W {
        return None;
    }
    let k = scroll + ((x - CONTROLS_W) / CELL_W).floor() as usize;
    (k < steps && k < scroll + visible_steps(w)).then_some(k)
}
/// The velocity lane's bar area.
pub fn lane_area(w: f32, h: f32) -> Rect {
    Rect::new(
        CONTROLS_W,
        h - LANE_H + 6.0,
        w - CONTROLS_W - 10.0,
        LANE_H - 12.0,
    )
}
/// Velocity 1..127 for a pointer y inside the lane.
pub fn lane_velocity(a: Rect, y: f32) -> i32 {
    (((a.y + a.h - y) / a.h) * 127.0).round().clamp(1.0, 127.0) as i32
}

/// The first chip index that keeps chip `sel` fully inside the strip, starting from `first`.
pub fn chip_first_showing(names: &[String], first: usize, sel: usize) -> usize {
    if names.is_empty() {
        return 0;
    }
    let sel = sel.min(names.len() - 1);
    let mut first = first.min(names.len() - 1);
    if sel < first {
        return sel;
    }
    let right = CHIP_AREA.x + CHIP_AREA.w - 3.0;
    while first < sel && {
        let r = chip_rects_from(names, first)[sel];
        r.x + r.w > right
    } {
        first += 1;
    }
    first
}
/// The band the channel rows scroll in: below the picker, above the velocity lane.
pub fn rows_band(h: f32) -> Rect {
    Rect::new(0.0, PICKER_H, 100_000.0, (h - LANE_H - PICKER_H).max(0.0))
}
/// How far the rows can scroll (px): all rows plus the add-channel button against the band's height.
pub fn max_scroll_y(channels: usize, h: f32) -> f32 {
    let content = channels as f32 * ROW_H + 28.0;
    (content - rows_band(h).h).max(0.0)
}
/// Scroll offset that brings row `i` fully into view, starting from `cur`.
pub fn scroll_to_row(cur: f32, i: usize, channels: usize, h: f32) -> f32 {
    let band_h = rows_band(h).h;
    let top = i as f32 * ROW_H;
    let mut s = cur;
    if top < s {
        s = top;
    } else if top + ROW_H > s + band_h {
        s = top + ROW_H - band_h;
    }
    s.clamp(0.0, max_scroll_y(channels, h))
}
