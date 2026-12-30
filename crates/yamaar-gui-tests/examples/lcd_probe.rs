//! Renders the BPM / SIGNATURE LCDs at their 1480x900 positions (x = 565 / 649, y = 8) for comparison with the original.
use yamaar_gfx::{png, Canvas, Rect};
use yamaar_ui::lcd::{draw_lcd, UiFonts};
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let p = preset_palette(0);
    let f = UiFonts::load().expect("system fonts");
    println!("font {} / {}", f.regular.family, f.bold.family);
    let mut c = Canvas::new(300, 52, 1.0);
    c.begin_frame(None);
    c.clear(p.panel);
    draw_lcd(
        &mut c,
        &p,
        &f,
        Rect::new(0.0, 8.0, 76.0, 36.0),
        "BPM",
        "124.00",
    );
    draw_lcd(
        &mut c,
        &p,
        &f,
        Rect::new(84.0, 8.0, 72.0, 36.0),
        "SIGNATURE",
        "4/4",
    );
    draw_lcd(
        &mut c,
        &p,
        &f,
        Rect::new(164.0, 8.0, 104.0, 36.0),
        "BAR . BEAT . TICK",
        "001.01.000",
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
