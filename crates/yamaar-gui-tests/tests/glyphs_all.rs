use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::glyphs::{draw, Glyph, Look};
use yamaar_ui::material::{Depth, Style};
use yamaar_ui::palette::preset_palette;

/// Every glyph of the family paints something and stays within its cell plus the shadow margin.
#[test]
fn every_glyph_draws_inside_its_cell() {
    let p = preset_palette(0);
    assert_eq!(Glyph::ALL.len(), 73);
    for g in Glyph::ALL {
        let mut c = Canvas::new(96, 96, 1.0);
        c.begin_frame(None);
        let bg = Color::rgb(60, 61, 64);
        c.fill_rect(Rect::new(0.0, 0.0, 96.0, 96.0), bg);
        draw(
            &mut c,
            &p,
            g,
            Rect::new(24.0, 24.0, 48.0, 48.0),
            Look {
                style: Style {
                    selected: false,
                    enabled: true,
                },
                hue: None,
                mono: None,
                depth: Depth::for_size(48.0).glyph_depth,
            },
        );
        let px = c.pixmap();
        let want = (60u32 << 16) | (61 << 8) | 64;
        let mut inside = 0;
        for y in 0..96u32 {
            for x in 0..96u32 {
                let v = px.get(x, y) & 0xffffff;
                if v != want {
                    // the soft shadow may reach a few px beyond the grid, never further than 12 px
                    assert!(
                        (12..84).contains(&x) && (12..84).contains(&y),
                        "{g:?} paints far outside its cell at {x},{y}"
                    );
                    inside += 1;
                }
            }
        }
        assert!(inside > 40, "{g:?} draws nothing");
    }
}
