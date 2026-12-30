#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::audioeditor::{draw_audio_editor, AudioEditorState};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

#[test]
fn audioeditor_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    draw_audio_editor(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        &AudioEditorState::default(),
    );
    approved::check("audioeditor", &c, (0, 0, w, h));
}
