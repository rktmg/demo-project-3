//! CP07: the assembled header (the first theme, 1480x900).
//! The original's shrinking layout for narrower windows is NOT implemented (fixed 1480 px positions).
#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::Canvas;
use yamaar_ui::header::{draw_header, HeaderState};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

#[test]
fn header_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else {
        eprintln!("no system font: skipped");
        return;
    };
    let p = preset_palette(0);
    let mut c = Canvas::new(1480, 52, 1.0);
    c.begin_frame(None);
    draw_header(&mut c, &p, &f, 1480.0, &HeaderState::default(), None);
    approved::check("header", &c, (0, 0, 1480, 52));
}
