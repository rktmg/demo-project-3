//! Prints pixel values of one 34x34 plate (original transport size) for comparison with the original capture.
use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::material::*;
use yamaar_ui::palette::preset_palette;
fn main() {
    let p = preset_palette(0);
    let mut c = Canvas::new(60, 60, 1.0);
    c.begin_frame(None);
    c.clear(p.panel);
    draw_surface(
        &mut c,
        &p,
        Rect::new(10.0, 9.0, 34.0, 34.0),
        Style::default(),
        Depth::for_size(34.0),
        Surface::default(),
    );
    let g = |x: u32, y: u32| {
        let v = c.pixels()[(y * 60 + x) as usize];
        ((v >> 16) & 255, (v >> 8) & 255, v & 255)
    };
    for (x, y) in [
        (4, 4),
        (29, 4),
        (4, 29),
        (29, 29),
        (17, 2),
        (17, 31),
        (2, 17),
        (31, 17),
        (17, 36),
    ] {
        println!("{x},{y} {:?}", g(10 + x, 9 + y));
    }
}
