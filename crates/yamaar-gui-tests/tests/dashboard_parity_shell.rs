//! JUCE Dashboard parity through the real `StudioShell`: pinned projects, the activity log, the last export and "Show in
//! folder", Dashboard Settings (cards, Quick Access, recent count, layout, favourite sections, unpin all), high contrast,
//! and the saved preferences file. Each test clicks the rectangles the page draws, then checks the state the application
//! ends in (saved preferences, queued requests, the folder that was asked for). The pixels are not compared here.
//!
//! The configuration directory is process-wide (`YAMAAR_CONFIG_DIR`), so every test takes `LOCK` and points it at its own
//! directory first.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_app::settings_io;
use yamaar_ui::app::Screen;
use yamaar_ui::browser::ProjectRequest;
use yamaar_ui::dashboard::{
    self as dash, DashAction, DashboardState, ExportRecord, ACTIVITY_MAX, CARD_CONTINUE,
    CARD_QUICK, RECENT_MAX, RECENT_MIN,
};
use yamaar_ui::dashboard_pages::{page_buttons, DASH_SETTINGS_PAGE, STATUS_PAGE};

static LOCK: Mutex<()> = Mutex::new(());
/// Folders the Show-in-folder request asked for (the test's folder opener records them here).
static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-dash-parity-{tag}-{}", std::process::id()));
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

/// Opens the Dashboard on its Home page, the way the application does at startup.
fn dashboard(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
    sh.app.dashboard.page = 0;
}

/// A point inside the button of `action` on `page`, as the page draws it.
fn on_page(sh: &StudioShell, page: usize, action: &DashAction) -> (f32, f32) {
    let r = page_buttons(page, &sh.app.dashboard)
        .into_iter()
        .find(|b| &b.1 == action)
        .expect("the page has that button")
        .2;
    (r.x + 10.0, r.y + 10.0)
}

fn fake_opener(folder: &Path) -> Result<(), String> {
    OPENED.lock().unwrap().push(folder.to_path_buf());
    Ok(())
}

fn export(file: &Path, ok: bool) -> ExportRecord {
    ExportRecord {
        file: file.display().to_string(),
        format: "WAV 24-bit 44100 Hz".into(),
        seconds: 12.5,
        ok,
        error: if ok {
            String::new()
        } else {
            "disk full".into()
        },
        when: dash::now_secs(),
    }
}

#[test]
fn a_recent_project_is_pinned_opens_from_the_pinned_list_and_is_saved() {
    let (_g, dir) = setup("pin");
    let old = dir.join("old.yamaarproject");
    std::fs::write(&old, "{}").unwrap();
    let old_s = old.display().to_string();
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.recent = vec![("Old song".into(), old_s.clone())];

    let pin = dash::pin_button_rect(&sh.app.dashboard, 0);
    click(&mut sh, (pin.x + 10.0, pin.y + 5.0));
    assert_eq!(
        sh.app.dashboard.pinned,
        vec![("Old song".to_string(), old_s.clone())],
        "the pin button pins the recent project"
    );

    let row = dash::pinned_row_rect(&sh.app.dashboard, 0);
    click(&mut sh, (row.x + 20.0, row.y + 5.0));
    assert!(
        matches!(sh.app.project_requests.as_slice(), [ProjectRequest::OpenFile(p)] if p == &old_s),
        "a pinned row opens its project"
    );

    // saved with the other Dashboard lists, and read back by the next start
    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert_eq!(
        again.app.dashboard.pinned,
        vec![("Old song".to_string(), old_s.clone())]
    );

    // the pin button toggles: a second click unpins it
    let mut sh = again;
    dashboard(&mut sh);
    sh.app.dashboard.recent = vec![("Old song".into(), old_s)];
    let pin = dash::pin_button_rect(&sh.app.dashboard, 0);
    click(&mut sh, (pin.x + 10.0, pin.y + 5.0));
    assert!(sh.app.dashboard.pinned.is_empty(), "a second click unpins");
}

#[test]
fn unpin_all_on_dashboard_settings_clears_every_pinned_project() {
    let (_g, dir) = setup("unpin-all");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.toggle_pin("A".into(), "/a.yamaarproject".into());
    sh.app.toggle_pin("B".into(), "/b.yamaarproject".into());
    assert_eq!(sh.app.dashboard.pinned.len(), 2);
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    {
        let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::UnpinAll);
        click(&mut sh, p);
    }
    assert!(sh.app.dashboard.pinned.is_empty());
    assert_eq!(
        sh.app.dashboard.page, DASH_SETTINGS_PAGE,
        "still on the page"
    );
}

#[test]
fn the_activity_log_keeps_the_newest_fifty_entries_and_is_saved() {
    let (_g, dir) = setup("activity");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    for i in 0..(ACTIVITY_MAX + 10) {
        sh.app.log_activity(format!("event {i}"));
    }
    assert_eq!(sh.app.dashboard.activity.len(), ACTIVITY_MAX, "capped");
    assert_eq!(
        sh.app.dashboard.activity[0].1,
        format!("event {}", ACTIVITY_MAX + 9),
        "newest first"
    );
    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert_eq!(again.app.dashboard.activity.len(), ACTIVITY_MAX);
    assert_eq!(
        again.app.dashboard.activity[0].1,
        sh.app.dashboard.activity[0].1
    );
}

#[test]
fn a_finished_export_is_shown_and_its_folder_is_opened_by_show_in_folder() {
    let (_g, dir) = setup("reveal");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let out = out_dir.join("mix.wav");
    std::fs::write(&out, b"RIFF").unwrap();
    OPENED.lock().unwrap().clear();

    let mut sh = shell(&dir);
    sh.set_folder_opener(fake_opener);
    dashboard(&mut sh);
    sh.app.record_export(export(&out, true));
    assert!(
        dash::export_can_reveal(&sh.app.dashboard),
        "the file exists"
    );

    let eb = dash::export_button(&sh.app.dashboard);
    click(&mut sh, (eb.x + 10.0, eb.y + 10.0));
    sh.pump(Some(Duration::ZERO));
    assert!(
        sh.app.reveal_requests.is_empty(),
        "the request was carried out"
    );
    assert_eq!(
        *OPENED.lock().unwrap(),
        vec![out_dir.clone()],
        "the folder that holds the exported file is shown"
    );
}

#[test]
fn a_failed_export_or_a_missing_file_cannot_be_shown_in_folder() {
    let (_g, dir) = setup("reveal-no");
    OPENED.lock().unwrap().clear();
    let missing = dir.join("gone.wav");
    let mut sh = shell(&dir);
    sh.set_folder_opener(fake_opener);
    dashboard(&mut sh);

    sh.app.record_export(export(&missing, true));
    assert!(
        !dash::export_can_reveal(&sh.app.dashboard),
        "a file that is not there"
    );
    sh.app.record_export(export(&missing, false));
    assert!(
        !dash::export_can_reveal(&sh.app.dashboard),
        "a failed export"
    );

    let eb = dash::export_button(&sh.app.dashboard);
    click(&mut sh, (eb.x + 10.0, eb.y + 10.0));
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.reveal_requests.is_empty());
    assert!(OPENED.lock().unwrap().is_empty(), "no folder is opened");
}

#[test]
fn quick_access_and_home_cards_change_the_home_page_and_are_saved() {
    let (_g, dir) = setup("cards");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    let before = dash::home_buttons(&sh.app.dashboard).len();

    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    {
        let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::ToggleQuick(0));
        click(&mut sh, p);
    }
    assert!(
        !sh.app.dashboard.quick.iter().any(|q| q.as_str() == "beat"),
        "Beat is switched off"
    );
    {
        let p = on_page(
            &sh,
            DASH_SETTINGS_PAGE,
            &DashAction::ToggleCard(CARD_CONTINUE),
        );
        click(&mut sh, p);
    }
    assert!(!sh.app.dashboard.cards[CARD_CONTINUE]);
    {
        let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::ToggleLayout);
        click(&mut sh, p);
    }
    assert!(sh.app.dashboard.compact, "the layout switches to compact");
    assert_eq!(
        sh.app.dashboard.page, DASH_SETTINGS_PAGE,
        "all of it on the page"
    );
    assert_eq!(sh.app.screen, Screen::Dashboard);

    sh.app.dashboard.page = 0;
    let home = dash::home_buttons(&sh.app.dashboard);
    assert!(
        home.len() < before,
        "the Continue button and a quick button are gone"
    );
    assert!(
        home.iter().all(|b| b.1 != DashAction::Continue),
        "a hidden Continue is not on the Home page"
    );
    // the hidden button's place does nothing
    sh.app.dashboard.cards[CARD_CONTINUE] = true;
    let place = dash::home_buttons(&sh.app.dashboard)
        .into_iter()
        .find(|b| b.1 == DashAction::Continue)
        .expect("Continue when its card is on")
        .2;
    sh.app.dashboard.cards[CARD_CONTINUE] = false;
    click(&mut sh, (place.x + 10.0, place.y + 5.0));
    assert!(sh.app.project_requests.is_empty());
    assert_eq!(sh.app.screen, Screen::Dashboard);

    sh.pump(Some(Duration::ZERO));
    let again = shell(&dir);
    assert!(!again
        .app
        .dashboard
        .quick
        .iter()
        .any(|q| q.as_str() == "beat"));
    assert!(!again.app.dashboard.cards[CARD_CONTINUE]);
    assert!(again.app.dashboard.compact);
    assert!(
        again.app.dashboard.cards[CARD_QUICK],
        "the Quick Access card is still on"
    );
}

#[test]
fn the_recent_count_stays_between_three_and_thirty() {
    let (_g, dir) = setup("recent-count");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    for _ in 0..40 {
        {
            let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::RecentCount(1));
            click(&mut sh, p);
        }
    }
    assert_eq!(sh.app.dashboard.recent_count, RECENT_MAX, "the top limit");
    for _ in 0..40 {
        {
            let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::RecentCount(-1));
            click(&mut sh, p);
        }
    }
    assert_eq!(
        sh.app.dashboard.recent_count, RECENT_MIN,
        "the bottom limit"
    );
}

#[test]
fn a_favourite_section_moves_to_the_top_of_the_navigation_and_opens_its_page() {
    let (_g, dir) = setup("favourites");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    // ToggleFavorite(5) is the Studio Status section (its index in SECTION_IDS)
    {
        let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::ToggleFavorite(5));
        click(&mut sh, p);
    }
    assert_eq!(
        sh.app.dashboard.favorite_sections,
        vec!["status".to_string()]
    );
    assert_eq!(
        dash::nav_order(&sh.app.dashboard.favorite_sections)[0],
        STATUS_PAGE
    );

    sh.app.dashboard.page = 0;
    let slot = dash::nav_slot_rect(0);
    click(&mut sh, (slot.x + 20.0, slot.y + 10.0));
    assert_eq!(
        sh.app.dashboard.page, STATUS_PAGE,
        "the top slot opens the favourite"
    );

    // switching it off again restores the usual order
    sh.app.dashboard.page = DASH_SETTINGS_PAGE;
    {
        let p = on_page(&sh, DASH_SETTINGS_PAGE, &DashAction::ToggleFavorite(5));
        click(&mut sh, p);
    }
    assert!(sh.app.dashboard.favorite_sections.is_empty());
    assert_eq!(dash::nav_order(&sh.app.dashboard.favorite_sections)[0], 0);
}

#[test]
fn high_contrast_is_switched_on_from_interface_saved_and_applied_at_start() {
    let (_g, dir) = setup("contrast");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    assert!(!sh.app.theme.is_high_contrast());
    sh.app.dashboard.page = dash::INTERFACE_PAGE;
    click(
        &mut sh,
        (
            dash::contrast_switch().x + 10.0,
            dash::contrast_switch().y + 10.0,
        ),
    );
    assert!(sh.app.theme.is_high_contrast(), "the palette is switched");
    assert!(sh.app.dashboard.high_contrast);
    sh.pump(Some(Duration::ZERO));

    let again = shell(&dir);
    assert!(
        again.app.theme.is_high_contrast(),
        "restored at the next start"
    );
}

#[test]
fn a_damaged_dashboard_file_keeps_the_valid_parts_and_the_defaults_for_the_rest() {
    let (_g, dir) = setup("damaged");
    let text = r#"{
        "pinned": [{"name": "A", "key": "/x/a.yamaarproject"}, 5, {"name": "no key"}],
        "activity": [{"when": 1, "text": "ok"}, "bad", {"when": -1, "text": "negative"}, {"when": 2.5, "text": "fraction"}],
        "lastExport": {},
        "recentCount": 999,
        "cards": [false, "x", false],
        "quickAccess": ["mix", "nope", "beat"],
        "favoriteSections": ["status", "bogus", "home"],
        "layout": "weird",
        "highContrast": "yes"
    }"#;
    std::fs::write(dir.join(settings_io::DASHBOARD_FILE), text).unwrap();
    let sh = shell(&dir);
    let st: &DashboardState = &sh.app.dashboard;
    assert_eq!(
        st.pinned,
        vec![("A".to_string(), "/x/a.yamaarproject".to_string())]
    );
    assert_eq!(st.activity, vec![(1, "ok".to_string())]);
    assert!(st.last_export.is_none());
    assert_eq!(st.recent_count, RECENT_MAX, "clamped to the top limit");
    assert!(!st.cards[0], "a valid switch is read");
    assert!(st.cards[1], "a wrong type keeps the default (on)");
    assert!(!st.cards[2]);
    assert_eq!(
        st.quick,
        vec!["beat".to_string(), "mix".to_string()],
        "unknown ids dropped, usual order"
    );
    assert_eq!(
        st.favorite_sections,
        vec!["home".to_string(), "status".to_string()]
    );
    assert!(!st.compact, "an unknown layout keeps the default");
    assert!(!st.high_contrast, "a wrong type keeps the default");
}

#[test]
fn the_dashboard_state_survives_a_save_and_load_unchanged() {
    let (_g, dir) = setup("round-trip");
    let mut sh = shell(&dir);
    dashboard(&mut sh);
    sh.app
        .toggle_pin("Pinned".into(), "/p.yamaarproject".into());
    sh.app.log_activity("Saved song".into());
    sh.app.record_export(export(&dir.join("x.wav"), false));
    sh.app.dashboard.recent_count = 12;
    sh.app.dashboard.compact = true;
    sh.app.dashboard.favorite_sections = vec!["samples".into()];
    settings_io::save_dashboard_state(&dir, &sh.app.dashboard).unwrap();

    let mut back = DashboardState::default();
    settings_io::load_dashboard_state(&dir, &mut back);
    assert_eq!(back.pinned, sh.app.dashboard.pinned);
    assert_eq!(back.activity, sh.app.dashboard.activity);
    assert_eq!(back.last_export, sh.app.dashboard.last_export);
    assert_eq!(back.recent_count, 12);
    assert!(back.compact);
    assert_eq!(back.favorite_sections, vec!["samples".to_string()]);
    assert_eq!(back.cards, sh.app.dashboard.cards);
    assert_eq!(back.quick, sh.app.dashboard.quick);
}
