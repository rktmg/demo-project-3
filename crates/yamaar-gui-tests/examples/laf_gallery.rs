use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::*;
use yamaar_ui::palette::preset_palette;
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let p = preset_palette(0);
    let mut c = Canvas::new(900, 420, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 900.0, 420.0), p.panel);
    draw_title_bar(&mut c, &p, &f, 900.0, Some(1), Some(2), false);
    // rotary knobs
    for (i, (pos, bi)) in [
        (0.0f32, false),
        (0.5, false),
        (1.0, false),
        (0.25, true),
        (0.5, true),
        (0.8, true),
    ]
    .iter()
    .enumerate()
    {
        draw_rotary_slider(
            &mut c,
            &p,
            Rect::new(20.0 + i as f32 * 64.0, 50.0, 56.0, 56.0),
            *pos,
            1.2 * std::f32::consts::PI,
            2.8 * std::f32::consts::PI,
            *bi,
            true,
        );
    }
    draw_rotary_slider(
        &mut c,
        &p,
        Rect::new(410.0, 50.0, 56.0, 56.0),
        0.5,
        1.2 * std::f32::consts::PI,
        2.8 * std::f32::consts::PI,
        false,
        false,
    );
    draw_linear_slider_h(
        &mut c,
        &p,
        Rect::new(20.0, 130.0, 200.0, 20.0),
        120.0,
        false,
        true,
    );
    draw_linear_slider_h(
        &mut c,
        &p,
        Rect::new(20.0, 160.0, 200.0, 20.0),
        70.0,
        true,
        true,
    );
    draw_linear_slider_h(
        &mut c,
        &p,
        Rect::new(20.0, 190.0, 200.0, 20.0),
        120.0,
        false,
        false,
    );
    draw_linear_slider_v(
        &mut c,
        &p,
        Rect::new(260.0, 120.0, 30.0, 120.0),
        170.0,
        true,
    );
    draw_toggle_button(
        &mut c,
        &p,
        &f,
        Rect::new(320.0, 130.0, 150.0, 22.0),
        "Show on startup",
        true,
        true,
        false,
    );
    draw_toggle_button(
        &mut c,
        &p,
        &f,
        Rect::new(320.0, 160.0, 150.0, 22.0),
        "Metronome",
        false,
        true,
        false,
    );
    draw_toggle_button(
        &mut c,
        &p,
        &f,
        Rect::new(320.0, 190.0, 150.0, 22.0),
        "Disabled",
        false,
        false,
        false,
    );
    draw_scrollbar(
        &mut c,
        &p,
        Rect::new(520.0, 120.0, 10.0, 120.0),
        true,
        20.0,
        50.0,
        false,
        false,
    );
    draw_scrollbar(
        &mut c,
        &p,
        Rect::new(550.0, 120.0, 10.0, 120.0),
        true,
        20.0,
        50.0,
        true,
        false,
    );
    draw_scrollbar(
        &mut c,
        &p,
        Rect::new(580.0, 120.0, 150.0, 10.0),
        false,
        20.0,
        60.0,
        false,
        false,
    );
    c.save();
    c.translate(20.0, 260.0);
    draw_popup_menu_background(&mut c, &p, 180.0, 100.0);
    draw_popup_menu_item(
        &mut c,
        &p,
        &f,
        Rect::new(1.0, 4.0, 178.0, 24.0),
        "Add Audio Track",
        false,
        true,
    );
    draw_popup_menu_item(
        &mut c,
        &p,
        &f,
        Rect::new(1.0, 28.0, 178.0, 24.0),
        "Add MIDI Track",
        true,
        true,
    );
    draw_popup_menu_item(
        &mut c,
        &p,
        &f,
        Rect::new(1.0, 52.0, 178.0, 24.0),
        "Add Folder",
        false,
        false,
    );
    c.restore();
    c.save();
    c.translate(240.0, 270.0);
    draw_tooltip(
        &mut c,
        &p,
        &f,
        "Where this channel's sound goes",
        210.0,
        24.0,
    );
    c.restore();
    c.fill_rect(Rect::new(0.0, 0.0, 0.0, 0.0), Color::BLACK);
    draw_title_bar(&mut c, &p, &f, 900.0, None, None, true);
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
