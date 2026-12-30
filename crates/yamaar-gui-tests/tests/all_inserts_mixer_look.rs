#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::mixer::draw_mixer_scroll;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::studio::{demo_state, mixer_strips};

#[test]
fn all_inserts_mixer_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    let mut st = demo_state();
    st.all_inserts = true;
    let (strips, master) = mixer_strips(&st);
    draw_mixer_scroll(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        &strips,
        &master,
        Some((0.0, 328.0)),
        None,
    );
    approved::check("allinsertsmixer", &c, (0, 0, w, h));
}
