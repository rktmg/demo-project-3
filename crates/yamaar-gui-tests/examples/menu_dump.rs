//! Writes PNG frames of the Studio window with its menu bar (each menu open, the Tool and Theme sub menus, the message
//! boxes, a light theme) into the directory given as argument. These are OUR renders: no capture of the original's menu
//! bar exists to compare with. `cargo run -p yamaar-gui-tests --example menu_dump -- DIR`
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::lookandfeel::menu_title_rects;

fn shot(sh: &mut StudioShell, path: &str) {
    sh.render();
    sh.save_png(path).expect("write png");
}

fn main() {
    let dir = std::env::args().nth(1).expect("output dir");
    std::fs::create_dir_all(&dir).unwrap();
    let Some(mut sh) = StudioShell::headless_scaled(1480, 928, 1.0) else {
        eprintln!("no system font");
        return;
    };
    sh.set_menu_bar(true);
    let rects = menu_title_rects(&UiFonts::load().expect("fonts"));
    let press = |sh: &mut StudioShell, i: usize| {
        sh.pointer_down(rects[i].x + rects[i].w * 0.5, 14.0);
    };
    let pick = |sh: &mut StudioShell, text: &str| {
        let all = sh.app.menu_entries();
        let sub = sh.app.submenu_entries();
        let r = all
            .iter()
            .chain(sub.iter())
            .find(|e| e.0 == text)
            .unwrap()
            .2;
        let (x, y) = sh.to_device(r.x + r.w * 0.5, r.y + r.h * 0.5);
        sh.pointer_down(x as f32, y as f32);
    };
    shot(&mut sh, &format!("{dir}/menu-closed.png"));
    for (i, name) in ["file", "edit", "view", "options", "window", "help"]
        .iter()
        .enumerate()
    {
        if i == 1 {
            sh.app.studio.clips[0].selected = true;
        }
        press(&mut sh, i);
        shot(&mut sh, &format!("{dir}/menu-{name}.png"));
        if i == 1 {
            pick(&mut sh, "Tool");
            shot(&mut sh, &format!("{dir}/menu-edit-tool.png"));
        }
        if i == 2 {
            pick(&mut sh, "Theme");
            shot(&mut sh, &format!("{dir}/menu-view-theme.png"));
        }
        press(&mut sh, i);
        if sh.app.open_menu_index().is_some() {
            sh.app.key(yamaar_ui::app::AppKey::Escape);
        }
    }
    press(&mut sh, 5);
    pick(&mut sh, "Keyboard Shortcuts");
    shot(&mut sh, &format!("{dir}/menu-help-shortcuts.png"));
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    press(&mut sh, 5);
    pick(&mut sh, "About YamAarStudio");
    shot(&mut sh, &format!("{dir}/menu-help-about.png"));
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    sh.app.theme.set_preset(1);
    press(&mut sh, 0);
    shot(&mut sh, &format!("{dir}/menu-file-theme1.png"));
}
