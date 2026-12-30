//! Renders plates at the original's transport/file-group sizes for visual comparison with the original capture.
use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::material::*;
use yamaar_ui::palette::preset_palette;

fn main() {
    let out = std::env::args().nth(1).expect("output.png");
    let bg = std::env::args()
        .nth(2)
        .map(|h| Color::argb(0xff000000 | u32::from_str_radix(&h, 16).unwrap()))
        .unwrap_or(preset_palette(0).panel);
    let p = preset_palette(0);
    let mut c = Canvas::new(140, 52, 1.0);
    c.begin_frame(None);
    c.clear(bg);
    // file group 30x32 at y=10, transport 34x34 at y=9 (sizes measured from the original, Open = x 48 ...)
    for (i, x) in [4.0, 38.0, 72.0].iter().enumerate() {
        draw_surface(
            &mut c,
            &p,
            Rect::new(*x, 10.0, 30.0, 32.0),
            Style::default(),
            Depth::for_size(30.0),
            Surface {
                hover: i == 1,
                ..Surface::default()
            },
        );
    }
    draw_surface(
        &mut c,
        &p,
        Rect::new(106.0, 9.0, 34.0, 34.0),
        Style {
            selected: true,
            enabled: true,
        },
        Depth::for_size(34.0),
        Surface::default(),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
