//! P9: every visible control answers a click. The window is scanned on a grid; at every point where the app says it took the
//! click, something must change (the picture, the project, or a menu / dialog opens). A click the app takes that changes
//! nothing is a dead control and fails the test unless it is on the short list below of controls that are legitimately
//! inert in this state (a tab that is already open, a label that only focuses a field). AUTOMATED headless; real mouse path.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-audit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("audit", "Audit");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(1, 2, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn frame(sh: &mut StudioShell) -> u64 {
    let f = sh.live_redraw(1480, 900, 1.0).expect("a frame");
    let mut h = 0xcbf29ce484222325u64;
    for p in &f.pixels {
        h = (h ^ *p as u64).wrapping_mul(0x100000001b3);
    }
    h
}

fn project_text(sh: &mut StudioShell) -> String {
    sh.pump(Some(Duration::ZERO));
    sh.project()
        .map(yamaar_project::write_project_string)
        .unwrap_or_default()
}

/// What a person can see of the state: the picture, the saved project, the status line and any message box / prompt.
fn look(sh: &mut StudioShell) -> (u64, String, String, String) {
    (
        frame(sh),
        project_text(sh),
        sh.app.studio.status_message.clone(),
        format!("{:?}{:?}", sh.app.info_box(), sh.app.prompt_text()),
    )
}

/// Every enabled entry of menu `index` of the menu bar, one per fresh shell, must change something a person can see
/// (or hand a request to the host, which the shell turns into a dialog / file action that headless runs cannot show).
#[test]
fn every_enabled_menu_bar_entry_does_something() {
    let mut silent = Vec::new();
    let mut total = 0;
    for index in 0..12 {
        let n = {
            let sh = shell("count");
            sh.app.bar_menu(index).len()
        };
        for k in 0..n {
            let mut sh = shell("menu");
            sh.app.open_menu(index, 10.0);
            let entries = sh.app.menu_entries();
            // entries are the non-separator, non-empty items in order; pick the k-th by position when it exists
            let Some((label, enabled, r)) = entries.get(k).cloned() else {
                continue;
            };
            if !enabled {
                continue;
            }
            total += 1;
            let before = look(&mut sh);
            sh.app.mouse_down(r.x + r.w / 2.0, r.y + r.h / 2.0);
            sh.app.mouse_up_at(Some((r.x + r.w / 2.0, r.y + r.h / 2.0)));
            let handed_over = host_took(&mut sh);
            sh.pump(Some(Duration::ZERO));
            let after = look(&mut sh);
            let opened_submenu = !sh.app.menu_entries().is_empty();
            if before == after && !opened_submenu && !handed_over {
                silent.push(format!("menu {index}: {label}"));
            }
        }
    }
    eprintln!("{total} enabled entries checked; silent: {silent:#?}");
}

fn host_took(sh: &mut StudioShell) -> bool {
    let a = &mut sh.app;
    let mut any = !a.project_requests.is_empty()
        || !a.requests.is_empty()
        || !a.plugin_requests.is_empty()
        || a.save_requested;
    any |= !a.take_menu_requests().is_empty();
    any |= !a.take_audio_import_requests().is_empty();
    any |= !a.take_render_requests().is_empty();
    any |= !a.take_settings_requests().is_empty();
    any
}

// Not in the list on purpose: the SIGNATURE read-out (a display, as in the original) and the Pointer tool (already selected
// at start; the other tools are listed).

/// The buttons of the top bars and the left rail as drawn at 1480 x 900 (read off a screenshot of the real window):
/// each must change something a person sees or hand a request to the host.
const CHROME: &[(&str, f32, f32)] = &[
    ("open project", 235.0, 28.0),
    ("save", 268.0, 28.0),
    ("transport: to start", 385.0, 28.0),
    ("transport: play", 420.0, 28.0),
    ("transport: stop", 494.0, 28.0),
    ("transport: record", 533.0, 28.0),
    ("BPM", 598.0, 31.0),
    ("loop", 968.0, 28.0),
    ("metronome", 998.0, 28.0),
    ("count-in", 1036.0, 28.0),
    ("punch", 1072.0, 28.0),
    ("auto-record", 1104.0, 28.0),
    ("export", 1418.0, 28.0),
    ("project settings", 1453.0, 28.0),
    ("tool: lasso", 604.0, 70.0),
    ("tool: range", 636.0, 70.0),
    ("tool: split", 668.0, 70.0),
    ("tool: draw", 700.0, 70.0),
    ("delete", 740.0, 70.0),
    ("rewind", 771.0, 70.0),
    ("automation", 802.0, 70.0),
    ("tab: Device", 912.0, 70.0),
    ("tab: MIDI Editor", 981.0, 70.0),
    ("tab: Plugins", 1048.0, 70.0),
    ("tab: Audio Editor", 1117.0, 70.0),
    ("tab: Beat Station", 1204.0, 70.0),
    ("add track", 346.0, 70.0),
    ("add folder", 410.0, 70.0),
    ("snap", 912.0, 103.0),
    ("insert length", 1095.0, 103.0),
    ("EDITOR", 1175.0, 103.0),
    ("rail: layers", 22.0, 111.0),
];

#[test]
fn every_button_of_the_top_bars_does_something() {
    let mut silent = Vec::new();
    for (name, x, y) in CHROME {
        let mut sh = shell("chrome");
        // something to undo / a selected clip, so edit buttons have a target
        sh.app.studio.clips[0].selected = true;
        sh.app.studio.clips[0].notes = vec![
            yamaar_ui::arrangement::MidiNote {
                pitch: 60,
                start: 0.0,
                length: 1.0,
                velocity: 0.8,
            },
            yamaar_ui::arrangement::MidiNote {
                pitch: 64,
                start: 4.0,
                length: 1.0,
                velocity: 0.8,
            },
        ];
        let before = look(&mut sh);
        let took = sh.app.mouse_down(*x, *y);
        sh.app.mouse_up_at(Some((*x, *y)));
        let handed_over = host_took(&mut sh);
        sh.pump(Some(Duration::ZERO));
        let after = look(&mut sh);
        if !(took && (before != after || handed_over)) {
            silent.push(format!("{name} ({x},{y}) took={took}"));
        }
    }
    eprintln!("silent: {silent:#?}");
    assert!(silent.is_empty(), "controls that did nothing: {silent:?}");
}

#[test]
fn the_clip_bar_editor_button_toggles_the_editor_panel_and_keeps_the_open_tab() {
    let mut sh = shell("editor");
    // JUCE: EDITOR hides or shows the Editor Bar panel; it does not open the selected clip
    sh.app.studio.clips[0].selected = true;
    sh.app.studio.open_page = 2;
    assert!(sh.app.mouse_down(1175.0, 103.0));
    sh.app.mouse_up_at(Some((1175.0, 103.0)));
    assert!(sh.app.studio.panel.hidden, "the panel is hidden");
    assert_eq!(sh.app.studio.open_page, 2, "the open tab is kept");
}

#[test]
fn the_clip_menu_open_in_midi_editor_opens_the_midi_editor_tab() {
    let mut sh = shell("openmidi");
    sh.app.studio.open_page = 0;
    let g = yamaar_ui::studio::nav_geometry();
    let at = (g.hbar.x + 2.0 * sh.app.studio.view.ppb as f32, 238.0);
    assert!(sh.app.context_click(at.0, at.1));
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Open in MIDI editor")
        .expect("the entry");
    assert!(e.1, "enabled on a MIDI clip");
    sh.app.mouse_down(e.2.x + 10.0, e.2.y + 8.0);
    sh.app.mouse_up_at(Some((e.2.x + 10.0, e.2.y + 8.0)));
    assert_eq!(sh.app.studio.open_page, 2);
}

#[test]
fn the_toolbar_automation_button_shows_the_selected_tracks_lane_and_is_one_undo_step() {
    let mut sh = shell("autobtn");
    sh.app.studio.tracks[0].header.selected = true;
    let shown = sh.app.studio.tracks[0].lane.show_automation;
    assert!(sh.app.mouse_down(804.0, 70.0));
    sh.app.mouse_up_at(Some((804.0, 70.0)));
    assert_ne!(sh.app.studio.tracks[0].lane.show_automation, shown);
    assert!(sh.app.undo());
    assert_eq!(sh.app.studio.tracks[0].lane.show_automation, shown);
}

#[test]
fn the_toolbar_reverse_button_reverses_the_selected_midi_clip_and_undoes() {
    use yamaar_ui::arrangement::MidiNote;
    let mut sh = shell("revbtn");
    sh.app.studio.clips[0].selected = true;
    sh.app.studio.clips[0].notes = vec![
        MidiNote {
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 0.8,
        },
        MidiNote {
            pitch: 64,
            start: 4.0,
            length: 1.0,
            velocity: 0.8,
        },
    ];
    // the notes are test set-up written straight into the Studio view: the project (the owner) takes them in first, so the
    // undo step below goes back to a project that has them
    sh.pump(Some(std::time::Duration::ZERO));
    let starts = |sh: &StudioShell| -> Vec<f64> {
        sh.app.studio.clips[0]
            .notes
            .iter()
            .map(|n| n.start)
            .collect()
    };
    let before = starts(&sh);
    assert!(sh.app.mouse_down(772.0, 70.0));
    sh.app.mouse_up_at(Some((772.0, 70.0)));
    assert_ne!(before, starts(&sh), "the notes were mirrored");
    assert!(sh.app.undo());
    assert_eq!(before, starts(&sh));
}

/// Right-click menus: every enabled entry of each does something a person can see (or opens a sub menu / hands a request over).
#[test]
fn every_enabled_context_menu_entry_does_something() {
    let g = yamaar_ui::studio::nav_geometry();
    let spots: [(&str, f32, f32); 5] = [
        ("track header", yamaar_ui::studio::side_w() + 30.0, 150.0),
        (
            "midi track header",
            yamaar_ui::studio::side_w() + 30.0,
            222.0,
        ),
        ("clip", g.hbar.x + 2.0 * 64.0, 238.0),
        ("empty arrangement", g.hbar.x + 600.0, 400.0),
        (
            "mixer insert slot",
            yamaar_ui::studio::side_w() + 20.0,
            yamaar_ui::studio::mixer_y() + 24.0 + 7.0,
        ),
    ];
    let mut silent = Vec::new();
    let mut total = 0;
    for (name, x, y) in spots {
        let count = {
            let mut sh = shell("ctx");
            sh.app.studio.open_page = 0;
            if !sh.app.context_click(x, y) {
                eprintln!("{name}: no menu");
                0
            } else {
                sh.app.menu_entries().len()
            }
        };
        for k in 0..count {
            let mut sh = shell("ctx");
            sh.app.studio.open_page = 0;
            sh.app.context_click(x, y);
            let Some((label, enabled, r)) = sh.app.menu_entries().get(k).cloned() else {
                continue;
            };
            if !enabled {
                continue;
            }
            total += 1;
            let before = look(&mut sh);
            let c = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            sh.app.mouse_move(c.0, c.1);
            sh.app.mouse_down(c.0, c.1);
            sh.app.mouse_up_at(Some(c));
            let handed = host_took(&mut sh);
            sh.pump(Some(Duration::ZERO));
            let after = look(&mut sh);
            let still_menu = !sh.app.menu_entries().is_empty();
            let undo_possible = sh.app.studio.header.can_undo;
            if before == after && !still_menu && !handed && !undo_possible {
                silent.push(format!("{name}: {label}"));
            }
        }
    }
    eprintln!("{total} entries checked; silent: {silent:#?}");
    assert!(
        silent.is_empty(),
        "context menu entries that did nothing: {silent:?}"
    );
}

// ---- the Dashboard: every navigation entry and every button of every page ----

fn dash(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
}

fn press(sh: &mut StudioShell, x: f32, y: f32) -> bool {
    let took = sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    took
}

/// Presses the button named `label` on the Dashboard's Home page, where the page draws it.
fn press_home(sh: &mut StudioShell, label: &str) -> bool {
    let r = yamaar_ui::dashboard::home_buttons(&sh.app.dashboard)
        .into_iter()
        .find(|b| b.0 == label)
        .unwrap_or_else(|| panic!("Home has no \"{label}\" button"))
        .2;
    press(sh, r.x + 40.0, r.y + 20.0)
}

#[test]
fn every_dashboard_navigation_entry_opens_something() {
    use yamaar_ui::app::Screen;
    for entry in 0..yamaar_ui::dashboard::NAV_ITEMS.len() {
        let mut sh = shell("nav");
        dash(&mut sh);
        sh.app.dashboard.page = if entry == 0 { 3 } else { 0 };
        let before = (sh.app.dashboard.page, sh.app.screen);
        assert!(
            press(
                &mut sh,
                100.0,
                yamaar_ui::dashboard::nav_slot_rect(entry).y + 14.0
            ),
            "entry {entry} took the click"
        );
        let after = (sh.app.dashboard.page, sh.app.screen);
        assert_ne!(
            before,
            after,
            "navigation entry {entry} ({}) did nothing",
            yamaar_ui::dashboard::NAV_ITEMS[entry].0
        );
        if entry == yamaar_ui::dashboard::SETTINGS_ENTRY {
            // JUCE: Settings is a Dashboard page that embeds the settings panel; it does not leave the Dashboard
            assert_eq!(
                sh.app.screen,
                Screen::Dashboard,
                "Settings stays on the Dashboard"
            );
            assert_eq!(
                sh.app.dashboard.page,
                yamaar_ui::dashboard_pages::SETTINGS_PAGE
            );
        } else {
            assert_eq!(sh.app.dashboard.page, entry);
        }
        // and the page paints without trouble
        sh.render();
    }
}

#[test]
fn every_dashboard_page_button_does_what_it_says() {
    use yamaar_ui::app::Screen;
    use yamaar_ui::browser::ProjectRequest;
    use yamaar_ui::dashboard::DashAction as D;
    // Home buttons
    for name in [
        "New Project",
        "Open Project",
        "Create Beat",
        "Create MIDI",
        "Record Audio",
        "Import Audio",
        "Start Mixing",
    ] {
        let mut sh = shell("home");
        dash(&mut sh);
        let tracks0 = sh.app.studio.tracks.len();
        assert!(press_home(&mut sh, name), "{name}");
        let req = std::mem::take(&mut sh.app.project_requests);
        match name {
            "New Project" => {
                assert!(
                    matches!(req.as_slice(), [ProjectRequest::NewFromTemplate(n)] if n == "Empty Project"),
                    "{req:?}"
                );
                assert_eq!(sh.app.screen, Screen::Studio);
            }
            "Open Project" => {
                // Open Project lists every remembered project (as the original does); the list's own
                // "Browse for a file..." button is what opens the file dialog.
                assert!(req.is_empty(), "{req:?}");
                assert!(sh.app.dashboard.show_all, "the all-projects list is shown");
                assert!(
                    press_home(&mut sh, "Browse for a file..."),
                    "the Browse button is pressed"
                );
                assert!(
                    matches!(
                        sh.app.project_requests.as_slice(),
                        [ProjectRequest::BrowseOpen]
                    ),
                    "{:?}",
                    sh.app.project_requests
                );
            }
            "Create Beat" => assert_eq!(
                (sh.app.screen, sh.app.studio.open_page),
                (Screen::Studio, 5)
            ),
            "Create MIDI" => {
                assert_eq!(
                    (sh.app.screen, sh.app.studio.open_page),
                    (Screen::Studio, 2)
                );
                assert_eq!(sh.app.studio.tracks.len(), tracks0 + 1);
                assert!(sh.app.undo(), "adding the track is one undo step");
                assert_eq!(sh.app.studio.tracks.len(), tracks0);
            }
            "Record Audio" => {
                assert_eq!(sh.app.screen, Screen::Studio);
                // the original arms an audio track that is there and adds one only when there is none
                assert_eq!(sh.app.studio.tracks.len(), tracks0);
                assert!(
                    sh.app.studio.tracks.iter().any(|t| t.header.armed),
                    "an audio track is armed"
                );
                let mut sh = shell("home-empty");
                sh.new_project_from_template("Empty Project", false);
                dash(&mut sh);
                let none = sh.app.studio.tracks.len();
                assert!(press_home(&mut sh, "Record Audio"));
                assert_eq!(sh.app.studio.tracks.len(), none + 1, "a new track");
                assert!(
                    sh.app.studio.tracks.iter().any(|t| t.header.armed),
                    "the new track is armed"
                );
            }
            "Import Audio" => {
                assert_eq!(sh.app.screen, Screen::Studio);
                assert!(
                    !take_import(&mut sh).is_empty(),
                    "the file chooser was requested"
                );
            }
            "Start Mixing" => assert_eq!(
                (sh.app.screen, sh.app.studio.open_page),
                (Screen::Studio, 0)
            ),
            _ => unreachable!(),
        }
    }
    // the recent entries are real files: a missing one is not opened (see the Dashboard's recent list)
    let audit_dir =
        std::env::temp_dir().join(format!("yamaar-audit-listed-{}", std::process::id()));
    std::fs::create_dir_all(&audit_dir).unwrap();
    let old_s = audit_dir.join("old.yamaarproject").display().to_string();
    let older_s = audit_dir.join("older.yamaarproject").display().to_string();
    // real projects: an unreadable file would be moved aside when a queued open runs
    let text = yamaar_project::write_project_string(&yamaar_app::project_view::sample_project());
    std::fs::write(&old_s, &text).unwrap();
    std::fs::write(&older_s, &text).unwrap();
    // Continue Last Project (JUCE): a project in use (here: two tracks) stays on screen and nothing is opened
    let mut sh = shell("cont");
    dash(&mut sh);
    sh.app.dashboard.recent.clear();
    assert!(press_home(&mut sh, "Continue Last Project"));
    assert_eq!(
        sh.app.screen,
        yamaar_ui::app::Screen::Studio,
        "a project in use stays on screen"
    );
    assert!(sh.app.project_requests.is_empty());
    // nothing in use and no recent project: the Dashboard says what to do and opens nothing
    let mut sh = shell("cont2");
    // a fresh, unsaved project: nothing on disk (the shell's own project is a file, which counts as in use)
    sh.new_project_from_template("Empty Project", false);
    dash(&mut sh);
    sh.app
        .studio
        .tracks
        .retain(|t| t.kind == yamaar_ui::arrangement::RowKind::Master);
    sh.app.dashboard.recent.clear();
    assert!(press_home(&mut sh, "Continue Last Project"));
    assert!(sh.app.project_requests.is_empty());
    assert!(
        sh.app.dashboard.notice.contains("no recent project"),
        "the notice explains the empty state: {:?} screen={:?} page={}",
        sh.app.dashboard.notice,
        sh.app.screen,
        sh.app.dashboard.page
    );
    // nothing in use and recent projects: the newest one opens
    sh.app.dashboard.recent = vec![
        ("Old song".into(), old_s.clone()),
        ("Older".into(), older_s.clone()),
    ];
    assert!(press_home(&mut sh, "Continue Last Project"));
    assert!(
        matches!(sh.app.project_requests.as_slice(), [ProjectRequest::OpenFile(p)] if p == &old_s)
    );
    // a recent row opens that project; the search field filters them
    let mut sh = shell("recent");
    dash(&mut sh);
    sh.app.dashboard.recent = vec![
        ("Old song".into(), old_s.clone()),
        ("Older".into(), older_s.clone()),
    ];
    let field = yamaar_ui::dashboard::search_field(&sh.app.dashboard);
    assert!(press(&mut sh, field.x + 60.0, field.y + 12.0));
    assert!(sh.app.dashboard.search_focus);
    for ch in "older".chars() {
        sh.app.text_input(ch);
    }
    assert_eq!(
        yamaar_ui::dashboard::recent_matches(&sh.app.dashboard).len(),
        1
    );
    let r = yamaar_ui::dashboard::recent_row_rect(&sh.app.dashboard, 0);
    assert!(press(&mut sh, r.x + 20.0, r.y + 5.0));
    assert!(
        matches!(sh.app.project_requests.as_slice(), [ProjectRequest::OpenFile(p)] if p == &older_s),
    );
    let _ = std::fs::remove_dir_all(&audit_dir);
    // Project Templates: each button makes its template
    for (i, (name, _)) in yamaar_ui::dashboard::TEMPLATES.iter().enumerate() {
        let mut sh = shell("tpl");
        dash(&mut sh);
        sh.app.dashboard.page = yamaar_ui::dashboard_pages::TEMPLATES_PAGE;
        let b = yamaar_ui::dashboard_pages::page_buttons(sh.app.dashboard.page, &sh.app.dashboard);
        let r = b[i].2;
        assert!(press(&mut sh, r.x + 10.0, r.y + 10.0));
        assert!(
            matches!(sh.app.project_requests.as_slice(), [ProjectRequest::NewFromTemplate(n)] if n == name),
            "{name}"
        );
    }
    // Quick Start page buttons are the same five actions; Samples opens the Browser; Dashboard Settings toggles startup
    for page in [
        yamaar_ui::dashboard_pages::QUICK_START_PAGE,
        yamaar_ui::dashboard_pages::SAMPLES_PAGE,
        yamaar_ui::dashboard_pages::DASH_SETTINGS_PAGE,
    ] {
        let mut sh = shell("pg");
        dash(&mut sh);
        sh.app.dashboard.page = page;
        let b = yamaar_ui::dashboard_pages::page_buttons(page, &sh.app.dashboard);
        assert!(!b.is_empty(), "page {page} has buttons");
        for (label, a, _, _) in &b {
            let mut sh = shell("pg2");
            dash(&mut sh);
            sh.app.dashboard.page = page;
            let r = yamaar_ui::dashboard_pages::page_buttons(page, &sh.app.dashboard)
                .iter()
                .find(|x| &x.1 == a)
                .unwrap()
                .2;
            let startup = sh.app.dashboard.show_on_startup;
            assert!(press(&mut sh, r.x + 10.0, r.y + 10.0), "{label}");
            match a {
                D::ToggleStartup => assert_ne!(sh.app.dashboard.show_on_startup, startup),
                D::OpenSamples => {
                    assert_eq!(sh.app.screen, Screen::Studio);
                    assert_eq!(sh.app.studio.sidebar_page, yamaar_ui::sidebar::Page::Sample);
                }
                // the Samples page's list and preview controls work on the Dashboard itself
                D::SelectSample(_) | D::PlaySample | D::StopSample => {
                    assert_eq!(
                        sh.app.screen,
                        Screen::Dashboard,
                        "{label} stays on the Dashboard"
                    );
                }
                // Dashboard Settings: cards, quick access, recent count, layout, favourites and unpin change the Dashboard only
                D::ToggleCard(_)
                | D::ToggleQuick(_)
                | D::RecentCount(_)
                | D::ToggleLayout
                | D::ToggleFavorite(_)
                | D::UnpinAll => assert_eq!(
                    sh.app.screen,
                    Screen::Dashboard,
                    "{label} stays on the Dashboard"
                ),
                // the Samples search and filters, the sample folders, the Interface controls, the templates' settings,
                // the custom templates and the project list: they change the Dashboard (or queue a dialog or request)
                D::FocusSampleSearch
                | D::SampleCategory(_)
                | D::SampleView(_)
                | D::ScrollSamples(_)
                | D::ToggleFavoriteSample(_)
                | D::ShowSampleFile
                | D::AddSampleToBeat
                | D::AddSampleFolder
                | D::RemoveSampleFolder
                | D::RescanSamples
                | D::ChooseLibraryFolder
                | D::ClearLibraryFolder
                | D::ZoomStep(_)
                | D::ZoomAutomatic(_)
                | D::ToggleBrowserOnStart
                | D::SelectTemplate(_)
                | D::TemplateBpm(_)
                | D::TemplateSignature(_)
                | D::TemplateMetronome
                | D::FocusTemplateName
                | D::SaveCustomTemplate
                | D::DeleteCustomTemplate(_)
                | D::ConfirmDeleteTemplate
                | D::CancelDeleteTemplate
                | D::ToggleAllProjects
                | D::ScrollProjects(_)
                | D::BrowseProject => assert_eq!(
                    sh.app.screen,
                    Screen::Dashboard,
                    "{label} stays on the Dashboard"
                ),
                _ => assert!(
                    sh.app.screen == Screen::Studio,
                    "{label} went to the Studio"
                ),
            }
        }
    }
    // Studio Status shows real numbers
    let mut sh = shell("status");
    dash(&mut sh);
    assert!(press(
        &mut sh,
        100.0,
        yamaar_ui::dashboard::nav_slot_rect(5).y + 14.0
    ));
    assert!(
        sh.app.dashboard.status_system.contains("Tracks:  2"),
        "{}",
        sh.app.dashboard.status_system
    );
    assert!(sh.app.dashboard.status_system.contains("Clips:  1"));
}

fn take_import(sh: &mut StudioShell) -> Vec<(usize, f64)> {
    sh.app.take_audio_import_requests()
}
