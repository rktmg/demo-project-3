#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::Canvas;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::{preset_palette, ThemeState};
use yamaar_ui::studio::{demo_state, draw_studio};

/// The composed Studio window.
#[test]
fn studio_window_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(1480, 900, 1.0);
    c.begin_frame(None);
    draw_studio(
        &mut c,
        &preset_palette(0),
        &ThemeState::default(),
        &f,
        &demo_state(),
    );
    approved::check("studio", &c, (0, 0, 1480, 900));
}
