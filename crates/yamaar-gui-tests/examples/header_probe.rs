use yamaar_gfx::{png, Canvas};
use yamaar_ui::header::{draw_header, HeaderState};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let p = preset_palette(0);
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 52, 1.0);
    c.begin_frame(None);
    draw_header(&mut c, &p, &f, 1480.0, &HeaderState::default(), None);
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
