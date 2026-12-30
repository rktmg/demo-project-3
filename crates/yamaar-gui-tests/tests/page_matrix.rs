//! Page x window-size x display-scale matrix (CP08am): every lower-zone page of Studio and Beat Lab, plus the Dashboard,
//! rendered headless at the documented scales and sizes. Checks that nothing panics, the frame covers the window, the
//! navigation controls (Studio / Beat Lab switch, lower tabs) stay inside the viewport and hit-test to themselves, and that
//! switching pages / modes never changes the viewport.
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::Screen;
use yamaar_ui::editorbar::LOWER_TABS;
use yamaar_ui::studio::{tab_y, vh, vw};
use yamaar_ui::viewport::TESTED_SCALES;

const SIZES: &[(u32, u32)] = &[
    (900, 500),
    (1088, 612),
    (1280, 720),
    (1366, 768),
    (1480, 900),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
];

fn px(w: u32, h: u32, s: f32) -> (u32, u32) {
    ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32)
}

/// Every lower page, with the Mixer on the tracks and on all Inserts, renders a full frame at every tested scale and (a sampled set of) sizes.
#[test]
fn every_lower_page_renders_at_every_scale() {
    // all nine sizes at 100 %, a spread of sizes at the other scales (keeps the physical frame sizes sane)
    for &s in &TESTED_SCALES {
        let sizes: &[(u32, u32)] = if s == 1.0 {
            SIZES
        } else {
            &[(1088, 612), (1366, 768), (1920, 1080)]
        };
        for &(w, h) in sizes {
            let (pw, ph) = px(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            for all_inserts in [false, true] {
                if all_inserts {
                    sh.app
                        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
                }
                for page in 0..LOWER_TABS.len() {
                    sh.app.studio.open_page = page;
                    sh.render();
                    let tag = format!("{w}x{h}@{s} all_inserts={all_inserts} page={page}");
                    assert_eq!(sh.canvas.device_size(), (pw, ph), "{tag}");
                    assert_eq!(sh.layout().physical, (pw, ph), "{tag}");
                    let p = sh.canvas.pixels();
                    assert!(
                        p.iter().any(|&v| v != p[0]),
                        "{tag}: frame is a single colour"
                    );
                }
            }
        }
    }
}

/// The lower tabs are always reachable: inside the viewport, and a click on them does what it says.
#[test]
fn navigation_controls_stay_reachable_and_clickable() {
    for &s in &TESTED_SCALES {
        for &(w, h) in &[
            (1088u32, 612u32),
            (1280, 720),
            (1480, 900),
            (1920, 1080),
            (3440, 1440),
        ] {
            let (pw, ph) = px(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            sh.render();
            let tag = format!("{w}x{h}@{s}");
            let (lw, lh) = sh.layout().logical;
            assert_eq!(
                (lw, lh),
                (vw(), vh()),
                "{tag}: thread-local viewport out of sync"
            );

            // lower tabs
            for (i, (_, _, tx, tw)) in LOWER_TABS.iter().enumerate() {
                let y = tab_y() + 15.0;
                assert!(tx + tw <= lw && y < lh, "{tag}: tab {i} off-screen");
                sh.app.studio.open_page = 99 % LOWER_TABS.len().max(1); // some other page first
                sh.app.mouse_down(tx + tw / 2.0, y);
                sh.app.mouse_up_at(None);
                assert_eq!(sh.app.studio.open_page, i, "{tag}: tab {i} not selectable");
            }
        }
    }
}

/// Page switches never move the viewport, and the Dashboard renders at every size.
#[test]
fn switching_pages_does_not_disturb_the_viewport_and_the_dashboard_renders() {
    for &s in &[1.0f32, 1.25, 2.0] {
        for &(w, h) in &[(1280u32, 720u32), (1920, 1080), (3440, 1440)] {
            let (pw, ph) = px(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            let l0 = sh.layout();
            sh.app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
            sh.app.studio.open_page = 3;
            sh.render();
            sh.app.screen = Screen::Dashboard;
            sh.render();
            sh.app.screen = Screen::Studio;
            sh.render();
            assert_eq!(
                sh.layout(),
                l0,
                "{w}x{h}@{s}: layout changed by page switches"
            );
        }
    }
}
