//! Interface: the themes as small pictures of themselves, custom colours, saved themes, the size and the language of the
//! interface, and what is open at the start.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, GAP, PAD, R_CARD, R_CONTROL, STRIP, T_BODY, T_SMALL};
use super::surface::{body_top, cell, column};
use super::*;
use crate::lcd::Justify;
use crate::palette::{
    color_to_hsv, colour_text, hsv_to_color, preset_palette, radius, PRESET_COUNT, PRESET_NAMES,
};
use yamaar_gfx::{LinearGradient, Point, Rect};

const THEMES_H: f32 = STRIP + 134.0;
const COLOURS_H: f32 = 236.0;

fn halves() -> (f32, f32, f32) {
    let (x, w) = column();
    let half = (w - GAP) * 0.5;
    (x, x + half + GAP, half)
}
fn themes_card() -> Rect {
    let (x, w) = column();
    Rect::new(x, body_top(), w, THEMES_H)
}
fn colours_card() -> Rect {
    let (x, _, w) = halves();
    Rect::new(x, themes_card().bottom() + GAP, w, COLOURS_H)
}
fn options_card() -> Rect {
    let (_, x, w) = halves();
    Rect::new(x, themes_card().bottom() + GAP, w, COLOURS_H)
}
fn saved_card(st: &DashboardState) -> Rect {
    let (x, w) = column();
    let rows = st.theme_names.len().max(1).div_ceil(5) as f32;
    Rect::new(
        x,
        colours_card().bottom() + GAP,
        w,
        STRIP + 78.0 + rows * 36.0,
    )
}

/// Whether the built-in theme `i` is the one in use; none is while a saved theme is.
fn is_active(st: &DashboardState, i: usize) -> bool {
    st.theme_active.is_none() && i == st.theme_preset
}

/// The tile of theme `i`.
pub fn theme_button(i: usize) -> Rect {
    let r = themes_card();
    cell(
        (r.x + PAD, r.w - 2.0 * PAD),
        PRESET_COUNT,
        GAP,
        r.y + STRIP + 12.0,
        110.0,
        i,
    )
}

fn colour_button(i: usize) -> Rect {
    let r = colours_card();
    let w = (r.w - 2.0 * PAD - 16.0) / 3.0;
    Rect::new(
        r.x + PAD + i as f32 * (w + 8.0),
        r.y + STRIP + 10.0,
        w,
        28.0,
    )
}
pub fn theme_bg_button() -> Rect {
    colour_button(0)
}
pub fn theme_accent_button() -> Rect {
    colour_button(1)
}
pub fn theme_reset_button() -> Rect {
    colour_button(2)
}
/// The picker: the saturation (x) and value (y) square, the hue strip and the hex field.
pub fn picker_sv() -> Rect {
    let r = colours_card();
    Rect::new(r.x + PAD, r.y + STRIP + 48.0, r.w - 2.0 * PAD, 78.0)
}
pub fn picker_hue() -> Rect {
    let r = picker_sv();
    Rect::new(r.x, r.bottom() + 9.0, r.w, 16.0)
}
/// Eight digits, `AARRGGBB` (`palette::colour_text`'s format).
pub fn picker_hex_field() -> Rect {
    let r = picker_hue();
    Rect::new(r.x, r.bottom() + 9.0, 150.0, 30.0)
}

/// The line of the interface size in its panel; the language is under it.
const SIZE_Y: f32 = STRIP + 132.0;

fn option_row(i: usize) -> Rect {
    let r = options_card();
    Rect::new(
        r.x + PAD - 2.0,
        r.y + STRIP + 6.0 + i as f32 * 30.0,
        r.w - 2.0 * PAD,
        28.0,
    )
}
pub fn tooltips_switch() -> Rect {
    option_row(0)
}
pub fn editor_start_switch() -> Rect {
    option_row(1)
}
fn browser_start_switch() -> Rect {
    option_row(2)
}
pub fn contrast_switch() -> Rect {
    option_row(3)
}

fn saved_row(i: usize) -> Rect {
    // name field, then five buttons
    const W: [f32; 6] = [0.27, 0.17, 0.14, 0.14, 0.14, 0.14];
    let c = colours_card();
    let (x, w) = column();
    let (x, w) = (x + PAD, w - 2.0 * PAD);
    let left: f32 = W[..i].iter().sum();
    Rect::new(
        x + w * left,
        c.bottom() + GAP + STRIP + 10.0,
        w * W[i] - 8.0,
        30.0,
    )
}
pub fn theme_name_field() -> Rect {
    saved_row(0)
}
pub fn theme_save_button() -> Rect {
    saved_row(1)
}
pub fn theme_import_button() -> Rect {
    saved_row(2)
}
pub fn theme_export_button() -> Rect {
    saved_row(3)
}
pub fn theme_apply_button() -> Rect {
    saved_row(4)
}
pub fn theme_delete_button() -> Rect {
    saved_row(5)
}
/// The button of saved theme `i`.
pub fn saved_theme_button(i: usize) -> Rect {
    let (x, w) = column();
    let y = theme_name_field().bottom() + 10.0;
    cell((x + PAD, w - 2.0 * PAD), 5, 8.0, y, 28.0, i)
}

pub(crate) fn controls(st: &DashboardState) -> Vec<Ctl> {
    use CtlLook as L;
    use DashAction as A;
    let mut v = Vec::new();
    for (i, name) in PRESET_NAMES.iter().enumerate() {
        v.push(Ctl::new(*name, A::SetTheme(i), theme_button(i), L::Own).on(is_active(st, i)));
    }
    let pick = st.theme_picker;
    v.push(
        Ctl::new(
            "Background",
            A::PickThemeColour(true),
            theme_bg_button(),
            L::Button,
        )
        .on(pick == Some(PickerTarget::Background)),
    );
    v.push(
        Ctl::new(
            "Accent",
            A::PickThemeColour(false),
            theme_accent_button(),
            L::Button,
        )
        .on(pick == Some(PickerTarget::Accent)),
    );
    v.push(Ctl::new(
        "Preset colours",
        A::ResetThemeColours,
        theme_reset_button(),
        L::Button,
    ));
    if pick.is_some() {
        v.push(
            Ctl::new(
                st.picker_hex.clone(),
                A::FocusPickerHex,
                picker_hex_field(),
                L::Own,
            )
            .on(st.picker_hex_focus),
        );
    }
    for (label, a, r, on) in [
        (
            "Show tooltips",
            A::ToggleTooltips,
            tooltips_switch(),
            st.tooltips,
        ),
        (
            "Editor panel open at start",
            A::ToggleEditorOnStart,
            editor_start_switch(),
            st.editor_on_start,
        ),
        (
            "Browser panel open at start",
            A::ToggleBrowserOnStart,
            browser_start_switch(),
            st.browser_open_on_start,
        ),
        (
            "High contrast: stronger text and borders",
            A::ToggleContrast,
            contrast_switch(),
            st.high_contrast,
        ),
    ] {
        v.push(Ctl::new(label, a, r, L::Toggle).on(on));
    }
    let o = options_card();
    let (x, y) = (o.right() - PAD, o.y + SIZE_Y);
    v.push(Ctl::new(
        "-",
        A::ZoomStep(-1),
        Rect::new(x - 266.0, y, 34.0, 28.0),
        L::Button,
    ));
    v.push(Ctl::new(
        "+",
        A::ZoomStep(1),
        Rect::new(x - 160.0, y, 34.0, 28.0),
        L::Button,
    ));
    v.push(
        Ctl::new(
            "Automatic",
            A::ZoomAutomatic(!st.zoom_automatic),
            Rect::new(x - 112.0, y, 112.0, 28.0),
            L::Button,
        )
        .on(st.zoom_automatic),
    );
    if st.languages > 1 {
        v.push(Ctl::new(
            st.language.clone(),
            A::NextLanguage,
            Rect::new(x - 266.0, y + 34.0, 266.0, 28.0),
            L::Button,
        ));
    }
    v.push(
        Ctl::new(
            st.theme_name.clone(),
            A::FocusThemeName,
            theme_name_field(),
            L::Field("Theme name", None),
        )
        .on(st.theme_name_focus),
    );
    let has = st.theme_selected.is_some();
    for (label, a, r, enabled) in [
        ("Save as theme", A::SaveTheme, theme_save_button(), true),
        ("Import...", A::ImportTheme, theme_import_button(), true),
        ("Export...", A::ExportTheme, theme_export_button(), true),
        ("Apply", A::ApplyTheme, theme_apply_button(), has),
        ("Delete", A::DeleteTheme, theme_delete_button(), has),
    ] {
        v.push(Ctl::new(label, a, r, L::Button).enabled(enabled));
    }
    for (i, name) in st.theme_names.iter().enumerate() {
        v.push(
            Ctl::new(
                name.clone(),
                A::SelectTheme(i),
                saved_theme_button(i),
                L::Button,
            )
            .on(st.theme_selected == Some(i)),
        );
    }
    v
}

pub(crate) fn bottom(st: &DashboardState) -> f32 {
    saved_card(st).bottom()
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    for (r, t) in [
        (themes_card(), "Theme"),
        (colours_card(), "Custom colours"),
        (options_card(), "Comfort"),
        (saved_card(st), "Saved themes"),
    ] {
        k.card(r);
        match &st.theme_active {
            // the title says which theme is in use when it is none of the five below it
            Some(name) if t == "Theme" => {
                k.title(r, &format!("{}: {name}", crate::i18n::tr(t)));
            }
            _ => k.title(r, t),
        }
    }
    for i in 0..PRESET_COUNT {
        theme_tile(k, st, i);
    }
    match st.theme_picker {
        Some(target) => picker(k, st, target),
        None => in_use(k, st),
    }
    let o = options_card();
    let y = o.y + SIZE_Y;
    let x = o.right() - PAD;
    k.left(
        false,
        "Interface size",
        o.x + PAD,
        y + 5.0,
        160.0,
        T_BODY,
        k.p.text,
    );
    k.text(
        true,
        &format!("{}%", st.zoom_percent),
        Rect::new(x - 232.0, y, 72.0, 28.0),
        T_BODY,
        Justify::Centre,
        k.p.text,
    );
    k.left(
        false,
        "Language",
        o.x + PAD,
        y + 39.0,
        160.0,
        T_BODY,
        k.p.text,
    );
    if st.languages <= 1 {
        let r = Rect::new(x - 266.0, y + 34.0, 266.0, 28.0);
        let t = format!("{} (the only one installed)", st.language);
        k.text(false, &t, r, T_SMALL, Justify::Right, k.p.text_dim);
    }
    if st.theme_names.is_empty() {
        let r = saved_theme_button(0);
        let t = "No saved themes yet. Give the colours in use a name and save them.";
        k.left(false, t, r.x, r.y + 8.0, 700.0, T_BODY, k.p.text_dim);
    }
    let c = saved_card(st);
    k.left(
        true,
        &st.theme_status,
        c.x + PAD,
        c.bottom() - 24.0,
        c.w - 2.0 * PAD,
        T_SMALL,
        k.p.accent,
    );
}

/// A theme drawn in its own colours: a small workspace with its sidebar, its header, a track and the mixer.
fn theme_tile(k: &mut Kit, st: &DashboardState, i: usize) {
    let r = theme_button(i);
    let q = preset_palette(i);
    let on = is_active(st, i);
    k.c.fill_rounded_rect(r, R_CARD, q.panel);
    let pic = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 38.0);
    k.c.fill_rect(pic, q.bg);
    let side = Rect::new(pic.x, pic.y, (pic.w * 0.24).round(), pic.h);
    k.c.fill_rect(side, q.panel_sunken);
    for j in 0..4 {
        let y = side.y + 8.0 + j as f32 * 14.0;
        let col = if j == 1 {
            q.accent
        } else {
            q.text_dim.with_alpha_f(0.5)
        };
        k.c.fill_rounded_rect(Rect::new(side.x + 6.0, y, side.w - 12.0, 4.0), 2.0, col);
    }
    let x = side.right();
    let w = pic.right() - x;
    k.c.fill_rect(Rect::new(x, pic.y, w, 14.0), q.panel_raised);
    k.c.fill_rounded_rect(
        Rect::new(x + 6.0, pic.y + 4.0, w * 0.22, 6.0),
        2.0,
        q.accent,
    );
    for j in 0..2 {
        let y = pic.y + 20.0 + j as f32 * 13.0;
        k.c.fill_rect(Rect::new(x, y, w, 9.0), q.grid);
        let clip = Rect::new(x + w * (0.08 + 0.26 * j as f32), y, w * 0.42, 9.0);
        k.c.fill_rect(clip, crate::palette::TRACK_COLOURS[j]);
    }
    let foot = Rect::new(x, pic.bottom() - 22.0, w, 22.0);
    k.c.fill_rect(foot, q.panel_sunken);
    for j in 0..4 {
        let sw = w / 4.0;
        let b = Rect::new(foot.x + j as f32 * sw + 1.0, foot.y + 1.0, sw - 2.0, 21.0);
        k.c.fill_rect(b, q.panel);
    }
    let name = Rect::new(r.x + 10.0, r.bottom() - 28.0, r.w - 20.0, 26.0);
    k.text(true, PRESET_NAMES[i], name, T_BODY, Justify::Left, q.text);
    let (w, edge) = if on {
        (2.0, k.p.accent)
    } else if k.over(r) {
        (1.0, k.p.text_dim)
    } else {
        (1.0, k.p.line())
    };
    k.c.stroke_rounded_rect(r, R_CARD, w, edge);
}

fn in_use(k: &mut Kit, st: &DashboardState) {
    let r = picker_sv();
    let list = [
        ("Background", st.theme_custom_bg, k.p.bg),
        ("Accent", st.theme_custom_acc, k.p.accent),
    ];
    for (i, (name, custom, now)) in list.into_iter().enumerate() {
        let y = r.y + 6.0 + i as f32 * 46.0;
        let b = Rect::new(r.x, y, 54.0, 34.0);
        k.c.fill_rounded_rect(b, R_CONTROL, now);
        k.c.stroke_rounded_rect(b, R_CONTROL, 1.0, k.p.border);
        k.left(true, name, r.x + 68.0, y, 200.0, T_BODY, k.p.text);
        let from = match custom {
            Some(c) => format!("{} (your own)", colour_text(c)),
            None => "from the theme".to_string(),
        };
        k.left(
            false,
            &from,
            r.x + 68.0,
            y + 18.0,
            220.0,
            T_SMALL,
            k.p.text_dim,
        );
    }
    let t = "Choose Background or Accent to change it.";
    k.left(false, t, r.x, r.y + 102.0, r.w, T_SMALL, k.p.text_dim);
}

/// The picker for one colour: the square at the colour's hue, the hue strip, markers, and the hex field.
fn picker(k: &mut Kit, st: &DashboardState, target: PickerTarget) {
    let cur = match target {
        PickerTarget::Background => st.theme_custom_bg.unwrap_or(k.p.bg),
        PickerTarget::Accent => st.theme_custom_acc.unwrap_or(k.p.accent),
    };
    let (hue, sat, val) = color_to_hsv(cur);
    let r = picker_sv();
    let across = |a: Color, b: Color| {
        LinearGradient::new(Point::new(r.x, 0.0), a, Point::new(r.right(), 0.0), b)
    };
    // white to the hue, and black over it from below: the square of saturation and value
    k.c.fill_rounded_rect_linear(
        r,
        R_CONTROL,
        across(Color::WHITE, hsv_to_color(hue, 1.0, 1.0)),
    );
    k.c.fill_rounded_rect_linear(
        r,
        R_CONTROL,
        LinearGradient::new(
            Point::new(0.0, r.y),
            Color::BLACK.with_alpha_f(0.0),
            Point::new(0.0, r.bottom()),
            Color::BLACK,
        ),
    );
    let h = picker_hue();
    const N: usize = 36;
    let w = h.w / N as f32;
    for i in 0..N {
        let b = Rect::new(h.x + i as f32 * w, h.y, w + 0.5, h.h);
        k.c.fill_rect(
            b,
            hsv_to_color((i as f32 + 0.5) * 360.0 / N as f32, 1.0, 1.0),
        );
    }
    let m = Point::new(r.x + sat * r.w, r.y + (1.0 - val) * r.h);
    k.c.fill_circle(m, 7.0, Color::WHITE);
    k.c.fill_circle(m, 5.0, cur);
    let hx = h.x + hue / 360.0 * h.w;
    k.c.fill_rounded_rect(
        Rect::new(hx - 3.0, h.y - 3.0, 6.0, h.h + 6.0),
        radius::SMALL,
        Color::WHITE,
    );
    let f = picker_hex_field();
    let text = if st.picker_hex_focus {
        st.picker_hex.clone()
    } else {
        colour_text(cur)
    };
    k.field(f, &text, "", st.picker_hex_focus, None);
    let t = match target {
        PickerTarget::Background => "The background, as AARRGGBB",
        PickerTarget::Accent => "The accent, as AARRGGBB",
    };
    k.left(
        false,
        t,
        f.right() + 12.0,
        f.y + 7.0,
        260.0,
        T_SMALL,
        k.p.text_dim,
    );
}
