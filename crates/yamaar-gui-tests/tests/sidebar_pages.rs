//! The sidebar pages of the original's `SideBrowser` (rail, Projects, Instruments, Effects, Samples, collapse) and what
//! their buttons do. Driven through the real `StudioApp` / `StudioShell`; the file dialog is replaced by a small command
//! that prints a path, so these tests prove the plumbing and NOT that a desktop's dialog window works.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::app::StudioApp;
use yamaar_ui::browser::{player_buttons_ex, BrowserLayout, PreviewRequest, ProjectRequest};
use yamaar_ui::sidebar::{filter_chips, shown_page, Page};
use yamaar_ui::studio::{self, side_collapsed, side_w};

fn area() -> Rect {
    Rect::new(0.0, 52.0, side_w() - 5.0, 824.0)
}
fn rail(i: usize) -> (f32, f32) {
    (22.0, 52.0 + 6.0 + i as f32 * 38.0 + 17.0)
}
fn press(a: &mut StudioApp, p: (f32, f32)) {
    a.mouse_down(p.0, p.1);
    a.mouse_up_at(Some(p));
}
fn row_pos(a: &StudioApp, k: usize) -> (f32, f32) {
    let l = BrowserLayout::new(area(), a.studio.browser.open)
        .list
        .unwrap();
    (l.x + 40.0, l.y + 10.0 + k as f32 * 38.0)
}
fn shown(a: &StudioApp) -> Page {
    shown_page(a.studio.sidebar_page, a.studio.browser.open)
}
fn config_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = std::env::temp_dir().join(format!("yamaar-sidebar-cfg-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        std::env::set_var("YAMAAR_CONFIG_DIR", d);
    });
}

#[test]
fn each_rail_page_opens_its_category_and_a_second_press_collapses_the_panel() {
    let mut a = StudioApp::new();
    press(&mut a, rail(2));
    assert_eq!(
        (a.studio.browser.open, shown(&a)),
        (Some(2), Page::Instrument)
    );
    press(&mut a, rail(3));
    assert_eq!((a.studio.browser.open, shown(&a)), (Some(3), Page::Effect));
    press(&mut a, rail(4));
    assert_eq!((a.studio.browser.open, shown(&a)), (Some(4), Page::Sample));
    press(&mut a, rail(1));
    assert_eq!(
        (a.studio.browser.open, shown(&a)),
        (Some(9), Page::Projects)
    );
    assert!(!side_collapsed());
    // the page that already shows: collapse to the rail; the workspace takes the room
    press(&mut a, rail(1));
    assert!(side_collapsed());
    assert_eq!(side_w(), 49.0);
    assert_eq!(studio::lower_zone_rect().x, 49.0);
    // any rail button brings the panel back with that page
    press(&mut a, rail(2));
    assert!(!side_collapsed());
    assert_eq!(side_w(), 325.0);
    assert_eq!(shown(&a), Page::Instrument);
    // the Browser button is the Home page: every category closed
    press(&mut a, rail(0));
    assert_eq!((a.studio.browser.open, shown(&a)), (None, Page::Browser));
    // Settings and Render keep working from the rail
    press(&mut a, rail(6));
    assert_eq!(a.studio.sidebar_page, Page::Setting);
    press(&mut a, rail(5));
    assert!(
        a.render_open(),
        "the rail's Render button opens the Render window"
    );
    assert_eq!(a.studio.sidebar_page, Page::Setting);
}

#[test]
fn the_collapse_button_at_the_foot_of_the_rail_toggles_the_panel() {
    let mut a = StudioApp::new();
    let b = (22.0, 52.0 + 824.0 - 20.0);
    press(&mut a, b);
    assert!(side_collapsed());
    // collapsed, a press beside the rail hits the workspace, not a hidden list
    press(&mut a, b);
    assert!(!side_collapsed());
    assert_eq!(side_w(), 325.0);
}

#[test]
fn the_projects_page_has_working_new_open_save_and_save_as_rows() {
    let mut a = StudioApp::new();
    press(&mut a, rail(1));
    let names: Vec<String> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        names,
        [
            "Project",
            "New project",
            "Open project...",
            "Save project",
            "Save project as...",
            "Demo",
            "Neon Skyline"
        ]
    );
    let at = row_pos(&a, 1);
    press(&mut a, at);
    let at = row_pos(&a, 2);
    press(&mut a, at);
    let at = row_pos(&a, 4);
    press(&mut a, at);
    assert_eq!(
        a.project_requests,
        vec![
            ProjectRequest::NewFromTemplate("Empty Project".into()),
            ProjectRequest::BrowseOpen,
            ProjectRequest::SaveAs
        ]
    );
    assert!(!a.save_requested);
    let at = row_pos(&a, 3);
    press(&mut a, at);
    assert!(a.save_requested);
}

thread_local! {
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}
fn starter(_k: &Kind, _t: &str) -> Result<FileDialog, String> {
    let a = ANSWER.with(|a| a.borrow().clone());
    Ok(FileDialog::answered(Ok((!a.is_empty()).then(|| a.into()))))
}
fn wait_dialog(sh: &mut StudioShell) {
    let t = Instant::now();
    loop {
        sh.pump_project_requests();
        sh.pump_dialogs();
        sh.pump(None);
        if !sh.dialog_open() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the dialog never finished"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    sh.pump_project_requests();
}
fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-sidebar-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn open_project_asks_for_a_file_opens_it_and_lists_it_as_recent() {
    config_once();
    let dir = temp("open");
    let path = dir.join("song.yamaarproject");
    let p = yamaar_app::project_view::sample_project();
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.set_file_dialog_starter(starter);
    ANSWER.with(|a| *a.borrow_mut() = path.display().to_string());
    press(&mut sh.app, rail(1));
    let at = row_pos(&sh.app, 2); // Open project...
    press(&mut sh.app, at);
    wait_dialog(&mut sh);
    assert!(
        sh.app.studio.status_message.contains("song.yamaarproject"),
        "{}",
        sh.app.studio.status_message
    );
    assert_eq!(sh.app.studio.project_name, p.name);
    // the Projects page now lists it under "Recent projects"
    press(&mut sh.app, rail(1));
    press(&mut sh.app, rail(1));
    let rows = &sh.app.studio.browser.rows;
    assert!(rows.iter().any(|r| r.name == "Recent projects"));
    let recent = rows
        .iter()
        .find(|r| r.kind == "project" && r.key == path.display().to_string());
    assert!(
        recent.is_some(),
        "{:?}",
        rows.iter().map(|r| &r.name).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_without_a_file_asks_for_a_name_and_the_next_save_keeps_a_backup() {
    config_once();
    let dir = temp("save");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.set_file_dialog_starter(starter);
    sh.show_project(&yamaar_app::project_view::sample_project());
    let target = dir.join("mine");
    ANSWER.with(|a| *a.borrow_mut() = target.display().to_string());
    sh.app.save_requested = true;
    wait_dialog(&mut sh);
    let file = dir.join("mine.yamaarproject");
    assert!(file.is_file(), "Save as adds the project extension");
    assert!(yamaar_project::read_project_bytes(&std::fs::read(&file).unwrap()).is_ok());
    assert!(
        !dir.join("mine.yamaarproject.bak").exists(),
        "nothing to back up the first time"
    );
    // saving again replaces the file and keeps the one before as <name>.bak
    let before = std::fs::read(&file).unwrap();
    sh.app.studio.project_name = "Renamed".into();
    sh.app.save_requested = true;
    sh.pump(None);
    assert_eq!(
        std::fs::read(dir.join("mine.yamaarproject.bak")).unwrap(),
        before
    );
    // with backups switched off no new .bak is written
    std::fs::remove_file(dir.join("mine.yamaarproject.bak")).unwrap();
    sh.app.studio.settings.keep_backups = false;
    sh.app.save_requested = true;
    sh.pump(None);
    assert!(!dir.join("mine.yamaarproject.bak").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cancelled_dialog_changes_nothing_and_says_so() {
    config_once();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.set_file_dialog_starter(|_, _| {
        // a program that ends with 1, as those of the desktops do when they are cancelled
        if cfg!(windows) {
            FileDialog::start_with("cmd".into(), vec!["/C".into(), "exit 1".into()])
        } else {
            FileDialog::start_with("/bin/sh".into(), vec!["-c".into(), "exit 1".into()])
        }
    });
    press(&mut sh.app, rail(1));
    let at = row_pos(&sh.app, 2);
    press(&mut sh.app, at);
    wait_dialog(&mut sh);
    assert_eq!(sh.app.studio.status_message, "Cancelled.");
}

#[test]
fn render_browse_puts_the_chosen_folder_into_the_destination() {
    config_once();
    let dir = temp("render");
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.set_file_dialog_starter(starter);
    ANSWER.with(|a| *a.borrow_mut() = dir.display().to_string());
    sh.app.show_render_page();
    let win = yamaar_ui::render_page::layout::window_rect(
        yamaar_ui::studio::vw(),
        yamaar_ui::studio::vh(),
    );
    let l = yamaar_ui::render_page::compute_layout(win, &sh.app.studio.render);
    let r = l
        .control_rect(yamaar_ui::render_page::RCtl::Browse)
        .expect("a Browse button");
    press(&mut sh.app, (r.x + r.w * 0.5, r.y + r.h * 0.5));
    sh.pump_render();
    let t = Instant::now();
    while sh.app.studio.render.destination.text() != dir.display().to_string() {
        sh.pump_dialogs();
        assert!(t.elapsed() < Duration::from_secs(10), "no folder came back");
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_loop_toggle_flips_and_tells_the_player() {
    let mut a = StudioApp::new();
    press(&mut a, rail(4));
    let lp = player_buttons_ex(BrowserLayout::new(area(), Some(4)).player).2;
    assert!(!a.studio.browser.player.looping);
    press(&mut a, (lp.x + 5.0, lp.y + 5.0));
    assert!(a.studio.browser.player.looping);
    assert_eq!(a.preview_requests.last(), Some(&PreviewRequest::Loop(true)));
    press(&mut a, (lp.x + 5.0, lp.y + 5.0));
    assert_eq!(
        a.preview_requests.last(),
        Some(&PreviewRequest::Loop(false))
    );
}

fn pick(a: &mut StudioApp, text: &str) {
    let e = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    press(a, (e.2.x + e.2.w * 0.5, e.2.y + e.2.h * 0.5));
}
fn mid(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

/// Opens every group row of the open category (Instruments and Effects list their plug-ins inside vendor groups), as a
/// user does to reach a plug-in.
fn open_groups(a: &mut StudioApp) {
    let keys: Vec<String> = a
        .studio
        .browser
        .rows
        .iter()
        .filter(|r| r.kind == "group")
        .map(|r| r.key.clone())
        .collect();
    a.studio.browser.open_folders.extend(keys);
    a.refresh_browser();
}

/// The names of the built-in rows of the open category, in list order.
fn builtin_names(a: &StudioApp) -> Vec<String> {
    a.studio
        .browser
        .rows
        .iter()
        .filter(|r| r.kind == "builtin")
        .map(|r| r.name.clone())
        .collect()
}

#[test]
fn effects_sort_and_category_controls_change_the_list() {
    let mut a = StudioApp::new();
    press(&mut a, rail(3));
    open_groups(&mut a);
    let first = |a: &StudioApp| builtin_names(a)[0].clone();
    assert_eq!(first(&a), "Parametric EQ");
    let (sort, cat) = filter_chips(area());
    press(&mut a, mid(sort));
    pick(&mut a, "Name A-Z");
    assert_eq!(first(&a), "Compressor");
    press(&mut a, mid(sort));
    pick(&mut a, "Name Z-A");
    assert_eq!(first(&a), "YamAar Tune");
    press(&mut a, mid(cat));
    pick(&mut a, "Dynamics");
    assert_eq!(builtin_names(&a), vec!["Compressor".to_string()]);
    press(&mut a, mid(cat));
    pick(&mut a, "All categories");
    assert_eq!(builtin_names(&a).len(), 5);
}

fn pm_row(key: &str, name: &str, instrument: bool) -> yamaar_ui::pluginmgr::PmRow {
    yamaar_ui::pluginmgr::PmRow {
        key: key.into(),
        name: name.into(),
        vendor: "Acme".into(),
        category: "Synth".into(),
        format: "VST3".into(),
        status: "ready".into(),
        usable: true,
        instrument,
        // the Instrument / Effect sidebar pages show only the built-ins and the plug-ins marked Favorite
        // (`PluginBrowserPage`); this helper is for tests of row wiring, not of that filter, so it marks every row.
        favorite: true,
        enabled: true,
    }
}

#[test]
fn installed_plugins_are_listed_and_the_add_button_and_double_click_put_them_on_the_selected_track()
{
    let mut a = StudioApp::new();
    a.studio = studio::demo_state();
    a.dashboard.plugins.rows = vec![
        pm_row("K-INST", "Acme Lead", true),
        pm_row("K-FX", "Acme Verb", false),
    ];
    press(&mut a, rail(2));
    open_groups(&mut a);
    let names: Vec<_> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert!(names.contains(&"Acme Lead".to_string()) && !names.contains(&"Acme Verb".to_string()));
    let k = names.iter().position(|n| n == "Acme Lead").unwrap();
    // no track selected: the reason is said, nothing is queued
    for t in a.studio.tracks.iter_mut() {
        t.header.selected = false;
    }
    let at = row_pos(&a, k);
    press(&mut a, at);
    press(&mut a, at); // a double click: two presses on the same row
    assert!(a.take_plugin_requests().is_empty());
    assert_eq!(a.studio.status_message, "Select a track first.");
    // a MIDI track selected: double click and the button both ask the host to add it
    let midi = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
        .expect("a MIDI track");
    a.studio.tracks[midi].header.selected = true;
    let at = row_pos(&a, k);
    press(&mut a, at);
    press(&mut a, at);
    let reqs = a.take_plugin_requests();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    press(
        &mut a,
        mid(BrowserLayout::new(area(), Some(2)).player.inflate(-8.0)),
    );
    assert_eq!(a.take_plugin_requests().len(), 1);
    // the effects page lists the effect instead
    press(&mut a, rail(3));
    open_groups(&mut a);
    assert!(a.studio.browser.rows.iter().any(|r| r.name == "Acme Verb"));
    assert!(!a.studio.browser.rows.iter().any(|r| r.name == "Acme Lead"));
}

#[test]
fn only_plugins_marked_favorite_appear_on_the_instrument_and_effect_pages() {
    // `PluginBrowserPage`: the built-ins and ONLY the third-party plug-ins marked Favorite in the Dashboard's Plugin
    // Manager - installed, enabled, non-favorite plug-ins stay out of the sidebar until starred there.
    let mut a = StudioApp::new();
    a.studio = studio::demo_state();
    let mut starred = pm_row("K-INST-STAR", "Acme Lead", true);
    starred.favorite = true;
    let mut unstarred = pm_row("K-INST-PLAIN", "Acme Pad", true);
    unstarred.favorite = false;
    a.dashboard.plugins.rows = vec![starred, unstarred];
    press(&mut a, rail(2));
    open_groups(&mut a);
    let names: Vec<_> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert!(names.contains(&"Acme Lead".to_string()), "{names:?}");
    assert!(
        !names.contains(&"Acme Pad".to_string()),
        "not starred as a favorite, so not shown: {names:?}"
    );
}

#[test]
fn the_add_button_without_a_selected_row_says_what_to_do() {
    let mut a = StudioApp::new();
    press(&mut a, rail(3));
    press(
        &mut a,
        mid(BrowserLayout::new(area(), Some(3)).player.inflate(-8.0)),
    );
    assert_eq!(
        a.studio.status_message,
        "Select an instrument or effect in the list first."
    );
}

#[test]
fn general_settings_has_working_tooltip_and_backup_switches() {
    let mut a = StudioApp::new();
    press(&mut a, rail(6));
    a.studio.settings.show_section_at(3); // CHANGED ON PURPOSE: Plugin management now sits at 2, General moved to 3
    let find = |a: &StudioApp, c: yamaar_ui::settings::layout::Ctl| {
        yamaar_ui::settings::layout::compute(area(), &a.studio.settings)
            .items
            .iter()
            .find_map(|p| match &p.item {
                yamaar_ui::settings::layout::Item::Control(k) if *k == c => Some(p.rect),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no control {c:?}"))
    };
    use yamaar_ui::settings::layout::Ctl;
    assert!(a.tooltips_on && a.studio.settings.keep_backups);
    let at = mid(find(&a, Ctl::Tooltips));
    press(&mut a, at);
    assert!(!a.tooltips_on && !a.studio.settings.show_tooltips);
    assert!(a.take_prefs_changed());
    let at = mid(find(&a, Ctl::Backups));
    press(&mut a, at);
    assert!(!a.studio.settings.keep_backups);
    assert!(a.take_prefs_changed());
}

#[test]
fn repeated_switching_across_all_8_pages_never_shows_browser_content_on_another_page() {
    // Step 2: Browser, Projects, Instrument, Effect and Sample must each show their own content, never the Browser's
    // (`shown_page`/`page_title`), and switching back and forth must never corrupt tracks or undo history.
    let mut a = StudioApp::new();
    let tracks_before = a.studio.tracks.len();
    for _ in 0..2 {
        press(&mut a, rail(0));
        assert_eq!(shown(&a), Page::Browser);
        assert_eq!(yamaar_ui::sidebar::page_title(Page::Browser), "BROWSER");
        press(&mut a, rail(1));
        assert_eq!(shown(&a), Page::Projects);
        assert_eq!(yamaar_ui::sidebar::page_title(Page::Projects), "PROJECTS");
        press(&mut a, rail(2));
        assert_eq!(shown(&a), Page::Instrument);
        assert_eq!(
            yamaar_ui::sidebar::page_title(Page::Instrument),
            "INSTRUMENTS"
        );
        press(&mut a, rail(3));
        assert_eq!(shown(&a), Page::Effect);
        assert_eq!(yamaar_ui::sidebar::page_title(Page::Effect), "EFFECTS");
        press(&mut a, rail(4));
        assert_eq!(shown(&a), Page::Sample);
        assert_eq!(yamaar_ui::sidebar::page_title(Page::Sample), "SAMPLES");
        press(&mut a, rail(5));
        assert!(a.render_open());
        // the window is modal: close it before the rail is used again
        a.close_render_window();
        press(&mut a, rail(6));
        assert_eq!(a.studio.sidebar_page, Page::Setting);
    }
    // Dashboard and back: the Studio's sidebar page and the project are exactly as they were.
    a.show_dashboard();
    assert_eq!(a.screen, yamaar_ui::app::Screen::Dashboard);
    let back = yamaar_ui::dashboard::back_button();
    press(&mut a, (back.x + 40.0, back.y + 12.0)); // Dashboard's "Back to Studio" button
    assert_eq!(a.screen, yamaar_ui::app::Screen::Studio);
    assert_eq!(
        a.studio.sidebar_page,
        Page::Setting,
        "unchanged by the Dashboard trip"
    );
    assert_eq!(
        a.studio.tracks.len(),
        tracks_before,
        "navigation touches no track"
    );
    assert!(!a.undo(), "pure navigation records no undo step");
}
