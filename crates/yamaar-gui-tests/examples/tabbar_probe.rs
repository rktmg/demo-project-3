use yamaar_gfx::{png, Canvas};
use yamaar_ui::editorbar::draw_tab_bar;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 30, 1.0);
    c.begin_frame(None);
    draw_tab_bar(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        0.0,
        1480.0,
        Some(0),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
