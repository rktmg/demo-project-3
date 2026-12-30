//! Coloured editor-bar buttons (the original's text-only IconButton with a tint): Mixer, Device, MIDI Editor,
//! Plugins, Audio Editor, Beat Station. STATUS: painter + the six buttons at the original x positions; the rest of the toolbar
//! is `toolbar.rs` and the clicks are handled in `app/`.

use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{self, Depth, Style, Surface};
use crate::palette::{radius, type_scale, Palette, ThemeState};
use yamaar_gfx::{Canvas, Color, Rect};

pub const EDITOR_TABS: [(&str, usize, f32, f32); 6] = [
    ("Mixer", 0, 831.0, 52.0),
    ("Device", 2, 885.0, 56.0),
    ("MIDI Editor", 1, 943.0, 80.0),
    ("Plugins", 2, 1025.0, 60.0),
    ("Audio Editor", 3, 1087.0, 88.0),
    ("Beat Station", 4, 1177.0, 92.0),
];

/// One button of the editor bar: the shared surface, `accent` when on.
pub fn draw_tint_button(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    accent: Color,
    on: bool,
    hover: bool,
    down: bool,
) {
    let side = b.w.min(b.h);
    material::draw_surface(
        c,
        p,
        b,
        Style {
            selected: on,
            enabled: true,
        },
        Depth::for_size(side),
        Surface {
            hover,
            pressed: down,
            flat: false,
            hue: Some(accent),
            corner: None,
        },
    );
    let fg = if on {
        p.readable(accent)
    } else if hover || down {
        p.text
    } else {
        p.text_soft()
    };
    let area = Rect::new(
        b.x + 1.0,
        b.y + 1.0 + if down { 1.0 } else { 0.0 },
        b.w - 2.0,
        b.h - 2.0,
    );
    draw_text(
        c,
        &f.bold,
        label,
        area,
        type_scale::BODY,
        Justify::Centre,
        fg,
    );
}

/// All six editor-bar buttons at their design positions (the 1480 px layout); `selected` is the open page (index into
/// `EDITOR_TABS`). The toolbar uses `draw_editor_tabs` with the room-dependent slots instead.
pub fn draw_editor_bar(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    y: f32,
    selected: Option<usize>,
) {
    let all: [Option<(f32, f32)>; 6] =
        std::array::from_fn(|i| Some((EDITOR_TABS[i].2, EDITOR_TABS[i].3)));
    draw_editor_tabs(c, p, t, f, y, selected, &all, None);
}

/// The editor-bar tabs drawn at the given slots (`toolbar::editor_slots`): a hidden tab (`None`) is not drawn.
/// `hover_pos` is `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window).
pub fn draw_editor_tabs(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    y: f32,
    selected: Option<usize>,
    slots: &[Option<(f32, f32)>; 6],
    hover_pos: Option<(f32, f32)>,
) {
    for (i, (label, _, _, _)) in EDITOR_TABS.iter().enumerate() {
        let Some((x, w)) = slots[i] else { continue };
        let r = Rect::new(x, y, w, 28.0);
        draw_tint_button(
            c,
            p,
            f,
            r,
            label,
            t.palette().accent,
            selected == Some(i),
            point_hovers(hover_pos, r, true),
            false,
        );
    }
}

/// The lower zone's tab strip entries: label, editor hue index, x, width (1480 px layout, y 556, 30 px high).
pub const LOWER_TABS: [(&str, usize, f32, f32); 6] = [
    ("Mixer", 0, 325.0, 90.0),
    ("Device", 2, 415.0, 80.0),
    ("MIDI Editor", 1, 495.0, 104.0),
    ("Plugins", 2, 599.0, 90.0),
    ("Audio Editor", 3, 689.0, 112.0),
    ("Beat Station", 4, 801.0, 112.0),
];

/// The lower strip's units in their Studio (fixed) order: the Mixer unit (the Mixer with the Device tab after it),
/// then MIDI Editor, Plugins, Audio Editor and Beat Station.
pub const LOWER_UNITS: [usize; 5] = [0, 2, 3, 4, 5];

/// The Device tab's `LOWER_TABS` index. It rides with the Mixer unit and is a plain click target: JUCE's
/// `LowerZone::tabIndexOf` returns -1 for the Device button, so it takes no part in tab ordering.
pub const DEVICE_TAB: usize = 1;

/// Design x where the lower strip's first unit starts (`LOWER_TABS` is laid out from here).
pub const LOWER_BASE_X: f32 = 325.0;

/// Width of a unit: the Mixer unit carries the Device tab after it (JUCE `tabWidth` plus the Device button).
pub fn lower_unit_width(unit: usize) -> f32 {
    LOWER_TABS[unit].3 + if unit == 0 { LOWER_TABS[1].3 } else { 0.0 }
}

/// Design x of every lower tab (per `LOWER_TABS` index), unit by unit from `LOWER_BASE_X`. The Device tab always sits right
/// after the Mixer.
pub fn lower_xs() -> [f32; 6] {
    let mut xs = [0.0_f32; 6];
    let mut x = LOWER_BASE_X;
    for unit in LOWER_UNITS {
        xs[unit] = x;
        if unit == 0 {
            xs[1] = x + LOWER_TABS[0].3;
        }
        x += lower_unit_width(unit);
    }
    xs
}

/// One boxed lower-zone tab: a raised surface (area reduced 2 x 3) with the label in the editor hue.
pub fn draw_boxed_tab(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    label: &str,
    accent: Color,
    on: bool,
    hover: bool,
    down: bool,
) {
    let area = Rect::new(b.x + 2.0, b.y + 3.0, b.w - 4.0, b.h - 6.0);
    material::draw_surface(
        c,
        p,
        area,
        Style {
            selected: on,
            enabled: true,
        },
        Depth::for_size(area.w.min(area.h)),
        Surface {
            hover,
            pressed: down,
            flat: false,
            hue: Some(accent),
            corner: None,
        },
    );
    let fg = if on || hover || down {
        p.text
    } else {
        p.text_soft()
    };
    let t = Rect::new(
        area.x,
        area.y + if down { 1.0 } else { 0.0 },
        area.w,
        area.h,
    );
    draw_text(c, &f.bold, label, t, 12.5, Justify::Centre, fg);
}

/// The tab strip in its Studio (fixed) order: raised background, bottom border, the six boxed tabs. `y` is the strip's
/// top. Production drawing calls `draw_tab_bar_at` with the live order; this wrapper stays for `tests/tabbar.rs` and
/// the `tabbar_probe` example, which draw the fixed strip.
pub fn draw_tab_bar(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    y: f32,
    width: f32,
    selected: Option<usize>,
) {
    let xs = lower_xs();
    draw_tab_bar_at(c, p, t, f, y, width, selected, &xs, None);
}

/// The lower strip at the given design xs (`lower_xs`).
/// `hover_pos` is in the same (possibly horizontally scrolled) coordinate space as `xs` and the canvas `c` is
/// currently drawing in - the caller translates both together (see `studio::draw::draw_lower_zone`), so a tab's
/// hover state is tested against exactly the rect it is painted with, scrolled or not.
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_bar_at(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    y: f32,
    width: f32,
    selected: Option<usize>,
    xs: &[f32; 6],
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rect(Rect::new(0.0, y, width, 30.0), p.panel);
    c.fill_rect(Rect::new(0.0, y + 29.0, width, 1.0), p.line());
    for (i, (label, _, _, w)) in LOWER_TABS.into_iter().enumerate() {
        let r = Rect::new(xs[i], y, w, 30.0);
        draw_boxed_tab(
            c,
            p,
            f,
            r,
            label,
            t.palette().accent,
            selected == Some(i),
            crate::glyphs::point_hovers(hover_pos, r, true),
            false,
        );
    }
}

/// The lower zone's right-hand controls (original `LowerZone`): Full / Detach icon buttons and the "Hide" panel toggle.
/// `x0` is the window x of the zone's left edge is irrelevant: positions are the original's at 1480 px width.
/// The hit rectangles of the lower zone's controls, from the tab strip's top `y` and the window's right edge `right`:
/// `(full, detach, hide)`. Drawing and clicks both use this, so they cannot disagree.
pub fn zone_control_rects(y: f32, right: f32) -> (Rect, Rect, Rect) {
    let hide = Rect::new(right - 68.0, y + 4.0, 62.0, 22.0);
    let detach = Rect::new(hide.x - 4.0 - 24.0, y + 4.0, 24.0, 22.0);
    let full = Rect::new(detach.x - 2.0 - 24.0, y + 4.0, 24.0, 22.0);
    (full, detach, hide)
}

pub fn draw_zone_controls(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    y: f32,
    right: f32,
    shown: bool,
) {
    draw_zone_controls_ex(c, p, f, y, right, shown, false, None);
}

/// The lower zone's controls. `floating`: the editor is in its own window, so the Detach control reads Dock.
/// `hover_pos` is `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window). The
/// Hide / Show control is hand-drawn rather than a standard icon button and has no confirmed JUCE hover treatment,
/// so it is left as it was; Full and Detach / Dock use the ordinary icon-button hover path.
pub fn draw_zone_controls_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    y: f32,
    right: f32,
    shown: bool,
    floating: bool,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::glyphs::{draw_icon_button, point_hovers, Glyph, IconButtonState};
    let st = IconButtonState {
        enabled: true,
        flat: true,
        ..Default::default()
    };
    let (full, detach, hide) = zone_control_rects(y, right);
    draw_icon_button(
        c,
        p,
        full,
        Glyph::Full,
        IconButtonState {
            hover: point_hovers(hover_pos, full, st.enabled),
            ..st
        },
    );
    draw_icon_button(
        c,
        p,
        detach,
        if floating { Glyph::Dock } else { Glyph::Detach },
        IconButtonState {
            hover: point_hovers(hover_pos, detach, st.enabled),
            ..st
        },
    );
    // PanelToggleButton
    let r = hide.inflate(-0.5);
    c.fill_rounded_rect(
        r,
        radius::SMALL,
        if shown {
            p.surface()
        } else {
            p.accent.with_alpha_f(0.22)
        },
    );
    c.stroke_rounded_rect_on_edge(
        hide,
        radius::SMALL,
        1.0,
        if shown { p.line() } else { p.accent },
    );
    let (cx, cy) = (r.x + 13.0, r.y + r.h * 0.5);
    let col = if shown { p.text_dim } else { p.accent_text() };
    let tri: [(f32, f32); 3] = if shown {
        [(cx - 4.5, cy - 2.5), (cx + 4.5, cy - 2.5), (cx, cy + 3.0)]
    } else {
        [(cx - 4.5, cy + 2.5), (cx + 4.5, cy + 2.5), (cx, cy - 3.0)]
    };
    c.fill_polygon(&tri, col);
    draw_text(
        c,
        &f.bold,
        if shown { "Hide" } else { "Show" },
        Rect::new(r.x + 22.0, r.y, r.w - 26.0, r.h),
        11.5,
        Justify::Left,
        if shown { p.text_dim } else { p.text },
    );
}

#[cfg(test)]
mod lower_strip_tests {
    use super::*;

    #[test]
    fn the_studio_order_lays_the_lower_strip_out_exactly_as_before() {
        let xs = lower_xs();
        for (i, (_, _, x, _)) in LOWER_TABS.iter().enumerate() {
            assert_eq!(xs[i], *x, "tab {i}");
        }
    }

    #[test]
    fn the_device_tab_always_follows_the_mixer() {
        let xs = lower_xs();
        assert_eq!(xs[1], xs[0] + LOWER_TABS[0].3);
    }
}
