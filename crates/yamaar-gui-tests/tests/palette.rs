//! CP07 / F1+F3: colour operations and the original palette system.
use yamaar_gfx::Color;
use yamaar_ui::palette::*;

fn argb(c: Color) -> u32 {
    ((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32
}

#[test]
fn brighter_darker_truncate_like_original() {
    // hand-computed: 255 - (255-22)/1.07 = 37.24 -> 37 ; 255 - 232/1.07 = 38.18 -> 38 ; 255 - 229/1.07 = 40.98 -> 40
    let bg = Color::argb(0xff16171a);
    assert_eq!(argb(bg.brighter(0.07)), 0xff252628);
    // 22/1.3=16.92 -> 16 ; 23/1.3=17.69 -> 17 ; 26/1.3=20
    assert_eq!(argb(bg.darker(0.30)), 0xff101114);
}

#[test]
fn interpolation_and_hsb() {
    assert_eq!(
        Color::BLACK.interpolated_with(Color::WHITE, 0.0),
        Color::BLACK
    );
    assert_eq!(
        Color::BLACK.interpolated_with(Color::WHITE, 1.0),
        Color::WHITE
    );
    // amount = round(.45*255)=115 ; 0xe9 + (((255-233)*115)>>8) = 233 + 9 = 242
    let p = Color::argb(0xffe9ebef).interpolated_with(Color::WHITE, 0.45);
    assert_eq!(p.r, 242);
    // negative direction uses lane wrap: 255 -> 0 at 115/256 : 255 + ((-255*115)>>8 wrap) ; must stay in 0..=255 and < 255
    let q = Color::WHITE.interpolated_with(Color::BLACK, 0.45);
    assert!(q.r < 255 && q.r > 100, "{}", q.r);
    assert_eq!(q.r, q.g);
    let (h, s, v) = Color::argb(0xff4aa8ff).hsb();
    assert!((v - 1.0).abs() < 1e-6 && s > 0.7 && h > 0.5 && h < 0.62);
    assert_eq!(
        Color::from_hsv(0.0, 0.0, 0.5, 255),
        Color::rgb(128, 128, 128)
    );
    assert_eq!(Color::from_hsv(0.0, 1.0, 1.0, 255), Color::rgb(255, 0, 0));
    assert!(Color::WHITE.perceived_brightness() > 0.999);
}

#[test]
fn graphite_pro_is_the_original_default() {
    let t = ThemeState::default();
    let p = t.palette();
    assert_eq!(t.preset(), 0);
    assert_eq!(argb(p.bg), 0xff16171a);
    assert_eq!(argb(p.accent), 0xff4aa8ff);
    assert_eq!(argb(p.panel), 0xff252628);
    assert_eq!(argb(p.panel_sunken), 0xff101114);
    assert_eq!(argb(p.text), 0xffe8eaee);
    assert_eq!(argb(p.text_dim), 0xff8d94a1);
    assert_eq!(argb(p.danger), 0xffe5484d);
    assert_eq!(argb(p.cat_solo), 0xff3ecf8e);
    assert_eq!(p.hover, Color::rgba(255, 255, 255, 18)); // 0.07*255 = 17.85 -> 18
}

#[test]
fn five_presets_and_light_variant() {
    assert_eq!(PRESET_NAMES[4], "Clean Light");
    for i in 0..PRESET_COUNT {
        let p = preset_palette(i);
        assert_eq!(p.cat_edit, p.accent);
        assert_eq!(p.cat_record, p.danger);
    }
    let l = preset_palette(4);
    assert_eq!(argb(l.text), 0xff1c1f26);
    assert_eq!(argb(l.danger), 0xffd23a40);
    assert!(l.panel_raised.r < l.bg.r && l.border.r < l.panel_raised.r);
    assert_eq!(l.hover.a, 15); // 0.06*255 = 15.3 -> 15
}

#[test]
fn custom_colours_high_contrast_and_revision() {
    let mut t = ThemeState::default();
    let r0 = t.revision();
    t.set_preset(2);
    assert!(t.revision() > r0);
    assert_eq!(argb(t.palette().accent), 0xff9b7cff);
    t.set_custom_colours(Some(Color::argb(0xffffffff)), None);
    // custom light background -> light derivation (perceived brightness > .55), accent stays the preset's
    assert_eq!(argb(t.palette().text), 0xff1c1f26);
    assert_eq!(argb(t.palette().accent), 0xff9b7cff);
    t.set_high_contrast(true);
    assert_eq!(t.palette().text, Color::BLACK);
    assert_eq!(t.palette().grid_strong, t.palette().border);
    t.set_preset(0); // clears custom colours, keeps high contrast
    assert!(t.is_high_contrast());
    assert_eq!(t.palette().text, Color::WHITE);
}

#[test]
fn semantic_hues_adapt_to_theme() {
    let mut t = ThemeState::default();
    let dark = t.browser_colour(0);
    assert!(dark.brightness() >= 0.86);
    t.set_preset(4);
    let light = t.browser_colour(0);
    assert!(light.brightness() < dark.brightness());
    assert_eq!(BROWSER_COUNT, 11);
    assert_eq!(EDITOR_COUNT, 5);
    assert_eq!(TRACK_COLOURS.len(), 8);
    assert_eq!(argb(TRACK_COLOURS[3]), 0xffff8a3d);
    assert_eq!(
        (dim::HEADER_H, dim::RAIL_W, dim::TRACK_LIST_W, dim::SPLITTER),
        (52, 44, 224, 5)
    );
}
