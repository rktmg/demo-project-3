use yamaar_gfx::{png, Canvas, Color};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::tracklist::{draw_track_header, TrackHeaderState};
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let p = preset_palette(0);
    let orange = Color::argb(0xffff8a2b);
    let mut c = Canvas::new(230, 144, 1.0);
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
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
