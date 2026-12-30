#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::Canvas;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::toolbar::draw_toolbar_row;

#[test]
fn toolbar_row_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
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
    approved::check("toolbar", &c, (325, 0, 1155, 36));
}
