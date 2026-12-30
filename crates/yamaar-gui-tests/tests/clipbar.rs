#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::clipbar::*;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

#[test]
fn selection_text_matches_original() {
    assert_eq!(selection_status_text(0), "No Clip Selected");
    assert_eq!(selection_status_text(1), "1 Clip Selected");
    assert_eq!(selection_status_text(3), "3 Clips Selected");
}

#[test]
fn clip_bar_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(1155, 32, 1.0);
    c.begin_frame(None);
    draw_clip_bar(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, 1155.0, 32.0),
        &ClipBarState::default(),
    );
    approved::check("clipbar", &c, (0, 0, 1155, 32));
}
