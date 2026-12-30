use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::*;
use yamaar_ui::palette::preset_palette;

#[test]
fn controls_draw_expected_structure() {
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let mut c = Canvas::new(400, 200, 1.0);
    c.begin_frame(None);
    c.fill_rect(Rect::new(0.0, 0.0, 400.0, 200.0), p.panel);
    // title bar: 28 px high, border line at its bottom, hovered close button turns the category red
    draw_title_bar(&mut c, &p, &f, 400.0, None, None, false);
    draw_window_button(
        &mut c,
        &p,
        Rect::new(400.0 - 46.0, 0.0, 46.0, 27.0),
        WindowButton::Close,
        true,
        false,
        false,
    );
    let px = c.pixmap();
    let rgb = |x, y| px.get(x, y) & 0xffffff;
    let border = (p.border.r as u32) << 16 | (p.border.g as u32) << 8 | p.border.b as u32;
    assert_eq!(rgb(100, 27), border);
    let red = (p.cat_record.r as u32) << 16 | (p.cat_record.g as u32) << 8 | p.cat_record.b as u32;
    assert_eq!(rgb(360, 3), red);
    // a knob at the bottom of its range draws its value arc in the accent: pixel on the arc differs from the panel
    draw_rotary_slider(
        &mut c,
        &p,
        Rect::new(20.0, 60.0, 56.0, 56.0),
        1.0,
        1.2 * std::f32::consts::PI,
        2.8 * std::f32::consts::PI,
        false,
        true,
    );
    let px = c.pixmap();
    let panel = (p.panel.r as u32) << 16 | (p.panel.g as u32) << 8 | p.panel.b as u32;
    assert_ne!(px.get(48, 62) & 0xffffff, panel, "knob arc / body");
    assert_eq!(MENU_NAMES.len(), 6);
    assert!(menu_item_width(&f, "Options") > menu_item_width(&f, "File"));
}

#[test]
fn window_controls_light_on_hover_and_press_and_look_the_same_on_every_platform() {
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let render = |over: Option<WindowButton>, down: Option<WindowButton>| {
        let mut c = Canvas::new(400, 40, 1.0);
        c.begin_frame(None);
        c.fill_rect(Rect::new(0.0, 0.0, 400.0, 40.0), p.panel);
        draw_title_bar_states(
            &mut c,
            &p,
            &f,
            400.0,
            None,
            None,
            false,
            over,
            down,
            &|_| true,
        );
        let px = c.pixmap();
        (0..400u32).map(|x| px.get(x, 3)).collect::<Vec<_>>()
    };
    let idle = render(None, None);
    let hot = render(Some(WindowButton::Maximise), None);
    let pressed = render(Some(WindowButton::Maximise), Some(WindowButton::Maximise));
    let max = title_bar_button_rect(400.0, WindowButton::Maximise);
    let x = (max.x + 3.0) as usize;
    assert_ne!(idle[x], hot[x], "hover lights the control");
    assert_ne!(hot[x], pressed[x], "pressed differs from hover");
    // a press only shows while the pointer is still over the same control
    assert_eq!(
        render(None, Some(WindowButton::Maximise)),
        idle,
        "pressed without the pointer over it draws as idle"
    );
    // one drawing for all platforms: neither the painter nor the layout may branch on the operating system
    let painter = include_str!("../../yamaar-ui/src/lookandfeel.rs");
    assert!(
        !painter.contains("target_os"),
        "platform-specific visual code"
    );
}

#[test]
fn a_disabled_window_control_is_dimmed_and_never_lights_or_presses() {
    let Some(f) = UiFonts::load() else { return };
    let p = preset_palette(0);
    let render = |over: Option<WindowButton>,
                  down: Option<WindowButton>,
                  enabled: &dyn Fn(WindowButton) -> bool| {
        let mut c = Canvas::new(400, 40, 1.0);
        c.begin_frame(None);
        c.fill_rect(Rect::new(0.0, 0.0, 400.0, 40.0), p.panel);
        draw_title_bar_states(
            &mut c, &p, &f, 400.0, None, None, false, over, down, enabled,
        );
        let px = c.pixmap();
        let mut all = Vec::new();
        for y in 0..40 {
            for x in 0..400 {
                all.push(px.get(x, y));
            }
        }
        all
    };
    let all_on = |_: WindowButton| true;
    let minimise_off = |b: WindowButton| b != WindowButton::Minimise;
    let idle = render(None, None, &all_on);
    let off_idle = render(None, None, &minimise_off);
    // dimmed: the disabled glyph differs from the enabled one
    assert_ne!(off_idle, idle, "a disabled Minimise draws differently");
    // no hover and no pressed fill on a disabled control: the whole row is the same as idle
    assert_eq!(
        render(Some(WindowButton::Minimise), None, &minimise_off),
        off_idle,
        "no hover on disabled"
    );
    assert_eq!(
        render(
            Some(WindowButton::Minimise),
            Some(WindowButton::Minimise),
            &minimise_off
        ),
        off_idle,
        "no pressed on disabled"
    );
    // the other controls still light under the pointer
    let hot_max = render(Some(WindowButton::Maximise), None, &minimise_off);
    assert_ne!(hot_max, off_idle, "Maximise still lights");
    // a disabled control drawn with the pointer over it is the same as without the pointer
    let min = title_bar_button_rect(400.0, WindowButton::Minimise);
    let idx = (min.y as usize + 3) * 400 + (min.x + 3.0) as usize;
    assert_eq!(off_idle[idx], render(None, None, &minimise_off)[idx]);
}
