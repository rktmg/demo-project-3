#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::tracklist::{draw_track_header, TrackHeaderState};

#[test]
fn track_headers_match_their_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let orange = Color::argb(0xffff8a2b);
    let mut c = Canvas::new(224, 144, 1.0);
    c.begin_frame(None);
    let drums = TrackHeaderState {
        name: "Drums".into(),
        colour: orange,
        parent_colour: None,
        selected: false,
        armed: false,
        mute: false,
        solo: false,
        show_arm: false,
        show_solo: true,
        volume: 1.0,
        pan: 0.0,
        show_knobs: true,
        icon: Some(yamaar_ui::glyphs::Glyph::Folder),
    };
    draw_track_header(&mut c, &p, &f, 0.0, 0.0, 72.0, &drums);
    let kick = TrackHeaderState {
        name: "Kick".into(),
        parent_colour: Some(orange),
        icon: Some(yamaar_ui::glyphs::Glyph::Audio),
        show_arm: true,
        show_solo: true,
        ..drums.clone()
    };
    draw_track_header(&mut c, &p, &f, 0.0, 72.0, 72.0, &kick);
    approved::check("tracklist", &c, (0, 0, 224, 144));
}
