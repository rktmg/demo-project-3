//! Tooltips through the real shell (checkpoint 08cm): 600 ms delay, texts of the original, kept on the same control,
//! hidden on press / menu / when off.
//! AUTOMATED headless tests.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-tip-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 5;
    sh.app.clear_history();
    sh
}

fn rest(sh: &mut StudioShell, x: f32, y: f32, secs: f64) {
    sh.app.mouse_move(x, y);
    sh.app.tick(secs);
}

fn chip_point(sh: &StudioShell) -> (f32, f32) {
    let z = yamaar_ui::studio::lower_zone_rect();
    let names: Vec<String> = sh
        .app
        .studio
        .rack
        .patterns
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let r = yamaar_ui::beatstation::chip_rects(&names)[0];
    (z.x + r.x + 4.0, z.y + r.y + 4.0)
}

#[test]
fn chip_tip_shows_after_600_ms_with_the_original_text() {
    let mut sh = shell();
    let (x, y) = chip_point(&sh);
    rest(&mut sh, x, y, 0.3);
    assert!(sh.app.tooltip_now().is_none());
    sh.app.tick(0.35);
    let (_, _, t) = sh.app.tooltip_now().expect("tip after 650 ms");
    assert!(t.starts_with("Pattern \""), "{t}");
    assert!(
        t.ends_with("double-click to rename, right-click for more"),
        "{t}"
    );
}

#[test]
fn moving_pressing_and_menus_hide_the_tip() {
    let mut sh = shell();
    let (x, y) = chip_point(&sh);
    rest(&mut sh, x, y, 0.7);
    assert!(sh.app.tooltip_now().is_some());
    // JUCE `TooltipWindow`: a small move on the same control keeps the tip where it is (no flicker); only leaving the
    // control, a press, a menu or a drag takes it away
    sh.app.mouse_move(x + 1.0, y);
    assert!(
        sh.app.tooltip_now().is_some(),
        "a small move on the same control keeps the tip"
    );
    sh.app.tick(0.7);
    assert!(sh.app.tooltip_now().is_some());
    sh.app.mouse_down(x, y);
    sh.app.mouse_up();
    assert!(sh.app.tooltip_now().is_none(), "a press hides it");
    sh.app.tick(0.7);
    assert!(
        sh.app.tooltip_now().is_none(),
        "and it stays hidden until the pointer moves"
    );
    sh.app.context_click(x, y);
    sh.app.mouse_move(x, y + 1.0);
    sh.app.tick(0.7);
    assert!(sh.app.tooltip_now().is_none(), "not while a menu is open");
}

#[test]
fn tooltips_can_be_switched_off() {
    let mut sh = shell();
    let (x, y) = chip_point(&sh);
    sh.app.tooltips_on = false;
    rest(&mut sh, x, y, 1.0);
    assert!(sh.app.tooltip_now().is_none());
    sh.app.tooltips_on = true;
    assert!(sh.app.tooltip_now().is_some());
}

#[test]
fn tick_reports_when_the_tip_appears() {
    let mut sh = shell();
    let (x, y) = chip_point(&sh);
    sh.app.mouse_move(x, y);
    assert!(!sh.app.tick(0.3));
    assert!(sh.app.tick(0.4), "the picture changes when the tip shows");
    assert!(!sh.app.tick(0.1));
}

#[test]
fn track_header_tips() {
    let mut sh = shell();
    sh.app.studio.open_page = 0;
    // track 0: name area, then the buttons at header-local y 29..49 (R at x 9, M at x 33)
    rest(&mut sh, 325.0 + 60.0, 144.0 + 10.0, 0.7);
    let (_, _, t) = sh.app.tooltip_now().expect("name tip");
    assert_eq!(t, "Double-click to rename");
    let tr = &sh.app.studio.tracks[0];
    let (mx, my) = (
        325.0 + if tr.header.show_arm { 33.0 } else { 9.0 } + 4.0,
        144.0 + 39.0,
    );
    rest(&mut sh, mx, my, 0.7);
    let (_, _, t) = sh.app.tooltip_now().expect("mute tip");
    assert!(t == "Mute" || t.starts_with("Mute:"), "{t}");
    let (rx, ry) = (325.0 + 13.0, 144.0 + 39.0);
    if sh.app.studio.tracks[0].header.show_arm {
        rest(&mut sh, rx, ry, 0.7);
        let (_, _, t) = sh.app.tooltip_now().expect("arm tip");
        assert!(t.starts_with("Record arm"), "{t}");
    }
    rest(&mut sh, 5.0, 5.0, 0.7);
    assert!(
        sh.app.tooltip_now().is_none(),
        "nothing under the pointer, no tip"
    );
}

#[test]
fn channel_row_tips() {
    let mut sh = shell();
    let z = yamaar_ui::studio::lower_zone_rect();
    assert!(!sh.app.studio.rack.channels.is_empty());
    let at = |r: yamaar_gfx::Rect| (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    let (x, y) = at(yamaar_ui::beatstation::volume_knob(0));
    rest(&mut sh, x, y, 0.7);
    assert_eq!(
        sh.app.tooltip_now().unwrap().2,
        "Channel volume (double-click to reset)"
    );
    let (x, y) = at(yamaar_ui::beatstation::pan_knob(0));
    rest(&mut sh, x, y, 0.7);
    assert_eq!(
        sh.app.tooltip_now().unwrap().2,
        "Channel pan (double-click to centre)"
    );
    let (x, y) = at(yamaar_ui::beatstation::name_area(0));
    rest(&mut sh, x - 40.0, y, 0.7);
    assert!(sh
        .app
        .tooltip_now()
        .unwrap()
        .2
        .starts_with("Click to select, double-click to rename"));
    let (x, y) = (
        z.x + yamaar_ui::beatstation::CONTROLS_W + 5.0,
        z.y + yamaar_ui::beatstation::row_y(0) + 5.0,
    );
    rest(&mut sh, x, y, 0.7);
    let t = sh.app.tooltip_now().unwrap().2;
    assert!(
        t.starts_with("Step 1 (")
            && t.ends_with("Click to switch, drag to paint, right-click to clear."),
        "{t}"
    );
}

#[test]
fn route_and_mixer_tips() {
    let mut sh = shell();
    let z = yamaar_ui::studio::lower_zone_rect();
    let r = yamaar_ui::beatstation::route_btn(0);
    rest(&mut sh, z.x + r.x + 5.0, z.y + r.y + 5.0, 0.7);
    let t = sh.app.tooltip_now().unwrap().2;
    assert!(t.starts_with("Mixer destination: "), "{t}");
    assert!(t.ends_with("Click to change."), "{t}");
    // the mixer's first strip: its input box
    sh.app.studio.open_page = 0;
    let area_y = yamaar_ui::studio::mixer_y();
    let s = sh.app.studio.strip_rows();
    assert!(!s.is_empty());
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 300.0, &strips[0]);
    let inp = g.input.expect("an input box");
    rest(&mut sh, 325.0 + inp.x + 5.0, area_y + inp.y + 3.0, 0.7);
    assert_eq!(
        sh.app.tooltip_now().unwrap().2,
        "Input of this channel (click to change)"
    );
}

#[test]
fn mixer_output_and_meter_tips() {
    let mut sh = shell();
    sh.app.studio.open_page = 0;
    let area_y = yamaar_ui::studio::mixer_y();
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 300.0, &strips[0]);
    let out = g.output.expect("an output box");
    rest(&mut sh, 325.0 + out.x + 5.0, area_y + out.y + 3.0, 0.7);
    assert_eq!(
        sh.app.tooltip_now().unwrap().2,
        "Output of this channel (click to see or change)"
    );
    rest(
        &mut sh,
        325.0 + g.meter.x + 3.0,
        area_y + g.meter.y + 10.0,
        0.7,
    );
    assert!(sh
        .app
        .tooltip_now()
        .unwrap()
        .2
        .starts_with("Level (post-fader"));
}
