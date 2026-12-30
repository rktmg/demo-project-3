#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::editorbar::draw_zone_controls;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

#[test]
fn zone_controls_match_their_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (140u32, 30u32);
    let p = preset_palette(0);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, w as f32, h as f32), p.panel_raised);
    draw_zone_controls(&mut c, &p, &f, 0.0, w as f32, true);
    approved::check("zonecontrols", &c, (0, 0, w, h));
}
