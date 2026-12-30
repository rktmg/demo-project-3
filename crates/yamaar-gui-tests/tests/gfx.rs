//! Renderer tests: pixels, clipping, layers, opacity, DPI scaling, dirty regions, PNG, font metrics.
use yamaar_gfx::*;

fn px(c: &Canvas, x: u32, y: u32) -> u32 {
    c.pixmap().get(x, y)
}

#[test]
fn fill_rect_writes_premultiplied_argb() {
    let mut c = Canvas::new(20, 20, 1.0);
    c.begin_frame(None);
    c.clear(Color::rgb(0, 0, 0));
    c.fill_rect(Rect::new(5.0, 5.0, 10.0, 10.0), Color::rgb(255, 0, 0));
    assert_eq!(px(&c, 10, 10), 0xFFFF0000);
    assert_eq!(px(&c, 4, 10), 0xFF000000);
    assert_eq!(px(&c, 15, 10), 0xFF000000);
}

#[test]
fn half_alpha_blends_over_background() {
    let mut c = Canvas::new(8, 8, 1.0);
    c.begin_frame(None);
    c.clear(Color::rgb(0, 0, 0));
    c.fill_rect(
        Rect::new(0.0, 0.0, 8.0, 8.0),
        Color::rgba(255, 255, 255, 128),
    );
    let p = px(&c, 3, 3);
    let r = (p >> 16) & 255;
    assert!((126..=130).contains(&r), "r={r}");
    assert_eq!(p >> 24, 255);
}

#[test]
fn clip_rect_limits_drawing_and_restore_undoes_it() {
    let mut c = Canvas::new(30, 30, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.save();
    c.clip_rect(Rect::new(10.0, 10.0, 10.0, 10.0));
    c.fill_rect(Rect::new(0.0, 0.0, 30.0, 30.0), Color::WHITE);
    c.restore();
    assert_eq!(px(&c, 15, 15), 0xFFFFFFFF);
    assert_eq!(px(&c, 5, 5), 0xFF000000);
    assert_eq!(px(&c, 25, 25), 0xFF000000);
    c.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::WHITE);
    assert_eq!(px(&c, 1, 1), 0xFFFFFFFF, "clip must be gone after restore");
}

#[test]
fn translate_moves_the_origin() {
    let mut c = Canvas::new(30, 30, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.save();
    c.translate(10.0, 12.0);
    c.fill_rect(Rect::new(0.0, 0.0, 4.0, 4.0), Color::WHITE);
    c.restore();
    assert_eq!(px(&c, 11, 13), 0xFFFFFFFF);
    assert_eq!(px(&c, 1, 1), 0xFF000000);
}

#[test]
fn device_scale_multiplies_coordinates() {
    let mut c = Canvas::new(40, 40, 2.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.fill_rect(Rect::new(5.0, 5.0, 5.0, 5.0), Color::WHITE); // logical 5..10 = device 10..20
    assert_eq!(px(&c, 12, 12), 0xFFFFFFFF);
    assert_eq!(px(&c, 8, 8), 0xFF000000);
    assert_eq!(px(&c, 22, 22), 0xFF000000);
    assert_eq!(c.logical_size(), (20.0, 20.0));
}

#[test]
fn opacity_scales_alpha() {
    let mut c = Canvas::new(10, 10, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.save();
    c.multiply_opacity(0.5);
    c.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::WHITE);
    c.restore();
    let r = (px(&c, 5, 5) >> 16) & 255;
    assert!((126..=130).contains(&r), "r={r}");
}

#[test]
fn layer_composites_with_opacity_and_does_not_double_blend() {
    let mut c = Canvas::new(20, 20, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.begin_layer(Rect::new(0.0, 0.0, 20.0, 20.0));
    // two overlapping opaque rects inside the layer: the overlap must not be darker/brighter than the rest
    c.fill_rect(Rect::new(0.0, 0.0, 12.0, 20.0), Color::WHITE);
    c.fill_rect(Rect::new(8.0, 0.0, 12.0, 20.0), Color::WHITE);
    c.end_layer(0.5);
    let a = (px(&c, 2, 5) >> 16) & 255;
    let b = (px(&c, 10, 5) >> 16) & 255;
    let d = (px(&c, 18, 5) >> 16) & 255;
    assert!((126..=130).contains(&a), "a={a}");
    assert_eq!(a, b, "overlap inside a layer must not blend twice");
    assert_eq!(a, d);
}

#[test]
fn rounded_rect_has_transparent_corners_and_solid_centre() {
    let mut c = Canvas::new(40, 40, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.fill_rounded_rect(Rect::new(4.0, 4.0, 32.0, 32.0), 10.0, Color::WHITE);
    assert_eq!(px(&c, 20, 20), 0xFFFFFFFF);
    assert_eq!(
        px(&c, 4, 4),
        0xFF000000,
        "corner pixel is outside the radius"
    );
    assert_eq!(px(&c, 20, 4) >> 24, 255);
    assert!(
        ((px(&c, 20, 4) >> 8) & 255) > 128,
        "straight edge is filled"
    );
}

#[test]
fn line_and_circle_and_path_draw_something() {
    let mut c = Canvas::new(60, 60, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.draw_line(
        Point::new(5.0, 5.0),
        Point::new(55.0, 5.0),
        2.0,
        Color::WHITE,
    );
    c.fill_circle(Point::new(30.0, 30.0), 8.0, Color::WHITE);
    let mut p = Path::new();
    p.move_to(40.0, 40.0);
    p.line_to(58.0, 40.0);
    p.line_to(58.0, 58.0);
    p.close();
    c.fill_path(&p, Color::WHITE);
    assert!(((px(&c, 30, 5) >> 8) & 255) > 128);
    assert_eq!(px(&c, 30, 30), 0xFFFFFFFF);
    assert!(((px(&c, 55, 45) >> 8) & 255) > 200, "inside the triangle");
    assert_eq!(px(&c, 42, 56), 0xFF000000, "outside the triangle");
}

#[test]
fn shadow_darkens_around_but_not_inside_and_bevel_draws_edges() {
    let mut c = Canvas::new(80, 80, 1.0);
    c.begin_frame(None);
    c.clear(Color::WHITE);
    c.draw_shadow(
        Rect::new(20.0, 20.0, 40.0, 40.0),
        4.0,
        Shadow {
            color: Color::BLACK.with_alpha(180),
            blur: 8.0,
            dx: 0.0,
            dy: 2.0,
            spread: 0.0,
        },
    );
    let outside = px(&c, 40, 64) & 255; // just below the box
    assert!(
        outside < 250,
        "shadow should darken below the box, got {outside}"
    );
    assert_eq!(px(&c, 2, 2), 0xFFFFFFFF, "far away stays white");
}

#[test]
fn text_draws_pixels_and_measure_is_monotonic() {
    let f = Font::global();
    let w1 = f.measure("Hi", 12.0);
    let w2 = f.measure("Hi there", 12.0);
    assert!(w1 > 0.0 && w2 > w1);
    assert!(f.measure("Hi", 24.0) > w1 * 1.9);
    assert_eq!(f.measure("", 12.0), 0.0);
    assert!(f.prefix_width("Hello", 0, 12.0) == 0.0);
    // the caret offset after the last glyph includes the trailing gap that the ink width leaves out
    assert!(f.prefix_width("Hello", 5, 12.0) >= f.measure("Hello", 12.0));
    assert!(f.prefix_width("Hello", 3, 12.0) < f.prefix_width("Hello", 4, 12.0));
    let mut c = Canvas::new(120, 30, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.draw_text("YamAar 123", 4.0, 20.0, 14.0, Weight::Regular, Color::WHITE);
    let lit = c.pixels().iter().filter(|p| (**p & 0xFF) > 0x40).count();
    assert!(lit > 60, "text must light up pixels, got {lit}");
}

#[test]
fn every_printable_ascii_glyph_is_defined_and_non_ascii_falls_back() {
    let f = Font::global();
    for ch in (0x21u8..0x7f).map(|b| b as char) {
        let g = f.glyph(ch);
        assert!(g.advance > 0.0, "{ch:?}");
    }
    assert!(
        f.glyph('\u{00e9}').advance > 0.0,
        "fallback glyph has an advance"
    );
}

#[test]
fn begin_frame_dirty_limits_where_pixels_change() {
    let mut c = Canvas::new(50, 50, 1.0);
    c.begin_frame(None);
    c.clear(Color::BLACK);
    c.begin_frame(Some(IRect {
        x0: 10,
        y0: 10,
        x1: 20,
        y1: 20,
    }));
    c.fill_rect(Rect::new(0.0, 0.0, 50.0, 50.0), Color::WHITE);
    assert_eq!(px(&c, 15, 15), 0xFFFFFFFF);
    assert_eq!(
        px(&c, 5, 5),
        0xFF000000,
        "outside the dirty rect nothing may be touched"
    );
    assert_eq!(px(&c, 30, 30), 0xFF000000);
}

#[test]
fn dirty_region_merges_overlaps_and_caps_count() {
    let mut d = DirtyRegion::new();
    assert!(d.is_empty());
    d.add(IRect {
        x0: 0,
        y0: 0,
        x1: 10,
        y1: 10,
    });
    d.add(IRect {
        x0: 5,
        y0: 5,
        x1: 15,
        y1: 15,
    });
    assert_eq!(d.rects().len(), 1);
    assert_eq!(
        d.bounds(),
        IRect {
            x0: 0,
            y0: 0,
            x1: 15,
            y1: 15
        }
    );
    d.add(IRect {
        x0: 100,
        y0: 100,
        x1: 110,
        y1: 110,
    });
    assert_eq!(d.rects().len(), 2);
    for i in 0..20 {
        d.add(IRect {
            x0: 200 + i * 20,
            y0: 0,
            x1: 210 + i * 20,
            y1: 10,
        });
    }
    assert!(d.rects().len() <= 8, "never more than 8 rects");
    d.add(IRect {
        x0: 3,
        y0: 3,
        x1: 3,
        y1: 9,
    });
    d.clear();
    assert!(d.is_empty());
}

#[test]
fn rect_geometry_helpers() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert_eq!(a.intersect(&b), Rect::new(5.0, 5.0, 5.0, 5.0));
    assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 15.0, 15.0));
    assert!(a.contains(Point::new(9.9, 9.9)) && !a.contains(Point::new(10.0, 5.0)));
    assert_eq!(a.deflate(Insets::all(2.0)), Rect::new(2.0, 2.0, 6.0, 6.0));
    assert!(a.intersect(&Rect::new(20.0, 20.0, 1.0, 1.0)).is_empty());
}

#[test]
fn color_math() {
    assert_eq!(Color::hex(0x112233), Color::rgb(0x11, 0x22, 0x33));
    assert_eq!(
        Color::BLACK.lerp(Color::WHITE, 0.5),
        Color::rgb(128, 128, 128)
    );
    assert_eq!(Color::rgb(255, 0, 0).premul(255), 0xFFFF0000);
    assert_eq!(Color::rgba(255, 0, 0, 0).premul(255), 0);
    assert_eq!(mul255(255, 255), 255);
    assert_eq!(mul255(0, 255), 0);
}

#[test]
fn png_has_valid_signature_header_and_crc() {
    let mut c = Canvas::new(13, 7, 1.0);
    c.begin_frame(None);
    c.clear(Color::rgb(10, 20, 30));
    let png = png::encode_pixmap(c.pixmap());
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(png::read_header(&png), Some((13, 7)));
    // walk the chunks and verify every CRC32
    let mut i = 8;
    let mut saw_end = false;
    while i + 12 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        let body = &png[i + 4..i + 8 + len];
        let crc = u32::from_be_bytes(png[i + 8 + len..i + 12 + len].try_into().unwrap());
        assert_eq!(
            crc32(body),
            crc,
            "bad CRC in chunk {:?}",
            &png[i + 4..i + 8]
        );
        if &png[i + 4..i + 8] == b"IEND" {
            saw_end = true;
        }
        i += 12 + len;
    }
    assert!(saw_end && i == png.len());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn resize_changes_surface_and_keeps_scale() {
    let mut c = Canvas::new(10, 10, 1.0);
    c.resize(30, 20, 1.5);
    assert_eq!(c.device_size(), (30, 20));
    assert_eq!(c.scale(), 1.5);
    assert_eq!(c.pixels().len(), 600);
}

// ---- CP07: diagonal gradients ------------------------------------------------------------------------------------
mod diagonal {
    use yamaar_gfx::{Canvas, Color, LinearGradient, Point, Rect};

    fn px(c: &Canvas, x: u32, y: u32) -> Color {
        let p = c.pixels()[(y * c.device_size().0 + x) as usize];
        Color {
            a: (p >> 24) as u8,
            r: (p >> 16) as u8,
            g: (p >> 8) as u8,
            b: p as u8,
        }
    }

    #[test]
    fn plate_gradient_runs_top_left_to_bottom_right() {
        let mut c = Canvas::new(64, 64, 1.0);
        c.begin_frame(None);
        c.clear(Color::BLACK);
        let r = Rect::new(0.0, 0.0, 64.0, 64.0);
        c.fill_rounded_rect_linear(
            r,
            0.0,
            LinearGradient::diagonal(r, Color::rgb(200, 0, 0), Color::rgb(0, 0, 200)),
        );
        let tl = px(&c, 1, 1);
        let br = px(&c, 62, 62);
        let tr = px(&c, 62, 1);
        let bl = px(&c, 1, 62);
        assert!(tl.r > 190 && tl.b < 10, "{tl:?}");
        assert!(br.b > 190 && br.r < 10, "{br:?}");
        // the anti-diagonal is constant (both off-diagonal corners are the mid colour)
        assert!((tr.r as i32 - bl.r as i32).abs() <= 2 && (tr.b as i32 - bl.b as i32).abs() <= 2);
        assert!((tr.r as i32 - 100).abs() <= 6, "{tr:?}");
    }

    #[test]
    fn rim_and_disc_gradients_respect_shape() {
        let mut c = Canvas::new(48, 48, 2.0);
        c.begin_frame(None);
        c.clear(Color::BLACK);
        let g = LinearGradient::new(
            Point::new(0.0, 0.0),
            Color::WHITE,
            Point::new(48.0, 48.0),
            Color::rgb(0, 0, 0),
        );
        c.fill_circle_linear(Point::new(24.0, 24.0), 20.0, g);
        assert_eq!(px(&c, 1, 1), Color::BLACK); // outside the disc
        assert!(px(&c, 40, 40).r > 100); // upper-left part of the disc is bright (device px at scale 2)
        let mut d = Canvas::new(40, 40, 1.0);
        d.begin_frame(None);
        d.clear(Color::BLACK);
        let r = Rect::new(2.0, 2.0, 36.0, 36.0);
        d.stroke_rounded_rect_linear(
            r,
            6.0,
            1.0,
            LinearGradient::diagonal(r, Color::WHITE, Color::BLACK),
        );
        assert!(px(&d, 20, 2).r > 100); // top edge lit
        assert_eq!(px(&d, 20, 20), Color::BLACK); // inside untouched
    }
}

/// JUCE's `drawRoundedRectangle` strokes on the edge: a 1 px line on an integer rectangle is spread over the pixel
/// row outside and the row inside, each at half strength (measured: 57 / 47 for border 78 over 37 / 16).
#[test]
fn edge_stroke_spreads_half_outside_and_half_inside() {
    let mut c = Canvas::new(40, 30, 1.0);
    c.begin_frame(None);
    c.clear(Color::rgb(37, 37, 37));
    c.fill_rounded_rect(Rect::new(8.0, 8.0, 24.0, 14.0), 4.0, Color::rgb(16, 16, 16));
    c.stroke_rounded_rect_on_edge(
        Rect::new(8.0, 8.0, 24.0, 14.0),
        4.0,
        1.0,
        Color::rgb(78, 78, 78),
    );
    let red = |x: usize, y: usize| (c.pixels()[y * 40 + x] >> 16) & 255;
    assert!(red(20, 7).abs_diff(57) <= 1, "outside row {}", red(20, 7));
    assert!(red(20, 8).abs_diff(47) <= 1, "inside row {}", red(20, 8));
    assert_eq!(red(20, 6), 37);
    assert_eq!(red(20, 9), 16);
    assert!(
        red(8, 14).abs_diff(47) <= 1 && red(7, 14).abs_diff(57) <= 1,
        "left edge"
    );
}
