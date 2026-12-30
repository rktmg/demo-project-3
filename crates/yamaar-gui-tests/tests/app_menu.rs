//! The in-window menu bar (`AppMenu`) driven through the real shell: the bar row above the workspace, opening and
//! switching menus, carrying every available command out, and the items that are disabled because this build does not
//! have the function. The pure content rules are in `yamaar-ui/src/appmenu/tests.rs` (ported from `MenuTests.cpp`).
//! Visual comparison with the original is NOT done here: the original's menu bar was never captured.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::AppKey;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::menu_title_rects;

const BAR: f32 = 28.0;

fn shell() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 928).expect("a system font");
    sh.set_menu_bar(true);
    sh
}

fn title_centre(i: usize) -> (f32, f32) {
    let r = menu_title_rects(&UiFonts::load().unwrap())[i];
    (r.x + r.w * 0.5, BAR * 0.5)
}

fn click_title(sh: &mut StudioShell, i: usize) {
    let (x, y) = title_centre(i);
    sh.pointer_down(x, y);
}

fn move_to_title(sh: &mut StudioShell, i: usize) {
    let (x, y) = title_centre(i);
    sh.pointer_move(x, y);
}

fn names(sh: &StudioShell) -> Vec<String> {
    sh.app.menu_entries().into_iter().map(|e| e.0).collect()
}

fn enabled(sh: &StudioShell, text: &str) -> bool {
    sh.app
        .menu_entries()
        .iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no item {text}"))
        .1
}

/// Clicks an item of the open menu (or of its open sub menu).
fn choose(sh: &mut StudioShell, text: &str) {
    let all = sh.app.menu_entries();
    let sub = sh.app.submenu_entries();
    let (_, _, r) = all
        .iter()
        .chain(sub.iter())
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no item {text}"))
        .clone();
    let (px, py) = sh.to_device(r.x + r.w * 0.5, r.y + r.h * 0.5);
    sh.pointer_down(px as f32, py as f32);
}

fn open(sh: &mut StudioShell, i: usize) {
    click_title(sh, i);
    assert_eq!(sh.app.open_menu_index(), Some(i));
}

#[test]
fn the_bar_row_is_above_the_workspace_and_the_workspace_keeps_its_size() {
    let sh = shell();
    assert_eq!(sh.layout().logical, (1480.0, 900.0));
    // a workspace point maps below the bar
    let (px, py) = sh.to_device(100.0, 100.0);
    assert_eq!((px, py), (100, 128));
    assert_eq!(sh.to_logical(100.0, 128.0), (100.0, 100.0));
}

#[test]
fn each_title_opens_its_menu_and_a_second_press_closes_it() {
    let mut sh = shell();
    for i in 0..6 {
        open(&mut sh, i);
        assert!(!names(&sh).is_empty(), "menu {i}");
        click_title(&mut sh, i);
        assert_eq!(sh.app.open_menu_index(), None, "second press closes {i}");
    }
    open(&mut sh, 0);
    assert!(sh.app.key(AppKey::Escape));
    assert_eq!(sh.app.open_menu_index(), None);
}

#[test]
fn with_a_menu_open_another_title_switches_to_its_menu() {
    let mut sh = shell();
    // without an open menu a hover opens nothing
    move_to_title(&mut sh, 1);
    assert_eq!(sh.app.open_menu_index(), None);
    open(&mut sh, 0);
    move_to_title(&mut sh, 1);
    assert_eq!(sh.app.open_menu_index(), Some(1));
    assert!(names(&sh).contains(&"Undo".to_string()));
    // a press in the workspace closes the menu and is consumed
    let (px, py) = sh.to_device(700.0, 400.0);
    sh.pointer_down(px as f32, py as f32);
    assert_eq!(sh.app.open_menu_index(), None);
}

#[test]
fn file_new_and_save_ask_the_host() {
    let mut sh = shell();
    open(&mut sh, 0);
    assert!(enabled(&sh, "New Project") && enabled(&sh, "Save Project"));
    choose(&mut sh, "Save Project");
    assert!(sh.app.save_requested);
    open(&mut sh, 0);
    choose(&mut sh, "New Project");
    assert!(matches!(
        sh.app.project_requests.as_slice(),
        [yamaar_ui::browser::ProjectRequest::NewFromTemplate(n)] if n == "Empty Project"
    ));
}

#[test]
fn functions_this_build_does_not_have_are_listed_but_disabled_and_do_nothing() {
    let mut sh = shell();
    open(&mut sh, 0);
    // Import Audio, Export MIDI and Open Project exist now (audio_import_shell.rs, export_midi_shell.rs): with the demo
    // workspace (audio and MIDI tracks, no project file) they are enabled, and Export says why it cannot write anything
    assert!(enabled(&sh, "Open Project..."));
    assert!(enabled(&sh, "Import Audio File...") && enabled(&sh, "Export MIDI File..."));
    choose(&mut sh, "Export MIDI File...");
    assert!(
        sh.app
            .studio
            .status_message
            .contains("no project to export"),
        "{}",
        sh.app.studio.status_message
    );
    // Open Project... asks the host for the open dialog
    open(&mut sh, 0);
    choose(&mut sh, "Open Project...");
    assert!(
        sh.dialog_open() || !sh.app.studio.status_message.is_empty(),
        "Open Project... did nothing"
    );
    // View > Notes Panel, View > Browser Panel, Options > Plugin Manager and Window > Reset Layout exist now
    for (i, n) in [
        (2, "Notes Panel"),
        (2, "Browser Panel"),
        (3, "Plugin Manager..."),
        (4, "Reset Layout"),
    ] {
        click_title(&mut sh, i);
        if sh.app.open_menu_index() != Some(i) {
            click_title(&mut sh, i);
        }
        assert!(enabled(&sh, n), "{n}");
    }
    // what this build still does not have: the window cannot be minimised / maximised from here (no such window call)
    for (i, n) in [(4, "Minimize"), (4, "Maximize")] {
        click_title(&mut sh, i);
        if sh.app.open_menu_index() != Some(i) {
            click_title(&mut sh, i);
        }
        assert!(!enabled(&sh, n), "{n}");
    }
}

#[test]
fn browser_panel_plugin_manager_and_reset_layout_do_what_they_say() {
    let mut sh = shell();
    // Browser Panel: ticked while the side panel is open, a pick collapses it and a second pick brings it back
    assert!(!yamaar_ui::studio::side_collapsed());
    assert!(sh.app.menu_state().browser_open);
    sh.app.menu_command(yamaar_ui::appmenu::cmd::VIEW_BROWSER);
    assert!(yamaar_ui::studio::side_collapsed());
    assert!(!sh.app.menu_state().browser_open);
    // Reset Layout: expands it again and gives the Notes panel its default width
    sh.app.studio.notes.width = 480.0;
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::WIN_RESET_LAYOUT);
    assert!(!yamaar_ui::studio::side_collapsed());
    assert_eq!(sh.app.studio.notes.width, yamaar_ui::notes::DEFAULT_WIDTH);
    // Plugin Manager: the Dashboard's page
    sh.app.menu_command(yamaar_ui::appmenu::cmd::OPT_PLUGINS);
    assert_eq!(sh.app.screen, yamaar_ui::app::Screen::Dashboard);
    assert_eq!(sh.app.dashboard.page, yamaar_ui::pluginmgr::PAGE);
}

#[test]
fn edit_commands_follow_the_selection_and_use_one_undo_step() {
    let mut sh = shell();
    let before = sh.app.studio.clips.len();
    open(&mut sh, 1);
    assert!(!enabled(&sh, "Undo") && !enabled(&sh, "Redo"));
    assert!(
        !enabled(&sh, "Delete") && !enabled(&sh, "Duplicate") && !enabled(&sh, "Split at Playhead")
    );
    assert!(enabled(&sh, "Select All"));
    choose(&mut sh, "Select All");
    assert!(sh.app.studio.clips.iter().all(|c| c.selected));
    open(&mut sh, 1);
    assert!(enabled(&sh, "Delete") && enabled(&sh, "Duplicate"));
    choose(&mut sh, "Delete");
    assert!(sh.app.studio.clips.is_empty());
    open(&mut sh, 1);
    assert!(enabled(&sh, "Undo") && !enabled(&sh, "Redo") && !enabled(&sh, "Select All"));
    choose(&mut sh, "Undo");
    assert_eq!(sh.app.studio.clips.len(), before);
    open(&mut sh, 1);
    assert!(!enabled(&sh, "Undo") && enabled(&sh, "Redo"));
    choose(&mut sh, "Redo");
    assert!(sh.app.studio.clips.is_empty());
    // duplicate: a copy after each selected clip
    sh.app.undo();
    sh.app
        .studio
        .clips
        .iter_mut()
        .for_each(|c| c.selected = false);
    sh.app.studio.clips[0].selected = true;
    open(&mut sh, 1);
    choose(&mut sh, "Duplicate");
    assert_eq!(sh.app.studio.clips.len(), before + 1);
}

#[test]
fn the_tool_sub_menu_has_the_five_tools_and_ticks_the_current_one() {
    let mut sh = shell();
    open(&mut sh, 1);
    choose(&mut sh, "Tool");
    let tools: Vec<String> = sh.app.submenu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        tools,
        ["Pointer", "Lasso", "Range", "Time Stretch", "Knife"]
    );
    choose(&mut sh, "Knife");
    assert_eq!(sh.app.studio.selected_tool, 4);
    assert_eq!(sh.app.studio.status_message, "Tool: Knife");
    assert_eq!(sh.app.open_menu_index(), None);
}

#[test]
fn view_shows_the_tabs_zoom_and_themes() {
    let mut sh = shell();
    for (name, page) in [
        ("MIDI Editor", 2usize),
        ("Plugins", 3),
        ("Beat Station", 5),
        ("Mixer", 0),
    ] {
        open(&mut sh, 2);
        choose(&mut sh, name);
        assert_eq!(sh.app.studio.open_page, page, "{name}");
    }
    // the tick follows the tab
    sh.app.studio.open_page = 2;
    open(&mut sh, 2);
    let ticked: Vec<_> = sh
        .app
        .bar_menu(2)
        .iter()
        .flat_map(|e| {
            e.items()
                .into_iter()
                .filter(|i| i.ticked)
                .map(|i| i.text.clone())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(ticked.contains(&"MIDI Editor".to_string()) && !ticked.contains(&"Mixer".to_string()));
    // zoom: the shell applies it like Ctrl + / Ctrl -
    choose(&mut sh, "Interface Zoom In");
    sh.pointer_move(1.0, 1.0);
    assert!((sh.zoom() - 1.1).abs() < 1e-9, "zoom {}", sh.zoom());
    open(&mut sh, 2);
    choose(&mut sh, "Interface Zoom Out");
    assert!((sh.zoom() - 1.0).abs() < 1e-9);
    open(&mut sh, 2);
    choose(&mut sh, "Interface Zoom In");
    open(&mut sh, 2);
    choose(&mut sh, "Interface Zoom Automatic");
    assert!((sh.zoom() - 1.0).abs() < 1e-9);
    // themes
    open(&mut sh, 2);
    choose(&mut sh, "Theme");
    let themes: Vec<String> = sh.app.submenu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(themes, yamaar_ui::palette::PRESET_NAMES);
    choose(&mut sh, &themes[2]);
    assert_eq!(sh.app.theme.preset(), 2);
}

#[test]
fn options_open_the_settings_pages_and_follow_toggles() {
    let mut sh = shell();
    open(&mut sh, 3);
    choose(&mut sh, "Audio Settings...");
    assert!(sh.app.settings_open());
    assert_eq!(sh.app.studio.settings.current_index(), 0);
    open(&mut sh, 3);
    choose(&mut sh, "MIDI Settings...");
    assert_eq!(sh.app.studio.settings.current_index(), 1);
    open(&mut sh, 3);
    choose(&mut sh, "Preferences...");
    assert!(sh.app.settings_open());
    let was = sh.app.studio.header.follow_on;
    open(&mut sh, 3);
    choose(&mut sh, "Follow Playhead");
    assert_eq!(sh.app.studio.header.follow_on, !was);
}

#[test]
fn help_shows_message_boxes_that_close_with_ok_or_escape() {
    let mut sh = shell();
    open(&mut sh, 5);
    choose(&mut sh, "Keyboard Shortcuts");
    let (title, text) = sh.app.info_box().expect("message box");
    assert_eq!(title, "Keyboard Shortcuts");
    assert!(text.contains("Always available") && text.contains("Ctrl+S"));
    assert!(sh.app.key(AppKey::Escape));
    assert!(sh.app.info_box().is_none());
    open(&mut sh, 5);
    choose(&mut sh, "About YamAarStudio");
    let (title, text) = sh.app.info_box().unwrap();
    assert_eq!(title, "About YamAarStudio");
    assert!(text.contains("YamAarStudio ") && text.contains("Rust") && !text.contains("JUCE"));
    // a press while it is open is consumed; OK closes it
    sh.pointer_down(5.0, 400.0);
    assert!(sh.app.info_box().is_none());
}

#[test]
fn exit_and_close_take_the_normal_quit_path() {
    for (menu, item) in [(0usize, "Exit"), (4, "Close")] {
        let mut sh = shell();
        open(&mut sh, menu);
        assert!(enabled(&sh, item));
        choose(&mut sh, item);
        assert!(!sh.pump(Some(Duration::ZERO)), "{item}");
    }
}

#[test]
fn the_menu_is_built_again_each_time_it_opens() {
    let mut sh = shell();
    open(&mut sh, 1);
    assert!(!enabled(&sh, "Undo"));
    assert!(sh.app.key(AppKey::Escape));
    sh.app.studio.clips[0].selected = true;
    sh.app.key(AppKey::Delete);
    open(&mut sh, 1);
    assert!(enabled(&sh, "Undo"));
}

#[test]
fn the_workspace_below_the_bar_still_receives_its_clicks() {
    let mut sh = shell();
    // the Lasso tool button of the toolbar row, at workspace (604, 70)
    let (px, py) = sh.to_device(604.0, 70.0);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up_at(Some((604.0, 70.0)));
    assert_eq!(sh.app.studio.selected_tool, 1);
}

#[test]
fn the_workspace_under_the_bar_is_the_same_picture_as_without_a_bar() {
    let mut with = shell();
    with.render();
    let mut without = StudioShell::headless(1480, 900).expect("a system font");
    without.render();
    let a = &with.canvas.pixels()[1480 * 28..];
    let b = without.canvas.pixels();
    assert_eq!(a.len(), b.len());
    // identical except for a few anti-aliasing pixels that round differently after the 28 px shift (one level of one channel)
    let mut off = 0;
    for (x, y) in a.iter().zip(b) {
        if x != y {
            off += 1;
            for shift in [0, 8, 16] {
                let d = ((x >> shift) & 255).abs_diff((y >> shift) & 255);
                assert!(d <= 1, "pixel differs by {d}");
            }
        }
    }
    assert!(off < 100, "{off} pixels differ");
}

#[test]
fn the_bar_is_painted_in_the_theme_colours_and_the_workspace_is_not_covered() {
    let mut sh = shell();
    sh.render();
    let p = sh.app.theme.palette();
    let px = |x: u32, y: u32| {
        let v = sh.canvas.pixels()[(y * 1480 + x) as usize];
        (
            ((v >> 16) & 255) as u8,
            ((v >> 8) & 255) as u8,
            (v & 255) as u8,
        )
    };
    let rgb = |c: yamaar_gfx::Color| (c.r, c.g, c.b);
    assert_eq!(px(1200, 3), rgb(p.panel), "bar background");
    assert_eq!(px(1200, 27), rgb(p.border), "bar bottom border");
    // an open menu paints over the workspace under its title
    open(&mut sh, 0);
    sh.render();
    let before = sh.canvas.pixels().to_vec();
    sh.app.key(AppKey::Escape);
    sh.render();
    assert_ne!(before, sh.canvas.pixels().to_vec());
}
