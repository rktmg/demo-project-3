//! Dashboard behaviour through the real `StudioShell`: the Home button, startup (Dashboard on / last valid project), the
//! Dashboard's recent list and the unsaved-changes question before a project is replaced. These tests check the state the
//! application ends in (screen, open project, saved preferences, queued requests), not how the page looks.
//!
//! The recent list and the preferences live in the configuration directory, which is process-wide (`YAMAAR_CONFIG_DIR`),
//! so every test takes `LOCK` and points the variable at its own directory first.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_app::settings_io;
use yamaar_ui::app::{AppKey, Screen};
use yamaar_ui::browser::ProjectRequest;
use yamaar_ui::dashboard::recent_row_rect;

static LOCK: Mutex<()> = Mutex::new(());

/// Logical centre of Home's button in the rail (the eighth button, directly below Settings).
const HOME_RAIL: (f32, f32) = (22.0, 52.0 + 6.0 + 7.0 * 38.0 + 17.0);
/// Logical position of the Dashboard's "Back to Studio" button.
fn back_to_studio() -> (f32, f32) {
    let r = yamaar_ui::dashboard::back_button();
    (r.x + 40.0, r.y + 12.0)
}

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!(
        "yamaar-dash-behaviour-{tag}-{}",
        std::process::id()
    ));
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

fn write_project(dir: &Path, file: &str) -> (PathBuf, String) {
    let p = yamaar_app::project_view::sample_project();
    let path = dir.join(file);
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    (path, p.name.clone())
}

#[test]
fn the_home_button_under_settings_shows_the_dashboard_and_keeps_the_project() {
    let (_g, dir) = setup("home");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    let tracks = sh.app.studio.tracks.len();
    let name = sh.app.studio.project_name.clone();
    let path = sh.project_path().map(str::to_string);
    assert_eq!(sh.app.screen, Screen::Studio);

    click(&mut sh, HOME_RAIL);
    assert_eq!(sh.app.screen, Screen::Dashboard, "Home shows the Dashboard");
    assert_eq!(
        sh.app.studio.project_name, name,
        "the project is not replaced"
    );
    assert_eq!(sh.app.studio.tracks.len(), tracks);
    assert_eq!(sh.project_path().map(str::to_string), path);
    assert!(
        sh.app.project_requests.is_empty(),
        "Home queues no project request: {:?}",
        sh.app.project_requests
    );

    click(&mut sh, back_to_studio());
    assert_eq!(sh.app.screen, Screen::Studio, "Back to Studio returns");
    assert_eq!(sh.app.studio.project_name, name);
    assert_eq!(sh.app.studio.tracks.len(), tracks);
}

#[test]
fn with_startup_on_the_dashboard_opens_over_an_empty_project() {
    let (_g, dir) = setup("startup-on");
    let mut sh = shell(&dir);
    assert!(sh.app.dashboard.show_on_startup, "on by default");
    sh.start_without_file(false);
    assert_eq!(sh.app.screen, Screen::Dashboard);
    assert_eq!(sh.app.studio.project_name, "Empty Project");
}

#[test]
fn with_startup_off_the_last_valid_project_comes_back() {
    let (_g, dir) = setup("startup-off");
    let (path, name) = write_project(&dir, "song.yamaarproject");
    settings_io::save_show_on_startup(&dir, false).unwrap();
    {
        let mut first = shell(&dir);
        first.app.note_recent_project(&path.display().to_string());
    }
    let mut sh = shell(&dir);
    assert!(!sh.app.dashboard.show_on_startup);
    sh.start_without_file(false);
    assert_eq!(
        sh.app.screen,
        Screen::Studio,
        "the project opens in the Studio"
    );
    assert_eq!(sh.app.studio.project_name, name);
    assert_eq!(sh.project_path(), Some(path.display().to_string().as_str()));
}

#[test]
fn with_startup_off_and_no_valid_project_the_dashboard_opens() {
    let (_g, dir) = setup("startup-none");
    settings_io::save_show_on_startup(&dir, false).unwrap();
    {
        let mut first = shell(&dir);
        first
            .app
            .note_recent_project(&dir.join("gone.yamaarproject").display().to_string());
    }
    let mut sh = shell(&dir);
    sh.start_without_file(false);
    assert_eq!(sh.app.screen, Screen::Dashboard);
    assert_eq!(sh.app.studio.project_name, "Empty Project");
    assert!(
        sh.app.dashboard.notice.is_empty(),
        "nothing failed: no notice"
    );
}

#[test]
fn with_startup_off_a_damaged_last_project_opens_the_dashboard_and_says_so() {
    let (_g, dir) = setup("startup-damaged");
    let bad = dir.join("bad.yamaarproject");
    std::fs::write(&bad, "this is not a project").unwrap();
    settings_io::save_show_on_startup(&dir, false).unwrap();
    {
        let mut first = shell(&dir);
        first.app.note_recent_project(&bad.display().to_string());
    }
    let mut sh = shell(&dir);
    sh.start_without_file(false);
    assert_eq!(sh.app.screen, Screen::Dashboard);
    assert_eq!(sh.app.studio.project_name, "Empty Project");
    assert!(
        sh.app.dashboard.notice.contains("could not be opened"),
        "{}",
        sh.app.dashboard.notice
    );
}

#[test]
fn the_startup_preference_is_saved_and_a_damaged_file_means_on() {
    let (_g, dir) = setup("prefs");
    assert!(settings_io::load_show_on_startup(&dir), "no file: on");
    std::fs::write(dir.join(settings_io::DASHBOARD_FILE), "{ broken").unwrap();
    assert!(settings_io::load_show_on_startup(&dir), "damaged file: on");
    settings_io::save_show_tooltips(&dir, false).unwrap();
    settings_io::save_show_on_startup(&dir, false).unwrap();
    assert!(!settings_io::load_show_on_startup(&dir));
    settings_io::save_show_on_startup(&dir, true).unwrap();
    assert!(settings_io::load_show_on_startup(&dir));
    assert!(
        !settings_io::load_show_tooltips(&dir),
        "other keys are kept"
    );
}

#[test]
fn toggling_startup_on_the_dashboard_marks_the_preference_for_saving() {
    let (_g, dir) = setup("toggle");
    let mut sh = shell(&dir);
    assert!(!sh.app.take_prefs_changed());
    sh.app.set_show_on_startup(false);
    assert!(!sh.app.dashboard.show_on_startup);
    assert!(
        sh.app.take_prefs_changed(),
        "the change is marked for saving"
    );
    sh.app.set_show_on_startup(false);
    assert!(!sh.app.take_prefs_changed(), "the same value marks nothing");
}

#[test]
fn a_recent_project_that_is_gone_is_not_listed() {
    let (_g, dir) = setup("gone");
    let (path, _) = write_project(&dir, "here.yamaarproject");
    {
        let mut first = shell(&dir);
        first.app.note_recent_project(&path.display().to_string());
        first
            .app
            .note_recent_project(&dir.join("gone.yamaarproject").display().to_string());
    }
    let mut sh = shell(&dir);
    sh.app.show_dashboard();
    let keys: Vec<&str> = sh
        .app
        .dashboard
        .recent
        .iter()
        .map(|r| r.1.as_str())
        .collect();
    assert!(keys.contains(&path.display().to_string().as_str()));
    assert!(
        !keys.iter().any(|k| k.ends_with("gone.yamaarproject")),
        "{keys:?}"
    );
}

#[test]
fn opening_a_recent_project_with_unsaved_changes_asks_first_and_stays_on_the_dashboard() {
    let (_g, dir) = setup("guard");
    let (path, name) = write_project(&dir, "other.yamaarproject");
    {
        let mut first = shell(&dir);
        first.app.note_recent_project(&path.display().to_string());
    }
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    sh.app.studio.header.unsaved = true;
    sh.app.show_dashboard();
    assert!(!sh.app.dashboard.recent.is_empty());
    let row = recent_row_rect(&sh.app.dashboard, 0);
    click(&mut sh, (row.x + 10.0, row.y + 10.0));
    assert_eq!(sh.app.screen, Screen::Dashboard, "still on the Dashboard");
    assert!(
        sh.app.prompt_text().is_some(),
        "the unsaved-changes question is shown"
    );
    assert!(sh.app.project_requests.is_empty());

    // Enter answers yes: the project opens
    sh.app.key(AppKey::Enter);
    assert_eq!(sh.app.screen, Screen::Studio);
    sh.pump_project_requests();
    assert_eq!(sh.app.studio.project_name, name);
}

#[test]
fn opening_a_recent_project_without_unsaved_changes_opens_it_directly() {
    let (_g, dir) = setup("direct");
    let (path, name) = write_project(&dir, "plain.yamaarproject");
    {
        let mut first = shell(&dir);
        first.app.note_recent_project(&path.display().to_string());
    }
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    sh.app.show_dashboard();
    let row = recent_row_rect(&sh.app.dashboard, 0);
    click(&mut sh, (row.x + 10.0, row.y + 10.0));
    assert_eq!(sh.app.screen, Screen::Studio);
    assert!(sh.app.prompt_text().is_none());
    assert!(sh
        .app
        .project_requests
        .iter()
        .any(|r| matches!(r, ProjectRequest::OpenFile(p) if p == &path.display().to_string())));
    sh.pump_project_requests();
    assert_eq!(sh.app.studio.project_name, name);
}

#[test]
fn the_interface_page_chooses_a_theme_that_is_saved_and_restored_at_start() {
    use yamaar_ui::dashboard::{theme_button, INTERFACE_PAGE};
    let (_g, dir) = setup("theme");
    let mut sh = shell(&dir);
    sh.app.show_dashboard();
    click(
        &mut sh,
        (
            100.0,
            yamaar_ui::dashboard::nav_slot_rect(INTERFACE_PAGE).y + 14.0,
        ),
    );
    assert_eq!(sh.app.dashboard.page, INTERFACE_PAGE);
    let b = theme_button(2);
    click(&mut sh, (b.x + 10.0, b.y + 10.0));
    assert_eq!(sh.app.theme.preset(), 2, "the theme changes at once");
    assert_eq!(
        sh.app.dashboard.theme_preset, 2,
        "the Interface page marks it"
    );
    // the shell writes the Dashboard preferences after the click: the file holds the choice
    assert_eq!(
        settings_io::load_theme_preset(&dir),
        2,
        "saved with the click"
    );

    // a restart reads it back
    let restarted = shell(&dir);
    assert_eq!(restarted.app.theme.preset(), 2);
    assert_eq!(restarted.app.dashboard.theme_preset, 2);
}

#[test]
fn a_saved_theme_that_is_not_a_theme_falls_back_to_the_first() {
    let (_g, dir) = setup("theme-bad");
    assert_eq!(settings_io::load_theme_preset(&dir), 0, "no file");
    settings_io::save_theme_preset(&dir, 9).unwrap();
    assert_eq!(settings_io::load_theme_preset(&dir), 0, "out of range");
    std::fs::write(dir.join(settings_io::DASHBOARD_FILE), "[1,2").unwrap();
    assert_eq!(settings_io::load_theme_preset(&dir), 0, "damaged file");
    let sh = shell(&dir);
    assert_eq!(sh.app.theme.preset(), 0);
}

#[test]
fn the_settings_page_embeds_the_studio_settings_and_its_switches_change_them() {
    let settings_panel = yamaar_ui::dashboard::settings_panel();
    use yamaar_ui::dashboard_pages::{content_bottom, SETTINGS_PAGE};
    use yamaar_ui::settings::layout::{compute_panel, Ctl, Item};
    use yamaar_ui::settings::state::Section;
    let (_g, dir) = setup("dash-settings");
    let mut sh = shell(&dir);
    sh.app.show_dashboard();
    // the embedded panel holds the Studio's whole settings (all six sections)
    assert_eq!(sh.app.studio.settings.num_sections(), 6);
    // the page's own content ends above the panel
    assert!(content_bottom(SETTINGS_PAGE, &sh.app.dashboard) < settings_panel.y);

    // the Settings entry of the navigation opens the page on the Dashboard (JUCE: a Dashboard page)
    click(
        &mut sh,
        (
            100.0,
            yamaar_ui::dashboard::nav_slot_rect(SETTINGS_PAGE).y + 14.0,
        ),
    );
    assert_eq!(sh.app.dashboard.page, SETTINGS_PAGE);
    assert_eq!(sh.app.screen, yamaar_ui::app::Screen::Dashboard);
    let general = (0..sh.app.studio.settings.num_sections())
        .find(|&i| {
            sh.app.studio.settings.show_section_at(i);
            sh.app.studio.settings.section() == Section::General
        })
        .expect("a General section");
    sh.app.studio.settings.show_section_at(general);
    let find = |sh: &StudioShell, c: Ctl| {
        compute_panel(settings_panel, &sh.app.studio.settings)
            .items
            .iter()
            .find_map(|p| match &p.item {
                Item::Control(k) if *k == c => Some(p.rect),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no control {c:?} in the embedded panel"))
    };
    let tip = find(&sh, Ctl::Tooltips);
    assert!(sh.app.tooltips_on);
    click(
        &mut sh,
        ((tip.x + tip.right()) / 2.0, (tip.y + tip.bottom()) / 2.0),
    );
    assert!(
        !sh.app.tooltips_on,
        "the embedded switch changes the same setting"
    );
    assert!(!sh.app.studio.settings.show_tooltips);
    assert!(
        !yamaar_app::settings_io::load_show_tooltips(&dir),
        "and is saved"
    );
    assert_eq!(sh.app.dashboard.page, SETTINGS_PAGE, "still on the page");
}

#[test]
fn the_samples_page_lists_the_sample_folders_and_selects_plays_and_stops_a_sample() {
    use yamaar_ui::browser::BrowserSource;
    use yamaar_ui::dashboard::DashAction;
    use yamaar_ui::dashboard_pages::{page_buttons, SAMPLES_PAGE};
    let (_g, dir) = setup("samples");
    let folder = dir.join("drums");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("kick.wav"), b"RIFF0000WAVEfmt ").unwrap();
    // the sample folder is added the way the Browser's Browser Settings adds one
    yamaar_app::browser_source::FsSource::new()
        .add_folder(&folder.display().to_string(), false)
        .expect("the folder is added");

    let mut sh = shell(&dir);
    sh.app.show_dashboard();
    click(
        &mut sh,
        (
            100.0,
            yamaar_ui::dashboard::nav_slot_rect(SAMPLES_PAGE).y + 14.0,
        ),
    );
    assert_eq!(sh.app.dashboard.page, SAMPLES_PAGE);
    assert_eq!(
        sh.app.dashboard.samples.len(),
        1,
        "{:?}",
        sh.app.dashboard.samples
    );
    let key = sh.app.dashboard.samples[0].key.clone();
    assert!(key.ends_with("kick.wav"));

    let rect_of = |sh: &StudioShell, want: &DashAction| {
        page_buttons(SAMPLES_PAGE, &sh.app.dashboard)
            .iter()
            .find(|(_, a, _, _)| a == want)
            .map(|(_, _, r, _)| *r)
            .unwrap_or_else(|| panic!("no button {want:?}"))
    };
    let row = rect_of(&sh, &DashAction::SelectSample(0));
    click(&mut sh, (row.x + 10.0, row.y + 10.0));
    assert_eq!(sh.app.dashboard.sample_selected, Some(0));
    assert_eq!(
        sh.app.screen,
        Screen::Dashboard,
        "a sample plays without leaving the Dashboard"
    );
    assert_eq!(
        sh.app.studio.browser.player.file, key,
        "the preview holds the sample"
    );

    let stop = rect_of(&sh, &DashAction::StopSample);
    click(&mut sh, (stop.x + 10.0, stop.y + 10.0));
    assert_eq!(
        sh.app.studio.browser.player.state,
        yamaar_ui::browser::PlayerState::Idle,
        "Stop stops the preview"
    );
}

#[test]
fn a_template_button_replaces_the_project_and_asks_first_when_there_are_unsaved_changes() {
    use yamaar_ui::browser::ProjectRequest;
    use yamaar_ui::dashboard::DashAction;
    use yamaar_ui::dashboard_pages::{page_buttons, TEMPLATES_PAGE};
    let (_g, dir) = setup("templates");
    let mut sh = shell(&dir);
    sh.new_project_from_template("Empty Project", false);
    let empty_tracks = sh.app.studio.tracks.len();
    sh.app.show_dashboard();
    click(
        &mut sh,
        (
            100.0,
            yamaar_ui::dashboard::nav_slot_rect(TEMPLATES_PAGE).y + 14.0,
        ),
    );
    let rect = page_buttons(TEMPLATES_PAGE, &sh.app.dashboard)
        .iter()
        .find(|(_, a, _, _)| *a == DashAction::Template(2))
        .map(|(_, _, r, _)| *r)
        .expect("the Music Production template button");

    // unsaved changes: the question comes first and nothing is replaced yet
    sh.app.studio.header.unsaved = true;
    click(&mut sh, (rect.x + 10.0, rect.y + 10.0));
    assert_eq!(sh.app.screen, Screen::Dashboard);
    assert!(sh.app.prompt_text().is_some());
    assert!(sh.app.project_requests.is_empty());
    sh.app.key(yamaar_ui::app::AppKey::Enter);
    assert!(matches!(
        sh.app.project_requests.as_slice(),
        [ProjectRequest::NewFromTemplate(n)] if n == "Music Production"
    ));
    sh.app.project_requests.clear();

    // no unsaved changes: the template is made at once
    sh.app.studio.header.unsaved = false;
    sh.app.show_dashboard();
    click(&mut sh, (rect.x + 10.0, rect.y + 10.0));
    assert_eq!(sh.app.screen, Screen::Studio);
    assert!(sh.app.prompt_text().is_none());
    sh.pump_project_requests();
    assert!(
        sh.app.studio.tracks.len() > empty_tracks,
        "the Music Production template has more tracks than Empty Project"
    );
}
