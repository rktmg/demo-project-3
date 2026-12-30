//! The Compact and Comfortable layouts of the Home page: the gaps between the cards, the list row pitch, the places of
//! the cards below Pinned Projects, the Layout button, and the choice kept for the next start; and that every control of
//! every page can be reached in every window size.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::dashboard::{self as dash, DashAction};
use yamaar_ui::dashboard_pages::{page_buttons, DASH_SETTINGS_PAGE};

static LOCK: Mutex<()> = Mutex::new(());

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-dash-layout-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh
}

fn click(sh: &mut StudioShell, logical: (f32, f32)) {
    let (px, py) = sh.to_device(logical.0, logical.1);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
}

fn press_on(sh: &mut StudioShell, page: usize, action: &DashAction) {
    let r: Rect = page_buttons(page, &sh.app.dashboard)
        .into_iter()
        .find(|b| &b.1 == action)
        .unwrap_or_else(|| panic!("page {page} has no {action:?} button"))
        .2;
    click(sh, (r.x + 10.0, r.y + 5.0));
    sh.pump(Some(Duration::ZERO));
}

fn settings_page(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    sh.pump(Some(Duration::ZERO));
}

fn layout_saved(dir: &Path) -> String {
    let text = std::fs::read_to_string(dir.join("dashboard-preferences.json")).unwrap_or_default();
    yamaar_project::json::parse(&text, 32)
        .ok()
        .and_then(|v| {
            v.as_obj()
                .and_then(|o| o.get("layout"))
                .and_then(|s| s.as_str().map(str::to_string))
        })
        .unwrap_or_default()
}

/// The cards of the right column, top to bottom.
fn side_cards(st: &dash::DashboardState) -> [Rect; 3] {
    [
        dash::pinned_card(st),
        dash::activity_card(st),
        dash::export_card(st),
    ]
}

#[test]
fn the_comfortable_layout_keeps_one_gap_between_the_home_cards() {
    let (_g, dir) = setup("comfortable");
    let sh = shell(&dir);
    let st = &sh.app.dashboard;
    assert!(!st.compact, "comfortable is the default");
    assert_eq!(dash::home_gap(st), 12.0);
    let [pinned, activity, export] = side_cards(st);
    assert_eq!(activity.y - pinned.bottom(), 12.0, "the gap under Pinned");
    assert_eq!(export.y - activity.bottom(), 12.0, "under Recent Activity");
    assert_eq!(dash::startup_row(st).y - export.bottom(), 12.0);
    let b = dash::export_button(st);
    assert!(
        b.y > export.y && b.bottom() < export.bottom(),
        "in its card"
    );
    assert_eq!(dash::recent_card(st).y, pinned.y, "both columns start");
}

#[test]
fn the_compact_layout_tightens_the_gaps_between_the_home_cards() {
    let (_g, dir) = setup("compact-gaps");
    let mut sh = shell(&dir);
    let comfortable = dash::startup_row(&sh.app.dashboard).y;
    sh.app.dashboard.compact = true;
    let st = &sh.app.dashboard;
    assert_eq!(dash::home_gap(st), 8.0);
    let [pinned, activity, export] = side_cards(st);
    assert_eq!(activity.y - pinned.bottom(), 8.0);
    assert_eq!(
        export.y - activity.bottom(),
        8.0,
        "the gap under Recent Activity"
    );
    // the buttons and the startup row move with their cards
    let b = dash::export_button(st);
    assert!(
        b.y > export.y && b.bottom() < export.bottom(),
        "in its card"
    );
    assert_eq!(dash::startup_row(st).y - export.bottom(), 8.0);
    assert!(dash::startup_row(st).y < comfortable, "the page is shorter");
}

#[test]
fn the_compact_layout_has_shorter_list_rows_than_the_comfortable_one() {
    let (_g, dir) = setup("compact-rows");
    let mut sh = shell(&dir);
    let step = |sh: &StudioShell| {
        let st = &sh.app.dashboard;
        let pinned = dash::pinned_row_rect(st, 1).y - dash::pinned_row_rect(st, 0).y;
        (dash::recent_row_rect(st, 0).h, pinned)
    };
    let comfortable = step(&sh);
    sh.app.dashboard.compact = true;
    let compact = step(&sh);
    assert!(compact.0 < comfortable.0, "smaller covers");
    // the rows are the original's 40 and 46
    assert_eq!((compact.1, comfortable.1), (40.0, 46.0));
}

/// Every page at every window size: a control lies in the page, no button covers another, and each control answers
/// somewhere (a card's buttons lie on the card, so the card answers beside them).
#[test]
fn every_control_of_every_page_can_be_reached_at_every_window_size() {
    let (_g, dir) = setup("reach");
    for (w, h) in [
        (1200u32, 640u32),
        (1100, 700),
        (1480, 900),
        (1920, 1080),
        (3440, 1440),
    ] {
        let mut sh = StudioShell::headless(w, h).expect("a system font");
        sh.use_config_dir(Some(dir.to_path_buf()));
        sh.app.show_dashboard();
        let projects: Vec<_> = (0..12)
            .map(|i| (format!("Song {i}"), format!("/songs/{i}")))
            .collect();
        for page in 0..dash::NAV_ITEMS.len() {
            sh.app.dashboard.page = page;
            sh.render();
            let st = &mut sh.app.dashboard;
            st.recent = projects.clone();
            st.pinned = projects[..2].to_vec();
            st.custom_templates = vec![("Mine".into(), "/templates/mine".into())];
            st.theme_names = vec!["Sunset".into()];
            let st = &sh.app.dashboard;
            let area = dash::surface::content();
            let bottom = dash::surface::size().1 + dash::max_scroll(page, st);
            let all = dash::controls(st);
            for (i, c) in all.iter().enumerate() {
                let (r, tag) = (c.rect, format!("{w}x{h} page {page} \"{}\"", c.label));
                assert!(r.w > 0.0 && r.h > 0.0, "{tag}: no size");
                assert!(
                    r.x >= area.x && r.right() <= area.right() + 0.5,
                    "{tag}: {r:?} is outside {area:?}"
                );
                assert!(r.y >= 0.0 && r.bottom() <= bottom, "{tag}: {r:?}");
                let answers = (0..40).any(|k| {
                    let p = yamaar_gfx::Point::new(
                        r.x + r.w * ((k % 8) as f32 + 0.5) / 8.0,
                        r.y + r.h * ((k / 8) as f32 + 0.5) / 5.0,
                    );
                    all.iter().position(|o| o.rect.contains(p)) == Some(i)
                });
                assert!(answers, "{tag} is covered by other controls");
                for o in &all[i + 1..] {
                    if c.look != dash::CtlLook::Own && o.look != dash::CtlLook::Own {
                        let apart = r.right() <= o.rect.x + 0.01
                            || o.rect.right() <= r.x + 0.01
                            || r.bottom() <= o.rect.y + 0.01
                            || o.rect.bottom() <= r.y + 0.01;
                        assert!(apart, "{tag} overlaps \"{}\"", o.label);
                    }
                }
            }
        }
        // the navigation: all rows and the way back are inside the window, none on another
        let slots: Vec<Rect> = (0..dash::NAV_ITEMS.len())
            .map(dash::nav_slot_rect)
            .collect();
        for p in slots.windows(2) {
            assert!(p[0].bottom() <= p[1].y, "{w}x{h}");
        }
        assert!(slots[10].bottom() <= dash::back_button().y, "{w}x{h}");
        assert!(dash::back_button().bottom() <= dash::surface::size().1);
    }
}

#[test]
fn hidden_cards_leave_no_hole_on_home() {
    let (_g, dir) = setup("reflow");
    let mut sh = shell(&dir);
    let st = &mut sh.app.dashboard;
    let (wide, foot) = (dash::recent_card(st).w, dash::activity_card(st).y);
    st.cards[dash::CARD_PINNED] = false;
    assert!(
        dash::activity_card(st).y < foot,
        "the next card takes its place"
    );
    st.cards[dash::CARD_ACTIVITY] = false;
    st.cards[dash::CARD_EXPORT] = false;
    assert!(
        dash::recent_card(st).w > wide,
        "the projects take the whole width"
    );
}

#[test]
fn the_layout_button_switches_the_layout_and_the_choice_is_kept_for_the_next_start() {
    let (_g, dir) = setup("toggle");
    let mut sh = shell(&dir);
    settings_page(&mut sh);
    assert!(!sh.app.dashboard.compact);
    let before = dash::export_button(&sh.app.dashboard).y;
    press_on(&mut sh, DASH_SETTINGS_PAGE, &DashAction::ToggleLayout);
    assert!(sh.app.dashboard.compact, "compact after the press");
    assert!(
        dash::export_button(&sh.app.dashboard).y < before,
        "the cards moved"
    );
    assert_eq!(layout_saved(&dir), "compact");

    let mut next = shell(&dir);
    assert!(next.app.dashboard.compact, "the next start is compact");
    settings_page(&mut next);
    press_on(&mut next, DASH_SETTINGS_PAGE, &DashAction::ToggleLayout);
    assert!(!next.app.dashboard.compact, "back to comfortable");
    assert_eq!(layout_saved(&dir), "comfortable");
}
