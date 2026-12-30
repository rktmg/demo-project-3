//! Shared by the tests that run our fixture plug-in through the real shell, scan worker and plug-in process.

#![allow(dead_code)] // each test program uses a part of it

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;

/// The folder of a bundle that holds the module on this system.
pub fn arch() -> &'static str {
    match (cfg!(windows), cfg!(target_arch = "x86_64")) {
        (false, true) => "x86_64-linux",
        (false, false) => "aarch64-linux",
        (true, true) => "x86_64-win",
        (true, false) => "arm64-win",
    }
}

/// The module's file name in the bundle `name`.
pub fn module_of(name: &str) -> String {
    format!("{name}.{}", if cfg!(windows) { "vst3" } else { "so" })
}

pub fn module() -> String {
    module_of("Fixture")
}

/// Writes our fixture module to `out`: compiled now, or the one `YAMAAR_TEST_FIXTURE` names, for a Windows build of the tests under
/// Wine, where no compiler runs (docs/architecture/PLUGIN-HOST.md, *Tests*). The worker then is what `YAMAAR_PLUGIN_WORKER` says.
pub fn write_module(out: &Path) {
    if let Some(ready) = std::env::var_os("YAMAAR_TEST_FIXTURE") {
        std::fs::copy(ready, out).unwrap();
        return;
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/src/lib.rs");
    let done = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
        .args(["--crate-type", "cdylib", "--edition", "2021", "-O"])
        .args(["-A", "warnings", "--cfg", "yamaar_variants", "-o"])
        .arg(out)
        .arg(src)
        .status();
    assert!(done.unwrap().success(), "the fixture did not compile");
}

/// A bundle with our fixture module, in the folder that is scanned.
pub fn bundle(dir: &Path) {
    let d = dir.join("Fixture.vst3").join("Contents").join(arch());
    std::fs::create_dir_all(&d).unwrap();
    write_module(&d.join(module()));
}

pub fn worker() -> PathBuf {
    if std::env::var_os("YAMAAR_TEST_FIXTURE").is_some() {
        let ready = std::env::var_os("YAMAAR_PLUGIN_WORKER");
        return ready.expect("the worker beside the fixture").into();
    }
    let exe = std::env::current_exe().unwrap();
    let profile = exe
        .ancestors()
        .find(|d| d.ends_with("debug") || d.ends_with("release"))
        .expect("a test runs from target/<profile>");
    let mut c = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
    c.args(["build", "--offline", "-p", "yamaar-plugin-worker"])
        .arg("--target-dir")
        .arg(profile.parent().unwrap());
    if profile.ends_with("release") {
        c.arg("--release");
    }
    assert!(c.status().unwrap().success(), "could not build the worker");
    profile.join("yamaar-plugin-worker")
}

pub fn until(sh: &mut StudioShell, what: &str, mut f: impl FnMut(&mut StudioShell) -> bool) {
    let t = Instant::now();
    while !f(sh) {
        sh.pump(Some(Duration::ZERO));
        assert!(t.elapsed() < Duration::from_secs(60), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn click(sh: &mut StudioShell, x: f32, y: f32) {
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
}

/// Moves through the open menu, "Menu > Entry", and clicks the last one.
pub fn pick(sh: &mut StudioShell, path: &[&str]) {
    for (k, name) in path.iter().enumerate() {
        let items = sh.app.open_menu_levels();
        let found = items.iter().rfind(|i| i.0.starts_with(name));
        let r = found
            .unwrap_or_else(|| panic!("no {name:?} in {items:?}"))
            .1;
        let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        sh.app.mouse_move(x, y);
        if k + 1 == path.len() {
            click(sh, x, y);
        }
    }
}

/// A shell with settings of its own in `dir`, that has scanned a folder with our fixture bundle the way the Plugin Manager page
/// does. The plug-in registry belongs to the process: one test per test program.
pub fn shell_with_plugins(dir: &Path) -> StudioShell {
    let _ = std::fs::remove_dir_all(dir);
    let (cfg, plugins) = (dir.join("cfg"), dir.join("plugins"));
    std::fs::create_dir_all(&cfg).unwrap();
    bundle(&plugins);
    std::env::set_var("YAMAAR_PLUGIN_WORKER", worker());
    std::env::set_var("YAMAAR_VST3_FOLDERS", ""); // only this test's own bundle
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(cfg));
    sh.app.screen = yamaar_ui::app::Screen::Dashboard;
    sh.app.dashboard.page = yamaar_ui::pluginmgr::PAGE;
    sh.pump(Some(Duration::ZERO));
    let press = |sh: &mut StudioShell, r: fn(&yamaar_ui::pluginmgr::Lay) -> yamaar_gfx::Rect| {
        let r = r(&yamaar_ui::pluginmgr::layout(&sh.app.dashboard.plugins));
        let (px, py) = sh.to_device(r.x + 4.0, r.y + 4.0);
        sh.pointer_down(px as f32, py as f32);
        sh.app.mouse_up();
        sh.pump(None);
    };
    press(&mut sh, |l| l.tabs[2]);
    press(&mut sh, |l| l.folder_input);
    for ch in plugins.display().to_string().chars() {
        assert!(sh.app.text_input(ch));
    }
    assert!(sh.app.key(yamaar_ui::app::AppKey::Enter));
    sh.pump(None);
    press(&mut sh, |l| l.scan);
    until(&mut sh, "the scan", |sh| {
        let s = &sh.app.dashboard.plugins.scan;
        !s.running && s.status.starts_with("Scan finished")
    });
    sh.app.screen = yamaar_ui::app::Screen::Studio;
    sh
}
