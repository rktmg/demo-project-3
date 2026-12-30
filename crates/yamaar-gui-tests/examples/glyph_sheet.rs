use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::glyphs::{draw, Glyph, Look};
use yamaar_ui::material::{Depth, Style};
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let p = preset_palette(0);
    let cols = 12usize;
    let rows = Glyph::ALL.len().div_ceil(cols);
    let cell = 56.0f32;
    let mut c = Canvas::new(
        (cols as f32 * cell) as u32,
        (rows as f32 * cell) as u32,
        1.0,
    );
    c.begin_frame(None);
    c.fill_rect(
        Rect::new(0.0, 0.0, cols as f32 * cell, rows as f32 * cell),
        Color::rgb(60, 61, 64),
    );
    for (i, g) in Glyph::ALL.iter().enumerate() {
        let (x, y) = ((i % cols) as f32 * cell, (i / cols) as f32 * cell);
        draw(
            &mut c,
            &p,
            *g,
            Rect::new(x + 8.0, y + 8.0, 40.0, 40.0),
            Look {
                style: Style {
                    selected: false,
                    enabled: true,
                },
                hue: None,
                mono: None,
                depth: Depth::for_size(40.0).glyph_depth,
            },
        );
    }
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
