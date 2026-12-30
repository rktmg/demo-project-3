use yamaar_gfx::{png, Canvas};
use yamaar_ui::editorbar::draw_editor_bar;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 28, 1.0);
    c.begin_frame(None);
    c.fill_rect(
        yamaar_gfx::Rect::new(0.0, 0.0, 1480.0, 28.0),
        yamaar_gfx::Color::argb(0xff3c3d40),
    );
    draw_editor_bar(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        0.0,
        Some(0),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
