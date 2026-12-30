//! Writes PNG frames of the Settings page (every section, the default theme at 1480x900, plus the other themes on
//! General) into the directory given as argument. These are OUR renders: there is no capture of the original's
//! Settings page to compare with. `cargo run -p yamaar-gui-tests --example settings_dump -- DIR`
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::settings::ShortcutCommand;

fn shot(sh: &mut StudioShell, path: &str) {
    sh.render();
    sh.save_png(path).expect("write png");
}

fn main() {
    let dir = std::env::args().nth(1).expect("output dir");
    std::fs::create_dir_all(&dir).unwrap();
    let Some(mut sh) = StudioShell::headless_scaled(1480, 900, 1.0) else {
        eprintln!("no system font");
        return;
    };
    sh.app.show_settings_section(3);
    sh.app.studio.settings.set_zoom_view(false, 1.1, 1.5);
    for (kind, name) in [
        (0, "audio"),
        (1, "midi"),
        (3, "general"),
        (4, "shortcuts"),
        (5, "computer-keyboard"),
    ] {
        sh.app.show_settings_section(kind);
        if kind == 4 {
            sh.app.studio.settings.begin_capture(ShortcutCommand::Save);
        }
        if kind == 5 {
            let mut ok = |_: i32, _: i32, _: bool| true;
            sh.app.studio.settings.keyboard.set_enabled(true, &mut ok);
        }
        shot(&mut sh, &format!("{dir}/settings-{name}.png"));
    }
    for preset in 0..yamaar_ui::palette::PRESET_COUNT {
        sh.app.theme.set_preset(preset);
        sh.app.show_settings_section(3);
        shot(
            &mut sh,
            &format!("{dir}/settings-general-theme{preset}.png"),
        );
    }
}
