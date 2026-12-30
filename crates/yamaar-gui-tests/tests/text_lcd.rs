//! CP07 / F2 + header LCD: system-font reader and the LCD display against the original capture.
use yamaar_gfx::sfnt::Face;
use yamaar_gfx::{Canvas, Color, FontWeight, Rect, SystemFont};
use yamaar_ui::lcd::{draw_lcd, UiFonts};
use yamaar_ui::palette::preset_palette;

fn ink(c: &Canvas, x0: u32, x1: u32, y0: u32, y1: u32, bg: Color) -> (u32, u32, u32, u32) {
    let (mut a, mut b, mut cy0, mut cy1) = (u32::MAX, 0, u32::MAX, 0);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = c.pixels()[(y * c.device_size().0 + x) as usize];
            let d = ((p >> 16 & 255) as i32 - bg.r as i32).abs()
                + ((p >> 8 & 255) as i32 - bg.g as i32).abs()
                + ((p & 255) as i32 - bg.b as i32).abs();
            if d > 40 {
                a = a.min(x);
                b = b.max(x);
                cy0 = cy0.min(y);
                cy1 = cy1.max(y);
            }
        }
    }
    (a, b, cy0, cy1)
}

#[test]
fn face_parses_system_sans_and_applies_original_metrics() {
    let Some(f) = SystemFont::load(FontWeight::Regular) else {
        eprintln!("no system font found: skipped");
        return;
    };
    let face: &Face = f.face();
    assert!(face.units_per_em >= 1000 && face.num_glyphs() > 200);
    assert_ne!(face.glyph_index('A'), 0);
    assert!(face.advance(face.glyph_index('W')) > face.advance(face.glyph_index('i')));
    // em = height / (ascent + descent); baseline = height * ascent / (ascent + descent)
    let (a, d) = (
        face.ascent as f32 / face.units_per_em as f32,
        face.descent as f32 / face.units_per_em as f32,
    );
    assert!((f.em(17.0) - 17.0 / (a + d)).abs() < 1e-4);
    assert!((f.ascent(17.0) - 17.0 * a / (a + d)).abs() < 1e-4);
    assert!(
        f.text_width("BPM", 9.0) > 10.0
            && f.text_width("BPM", 18.0) > 1.9 * f.text_width("BPM", 9.0)
    );
}

/// The interface font is part of the program: Inter on every system, with its licence beside it, whatever is installed.
#[test]
fn the_interface_font_is_the_embedded_inter() {
    for weight in [FontWeight::Regular, FontWeight::SemiBold, FontWeight::Bold] {
        let f = SystemFont::embedded(weight).expect("the embedded face can be read");
        assert_eq!(f.family, "Inter");
        assert_eq!(SystemFont::load(weight).unwrap().family, "Inter");
        // every letter, sign and arrow that the interface writes has a glyph
        for ch in (' '..='~').chain("·–—…→←↑↓×•°±".chars()) {
            assert_ne!(f.face().glyph_index(ch), 0, "{weight:?} has no {ch:?}");
        }
    }
    let (r, b) = (
        SystemFont::embedded(FontWeight::Regular).unwrap(),
        SystemFont::embedded(FontWeight::Bold).unwrap(),
    );
    assert!(b.text_width("Mixer", 20.0) > r.text_width("Mixer", 20.0));
    let fonts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-gfx/assets/fonts");
    let licence = std::fs::read_to_string(fonts.join("Inter-OFL-1.1.txt")).expect("the licence");
    assert!(licence.contains("Copyright (c) 2016 The Inter Project Authors"));
    assert!(licence.contains("SIL OPEN FONT LICENSE Version 1.1"));
}

/// Original capture (Graphite Pro 1480x900): BPM LCD at x=566, y=8, 76x36: caption ink x 596..611 y 12..17,
/// value ink x 581..626 y 26..37 (relative to the LCD: 30..45 / 15..60). The value glyphs differ slightly in width
/// between the original's font rasterisation and ours (UNRESOLVED, see UI_FIDELITY_GAP_REPORT), so x is checked within 3 px.
#[test]
fn bpm_lcd_matches_original_layout() {
    let Some(f) = UiFonts::load() else {
        eprintln!("no system font found: skipped");
        return;
    };
    let p = preset_palette(0);
    let mut c = Canvas::new(100, 52, 1.0);
    c.begin_frame(None);
    c.clear(p.panel);
    draw_lcd(
        &mut c,
        &p,
        &f,
        Rect::new(4.0, 8.0, 76.0, 36.0),
        "BPM",
        "124.00",
    );
    // box colours: sunken fill inside; the 1 px border is centred on the edge like JUCE's drawRoundedRectangle, so
    // the rows either side of the edge (y 7 over the header, y 8 over the field) are each half border
    let px = |x: u32, y: u32| c.pixels()[(y * 100 + x) as usize] & 0xffffff;
    let rgb = |col: Color| ((col.r as u32) << 16) | ((col.g as u32) << 8) | col.b as u32;
    let half = |a: Color, b: Color| {
        let m = |x: u8, y: u8| (x as u32 + y as u32).div_ceil(2) as u8;
        rgb(Color::rgb(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b)))
    };
    let close = |got: u32, want: u32| {
        (0..3).all(|k| ((got >> (8 * k)) & 255).abs_diff((want >> (8 * k)) & 255) <= 2)
    };
    assert_eq!(px(8, 14), rgb(p.panel_sunken));
    assert!(
        close(px(40, 8), half(p.border, p.panel_sunken)),
        "{:06x}",
        px(40, 8)
    );
    assert!(
        close(px(40, 7), half(p.border, p.panel)),
        "{:06x}",
        px(40, 7)
    );
    let cap = ink(&c, 8, 76, 10, 20, p.panel_sunken);
    let val = ink(&c, 8, 76, 21, 42, p.panel_sunken);
    let (ocx0, ocx1) = (30 + 4, 45 + 4);
    assert!(
        cap.0.abs_diff(ocx0) <= 1 && cap.1.abs_diff(ocx1) <= 1,
        "caption {cap:?}"
    );
    assert_eq!((cap.2, cap.3), (12, 17), "caption rows");
    assert!(
        val.0.abs_diff(15 + 4) <= 3 && val.1.abs_diff(60 + 4) <= 3,
        "value {val:?}"
    );
    assert!(
        val.2.abs_diff(26) <= 1 && val.3.abs_diff(37) <= 1,
        "value rows {val:?}"
    );
}
