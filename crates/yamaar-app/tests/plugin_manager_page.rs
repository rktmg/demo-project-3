//! The Dashboard's Plugin Manager page through the real shell, the real plug-in manager back end, the real scan worker
//! process and our fixture plug-in bundle (compiled here with rustc, like the plug-in engine's tests). AUTOMATED headless
//! tests; no third-party plug-in was scanned.

mod hosted;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::{AppKey, Screen};
use yamaar_ui::pluginmgr::{layout, PmState, PAGE};

fn root() -> &'static Path {
    static R: OnceLock<PathBuf> = OnceLock::new();
    R.get_or_init(|| {
        let r = std::env::temp_dir().join(format!("yamaar-app-pm-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(&r).unwrap();
        r
    })
}

/// A folder holding `Fixture.vst3` (our fixture module).
fn plugin_folder(name: &str) -> PathBuf {
    static SO: OnceLock<PathBuf> = OnceLock::new();
    let so = SO.get_or_init(|| {
        let out = root().join("fixture.so");
        hosted::write_module(&out);
        out
    });
    let dir = root().join(name);
    let d = dir
        .join("Fixture.vst3")
        .join("Contents")
        .join(hosted::arch());
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(so, d.join(hosted::module())).unwrap();
    dir
}

fn shell(name: &str) -> (StudioShell, PathBuf) {
    static WORKER: OnceLock<PathBuf> = OnceLock::new();
    std::env::set_var("YAMAAR_PLUGIN_WORKER", WORKER.get_or_init(hosted::worker));
    std::env::set_var("YAMAAR_VST3_FOLDERS", ""); // only this test's own bundles
    let cfg = root().join(format!("{name}-cfg"));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(cfg.clone()));
    sh.app.screen = Screen::Dashboard;
    (sh, cfg)
}

fn pm(sh: &mut StudioShell) -> &mut PmState {
    &mut sh.app.dashboard.plugins
}

fn click(sh: &mut StudioShell, r: yamaar_gfx::Rect) {
    let (px, py) = sh.to_device(r.x + 4.0, r.y + 4.0);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    sh.pump(None);
}

fn click_at(sh: &mut StudioShell, f: impl Fn(&yamaar_ui::pluginmgr::Lay) -> yamaar_gfx::Rect) {
    let l = layout(pm(sh));
    click(sh, f(&l));
}

fn open_page(sh: &mut StudioShell) {
    let (px, py) = sh.to_device(100.0, yamaar_ui::dashboard::nav_slot_rect(PAGE).y + 14.0);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    assert_eq!(sh.app.dashboard.page, PAGE);
    sh.pump(None);
}

fn type_text(sh: &mut StudioShell, text: &str) {
    for ch in text.chars() {
        assert!(sh.app.text_input(ch));
    }
}

fn until(sh: &mut StudioShell, what: &str, mut f: impl FnMut(&mut StudioShell) -> bool) {
    let t = Instant::now();
    while !f(sh) {
        sh.pump(None);
        assert!(t.elapsed() < Duration::from_secs(60), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Opens the page, adds the fixture folder by typing it, scans, and waits until the rows are there.
fn scanned(name: &str) -> (StudioShell, PathBuf) {
    let (mut sh, cfg) = shell(name);
    open_page(&mut sh);
    let folder = plugin_folder(&format!("{name}-plugins"));
    // the Plugins tab
    let l = layout(pm(&mut sh));
    click(&mut sh, l.tabs[2]);
    let l = layout(pm(&mut sh));
    click(&mut sh, l.folder_input);
    type_text(&mut sh, &folder.display().to_string());
    assert!(sh.app.key(AppKey::Enter));
    sh.pump(None);
    assert!(
        pm(&mut sh)
            .folders
            .iter()
            .any(|(p, c)| *c && Path::new(p) == folder),
        "{:?}",
        pm(&mut sh).folders
    );
    let l = layout(pm(&mut sh));
    click(&mut sh, l.scan);
    assert!(pm(&mut sh).scan.running || !pm(&mut sh).rows.is_empty());
    until(&mut sh, "scan to finish", |sh| {
        let p = pm(sh);
        !p.scan.running && p.scan.status.starts_with("Scan finished")
    });
    (sh, cfg)
}

#[test]
fn scanning_from_the_page_fills_the_lists_from_the_real_worker() {
    let (mut sh, _cfg) = scanned("scan");
    let p = pm(&mut sh);
    assert!(
        p.scan.status.contains("failed or unsupported"),
        "{}",
        p.scan.status
    );
    assert!(p.rows.len() >= 3, "{:?}", p.rows);
    let gain = p
        .rows
        .iter()
        .find(|r| r.name == "YamAar Test Gain")
        .expect("the Gain fixture is listed");
    assert!(gain.usable && gain.status == "ready" && gain.format == "VST3" && !gain.instrument);
    let synth = p
        .rows
        .iter()
        .find(|r| r.instrument)
        .expect("an instrument is listed");
    assert!(synth.usable);
    assert!(
        p.totals.contains("instrument plugin(s)") && !p.totals.starts_with("0 instrument"),
        "{}",
        p.totals
    );
    // classes of the broken fixture variants are not "ready"
    // (the built-in effects are listed too, with their own status; they are not scanned plug-ins)
    assert!(p
        .rows
        .iter()
        .filter(|r| r.format != "Built-in")
        .all(|r| r.usable == (r.status == "ready")));
    assert!(p
        .rows
        .iter()
        .filter(|r| r.format == "Built-in")
        .all(|r| r.usable && r.key.starts_with("builtin:") && r.status.starts_with("built-in")));
}

#[test]
fn tabs_search_filters_and_the_table_show_what_the_scan_found() {
    let (mut sh, _cfg) = scanned("tabs");
    let l = layout(pm(&mut sh));
    click(&mut sh, l.tabs[1]); // Effects
    let names: Vec<String> = pm(&mut sh)
        .visible()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert!(names.contains(&"YamAar Test Gain".to_string()), "{names:?}");
    let l = layout(pm(&mut sh));
    click(&mut sh, l.search);
    type_text(&mut sh, "gain");
    let v: Vec<String> = pm(&mut sh)
        .visible()
        .iter()
        .map(|r| r.name.to_lowercase())
        .collect();
    assert!(
        !v.is_empty() && v.iter().all(|n| n.contains("gain")),
        "{v:?}"
    );
    for _ in 0..4 {
        assert!(sh.app.key(AppKey::Backspace));
    }
    assert_eq!(pm(&mut sh).search, "");
    click_at(&mut sh, |l| l.tabs[0]);
    assert!(pm(&mut sh).visible().iter().all(|r| r.instrument));
}

#[test]
fn a_favorite_is_saved_and_survives_a_new_session_and_disable_gates_the_class() {
    let (mut sh, cfg) = scanned("fav");
    click_at(&mut sh, |l| l.tabs[1]);
    // the built-in effects and the broken fixture classes come first in the list: narrow it to a scanned effect so its row
    // is on the first screen of the table
    pm(&mut sh).search = "Test Gain".into();
    let l = layout(pm(&mut sh));
    let idx = pm(&mut sh)
        .visible()
        .iter()
        .position(|r| r.usable && r.format == "VST3")
        .expect("a usable effect");
    let key = pm(&mut sh).visible()[idx].key.clone();
    // select that row, then press "Add to favorites"
    click(
        &mut sh,
        yamaar_gfx::Rect::new(
            l.table.x + 100.0,
            l.table.y + 24.0 + 2.0 + 30.0 * idx as f32,
            20.0,
            20.0,
        ),
    );
    assert_eq!(pm(&mut sh).selected.as_deref(), Some(key.as_str()));
    let l = layout(pm(&mut sh));
    click(&mut sh, l.fav);
    assert!(
        pm(&mut sh)
            .rows
            .iter()
            .find(|r| r.key == key)
            .unwrap()
            .favorite
    );
    let saved = std::fs::read_to_string(cfg.join("plugin-manager.json")).unwrap();
    assert!(
        saved.contains(&key),
        "the favourite is written to disk: {saved}"
    );
    // disable: the back end refuses the class from now on and the page shows it
    click(&mut sh, l.enable);
    let row = pm(&mut sh)
        .rows
        .iter()
        .find(|r| r.key == key)
        .unwrap()
        .clone();
    assert!(
        !row.enabled && row.status == "disabled" && !row.usable,
        "{row:?}"
    );
    let saved = std::fs::read_to_string(cfg.join("plugin-manager.json")).unwrap();
    assert!(saved.contains("disabled"), "{saved}");
    // a brand new session reads both back
    drop(sh);
    let mut sh2 = StudioShell::headless(1480, 900).unwrap();
    sh2.use_config_dir(Some(cfg.clone()));
    sh2.app.screen = Screen::Dashboard;
    open_page(&mut sh2);
    let row = pm(&mut sh2)
        .rows
        .iter()
        .find(|r| r.key == key)
        .unwrap()
        .clone();
    assert!(
        row.favorite && !row.enabled && row.status == "disabled",
        "{row:?}"
    );
    // and enabling it again works
    click_at(&mut sh2, |l| l.tabs[1]);
    pm(&mut sh2).search = "Test Gain".into(); // keeps the row on the first screen (built-in rows come first)
    let l = layout(pm(&mut sh2));
    let idx = pm(&mut sh2)
        .visible()
        .iter()
        .position(|r| r.key == key)
        .unwrap();
    click(
        &mut sh2,
        yamaar_gfx::Rect::new(
            l.table.x + 100.0,
            l.table.y + 24.0 + 2.0 + 30.0 * idx as f32,
            20.0,
            20.0,
        ),
    );
    click_at(&mut sh2, |l| l.enable);
    assert!(
        pm(&mut sh2)
            .rows
            .iter()
            .find(|r| r.key == key)
            .unwrap()
            .usable
    );
}

#[test]
fn folders_can_be_added_selected_and_removed_and_a_bad_path_says_why() {
    let (mut sh, cfg) = shell("folders");
    open_page(&mut sh);
    click_at(&mut sh, |l| l.tabs[2]);
    let l = layout(pm(&mut sh));
    click(&mut sh, l.folder_input);
    type_text(&mut sh, "/definitely/not/a/folder");
    sh.app.key(AppKey::Enter);
    sh.pump(None);
    assert!(
        pm(&mut sh).note.contains("is not a folder"),
        "{}",
        pm(&mut sh).note
    );
    let dir = root().join("extra-plugins");
    std::fs::create_dir_all(&dir).unwrap();
    let l = layout(pm(&mut sh));
    click(&mut sh, l.folder_input);
    type_text(&mut sh, &dir.display().to_string());
    click_at(&mut sh, |l| l.add_folder);
    let idx = pm(&mut sh)
        .folders
        .iter()
        .position(|(p, c)| *c && Path::new(p) == dir)
        .expect("added");
    assert!(std::fs::read_to_string(cfg.join("plugin-manager.json"))
        .unwrap()
        .contains("extra-plugins"));
    let l = layout(pm(&mut sh));
    click(
        &mut sh,
        yamaar_gfx::Rect::new(
            l.folders.x + 20.0,
            l.folders.y + 4.0 + 16.0 * idx as f32,
            20.0,
            8.0,
        ),
    );
    assert_eq!(pm(&mut sh).folder_sel, Some(idx));
    click_at(&mut sh, |l| l.remove_folder);
    assert!(!pm(&mut sh).folders.iter().any(|(p, _)| Path::new(p) == dir));
    assert!(!std::fs::read_to_string(cfg.join("plugin-manager.json"))
        .unwrap()
        .contains("extra-plugins"));
}

#[test]
fn a_scan_can_be_cancelled_and_reports_it() {
    let (mut sh, _cfg) = shell("cancel");
    open_page(&mut sh);
    click_at(&mut sh, |l| l.tabs[2]);
    // many bundles so the scan lasts a while
    let dir = root().join("many-plugins");
    for i in 0..30 {
        let d = plugin_folder("many-tmp");
        let dst = dir.join(format!("P{i:02}.vst3"));
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        copy_dir(&d.join("Fixture.vst3"), &dst);
    }
    pm(&mut sh).folder_text = dir.display().to_string();
    sh.app.dashboard.plugins.folder_focus = true;
    sh.app.key(AppKey::Enter);
    sh.pump(None);
    click_at(&mut sh, |l| l.scan);
    until(&mut sh, "scan to start", |sh| pm(sh).scan.running);
    click_at(&mut sh, |l| l.cancel);
    until(&mut sh, "scan to end", |sh| {
        !pm(sh).scan.running && pm(sh).scan.status.contains("cancelled")
    });
    assert!(
        pm(&mut sh).scan.status.contains("of 30"),
        "{}",
        pm(&mut sh).scan.status
    );
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (s, d) = (e.path(), to.join(e.file_name()));
        if s.is_dir() {
            copy_dir(&s, &d);
        } else {
            std::fs::copy(&s, &d).unwrap();
        }
    }
}

#[test]
fn without_a_settings_folder_the_page_says_so_and_offers_no_scan() {
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.app.screen = Screen::Dashboard;
    open_page(&mut sh);
    let p = pm(&mut sh);
    assert!(p.formats.contains("not available") && !p.can_scan);
}

#[test]
fn the_page_paints_on_both_kinds_of_tab() {
    let Some(f) = yamaar_ui::lcd::UiFonts::load() else {
        return;
    };
    let pal = yamaar_ui::palette::preset_palette(0);
    let (mut sh, _c) = scanned("paint");
    let mut frames = vec![];
    for tab in [0, 2] {
        click_at(&mut sh, |l| l.tabs[tab]);
        let mut c = yamaar_gfx::Canvas::new(1480, 900, 1.0);
        c.begin_frame(None);
        yamaar_ui::dashboard::draw_dashboard(&mut c, &pal, &f, &sh.app.dashboard);
        let px = c.pixmap();
        let lit = (0..900u32)
            .step_by(7)
            .flat_map(|y| (252..1440u32).step_by(7).map(move |x| (x, y)))
            .filter(|(x, y)| px.get(*x, *y) != px.get(1470, 890))
            .count();
        assert!(lit > 300, "tab {tab} drew almost nothing ({lit})");
        if let Ok(dir) = std::env::var("YAMAAR_EVIDENCE_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                Path::new(&dir).join(format!("plugin-manager-tab{tab}.png")),
                yamaar_gfx::png::encode_pixmap(c.pixmap()),
            );
        }
        frames.push(lit);
    }
}

#[test]
fn a_plugin_that_crashes_the_scan_appears_under_problems() {
    let (mut sh, _cfg) = shell("crash-problem");
    let folder = plugin_folder("crash-problem-plugins");
    // the same module under a crash name, next to the good one
    let good = folder
        .join("Fixture.vst3")
        .join("Contents")
        .join(hosted::arch());
    let bad = folder
        .join("CrashOnEntry.vst3")
        .join("Contents")
        .join(hosted::arch());
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::copy(
        good.join(hosted::module()),
        bad.join(hosted::module_of("CrashOnEntry")),
    )
    .unwrap();
    open_page(&mut sh);
    pm(&mut sh).folder_text = folder.display().to_string();
    assert!(pm(&mut sh).request_add_folder());
    sh.pump(None);
    assert!(pm(&mut sh).request_scan(false));
    let t = Instant::now();
    sh.pump(None);
    while pm(&mut sh).scan.running || !pm(&mut sh).scan.status.starts_with("Scan finished") {
        assert!(
            t.elapsed() < Duration::from_secs(90),
            "{:?}",
            pm(&mut sh).scan
        );
        std::thread::sleep(Duration::from_millis(20));
        sh.pump(None);
    }
    let problems = pm(&mut sh).problems.clone();
    assert!(
        problems
            .iter()
            .any(|p| p.starts_with("CrashOnEntry.vst3: suspect:")),
        "{problems:?}"
    );
}

/// **Rescan All through the whole application.** A plug-in that is refused while a project is open must be in the signal
/// path again after a full rescan, without another edit: the page tells the registry, the shell rebuilds the project, and
/// the engine makes the instance. The engine is real (a deterministic manual device), so this is the flow, not the flag:
/// an instance only exists when a renderer was built. Everything else in the project must come through untouched.
#[test]
fn rescan_all_puts_a_refused_plugin_back_into_the_running_engine() {
    use yamaar_app::device_host::DeviceHost;
    use yamaar_audio_io::manual::ManualBackend;
    use yamaar_model::{Project, Track, TrackKind};
    use yamaar_plugin_engine::store::{Store, TAG_CRASHED, TAG_OK};

    let (mut sh, cfg) = scanned("rescan-rebuild");
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    // a real engine without a sound card
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        yamaar_midi_io::default_backend(),
        Some(cfg.clone()),
    ));
    sh.pump(None);

    let key = pm(&mut sh)
        .rows
        .iter()
        .find(|r| r.name == "YamAar Test Gain")
        .expect("the scan found the gain fixture")
        .key
        .clone();

    // a project that uses it, plus a track that has nothing to do with it
    let mut p = Project::new("rr-1", "Rescan test");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks.push(Track::new(1, "Vox", TrackKind::Audio));
    p.tracks.push(Track::new(2, "Keys", TrackKind::Audio));
    p.tracks.push(Track::new(3, "Master", TrackKind::Master));
    let fx = yamaar_app::plugins::ensure().new_effect(1, &key).unwrap();
    p.tracks[0].effects.push(fx);
    let path = cfg.join("rescan.yamaar");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();

    // the bundle became a suspect: whatever the last session left behind
    let mut store = Store::load(&cfg).0;
    let bundle = store.entries[0].path.clone();
    store
        .update(&cfg, |s| {
            let e = s.entries.iter_mut().find(|e| e.path == bundle).unwrap();
            e.tag = TAG_CRASHED.into();
            e.detail = "left over from the last session".into();
        })
        .unwrap();
    yamaar_app::plugins::ensure().with_catalog(|c| c.refresh());

    // with audio: the shell opens the project's stream on the manual device, so there is a real engine to rebuild
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(None);
    sh.settle_engine();

    let reg = yamaar_app::plugins::existing().expect("the project made a registry");
    assert!(
        !reg.keys().contains(&(1, 1)),
        "a suspect must not be loaded: {:?}",
        reg.keys()
    );
    let why = reg.problem((1, 1), &key);
    assert!(why.contains("suspect"), "{why}");

    // the user presses Full rescan, and nothing else
    open_page(&mut sh);
    click_at(&mut sh, |l| l.rescan);
    until(&mut sh, "the rescan to finish", |sh| {
        let p = pm(sh);
        !p.scan.running && p.scan.status.starts_with("Scan finished")
    });
    // the page hands over to the shell on the next passes
    for _ in 0..5 {
        sh.pump(None);
    }
    sh.settle_engine();

    // the list says it is good again...
    let e = Store::load(&cfg).0.find(&bundle).unwrap().clone();
    assert_eq!(e.tag, TAG_OK, "{e:?}");
    // ...and the running engine has built the instance: only a rebuilt renderer can have made it
    assert!(
        reg.keys().contains(&(1, 1)),
        "the plug-in must be in the signal path again without another edit: {:?}",
        reg.keys()
    );
    assert_eq!(reg.problem((1, 1), &key), "");
    assert!(reg.report((1, 1)).unwrap().installed);

    // the project itself is untouched by all of this
    let open = sh
        .app
        .manager
        .as_ref()
        .expect("a project is open")
        .project();
    assert_eq!(
        open.tracks
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["Vox", "Keys", "Master"]
    );
    assert_eq!(open.tracks[0].effects.len(), 1);
    assert!(open.tracks[1].effects.is_empty());
    assert_eq!(open.name, "Rescan test");
}
