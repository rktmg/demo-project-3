#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::pianoroll::{draw_piano_roll, note_name};
use yamaar_ui::studio::{demo_state, piano_roll_state};

#[test]
fn note_names_match_original() {
    assert_eq!(note_name(36), "C2");
    assert_eq!(note_name(34), "A#1");
    assert_eq!(note_name(39), "D#2");
}

#[test]
fn demo_clip_has_20_notes() {
    assert_eq!(piano_roll_state(&demo_state()).notes.len(), 20);
}

#[test]
fn piano_roll_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    draw_piano_roll(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        &piano_roll_state(&demo_state()),
    );
    approved::check("pianoroll", &c, (0, 0, w, h));
}
