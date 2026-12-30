//! Interface language (sidebar completion, part D).
//!
//! No translation exists anywhere in the project, so none ships: English is the only real language. These tests use a
//! FIXTURE pack written by the test itself (a made-up code "zz" with made-up words) to prove the mechanism: the selector,
//! the drawing path, persistence, fallback and layout protection. The fixture is not a translation and is not shipped.
//!
//! The active language is process-global, so everything runs in ONE test (no other test in this binary).

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::i18n;
use yamaar_ui::lcd::{draw_text, Justify, UiFonts};
use yamaar_ui::settings::layout::{compute, Ctl};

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
fn open_general(sh: &mut StudioShell) {
    click(sh, (22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0));
    sh.app.show_settings_section(3);
    sh.pump_settings();
}
fn click_ctl(sh: &mut StudioShell, c: Ctl) {
    let r = compute(side(), &sh.app.studio.settings)
        .control_rect(c)
        .unwrap();
    click(sh, centre(r));
}
fn pick(sh: &mut StudioShell, text: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no entry {text}"));
    click(sh, centre(e.2));
}
fn shell(cfg: &std::path::Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(cfg.to_path_buf()));
    sh
}

#[test]
fn the_language_selector_pack_loading_persistence_fallback_and_layout() {
    let root = std::env::temp_dir().join(format!("yamaar-lang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();

    // 1. nothing installed: the selector offers English only and says so
    let mut sh = shell(&cfg);
    open_general(&mut sh);
    assert_eq!(
        sh.app.studio.settings.languages,
        vec![("en".to_string(), "English".to_string())]
    );
    assert!(sh
        .app
        .studio
        .settings
        .language_hint()
        .contains("Only English is installed"));
    click_ctl(&mut sh, Ctl::Language);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["English"]);
    pick(&mut sh, "English");
    assert_eq!(i18n::active_code(), "en");
    assert_eq!(i18n::tr("Play"), "Play");

    // 2. a pack is dropped into the languages folder: it is offered, and picking it switches at once (no restart)
    std::fs::create_dir_all(cfg.join("languages")).unwrap();
    std::fs::write(
        cfg.join("languages").join("zz.lang"),
        "# test fixture, not a translation\n@code\tzz\n@name\tZed (fixture)\nPlay\tPLAY-ZZ\nStop\tSTOP-ZZ\nLanguage\tLANG-ZZ\nShow tooltips\tAn extremely long made up label that cannot possibly fit into its button\n",
    )
    .unwrap();
    std::fs::write(
        cfg.join("languages").join("broken.lang"),
        "@code\tbroken\nno name, no tab",
    )
    .unwrap();
    std::fs::write(
        cfg.join("languages").join("mismatch.lang"),
        "@code\tother\n@name\tWrong file name\n",
    )
    .unwrap();
    let mut sh = shell(&cfg);
    let langs: Vec<String> = sh
        .app
        .studio
        .settings
        .languages
        .iter()
        .map(|l| l.1.clone())
        .collect();
    assert_eq!(
        langs,
        ["English", "Zed (fixture)"],
        "a damaged pack and a file named differently from its code are not offered"
    );
    open_general(&mut sh);
    click_ctl(&mut sh, Ctl::Language);
    pick(&mut sh, "Zed (fixture)");
    sh.pump(Some(Duration::ZERO));
    assert_eq!(i18n::active_code(), "zz");
    assert_eq!(sh.app.studio.settings.language, "zz");
    assert_eq!(i18n::tr("Play"), "PLAY-ZZ");
    assert_eq!(
        i18n::tr("Never listed"),
        "Never listed",
        "missing entries stay English"
    );
    assert!(sh
        .app
        .studio
        .settings
        .language_hint()
        .contains("no restart is needed"));
    // the drawn interface changed: the same frame differs from the English one
    sh.render();
    let (fz, fe) = (root.join("zz.png"), root.join("en.png"));
    sh.save_png(fz.to_str().unwrap()).unwrap();
    i18n::set_active(None);
    sh.app.studio.settings.requests.clear();
    sh.render();
    sh.save_png(fe.to_str().unwrap()).unwrap();
    assert_ne!(
        std::fs::read(&fz).unwrap(),
        std::fs::read(&fe).unwrap(),
        "the frame in the second language differs from English"
    );
    i18n::set_active(Some(i18n::load(&cfg, "zz").unwrap()));

    // 3. the choice is remembered across a restart
    assert!(
        std::fs::read_to_string(cfg.join("dashboard-preferences.json"))
            .unwrap()
            .contains("\"language\"")
    );
    drop(sh);
    i18n::set_active(None);
    let sh2 = shell(&cfg);
    assert_eq!(
        (
            sh2.app.studio.settings.language.as_str(),
            i18n::active_code().as_str()
        ),
        ("zz", "zz")
    );

    // 4. the saved pack is deleted or damaged: English again, and the reason is shown
    std::fs::write(cfg.join("languages").join("zz.lang"), "this is not a pack").unwrap();
    drop(sh2);
    i18n::set_active(None);
    let sh3 = shell(&cfg);
    assert_eq!(
        (
            sh3.app.studio.settings.language.as_str(),
            i18n::active_code().as_str()
        ),
        ("en", "en")
    );
    std::fs::remove_file(cfg.join("languages").join("zz.lang")).unwrap();
    drop(sh3);
    let sh4 = shell(&cfg);
    assert_eq!(
        i18n::active_code(),
        "en",
        "a language that is no longer installed falls back to English"
    );
    drop(sh4);

    // 5. layout: a translation longer than its box is made smaller, then shortened: nothing is drawn outside the box
    std::fs::write(
        cfg.join("languages").join("zz.lang"),
        "@code\tzz\n@name\tZed\nShow tooltips\tAn extremely long made up label that cannot possibly fit into its button\n",
    )
    .unwrap();
    i18n::set_active(Some(i18n::load(&cfg, "zz").unwrap()));
    let Some(f) = UiFonts::load() else { return };
    let mut c = Canvas::new(300, 60, 1.0);
    c.clear(Color::BLACK);
    let boxr = Rect::new(100.0, 10.0, 80.0, 24.0);
    draw_text(
        &mut c,
        &f.regular,
        "Show tooltips",
        boxr,
        12.0,
        Justify::Centre,
        Color::WHITE,
    );
    let px = c.pixmap();
    let (mut inside, mut outside) = (0, 0);
    for y in 0..60u32 {
        for x in 0..300u32 {
            if px.get(x, y) & 0x00ff_ffff != 0 {
                if (x as f32) >= boxr.x - 1.0 && (x as f32) <= boxr.right() + 1.0 {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    assert!(inside > 50, "the shortened text is drawn");
    assert_eq!(outside, 0, "no pixel outside the box (left or right)");
    i18n::set_active(None);
    let _ = std::fs::remove_dir_all(&root);
}
