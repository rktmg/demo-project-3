use yamaar_gfx::{png, Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::sidebar::draw_side_browser;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let p = preset_palette(0);
    let t = ThemeState::default();
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(330, 560, 1.0);
    c.begin_frame(None);
    draw_side_browser(&mut c, &p, &t, &f, Rect::new(0.0, 0.0, 330.0, 560.0), None);
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
