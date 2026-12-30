#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::editorbar::draw_tab_bar;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};

#[test]
fn lower_zone_tab_bar_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(1480, 30, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 1480.0, 30.0), Color::argb(0xff3c3d40));
    draw_tab_bar(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        0.0,
        1480.0,
        Some(0),
    );
    approved::check("tabbar", &c, (320, 0, 610, 30));
}
