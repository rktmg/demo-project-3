#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::sidebar::draw_side_browser;

#[test]
fn sidebar_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(330, 560, 1.0);
    c.begin_frame(None);
    draw_side_browser(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        Rect::new(0.0, 0.0, 330.0, 560.0),
        None,
    );
    approved::check("sidebar", &c, (0, 0, 330, 470));
}
