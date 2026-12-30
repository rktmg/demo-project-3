#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::timeline::{draw_ruler, RulerView};

#[test]
fn ruler_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(920, 24, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 920.0, 24.0), Color::argb(0xff3c3d40));
    draw_ruler(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, 920.0, 24.0),
        &RulerView::default(),
    );
    approved::check("ruler", &c, (0, 0, 920, 24));
}
