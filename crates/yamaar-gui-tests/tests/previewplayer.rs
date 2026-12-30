#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::sidebar::draw_preview_player;

#[test]
fn preview_player_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (276u32, 74u32);
    let p = preset_palette(0);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, w as f32, h as f32), p.panel);
    // the card sits at x 8 of the crop (window x 52)
    draw_preview_player(
        &mut c,
        &p,
        &f,
        Rect::new(8.0, 0.0, 260.0, 74.0),
        "Select a sample to preview it",
        0.0,
        0.8,
    );
    let _ = Color::WHITE;
    approved::check("previewplayer", &c, (0, 0, w, h));
}
