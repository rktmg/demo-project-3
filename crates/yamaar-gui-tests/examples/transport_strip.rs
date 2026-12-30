//! Renders the 5 transport buttons (plate + glyph) at the original's 1480x900 positions: x = 366 + 38*i, y = 9, 34x34.
use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::glyphs::{draw_icon_button, Glyph, IconButtonState};
use yamaar_ui::palette::preset_palette;

fn main() {
    let out = std::env::args().nth(1).expect("output.png");
    let p = preset_palette(0);
    let mut c = Canvas::new(210, 52, 1.0);
    c.begin_frame(None);
    c.clear(p.panel);
    let items = [
        Glyph::ToStart,
        Glyph::Play,
        Glyph::Pause,
        Glyph::Stop,
        Glyph::Record,
    ];
    for (i, g) in items.iter().enumerate() {
        let r = Rect::new(4.0 + 38.0 * i as f32, 9.0, 34.0, 34.0);
        draw_icon_button(
            &mut c,
            &p,
            r,
            *g,
            IconButtonState {
                enabled: true,
                ..Default::default()
            },
        );
    }
    let _ = Color::BLACK;
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
