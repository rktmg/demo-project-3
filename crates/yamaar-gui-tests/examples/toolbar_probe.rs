use yamaar_gfx::{png, Canvas};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::toolbar::draw_toolbar_row;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 36, 1.0);
    c.begin_frame(None);
    draw_toolbar_row(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        0.0,
        325.0,
        1155.0,
        Some(0),
        Some(0),
        None,
        None,
        false,
        None,
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
