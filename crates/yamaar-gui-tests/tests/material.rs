//! CP07 / F4 (part 1): the Material system — tones, depth steps, plates, surfaces, solid glyph forms.
#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, LinearGradient, Path, Point, Rect};
use yamaar_ui::material::*;
use yamaar_ui::palette::{preset_palette, ThemeState};

fn px(c: &Canvas, x: u32, y: u32) -> Color {
    let p = c.pixels()[(y * c.device_size().0 + x) as usize];
    Color {
        a: (p >> 24) as u8,
        r: (p >> 16) as u8,
        g: (p >> 8) as u8,
        b: p as u8,
    }
}
fn lum(c: Color) -> i32 {
    c.r as i32 + c.g as i32 + c.b as i32
}
fn fresh(w: u32, h: u32, bg: Color) -> Canvas {
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    c.clear(bg);
    c
}

#[test]
fn depth_steps_by_size() {
    assert_eq!(Depth::for_size(44.0), Depth::FULL);
    assert_eq!(Depth::for_size(36.0), Depth::FULL);
    assert_eq!(Depth::for_size(34.0), Depth::MEDIUM);
    assert_eq!(Depth::for_size(24.0), Depth::MEDIUM);
    assert_eq!(Depth::for_size(23.0), Depth::LIGHT);
    assert_eq!(Depth::for_size(16.0), Depth::LIGHT);
}

#[test]
fn tones_follow_the_formulas() {
    let p = preset_palette(0);
    let t = tone_for(&p, Style::default());
    assert_eq!(t.base, p.text.interpolated_with(p.panel_raised, 0.45));
    assert_eq!(t.light, t.base.brighter(0.55));
    assert_eq!(t.dark, t.base.darker(0.55));
    assert_eq!(t.rim, Color::WHITE.with_alpha_f(0.45));
    let sel = tone_for(
        &p,
        Style {
            selected: true,
            enabled: true,
        },
    );
    assert_eq!(sel.base, p.accent.brighter(0.25));
    assert_eq!(sel.rim.a, (0.75f32 * 255.0).round() as u8);
    let off = tone_for(
        &p,
        Style {
            selected: false,
            enabled: false,
        },
    );
    assert_eq!(off.base.a, 102);
    // a transparent hue falls back to the neutral metal; a real hue pulls the colour towards it
    assert_eq!(tone_for_hue(&p, Style::default(), Color::TRANSPARENT), t);
    let hued = tone_for_hue(&p, Style::default(), p.cat_audio);
    assert!(hued.base.b > t.base.b - 1 && hued.base != t.base);
}

#[test]
fn plate_is_raised_lit_top_left_with_shadow_below() {
    let p = preset_palette(0);
    let mut c = fresh(80, 80, p.panel);
    let (origin, u) = draw_plate(
        &mut c,
        &p,
        Rect::new(8.0, 8.0, 64.0, 64.0),
        Style::default(),
        Depth::FULL,
    );
    // glyph box: 66 % of 64, centred
    assert!((u - 64.0 * 0.66 / 24.0).abs() < 1e-5);
    assert!((origin.x - (40.0 - 64.0 * 0.66 / 2.0)).abs() < 1e-4);
    // lit gradient: upper-left of the plate is brighter than its lower-right
    assert!(lum(px(&c, 20, 20)) > lum(px(&c, 60, 60)));
    // drop shadow darkens the window just below the plate but not far above it
    assert!(lum(px(&c, 40, 71)) < lum(p.panel), "{:?}", px(&c, 40, 71));
    assert_eq!(px(&c, 40, 2), p.panel);
}

#[test]
fn selected_plate_glows_in_the_hue_and_pressed_is_darker() {
    let t = ThemeState::default();
    let p = t.palette();
    let r = Rect::new(4.0, 4.0, 40.0, 40.0);
    let mut a = fresh(48, 48, p.panel);
    draw_surface(
        &mut a,
        p,
        r,
        Style::default(),
        Depth::FULL,
        Surface::default(),
    );
    let mut s = fresh(48, 48, p.panel);
    draw_surface(
        &mut s,
        p,
        r,
        Style {
            selected: true,
            enabled: true,
        },
        Depth::FULL,
        Surface::default(),
    );
    // the accent is blue: the selected plate has relatively more blue than the neutral one
    let (n, g) = (px(&a, 24, 24), px(&s, 24, 24));
    assert!(
        (g.b as i32 - g.r as i32) > (n.b as i32 - n.r as i32) + 10,
        "{n:?} {g:?}"
    );
    // custom hue replaces the accent (record red)
    let mut red = fresh(48, 48, p.panel);
    draw_surface(
        &mut red,
        p,
        r,
        Style {
            selected: true,
            enabled: true,
        },
        Depth::FULL,
        Surface {
            hue: Some(p.danger),
            ..Surface::default()
        },
    );
    assert!(px(&red, 24, 24).r > px(&red, 24, 24).b);
    // pressed darkens and loses its lift
    let mut pr = fresh(48, 48, p.panel);
    draw_surface(
        &mut pr,
        p,
        r,
        Style::default(),
        Depth::FULL,
        Surface {
            pressed: true,
            ..Surface::default()
        },
    );
    assert!(lum(px(&pr, 24, 24)) < lum(px(&a, 24, 24)));
    // hover adds a white veil
    let mut h = fresh(48, 48, p.panel);
    draw_surface(
        &mut h,
        p,
        r,
        Style::default(),
        Depth::FULL,
        Surface {
            hover: true,
            ..Surface::default()
        },
    );
    assert!(lum(px(&h, 24, 24)) > lum(px(&a, 24, 24)));
}

#[test]
fn flat_surface_has_no_shadow() {
    let p = preset_palette(0);
    let r = Rect::new(6.0, 6.0, 40.0, 40.0);
    let mut sh = fresh(54, 54, p.panel);
    draw_surface(
        &mut sh,
        &p,
        r,
        Style::default(),
        Depth::FULL,
        Surface::default(),
    );
    let mut fl = fresh(54, 54, p.panel);
    draw_surface(
        &mut fl,
        &p,
        r,
        Style::default(),
        Depth::FULL,
        Surface {
            flat: true,
            ..Surface::default()
        },
    );
    // plate bottom is 45 (1 px inset); the shadow is offset 1.5 px, so row 45 holds shadow only when not flat
    assert!(
        lum(px(&sh, 26, 45)) < lum(px(&fl, 26, 45)),
        "{:?} {:?}",
        px(&sh, 26, 45),
        px(&fl, 26, 45)
    );
    assert_eq!(px(&fl, 26, 48), p.panel);
    assert_eq!(px(&sh, 26, 49), p.panel);
}

#[test]
fn solid_glyph_is_lit_top_left_and_casts_a_shadow() {
    let p = preset_palette(0);
    let mut c = fresh(60, 60, p.panel_raised);
    let mut path = Path::new();
    path.add_rounded_rect(Rect::new(10.0, 10.0, 36.0, 30.0), 4.0);
    let tone = tone_for(&p, Style::default());
    solid(&mut c, &path, &tone, 1.5, 1.0);
    assert!(
        lum(px(&c, 16, 16)) > lum(px(&c, 40, 34)),
        "{:?} {:?}",
        px(&c, 16, 16),
        px(&c, 40, 34)
    );
    assert!(lum(px(&c, 28, 41)) < lum(p.panel_raised)); // shadow just below the form
    assert_eq!(px(&c, 28, 52), p.panel_raised);
}

#[test]
fn path_gradient_and_bounds() {
    let mut path = Path::new();
    path.move_to(2.0, 3.0)
        .line_to(30.0, 3.0)
        .line_to(30.0, 20.0)
        .close();
    let b = path.bounds();
    assert_eq!((b.x, b.y, b.w, b.h), (2.0, 3.0, 28.0, 17.0));
    let mut c = fresh(40, 30, Color::BLACK);
    let mut r = Path::new();
    r.add_rect(Rect::new(0.0, 0.0, 40.0, 30.0));
    c.fill_path_linear(
        &r,
        LinearGradient::new(
            Point::new(0.0, 0.0),
            Color::WHITE,
            Point::new(40.0, 0.0),
            Color::BLACK,
        ),
    );
    assert!(px(&c, 2, 15).r > 220 && px(&c, 37, 15).r < 35);
    // the gradient state does not leak into later plain fills
    c.fill_path(&r, Color::rgb(9, 9, 9));
    assert_eq!(px(&c, 2, 15), Color::rgb(9, 9, 9));
}

/// The resting 34 x 34 plate of the transport: a hair lighter than its bar, darker at the foot than at the head, with a rounded
/// corner, and nothing painted beside it but its short drop.
#[test]
fn transport_plate_is_a_quiet_raised_key() {
    for theme in 0..5 {
        let p = preset_palette(theme);
        let mut c = fresh(60, 60, p.panel);
        draw_surface(
            &mut c,
            &p,
            Rect::new(10.0, 9.0, 34.0, 34.0),
            Style::default(),
            Depth::for_size(34.0),
            Surface::default(),
        );
        let (head, foot) = (px(&c, 27, 14), px(&c, 27, 38));
        assert_ne!(head, p.panel, "theme {theme}: the plate is seen");
        assert!(
            lum(head) >= lum(foot),
            "theme {theme}: {head:?} over {foot:?}"
        );
        assert!(
            (lum(head) - lum(foot)).abs() < 60,
            "theme {theme}: no strong gradient"
        );
        let across = lum(px(&c, 14, 26)) - lum(px(&c, 40, 26));
        assert!(
            across.abs() < 24,
            "theme {theme}: nearly one tone, {across}"
        );
        // outside the rounded corner, and three pixels beside the plate, the bar is untouched
        for (x, y) in [(10, 9), (43, 9), (7, 26), (47, 26), (27, 6)] {
            assert_eq!(px(&c, x, y), p.panel, "theme {theme} at {x}, {y}");
        }
    }
}

/// The five transport buttons, plate and glyph.
#[test]
fn transport_buttons_match_their_approved_look() {
    use yamaar_ui::glyphs::{draw_icon_button, Glyph, IconButtonState};
    let p = preset_palette(0);
    let mut c = fresh(210, 52, p.panel);
    let items = [
        Glyph::ToStart,
        Glyph::Play,
        Glyph::Pause,
        Glyph::Stop,
        Glyph::Record,
    ];
    for (i, g) in items.iter().enumerate() {
        draw_icon_button(
            &mut c,
            &p,
            Rect::new(4.0 + 38.0 * i as f32, 9.0, 34.0, 34.0),
            *g,
            IconButtonState {
                enabled: true,
                ..Default::default()
            },
        );
    }
    approved::check("transport", &c, (0, 9, 210, 34));
}
