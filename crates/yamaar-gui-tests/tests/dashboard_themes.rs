//! The Interface page's colour themes, checked through the page: the picker, the preset reset, the saved colours at the
//! next start, the saved themes (save, apply, delete), and the import and export of `.yamtheme` files. Each test clicks
//! the rectangles the page draws and checks the palette, the preferences file and the themes folder. Import and export
//! answer their file dialog with a stand-in program that prints the path.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_app::settings_io;
use yamaar_gfx::Color;
use yamaar_ui::app::AppKey;
use yamaar_ui::dashboard as dash;
use yamaar_ui::palette::{colour_text, hsv_to_color, preset_palette, PRESET_NAMES};

static LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}

fn starter(_k: &Kind, _t: &str) -> Result<FileDialog, String> {
    let a = ANSWER.with(|a| a.borrow().clone());
    Ok(FileDialog::answered(Ok((!a.is_empty()).then(|| a.into()))))
}

fn settle(sh: &mut StudioShell) {
    let t = Instant::now();
    loop {
        sh.pump_dialogs();
        sh.pump(Some(Duration::ZERO));
        if !sh.dialog_open() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the dialog did not finish"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-dash-themes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh.set_file_dialog_starter(starter);
    sh
}

fn click(sh: &mut StudioShell, logical: (f32, f32)) {
    let (px, py) = sh.to_device(logical.0, logical.1);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
}

/// Shows the Interface page of the Dashboard.
fn interface(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.pump(Some(Duration::ZERO));
    sh.app.dashboard.page = dash::INTERFACE_PAGE;
    sh.pump(Some(Duration::ZERO));
}

/// The centre of a rectangle, in logical pixels.
fn centre(r: yamaar_gfx::Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Clicks the picker square at (saturation, value) in 0..1, and the hue strip at a hue in 0..360. The far edges of a
/// rectangle are outside it (as in every hit test), so a value of 1 is clicked just inside.
fn pick_sv(sh: &mut StudioShell, sat: f32, val: f32) {
    let r = dash::picker_sv();
    let x = r.x + sat.min(0.995) * r.w;
    let y = r.y + (1.0 - val).max(0.005) * r.h;
    click(sh, (x, y));
}
fn pick_hue(sh: &mut StudioShell, hue: f32) {
    let r = dash::picker_hue();
    click(sh, (r.x + (hue / 360.0).min(0.995) * r.w, r.y + r.h / 2.0));
}

fn prefs_text(dir: &Path, key: &str) -> String {
    let text = std::fs::read_to_string(dir.join("dashboard-preferences.json")).unwrap_or_default();
    let v = yamaar_project::json::parse(&text, 32).unwrap();
    v.as_obj()
        .and_then(|o| o.get(key))
        .and_then(|s| s.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn close(a: Color, b: Color) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs() <= 1;
    d(a.r, b.r) && d(a.g, b.g) && d(a.b, b.b)
}

#[test]
fn picking_a_background_changes_the_palette_and_is_saved_for_the_next_start() {
    let (_g, dir) = setup("picker-bg");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_bg_button()));
    assert_eq!(
        sh.app.dashboard.theme_picker,
        Some(dash::PickerTarget::Background)
    );
    pick_sv(&mut sh, 0.5, 0.5);
    let chosen = sh
        .app
        .theme
        .custom_colours()
        .0
        .expect("a custom background");
    assert!(
        close(sh.app.theme.palette().bg, chosen),
        "the palette uses it"
    );
    assert!(close(
        chosen,
        hsv_to_color(yamaar_ui::palette::color_to_hsv(chosen).0, 0.5, 0.5)
    ));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(prefs_text(&dir, "customBackground"), colour_text(chosen));
    assert_eq!(
        prefs_text(&dir, "customAccent"),
        "",
        "the accent is still the preset's"
    );

    // the next start shows the saved background
    let next = shell(&dir);
    assert_eq!(next.app.theme.custom_colours().0, Some(chosen));
    assert!(close(next.app.theme.palette().bg, chosen));
}

#[test]
fn the_hue_strip_changes_the_hue_and_keeps_saturation_and_value() {
    let (_g, dir) = setup("picker-hue");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_accent_button()));
    // the square keeps the hue it starts from, so the hue is chosen first
    pick_hue(&mut sh, 0.0);
    pick_sv(&mut sh, 1.0, 1.0);
    let first = sh.app.theme.custom_colours().1.unwrap();
    assert!(
        first.r > 248 && first.g < 3 && first.b < 3,
        "pure red, got {first:?}"
    );
    pick_hue(&mut sh, 120.0);
    let green = sh.app.theme.custom_colours().1.unwrap();
    assert!(
        green.g > 250 && green.r < 6 && green.b < 6,
        "green, got {green:?}"
    );
    pick_hue(&mut sh, 240.0);
    let blue = sh.app.theme.custom_colours().1.unwrap();
    assert!(
        blue.b > 250 && blue.r < 6 && blue.g < 6,
        "blue, got {blue:?}"
    );
}

#[test]
fn the_hex_field_shows_the_current_colour_and_a_typed_value_applies_it() {
    let (_g, dir) = setup("picker-hex");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.4, 0.4);
    let chosen = sh.app.theme.custom_colours().0.unwrap();

    // not focused: the field shows the current colour's hex, unprompted
    assert!(!sh.app.dashboard.picker_hex_focus);

    click(&mut sh, centre(dash::picker_hex_field()));
    assert!(
        sh.app.dashboard.picker_hex_focus,
        "the field takes the typing"
    );
    assert_eq!(
        sh.app.dashboard.picker_hex,
        colour_text(chosen),
        "prefilled with the colour being edited"
    );

    // typing replaces it (the field does not insert into the prefilled text)
    sh.app.dashboard.picker_hex.clear();
    for ch in "FF3366CC".chars() {
        sh.app.text_input(ch);
    }
    assert!(sh.app.key(AppKey::Enter));
    assert!(!sh.app.dashboard.picker_hex_focus, "Enter leaves the field");
    assert_eq!(
        sh.app.theme.custom_colours().0,
        Some(Color::rgba(0x33, 0x66, 0xCC, 0xFF)),
        "AARRGGBB applied"
    );
}

#[test]
fn an_invalid_hex_value_is_refused_and_keeps_editing() {
    let (_g, dir) = setup("picker-hex-invalid");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.4, 0.4);
    let before = sh.app.theme.custom_colours().0.unwrap();
    click(&mut sh, centre(dash::picker_hex_field()));
    sh.app.dashboard.picker_hex.clear();
    for ch in "ZZ".chars() {
        sh.app.text_input(ch); // non-hex characters are rejected by the field itself
    }
    assert_eq!(
        sh.app.dashboard.picker_hex, "",
        "non-hex digits are not accepted"
    );
    for ch in "AB".chars() {
        sh.app.text_input(ch); // too short to be a colour (needs exactly 8 digits)
    }
    assert!(sh.app.key(AppKey::Enter));
    assert!(
        sh.app.dashboard.picker_hex_focus,
        "a bad value keeps the field open for correction"
    );
    assert_eq!(
        sh.app.theme.custom_colours().0,
        Some(before),
        "nothing is applied"
    );
    assert!(
        !sh.app.dashboard.theme_status.is_empty(),
        "a message explains why"
    );

    assert!(sh.app.key(AppKey::Escape));
    assert!(
        !sh.app.dashboard.picker_hex_focus,
        "Escape leaves the field"
    );
    assert_eq!(sh.app.theme.custom_colours().0, Some(before));
}

#[test]
fn a_preset_click_and_the_reset_button_drop_the_custom_colours() {
    let (_g, dir) = setup("reset");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.3, 0.7);
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.theme.custom_colours().0.is_some());

    click(&mut sh, centre(dash::theme_reset_button()));
    assert_eq!(sh.app.theme.custom_colours(), (None, None));
    assert_eq!(sh.app.dashboard.theme_custom_bg, None, "the page follows");
    sh.pump(Some(Duration::ZERO));
    assert_eq!(prefs_text(&dir, "customBackground"), "");

    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.3, 0.7);
    click(&mut sh, centre(dash::theme_button(1)));
    assert_eq!(
        sh.app.theme.custom_colours(),
        (None, None),
        "a preset tile clears them"
    );
    assert_eq!(sh.app.theme.preset(), 1);
}

#[test]
fn saved_colours_are_applied_at_the_start_after_the_preset() {
    let (_g, dir) = setup("start-order");
    settings_io::save_theme_preset(&dir, 2).unwrap();
    settings_io::save_custom_colours(
        &dir,
        Some(Color::rgba(0x10, 0x20, 0x3A, 0xFF)),
        Some(Color::rgba(0xE0, 0xA0, 0x30, 0xFF)),
    )
    .unwrap();
    let sh = shell(&dir);
    assert_eq!(sh.app.theme.preset(), 2, "the preset is kept");
    assert_eq!(
        sh.app.theme.custom_colours(),
        (
            Some(Color::rgba(0x10, 0x20, 0x3A, 0xFF)),
            Some(Color::rgba(0xE0, 0xA0, 0x30, 0xFF))
        ),
        "the custom colours are not cleared by the preset that is applied first"
    );
}

/// Types a name into the theme name field, the way the keyboard does.
fn type_name(sh: &mut StudioShell, name: &str) {
    click(sh, centre(dash::theme_name_field()));
    assert!(
        sh.app.dashboard.theme_name_focus,
        "the field takes the typing"
    );
    for ch in name.chars() {
        sh.app.text_input(ch);
    }
}

#[test]
fn a_saved_theme_is_written_listed_applied_and_deleted() {
    let (_g, dir) = setup("save-apply-delete");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.4, 0.4);
    let colour = sh.app.theme.custom_colours().0.unwrap();
    type_name(&mut sh, "Night Sea");
    assert_eq!(sh.app.dashboard.theme_name, "Night Sea");
    click(&mut sh, centre(dash::theme_save_button()));
    assert_eq!(sh.app.dashboard.theme_names, vec!["Night Sea".to_string()]);
    let file = dir.join("themes").join("Night Sea.yamtheme");
    assert!(file.is_file(), "the file is in the themes folder");
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("YamAarStudioTheme"));

    // change the colours, then apply the saved theme from the list
    click(&mut sh, centre(dash::theme_reset_button()));
    assert_eq!(sh.app.theme.custom_colours(), (None, None));
    click(&mut sh, centre(dash::saved_theme_button(0)));
    assert_eq!(sh.app.dashboard.theme_selected, Some(0));
    click(&mut sh, centre(dash::theme_apply_button()));
    assert_eq!(
        sh.app.theme.custom_colours().0,
        Some(colour),
        "the saved colour is back"
    );

    click(&mut sh, centre(dash::theme_delete_button()));
    assert!(!file.exists(), "the file is removed");
    assert!(sh.app.dashboard.theme_names.is_empty());
    assert_eq!(sh.app.dashboard.theme_selected, None);
}

#[test]
fn apply_and_delete_do_nothing_without_a_selected_theme() {
    let (_g, dir) = setup("no-selection");
    let mut sh = shell(&dir);
    interface(&mut sh);
    click(&mut sh, centre(dash::theme_apply_button()));
    click(&mut sh, centre(dash::theme_delete_button()));
    assert_eq!(sh.app.theme.custom_colours(), (None, None));
    assert!(sh.app.dashboard.theme_names.is_empty());
}

#[test]
fn import_copies_a_theme_file_into_the_list_and_applies_it() {
    let (_g, dir) = setup("import");
    let golden = dir.join("Sunset.yamtheme");
    std::fs::write(
        &golden,
        r#"{"format":"YamAarStudioTheme","version":1,"name":"Sunset","preset":3,"background":"FF10203A","accent":"FFE0A030","highContrast":true}"#,
    )
    .unwrap();
    let mut sh = shell(&dir);
    interface(&mut sh);
    ANSWER.with(|a| *a.borrow_mut() = golden.display().to_string());
    click(&mut sh, centre(dash::theme_import_button()));
    settle(&mut sh);
    assert_eq!(sh.app.dashboard.theme_names, vec!["Sunset".to_string()]);
    assert!(dir.join("themes").join("Sunset.yamtheme").is_file());
    assert_eq!(sh.app.theme.preset(), 3);
    assert!(sh.app.theme.is_high_contrast());
    assert_eq!(
        sh.app.theme.custom_colours().0,
        Some(Color::rgba(0x10, 0x20, 0x3A, 0xFF))
    );
    assert!(
        sh.app
            .dashboard
            .theme_status
            .starts_with("Imported and applied"),
        "{}",
        sh.app.dashboard.theme_status
    );
}

#[test]
fn import_of_a_file_that_is_not_a_theme_changes_nothing_and_says_why() {
    let (_g, dir) = setup("import-bad");
    let bad = dir.join("notes.yamtheme");
    std::fs::write(&bad, r#"{"hello":"world"}"#).unwrap();
    let mut sh = shell(&dir);
    interface(&mut sh);
    sh.app.theme.set_preset(1);
    ANSWER.with(|a| *a.borrow_mut() = bad.display().to_string());
    click(&mut sh, centre(dash::theme_import_button()));
    settle(&mut sh);
    assert_eq!(sh.app.theme.preset(), 1, "the theme is unchanged");
    assert!(
        sh.app.dashboard.theme_names.is_empty(),
        "nothing was copied"
    );
    assert_eq!(
        sh.app.dashboard.theme_status,
        "\"notes.yamtheme\" is not a YamAarStudio theme file."
    );
}

#[test]
fn export_writes_the_theme_in_use_to_the_chosen_file() {
    let (_g, dir) = setup("export");
    let mut sh = shell(&dir);
    interface(&mut sh);
    sh.app.theme.set_preset(4);
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.6, 0.2);
    let colour = sh.app.theme.custom_colours().0.unwrap();
    let out = dir.join("My Export.yamtheme");
    ANSWER.with(|a| *a.borrow_mut() = out.display().to_string());
    click(&mut sh, centre(dash::theme_export_button()));
    settle(&mut sh);
    let text = std::fs::read_to_string(&out).expect("the file was written");
    assert!(text.contains("\"preset\": 4"), "{text}");
    assert!(
        text.contains(&format!("\"background\": \"{}\"", colour_text(colour))),
        "{text}"
    );
    assert!(sh
        .app
        .dashboard
        .theme_status
        .starts_with("Exported the theme to"));
}

/// The theme file that comes with the application.
fn graphite_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/Graphite Pro.yamtheme")
}

fn import(sh: &mut StudioShell, file: &Path) {
    interface(sh);
    ANSWER.with(|a| *a.borrow_mut() = file.display().to_string());
    click(sh, centre(dash::theme_import_button()));
    settle(sh);
}

/// The seven colours the owner chose for Graphite Pro, where the application takes them from.
fn assert_graphite(sh: &StudioShell) {
    let p = sh.app.theme.palette();
    for (what, got, want) in [
        ("background", p.bg, 0x17191F),
        ("panel", p.panel, 0x20232B),
        ("surface", p.surface(), 0x292D36),
        ("primary accent", p.accent, 0xA0A6B2),
        ("secondary accent", p.violet(), 0x737D8C),
        ("time and playback", p.cyan(), 0xA0A6B2),
        ("text", p.text, 0xE1E4EA),
        ("border", p.border, 0x3A3F49),
    ] {
        assert_eq!(got, Color::argb(0xff00_0000 | want), "{what}");
    }
}

#[test]
fn the_default_theme_is_the_yamaar_signature_with_its_own_accents() {
    let (_g, dir) = setup("signature");
    let sh = shell(&dir);
    assert_eq!(sh.app.theme.preset(), 0);
    assert_eq!(PRESET_NAMES[0], "YamAar Signature");
    assert_eq!(PRESET_NAMES.len(), 5, "the list keeps its five places");
    assert!(
        !PRESET_NAMES.contains(&"Graphite Pro"),
        "it is a theme file"
    );
    let p = sh.app.theme.palette();
    assert_eq!(p.accent, Color::argb(0xff4aa8ff));
    assert_eq!(p.violet(), Color::argb(0xffa78bff));
    assert_eq!(p.cyan(), Color::argb(0xff35d3da));
    assert_eq!(*p, preset_palette(0));
}

/// What every place names as the theme in use: the tiles, the saved themes, the title of the card, the box of the Settings and
/// its list, and the menu.
fn assert_active(sh: &mut StudioShell, builtin: Option<usize>, saved: Option<&str>) {
    let d = &sh.app.dashboard;
    let tiles: Vec<bool> = dash::controls(d)
        .into_iter()
        .filter(|c| matches!(c.action, dash::DashAction::SetTheme(_)))
        .map(|c| c.on)
        .collect();
    let want: Vec<bool> = (0..5).map(|i| Some(i) == builtin).collect();
    assert_eq!(tiles, want, "the five tiles");
    let chosen = d.theme_selected.map(|i| d.theme_names[i].as_str());
    assert_eq!(chosen, saved, "the saved themes");
    assert_eq!(d.theme_active.as_deref(), saved, "the title of the card");
    assert_eq!(sh.app.studio.settings.saved_theme.as_deref(), saved);
    let ticks: Vec<bool> = (0..5)
        .map(|i| {
            yamaar_ui::appmenu::is_ticked(
                yamaar_ui::appmenu::cmd::THEME_BASE + i,
                &sh.app.menu_state(),
            )
        })
        .collect();
    assert_eq!(ticks, want, "View > Theme");
}

#[test]
fn every_place_names_the_theme_in_use_and_nothing_moves() {
    let (_g, dir) = setup("active");
    let mut sh = shell(&dir);
    interface(&mut sh);
    assert_active(&mut sh, Some(0), None);
    let before = dash::controls(&sh.app.dashboard);
    import(&mut sh, &graphite_file());
    assert_active(&mut sh, None, Some("Graphite Pro"));
    let after = dash::controls(&sh.app.dashboard);
    for c in &before {
        assert!(
            after
                .iter()
                .any(|a| a.action == c.action && a.rect == c.rect),
            "{:?} moved",
            c.action
        );
    }
    // high contrast is a switch of its own
    sh.app.set_high_contrast_pref(true);
    assert_active(&mut sh, None, Some("Graphite Pro"));
    sh.app.set_high_contrast_pref(false);
    // the next start
    sh.pump(Some(Duration::ZERO));
    let mut sh = shell(&dir);
    interface(&mut sh);
    assert_active(&mut sh, None, Some("Graphite Pro"));
    // each built-in theme, from the page
    for i in [0, 3, 0] {
        click(&mut sh, centre(dash::theme_button(i)));
        assert_active(&mut sh, Some(i), None);
    }
    sh.pump(Some(Duration::ZERO));
    let mut sh = shell(&dir);
    interface(&mut sh);
    assert_active(&mut sh, Some(0), None);
    // choosing a saved theme does not apply it; Apply does
    click(&mut sh, centre(dash::saved_theme_button(0)));
    assert_eq!(sh.app.dashboard.theme_active, None);
    click(&mut sh, centre(dash::theme_apply_button()));
    assert_active(&mut sh, None, Some("Graphite Pro"));
    // a colour of the user's own: it is not Graphite Pro any more
    click(&mut sh, centre(dash::theme_accent_button()));
    pick_sv(&mut sh, 0.9, 0.9);
    assert_eq!(sh.app.dashboard.theme_active, None);
    // saved under a name it is that theme
    type_name(&mut sh, "Mine");
    click(&mut sh, centre(dash::theme_save_button()));
    assert_active(&mut sh, None, Some("Mine"));
}

#[test]
fn graphite_pro_is_imported_kept_for_the_next_start_and_left_again() {
    let (_g, dir) = setup("graphite");
    let mut sh = shell(&dir);
    interface(&mut sh);
    let rects = |sh: &StudioShell| {
        dash::controls(&sh.app.dashboard)
            .into_iter()
            .map(|c| (c.action, c.rect))
            .collect::<Vec<_>>()
    };
    let before = rects(&sh);
    import(&mut sh, &graphite_file());
    assert_eq!(
        sh.app.dashboard.theme_status,
        "Imported and applied the theme \"Graphite Pro\"."
    );
    assert_eq!(sh.app.dashboard.theme_names, vec!["Graphite Pro"]);
    assert_graphite(&sh);
    // the page only gained the saved theme's own button
    let after = rects(&sh);
    assert!(before.iter().all(|c| after.contains(c)), "a control moved");
    assert_eq!(after.len(), before.len() + 1);

    // the next start
    sh.pump(Some(Duration::ZERO));
    let mut sh = shell(&dir);
    assert_graphite(&sh);
    interface(&mut sh);
    // exported after the restart, it is the file that was imported
    let out = dir.join("Graphite Pro.yamtheme");
    ANSWER.with(|a| *a.borrow_mut() = out.display().to_string());
    click(&mut sh, centre(dash::theme_export_button()));
    settle(&mut sh);
    let read = |p: &Path| -> Vec<String> {
        let text = std::fs::read_to_string(p).unwrap();
        text.lines().map(|l| l.trim().to_string()).collect()
    };
    assert_eq!(read(&out), read(&graphite_file()));

    // the first tile brings the signature back, whole, and that is saved too
    click(&mut sh, centre(dash::theme_button(0)));
    assert_eq!(*sh.app.theme.palette(), preset_palette(0));
    sh.pump(Some(Duration::ZERO));
    let mut sh = shell(&dir);
    assert_eq!(*sh.app.theme.palette(), preset_palette(0));

    // and the saved theme can be applied again from the list
    interface(&mut sh);
    click(&mut sh, centre(dash::saved_theme_button(0)));
    click(&mut sh, centre(dash::theme_apply_button()));
    assert_graphite(&sh);
}

#[test]
fn the_further_colours_are_exported_and_a_new_background_replaces_them() {
    let (_g, dir) = setup("graphite-export");
    let mut sh = shell(&dir);
    import(&mut sh, &graphite_file());
    let out = dir.join("Mine.yamtheme");
    ANSWER.with(|a| *a.borrow_mut() = out.display().to_string());
    click(&mut sh, centre(dash::theme_export_button()));
    settle(&mut sh);
    let text = std::fs::read_to_string(&out).unwrap();
    for want in [
        "\"panel\": \"FF20232B\"",
        "\"surface\": \"FF292D36\"",
        "\"secondaryAccent\": \"FF737D8C\"",
        "\"text\": \"FFE1E4EA\"",
        "\"border\": \"FF3A3F49\"",
    ] {
        assert!(text.contains(want), "{want} in {text}");
    }
    // a light background of the user's own: the dark panels and the light text of the file would not fit it
    click(&mut sh, centre(dash::theme_bg_button()));
    pick_sv(&mut sh, 0.02, 0.95);
    let p = sh.app.theme.palette();
    assert!(p.panel.brightness() > 0.8 && p.text.brightness() < 0.3);
    // a theme without further colours leaves none behind
    click(&mut sh, centre(dash::theme_reset_button()));
    assert_eq!(
        sh.app.theme.theme_colours(),
        yamaar_ui::palette::ThemeColours::default()
    );
}

#[test]
fn a_bad_further_colour_refuses_the_whole_file() {
    let (_g, dir) = setup("graphite-bad");
    let bad = dir.join("Bad.yamtheme");
    std::fs::write(
        &bad,
        r#"{"format":"YamAarStudioTheme","background":"FF17191F","border":"3A3F49"}"#,
    )
    .unwrap();
    let mut sh = shell(&dir);
    import(&mut sh, &bad);
    assert!(sh.app.dashboard.theme_status.contains("border"));
    assert_eq!(*sh.app.theme.palette(), preset_palette(0));
    assert!(sh.app.dashboard.theme_names.is_empty());
}
