//! The Settings page of the Sidebar (`SettingsPanel`) driven through the real shell: rail button, section menu, controls,
//! persistence across a restart, interface scale and window resizing, and the Studio / Beat Lab pages around it.
//! Visual comparison with the original is NOT done here: no capture of the original's Settings page exists.

use std::path::PathBuf;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::settings::layout::{compute, Ctl};
use yamaar_ui::settings::{Chord, KeyCode, ShortcutCommand, ShortcutMap};
use yamaar_ui::sidebar::Page;
use yamaar_window as w;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-settings-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn shell(dir: Option<&PathBuf>) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    if let Some(d) = dir {
        sh.use_config_dir(Some(d.clone()));
    }
    sh
}

fn side() -> Rect {
    Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0)
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn click(sh: &mut StudioShell, p: (f32, f32)) {
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
    sh.pump_settings();
}

fn open_settings(sh: &mut StudioShell) {
    click(sh, (22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0));
    assert!(sh.app.settings_open());
}

fn ctl(sh: &StudioShell, c: Ctl) -> Rect {
    compute(side(), &sh.app.studio.settings)
        .control_rect(c)
        .unwrap()
}

fn click_ctl(sh: &mut StudioShell, c: Ctl) {
    let r = ctl(sh, c);
    click(sh, centre(r));
}

fn click_menu(sh: &mut StudioShell) {
    let r = compute(side(), &sh.app.studio.settings).menu;
    click(sh, centre(r));
}

fn key(sh: &mut StudioShell, k: w::Key, ctrl: bool) -> bool {
    sh.handle_key_down(
        &k,
        &w::Modifiers {
            ctrl,
            ..Default::default()
        },
    )
}

/// Chooses an entry of the open menu by its text.
fn pick(sh: &mut StudioShell, text: &str) {
    let entry = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    click(sh, centre(entry.2));
}

#[test]
fn the_rail_opens_settings_and_the_browser_comes_back_unchanged() {
    let mut sh = shell(None);
    sh.render();
    let before = sh.canvas.pixels().to_vec();
    open_settings(&mut sh);
    sh.render();
    assert_ne!(
        sh.canvas.pixels(),
        before.as_slice(),
        "the side area shows another page"
    );
    // the Browser button
    click(&mut sh, (22.0, 52.0 + 6.0 + 17.0));
    assert!(!sh.app.settings_open());
    assert_eq!(sh.app.studio.sidebar_page, Page::Browser);
    sh.render();
    assert_eq!(
        sh.canvas.pixels(),
        before.as_slice(),
        "Studio page is pixel-identical after a visit to Settings"
    );
}

#[test]
fn the_section_menu_lists_the_original_pages_and_opens_each() {
    let mut sh = shell(None);
    open_settings(&mut sh);
    assert_eq!(
        sh.app
            .studio
            .settings
            .section_name(sh.app.studio.settings.current_index()),
        "General"
    );
    click_menu(&mut sh);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        [
            "Audio",
            "MIDI",
            "Plugin management", // CHANGED ON PURPOSE (part G): the Sidebar's Setting page has a Plugin management page now
            "General",
            "Keyboard shortcuts",
            "Computer MIDI keyboard"
        ]
    );
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    assert!(sh.app.menu_entries().is_empty(), "Escape closes the menu");
    for n in [
        "Audio",
        "MIDI",
        "Plugin management",
        "Keyboard shortcuts",
        "Computer MIDI keyboard",
        "General",
    ] {
        click_menu(&mut sh);
        pick(&mut sh, n);
        let st = &sh.app.studio.settings;
        assert_eq!(st.section_name(st.current_index()), n);
        assert!(sh.app.menu_entries().is_empty());
        sh.render();
    }
    // the Options-menu numbers
    sh.app.show_settings_section(4);
    assert_eq!(
        sh.app.studio.settings.section().name(),
        "Keyboard shortcuts"
    );
    sh.app.show_settings_section(2); // Plugin management (it used to be ignored; part G added the page)
    assert_eq!(sh.app.studio.settings.section().name(), "Plugin management");
    sh.app.show_settings_section(7); // a number that does not exist is still ignored
    assert_eq!(sh.app.studio.settings.section().name(), "Plugin management");
}

#[test]
fn theme_menu_changes_the_theme_live() {
    let mut sh = shell(None);
    open_settings(&mut sh);
    let first = sh.app.theme.preset();
    click_ctl(&mut sh, Ctl::ThemeMenu);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(names.len(), yamaar_ui::palette::PRESET_COUNT);
    let other = names
        .iter()
        .find(|n| **n != yamaar_ui::palette::PRESET_NAMES[first])
        .unwrap()
        .clone();
    pick(&mut sh, &other);
    assert_ne!(sh.app.theme.preset(), first);
}

#[test]
fn interface_scale_slider_applies_on_release_and_is_saved_and_restored() {
    let dir = tmp("scale");
    let mut sh = shell(Some(&dir));
    open_settings(&mut sh);
    assert!(sh.app.studio.settings.zoom_automatic);
    // automatic: the slider does nothing
    let r = ctl(&sh, Ctl::ScaleSlider);
    sh.app.mouse_down(r.x + 10.0, r.y + 10.0);
    sh.app.mouse_up_at(None);
    sh.pump_settings();
    assert!(sh.app.studio.settings.zoom_automatic && (sh.zoom() - 1.0).abs() < 1e-9);
    // untick "Automatic", drag the slider right
    click_ctl(&mut sh, Ctl::AutoScale);
    assert!(!sh.app.studio.settings.zoom_automatic);
    let r = ctl(&sh, Ctl::ScaleSlider);
    let track_w = r.w - 60.0 - 12.0;
    sh.app.mouse_down(r.x + 6.0 + track_w * 0.5, r.y + 10.0);
    sh.app.mouse_drag(r.x + 6.0 + track_w, r.y + 10.0);
    sh.pump_settings();
    assert!(
        (sh.zoom() - 1.0).abs() < 1e-9,
        "nothing is applied while the thumb is dragged"
    );
    assert_eq!(sh.app.studio.settings.scale_value(), 150);
    sh.app.mouse_up_at(None);
    sh.pump_settings();
    assert!((sh.zoom() - 1.5).abs() < 1e-9);
    assert_eq!(sh.app.studio.settings.zoom_percent, 150);
    let text = std::fs::read_to_string(dir.join("ui-preferences.json")).unwrap();
    assert!(text.contains("manual") && text.contains("150"), "{text}");
    // the shortcut keys and the slider agree
    key(&mut sh, w::Key::Char('-'), true);
    assert_eq!(sh.app.studio.settings.zoom_percent, 125);
    // a restart finds the choice again
    let sh2 = shell(Some(&dir));
    assert!((sh2.zoom() - 1.25).abs() < 1e-9);
    assert!(!sh2.app.studio.settings.zoom_automatic);
    // Ctrl 0 = automatic, also saved
    let mut sh2 = sh2;
    key(&mut sh2, w::Key::Char('0'), true);
    assert!(sh2.app.studio.settings.zoom_automatic);
    assert!(shell(Some(&dir)).app.studio.settings.zoom_automatic);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rebinding_a_shortcut_changes_what_the_keys_do_and_survives_a_restart() {
    let dir = tmp("keys");
    let mut sh = shell(Some(&dir));
    open_settings(&mut sh);
    sh.app.show_settings_section(4);
    assert!(!sh.app.studio.header.playing);
    // press without "click first": the key is an ordinary Space and plays
    assert!(key(&mut sh, w::Key::Space, false));
    assert!(sh.app.studio.header.playing);
    assert!(key(&mut sh, w::Key::Space, false));
    assert!(!sh.app.studio.header.playing);

    // click the Play / pause row, press F5
    click_ctl(&mut sh, Ctl::ShortcutKey(0));
    assert_eq!(
        sh.app.studio.settings.capturing,
        Some(ShortcutCommand::PlayPause)
    );
    key(&mut sh, w::Key::F(5), false);
    assert_eq!(sh.app.studio.settings.capturing, None);
    assert!(dir.join("shortcuts.json").exists(), "saved at once");
    assert!(key(&mut sh, w::Key::F(5), false));
    assert!(sh.app.studio.header.playing, "F5 plays now");
    assert!(
        !key(&mut sh, w::Key::Space, false),
        "the old key does nothing any more"
    );
    assert!(sh.app.studio.header.playing);
    key(&mut sh, w::Key::F(5), false);

    // a key another command uses is refused
    click_ctl(&mut sh, Ctl::ShortcutKey(0));
    key(&mut sh, w::Key::Char('z'), true);
    assert_eq!(
        sh.app.studio.settings.shortcuts.find(&Chord::ctrl('z')),
        Some(ShortcutCommand::Undo)
    );
    assert!(sh.app.studio.settings.message.contains("Undo"));
    // Escape cancels
    click_ctl(&mut sh, Ctl::ShortcutKey(0));
    key(&mut sh, w::Key::Escape, false);
    assert_eq!(sh.app.studio.settings.message, "Cancelled.");
    // a click anywhere else while waiting also ends the capture
    click_ctl(&mut sh, Ctl::ShortcutKey(0));
    click(&mut sh, (200.0, 500.0));
    assert_eq!(sh.app.studio.settings.capturing, None);

    // restart: still F5
    let mut sh2 = shell(Some(&dir));
    assert_eq!(
        sh2.app
            .studio
            .settings
            .shortcuts
            .find(&Chord::plain(KeyCode::F(5))),
        Some(ShortcutCommand::PlayPause)
    );
    assert!(key(&mut sh2, w::Key::F(5), false) && sh2.app.studio.header.playing);

    // Reset (one row) and Reset all
    sh.app.show_settings_section(4);
    click_ctl(&mut sh, Ctl::ShortcutReset(0));
    assert!(sh
        .app
        .studio
        .settings
        .shortcuts
        .is_default(ShortcutCommand::PlayPause));
    assert!(
        !dir.join("shortcuts.json").exists(),
        "back to the defaults: no file"
    );
    sh.app
        .studio
        .settings
        .shortcuts
        .set_primary(ShortcutCommand::Save, Chord::ctrl_shift('s'));
    click_ctl(&mut sh, Ctl::ResetAll);
    assert!(!sh.app.studio.settings.shortcuts.has_overrides());
    assert_eq!(
        sh.app.studio.settings.message,
        "All shortcuts are back to their defaults."
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_default_keys_still_do_what_they_always_did() {
    let mut sh = shell(None);
    assert!(key(&mut sh, w::Key::Space, false));
    assert!(sh.app.studio.header.playing);
    // Ctrl + / - / 0 work without the Settings page being open
    key(&mut sh, w::Key::Char('='), true);
    assert_eq!(sh.app.studio.settings.zoom_percent, 110);
    key(&mut sh, w::Key::Char('-'), true);
    key(&mut sh, w::Key::Char('-'), true);
    assert_eq!(sh.app.studio.settings.zoom_percent, 90);
    key(&mut sh, w::Key::Char('0'), true);
    assert!(sh.app.studio.settings.zoom_automatic);
    assert_eq!(
        ShortcutMap::default().keys(ShortcutCommand::Undo),
        [Chord::ctrl('z')]
    );
}

#[test]
fn the_computer_keyboard_page_takes_note_keys_only_while_enabled() {
    let mut sh = shell(None);
    open_settings(&mut sh);
    sh.app.show_settings_section(5);
    let off = "Off - the computer keyboard types and runs shortcuts as usual.";
    assert_eq!(sh.app.studio.settings.keyboard.status(), off);
    assert!(!sh.app.computer_keyboard_captures('z', false, false));
    click_ctl(&mut sh, Ctl::KbEnable);
    assert!(sh.app.studio.settings.keyboard.enabled());
    assert!(
        sh.app.computer_keyboard_captures('s', false, false),
        "S is a note now, not Split"
    );
    assert!(
        !sh.app.computer_keyboard_captures('s', true, false),
        "Ctrl+S stays a shortcut"
    );
    assert!(key(&mut sh, w::Key::Char('z'), false));
    assert!(sh
        .app
        .studio
        .settings
        .keyboard
        .status()
        .starts_with("On, but nothing to play"));
    // octave and velocity sliders
    let r = ctl(&sh, Ctl::KbOctave);
    let tw = r.w - 40.0 - 12.0;
    sh.app.mouse_down(r.x + 6.0 + tw, r.y + 10.0);
    sh.app.mouse_up_at(None);
    assert_eq!(sh.app.studio.settings.keyboard.octave(), 3);
    sh.app.mouse_down(r.x + 6.0, r.y + 10.0);
    sh.app.mouse_up_at(None);
    assert_eq!(sh.app.studio.settings.keyboard.octave(), -3);
    let v = ctl(&sh, Ctl::KbVelocity);
    sh.app.mouse_down(v.x + 6.0, v.y + 10.0);
    sh.app.mouse_up_at(None);
    assert_eq!(sh.app.studio.settings.keyboard.velocity(), 1);
    // layout menu
    click_ctl(&mut sh, Ctl::KbLayoutMenu);
    pick(&mut sh, "AZERTY");
    assert_eq!(sh.app.studio.settings.keyboard.layout().index(), 2);
    // disabling gives the keys back
    click_ctl(&mut sh, Ctl::KbEnable);
    assert!(!sh.app.computer_keyboard_captures('s', false, false));
    sh.render();
}

#[test]
fn audio_and_midi_pages_say_the_engine_is_not_available() {
    let mut sh = shell(None);
    open_settings(&mut sh);
    sh.app.show_settings_section(0);
    sh.render();
    sh.app.show_settings_section(1);
    sh.render();
    let l = compute(side(), &sh.app.studio.settings);
    // no control on these pages except the section menu: nothing pretends to work
    assert!(l
        .items
        .iter()
        .all(|i| !matches!(i.item, yamaar_ui::settings::layout::Item::Control(_))));
}

#[test]
fn every_control_stays_inside_the_side_area_at_other_scales_and_window_sizes() {
    for (pw, ph, dpi) in [
        (1480u32, 900u32, 1.0f32),
        (1000, 640, 1.0),
        (2960, 1800, 2.0),
        (1480, 900, 1.25),
        (1200, 720, 1.5),
    ] {
        let mut sh = StudioShell::headless_scaled(pw, ph, dpi).unwrap();
        open_settings(&mut sh);
        for section in [3, 4, 5, 0, 1] {
            sh.app.show_settings_section(section);
            let area = Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0);
            let l = compute(area, &sh.app.studio.settings);
            assert!(l.body.bottom() <= area.bottom() + 0.01, "{pw}x{ph}@{dpi}");
            assert!(l.menu.right() <= area.right());
            sh.render();
            if section == 5 || section == 3 {
                // a visible control can be hit where it is drawn
                let c = if section == 5 {
                    Ctl::KbEnable
                } else {
                    Ctl::AutoScale
                };
                let r = l.control_rect(c).unwrap();
                if r.bottom() <= l.body.bottom() {
                    assert_eq!(l.control_at(r.x + 3.0, r.y + 3.0).map(|x| x.0), Some(c));
                }
            }
        }
        // resizing the window with the page open keeps it open and valid
        sh.resize_physical(pw + 200, ph + 100);
        assert!(sh.app.settings_open());
        sh.render();
    }
}

#[test]
fn a_short_window_scrolls_the_keyboard_page() {
    let mut sh = StudioShell::headless_scaled(1000, 640, 1.0).unwrap();
    open_settings(&mut sh);
    sh.app.show_settings_section(5);
    let area = Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0);
    let l = compute(area, &sh.app.studio.settings);
    if l.max_scroll() > 0.0 {
        let before = sh.app.studio.settings.scroll;
        let c = centre(l.body);
        assert!(sh.app.wheel(c.0, c.1, 0.0, -1.0));
        assert!(sh.app.studio.settings.scroll > before);
        sh.render();
    }
}
