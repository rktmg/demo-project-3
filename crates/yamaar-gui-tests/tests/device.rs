use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::device::draw_device;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

/// No original capture of the Device tab exists: this only guards that the painter draws the header divider, the
/// slate "+ Add Effect" button and the four quick-open buttons at the documented places.
#[test]
fn device_tab_draws_header_and_quick_buttons() {
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let (w, h) = (1155u32, 290u32);
    let mut c = Canvas::new(w, h, 1.0);
    c.begin_frame(None);
    draw_device(
        &mut c,
        &p,
        &f,
        Rect::new(0.0, 0.0, w as f32, h as f32),
        "Bass",
        "MIDI track",
        "Output: Master",
    );
    let px = c.pixmap();
    let panel = (p.panel.r as u32) << 16 | (p.panel.g as u32) << 8 | p.panel.b as u32;
    let at = |x: u32, y: u32| px.get(x, y) & 0xffffff;
    assert_ne!(at(500, 63), panel, "header divider");
    assert_ne!(at(1040, 6), panel, "Add Effect border");
    for i in 0..4u32 {
        assert_ne!(
            at(10 + i * 110 + 50, 290 - 30 + 3),
            panel,
            "quick button {i}"
        );
    }
}
