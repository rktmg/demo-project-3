#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::editorbar::draw_editor_bar;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};

#[test]
fn editor_bar_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(1480, 28, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 1480.0, 28.0), Color::argb(0xff3c3d40));
    draw_editor_bar(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        0.0,
        Some(0),
    );
    approved::check("editorbar", &c, (825, 0, 450, 28));
}
