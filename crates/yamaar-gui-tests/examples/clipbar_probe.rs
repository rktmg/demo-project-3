use yamaar_gfx::{png, Canvas, Rect};
use yamaar_ui::clipbar::{draw_clip_bar, ClipBarState};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let mut c = Canvas::new(1155, 32, 1.0);
    c.begin_frame(None);
    draw_clip_bar(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, 1155.0, 32.0),
        &ClipBarState::default(),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
