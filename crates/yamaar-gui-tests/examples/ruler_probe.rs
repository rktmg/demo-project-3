use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::timeline::{draw_ruler, RulerView};
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1480, 24, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 1480.0, 24.0), Color::argb(0xff3c3d40));
    draw_ruler(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(549.0, 0.0, 920.0, 24.0),
        &RulerView::default(),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
