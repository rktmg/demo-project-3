#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::mixer::{draw_mixer, fader_db_text};
use yamaar_ui::palette::preset_palette;
use yamaar_ui::studio::{demo_state, mixer_strips};

#[test]
fn db_text_matches_original() {
    assert_eq!(fader_db_text(1.0), "0.0 dB");
    assert_eq!(fader_db_text(0.9), "-0.9 dB");
    assert_eq!(fader_db_text(0.7), "-3.1 dB");
    assert_eq!(fader_db_text(1.05), "0.4 dB");
    assert_eq!(fader_db_text(0.0), "-inf");
}

#[test]
fn mixer_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    let (strips, master) = mixer_strips(&demo_state());
    assert_eq!(strips.len(), 7);
    draw_mixer(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        &strips,
        &master,
    );
    approved::check("mixer", &c, (0, 0, w, h));
}
