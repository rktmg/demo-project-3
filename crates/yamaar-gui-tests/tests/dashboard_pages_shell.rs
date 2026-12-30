//! The Dashboard's Tutorials & Updates and About pages through the real shell (checkpoint 08ct): the navigation entries
//! open them, the wheel scrolls a long page, and the pages paint. AUTOMATED headless tests (no pixel comparison).

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Canvas;
use yamaar_ui::app::Screen;
use yamaar_ui::dashboard_pages::{max_scroll, ABOUT_PAGE, TUTORIALS_PAGE};

fn shell() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.app.screen = Screen::Dashboard;
    sh
}

fn open(sh: &mut StudioShell, page: usize) {
    let (px, py) = sh.to_device(100.0, yamaar_ui::dashboard::nav_slot_rect(page).y + 14.0);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    assert_eq!(sh.app.dashboard.page, page);
}

#[test]
fn the_navigation_opens_the_text_pages() {
    let mut sh = shell();
    open(&mut sh, TUTORIALS_PAGE);
    assert!(sh.app.dashboard.shortcuts_text.contains("Always available"));
    open(&mut sh, ABOUT_PAGE);
    open(&mut sh, 0);
}

#[test]
fn a_long_page_scrolls_with_the_wheel_and_a_short_one_does_not() {
    let mut sh = shell();
    open(&mut sh, TUTORIALS_PAGE);
    let max = max_scroll(TUTORIALS_PAGE, &sh.app.dashboard);
    assert!(max > 0.0, "the Tutorials page is longer than the window");
    assert!(sh.app.wheel(800.0, 400.0, 0.0, 3.0));
    assert!(sh.app.dashboard.scroll > 0.0);
    for _ in 0..200 {
        sh.app.wheel(800.0, 400.0, 0.0, 5.0);
    }
    assert_eq!(sh.app.dashboard.scroll, max, "stops at the end");
    assert!(sh.app.wheel(800.0, 400.0, 0.0, -1000.0));
    assert_eq!(sh.app.dashboard.scroll, 0.0);
    open(&mut sh, ABOUT_PAGE);
    assert_eq!(max_scroll(ABOUT_PAGE, &sh.app.dashboard), 0.0);
    assert!(!sh.app.wheel(800.0, 400.0, 0.0, 3.0));
}

#[test]
fn opening_another_page_starts_at_the_top() {
    let mut sh = shell();
    open(&mut sh, TUTORIALS_PAGE);
    sh.app.wheel(800.0, 400.0, 0.0, 3.0);
    open(&mut sh, ABOUT_PAGE);
    assert_eq!(sh.app.dashboard.scroll, 0.0);
}

#[test]
fn both_pages_paint_something_different_from_home() {
    let Some(f) = yamaar_ui::lcd::UiFonts::load() else {
        return;
    };
    let pal = yamaar_ui::palette::preset_palette(0);
    let mut sh = shell();
    let mut frames = vec![];
    for page in [0, TUTORIALS_PAGE, ABOUT_PAGE] {
        open(&mut sh, page);
        let mut c = Canvas::new(1480, 900, 1.0);
        c.begin_frame(None);
        yamaar_ui::dashboard::draw_dashboard(&mut c, &pal, &f, &sh.app.dashboard);
        let px = c.pixmap();
        let sum: u64 = (0..900)
            .step_by(3)
            .flat_map(|y| (252..1480).step_by(3).map(move |x| (x, y)))
            .map(|(x, y)| u64::from(px.get(x, y)))
            .sum();
        frames.push(sum);
    }
    assert!(frames[0] != frames[1] && frames[1] != frames[2] && frames[0] != frames[2]);
}
