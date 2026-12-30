//! Step 1 of the Sidebar Tooltip + Navigation campaign: the 8 rail buttons (Browser, Projects, Instrument, Effect,
//! Sample, Render, Setting, Dashboard) show only their own name as a tooltip (JUCE `SidebarIconButton::setTooltip`,
//! built from `sidebar::order`'s `title` for the first 7 and the Dashboard button's own literal name) - no
//! description, no extra wording. Timing, single-tip-at-a-time and dismiss-on-leave are the shared `tooltip` engine
//! (see `tooltip.rs` unit tests and `tooltip_coverage_shell.rs`); this file is the sidebar's own text and reach.
//! AUTOMATED headless.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-railtips-{}-{}",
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
    sh.app.set_show_tooltips(true);
    sh.app.clear_history();
    sh
}

/// The rail button centre for index `i` (0 = Browser ... 6 = Setting, 7 = Dashboard): `sidebar_pages.rs`'s `rail()`.
fn rail(i: usize) -> (f32, f32) {
    (22.0, 52.0 + 6.0 + i as f32 * 38.0 + 17.0)
}

fn tip_at(sh: &mut StudioShell, at: (f32, f32)) -> Option<String> {
    sh.app.mouse_move(at.0, at.1);
    sh.app.tick(0.7);
    sh.app.tooltip_now().map(|t| t.2)
}

const NAMES: [&str; 8] = [
    "Browser",
    "Projects",
    "Instrument",
    "Effect",
    "Sample",
    "Render",
    "Setting",
    "Dashboard",
];

#[test]
fn each_rail_button_shows_only_its_own_name() {
    let mut sh = shell();
    for (i, &name) in NAMES.iter().enumerate() {
        let t = tip_at(&mut sh, rail(i));
        assert_eq!(t.as_deref(), Some(name), "button {i}");
    }
}

#[test]
fn the_tooltip_appears_after_the_delay_and_not_before() {
    let mut sh = shell();
    sh.app.mouse_move(rail(0).0, rail(0).1);
    sh.app.tick(0.3);
    assert!(
        sh.app.tooltip_now().is_none(),
        "nothing yet: under the 600 ms delay"
    );
    sh.app.tick(0.4); // 0.7 s total, past the 600 ms delay
    assert_eq!(
        sh.app.tooltip_now().map(|t| t.2).as_deref(),
        Some("Browser")
    );
}

#[test]
fn the_tooltip_hides_when_the_pointer_leaves_the_button() {
    let mut sh = shell();
    assert_eq!(
        tip_at(&mut sh, rail(0)).as_deref(),
        Some("Browser"),
        "showing over the Browser button"
    );
    // moves well away from every rail button and every other tipped control
    sh.app.mouse_move(700.0, 500.0);
    sh.app.tick(0.1);
    assert!(
        sh.app.tooltip_now().is_none(),
        "gone once the pointer left the button"
    );
}

#[test]
fn moving_between_rail_buttons_never_shows_two_tooltips_at_once() {
    let mut sh = shell();
    assert_eq!(tip_at(&mut sh, rail(0)).as_deref(), Some("Browser"));
    // JUCE `TooltipWindow`: moving onto another tipped control replaces the tip at once, never alongside it
    sh.app.mouse_move(rail(2).0, rail(2).1);
    sh.app.tick(0.0);
    let shown = sh.app.tooltip_now();
    assert_eq!(
        shown.map(|t| t.2).as_deref(),
        Some("Instrument"),
        "exactly one tip, and it is the new button's"
    );
}

#[test]
fn sweeping_the_whole_rail_twice_always_shows_the_hovered_buttons_own_name() {
    // repeated switching (Step 2's own navigation requirement) must never leave a stale or borrowed tip behind.
    let mut sh = shell();
    for _ in 0..2 {
        for (i, &name) in NAMES.iter().enumerate() {
            assert_eq!(
                tip_at(&mut sh, rail(i)).as_deref(),
                Some(name),
                "pass over button {i}"
            );
        }
    }
}
