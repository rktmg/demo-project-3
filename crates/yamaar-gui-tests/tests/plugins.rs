#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::plugins::draw_plugins_page;

#[test]
fn plugins_page_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    draw_plugins_page(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        "Bass",
        0,
    );
    approved::check("plugins", &c, (0, 0, w, h));
}
