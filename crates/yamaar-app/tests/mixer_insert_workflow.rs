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

#[cfg(target_os = "linux")]
use yamaar_test_x11 as x;

fn scanned_in(cfg_name: &str) -> (StudioShell, PathBuf) {
    let (mut sh, cfg) = shell(cfg_name);
    // the registry reads the same settings folder as the page
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    open_page(&mut sh);
    let folder = plugin_folder(&format!("{cfg_name}-plugins"));
    let l = layout(pm(&mut sh));
    click(&mut sh, l.tabs[2]);
    let l = layout(pm(&mut sh));
    click(&mut sh, l.folder_input);
    type_text(&mut sh, &folder.display().to_string());
    assert!(sh.app.key(AppKey::Enter));
    sh.pump(None);
    let l = layout(pm(&mut sh));
    click(&mut sh, l.scan);
    until(&mut sh, "scan to finish", |sh| {
        let p = pm(sh);
        !p.scan.running && p.scan.status.starts_with("Scan finished")
    });
    (sh, cfg)
}

fn read_back(sh: &mut StudioShell, path: &Path) -> yamaar_model::Project {
    sh.app.save_requested = true;
    sh.pump(None);
    sh.pump(None);
    yamaar_project::read_project_bytes(&std::fs::read(path).unwrap()).unwrap()
}

/// The whole mixer insert workflow of a hosted plug-in through the real shell, scan worker, scan list gate, project file and
/// plug-in registry (our fixture bundle; no third-party plug-in). One test because the plug-in registry is per process.
#[test]
fn a_hosted_plugin_goes_through_the_whole_insert_workflow() {
    use yamaar_model::{EffectKind, Project, Track, TrackKind};
    // the X server comes first: plug-in workers inherit DISPLAY when they start
    #[cfg(target_os = "linux")]
    let server = x::xvfb();
    let (mut sh, cfg) = scanned_in("insert");
    // a project with one audio track and a master, shown in the Studio
    let mut p = Project::new("ins-1", "Insert test");
    p.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    p.tracks.push(Track::new(1, "Vox", TrackKind::Audio));
    p.tracks.push(Track::new(2, "Master", TrackKind::Master));
    let path = cfg.join("insert.yamaar");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(None);

    // 1. nothing selected: the button is dimmed and says why
    for t in sh.app.studio.tracks.iter_mut() {
        t.header.selected = false;
    }
    sh.pump(None);
    let key = pm(&mut sh)
        .rows
        .iter()
        .find(|r| r.name == "YamAar Test Gain")
        .expect("the scan found the gain fixture")
        .key
        .clone();
    click_at(&mut sh, |l| l.tabs[1]);
    pm(&mut sh).selected = Some(key.clone());
    sh.pump(None);
    assert_eq!(
        pm(&mut sh).add_block.as_deref(),
        Some("no track is selected in the Studio")
    );
    let before = sh.app.studio.tracks[0].lane.inserts.len();
    click_at(&mut sh, |l| l.add);
    sh.pump(None);
    assert_eq!(
        sh.app.studio.tracks[0].lane.inserts.len(),
        before,
        "a dimmed button does nothing"
    );

    // 2. select the track, add: an insert `plugin:1` appears and the page says so
    sh.app.studio.tracks[0].header.selected = true;
    sh.pump(None);
    assert_eq!(pm(&mut sh).add_block, None);
    assert_eq!(pm(&mut sh).add_target, "Vox");
    click_at(&mut sh, |l| l.add);
    sh.pump(None);
    sh.pump(None);
    let lane = &sh.app.studio.tracks[0].lane;
    assert_eq!(lane.inserts, vec!["plugin:1".to_string()]);
    assert_eq!(lane.insert_label(0), "YamAar Test Gain");
    assert_eq!(lane.hosted[0].uid, key);
    assert!(
        pm(&mut sh).note.starts_with("Added YamAar Test Gain"),
        "{}",
        pm(&mut sh).note
    );

    // 3. the project file now holds a real hosted effect with the plug-in reference
    let saved = read_back(&mut sh, &path);
    let t = saved.tracks.iter().find(|t| t.id == 1).unwrap();
    let fx: Vec<_> = t
        .effects
        .iter()
        .filter(|e| e.kind != EffectKind::Synth)
        .collect();
    assert_eq!(fx.len(), 1);
    assert_eq!(fx[0].kind, EffectKind::Plugin);
    assert_eq!(fx[0].id, 1);
    let made = fx[0].clone();
    let h = yamaar_plugin_engine::hosted_summary(fx[0]).unwrap();
    assert_eq!(
        (h.uid.as_str(), h.name.as_str()),
        (key.as_str(), "YamAar Test Gain")
    );

    // 4. the registry builds a live instance for exactly that effect and reports nothing wrong
    let reg = yamaar_app::plugins::existing().expect("a registry exists now");
    let srcs = yamaar_engine::MemorySources::default();
    let rs = yamaar_engine::RenderSettings::default();
    let mut r = reg.live_renderer(&saved, &srcs, &rs);
    assert!(reg.keys().contains(&(1, 1)), "{:?}", reg.keys());
    assert_eq!(reg.problem((1, 1), &key), "");

    // 4b. the insert's menu request opens the plug-in's own editor window (real X pixels), and closing works
    #[cfg(target_os = "linux")]
    if server.is_some() {
        let probe = x::Probe::new();
        let title = "yamaar-insert-editor";
        sh.app
            .plugin_requests
            .push(yamaar_ui::app::PluginRequest::OpenEditor {
                row: 0,
                effect_id: 1,
                title: title.into(),
            });
        sh.pump(None);
        assert!(
            sh.app
                .studio
                .status_message
                .starts_with("Opened the editor"),
            "{}",
            sh.app.studio.status_message
        );
        assert!(reg.editor_open((1, 1)));
        x::wait_for("the editor window", || probe.find_window(title).is_some());
        let top = probe.find_window(title).unwrap();
        x::wait_for("the plug-in's paint", || {
            probe.pixel(top, 10, 10) == Some(0x3F6020)
        });
        reg.close_editor((1, 1));
        assert!(!reg.editor_open((1, 1)));
        x::wait_for("the window to go", || probe.find_window(title).is_none());
        // an insert that is not loaded says so instead of doing nothing
        sh.app
            .plugin_requests
            .push(yamaar_ui::app::PluginRequest::OpenEditor {
                row: 0,
                effect_id: 99,
                title: "none".into(),
            });
        sh.pump(None);
        assert!(
            sh.app
                .studio
                .status_message
                .starts_with("Cannot open the plug-in editor"),
            "{}",
            sh.app.studio.status_message
        );
    }

    // 4c. the generic parameter panel: the plug-in's parameters are listed, a click on a slider reaches the real plug-in
    {
        use yamaar_ui::hostparams::{rows, value_at};
        sh.app.screen = yamaar_ui::app::Screen::Studio;
        for (k, tr) in sh.app.studio.tracks.iter_mut().enumerate() {
            tr.header.selected = k == 0;
        }
        sh.app.studio.open_page = 3;
        sh.app.studio.plugin_sel = 0;
        sh.app.studio.hosted_scroll = 0;
        sh.pump(None);
        let ps = sh.app.studio.tracks[0].lane.hosted[0].params.clone();
        // the bypass switch is the host's business and the level meter is read-only: neither is offered
        assert!(ps.iter().any(|p| p.id == 100 && p.name == "Gain"), "{ps:?}");
        assert!(!ps.iter().any(|p| p.id == 101 || p.id == 102), "{ps:?}");
        let idx = ps.iter().position(|p| p.id == 100).unwrap();
        assert!((ps[idx].value - 0.25).abs() < 1e-6 && (ps[idx].default - 0.25).abs() < 1e-6);
        // click at 80 % of the Gain slider (real pointer path: shell -> UI -> request -> registry)
        let zone = yamaar_ui::studio::lower_zone_rect();
        let card = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
        let r0 = rows(card, 0, ps.len())[idx];
        let track = yamaar_gfx::Rect::new(
            zone.x + r0.track.x,
            zone.y + r0.track.y,
            r0.track.w,
            r0.track.h,
        );
        let (px, py) = sh.to_device(track.x + track.w * 0.8, track.y + 5.0);
        sh.pointer_down(px as f32, py as f32);
        sh.app.mouse_up();
        sh.pump(None);
        let want = sh.app.studio.tracks[0].lane.hosted[0].params[idx].value as f64;
        assert!(
            (want - value_at(track, track.x + track.w * 0.8) as f64).abs() < 0.03,
            "{want}"
        );
        assert!((want - 0.8).abs() < 0.03, "{want}");
        // one block later the plug-in has it
        let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
        r.render_chunk(0, 1024, &mut l, &mut rr);
        let got = reg
            .parameter_value((1, 1), 100)
            .expect("the plug-in answers");
        assert!((got - want).abs() < 1e-6, "plug-in {got} vs panel {want}");
        // right-click resets to the plug-in's default
        assert!(sh.app.context_click(track.x + 5.0, track.y + 5.0));
        sh.pump(None);
        r.render_chunk(1024, 1024, &mut l, &mut rr);
        let got = reg.parameter_value((1, 1), 100).unwrap();
        assert!((got - 0.25).abs() < 1e-6, "{got}");
        sh.app.screen = yamaar_ui::app::Screen::Dashboard;
    }

    // 4d. hosted parameter automation: a lane made from the panel is saved keyed by the plug-in's parameter id, and the engine
    // accepts exactly that file
    {
        use yamaar_ui::hostparams::rows;
        sh.app.screen = yamaar_ui::app::Screen::Studio;
        for (k, tr) in sh.app.studio.tracks.iter_mut().enumerate() {
            tr.header.selected = k == 0;
        }
        sh.app.studio.open_page = 3;
        sh.app.studio.plugin_sel = 0;
        sh.app.studio.hosted_scroll = 0;
        sh.pump(None);
        let ps = sh.app.studio.tracks[0].lane.hosted[0].params.clone();
        let idx = ps.iter().position(|p| p.id == 100).unwrap();
        let zone = yamaar_ui::studio::lower_zone_rect();
        let card = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
        let r0 = rows(card, 0, ps.len())[idx];
        // click the parameter's name: the lane is made
        let (px, py) = sh.to_device(zone.x + r0.label.x + 4.0, zone.y + r0.label.y + 8.0);
        sh.pointer_down(px as f32, py as f32);
        sh.app.mouse_up();
        sh.pump(None);
        assert_eq!(
            sh.app.studio.tracks[0].lane.param,
            yamaar_ui::studio::AutoParam::Effect {
                slot: 0,
                param: 100
            }
        );
        // two more points (what double-clicking the lane does), then the shell writes the project
        {
            let l = sh.app.studio.tracks[0].lane.effect_lane_mut(0, 100);
            l.push(yamaar_ui::studio::AutoPoint {
                beat: 2.0,
                value: 0.5,
            });
            l.push(yamaar_ui::studio::AutoPoint {
                beat: 4.0,
                value: 1.0,
            });
        }
        sh.pump(None);
        let saved = read_back(&mut sh, &path);
        let e = saved
            .tracks
            .iter()
            .find(|t| t.id == 1)
            .unwrap()
            .effects
            .iter()
            .find(|e| e.kind == EffectKind::Plugin)
            .unwrap();
        let lanes = e.raw.get("automation").and_then(|v| v.as_arr()).unwrap();
        assert_eq!(lanes.len(), 1);
        let lane = lanes[0].as_obj().unwrap();
        assert_eq!(lane.get("paramId").map(|v| v.f64_or(-1.0)), Some(100.0));
        assert!(
            lane.get("param").is_none(),
            "a hosted lane has no parameter index"
        );
        assert_eq!(
            lane.get("points").and_then(|v| v.as_arr()).unwrap().len(),
            3
        );
        // loading the file again gives the same lane back in the interface (keyed by the parameter id)
        let back = yamaar_app::project_view::studio_from_project(&saved);
        let bl = &back.tracks[0].lane;
        let got = bl
            .effect_lanes
            .iter()
            .find(|l| l.param == 100)
            .expect("the lane is read back");
        assert_eq!(got.slot, 0);
        assert_eq!(got.points.len(), 3);
        assert_eq!(got.points[2].beat, 4.0);
        // the engine takes the file as it is (a lane for a parameter the plug-in has raises a warning otherwise)
        let srcs = yamaar_engine::MemorySources::default();
        let r2 = reg.live_renderer(&saved, &srcs, &yamaar_engine::RenderSettings::default());
        assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
        sh.app.screen = yamaar_ui::app::Screen::Dashboard;
    }

    // 5. bypass and power survive the trip (the insert keeps its effect, identity by id)
    {
        let l = &mut sh.app.studio.tracks[0].lane;
        l.insert_off = vec![true];
        l.insert_disabled = vec![true];
    }
    sh.pump(None);
    let saved = read_back(&mut sh, &path);
    let e = saved
        .tracks
        .iter()
        .find(|t| t.id == 1)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.kind == EffectKind::Plugin)
        .unwrap();
    assert!(e.bypassed && !e.enabled && e.id == 1);

    // 6. the class is disabled in the manager: the insert says it does not process (no silent pass-through)
    click_at(&mut sh, |l| l.enable);
    sh.pump(None);
    sh.pump(None);
    let prob = sh.app.studio.tracks[0].lane.hosted[0].problem.clone();
    // an instance that already exists keeps running (nothing to report); the gate refuses new ones
    assert_eq!(prob, "");
    let again = pm(&mut sh)
        .rows
        .iter()
        .find(|r| r.key == key)
        .unwrap()
        .enabled;
    assert!(!again);
    // adding the disabled class again is refused with the reason
    sh.app.studio.tracks[0].header.selected = true;
    sh.pump(None);
    assert!(pm(&mut sh).add_block.is_none());
    let row = pm(&mut sh)
        .rows
        .iter()
        .find(|r| r.key == key)
        .cloned()
        .unwrap();
    assert!(pm(&mut sh).add_problem(&row).unwrap().contains("disabled"));
    click_at(&mut sh, |l| l.enable); // enable again

    // 7. remove: the effect leaves the project and the instance leaves the registry
    {
        let l = &mut sh.app.studio.tracks[0].lane;
        l.inserts.clear();
        l.insert_off.clear();
        l.insert_disabled.clear();
        l.insert_params.clear();
        l.insert_sc.clear();
    }
    sh.pump(None);
    let saved = read_back(&mut sh, &path);
    assert!(saved
        .tracks
        .iter()
        .find(|t| t.id == 1)
        .unwrap()
        .effects
        .iter()
        .all(|e| e.kind != EffectKind::Plugin));
    let _r2 = reg.live_renderer(&saved, &srcs, &rs);
    assert!(!reg.keys().contains(&(1, 1)), "{:?}", reg.keys());

    // 8. a project whose plug-in is not installed: the insert shows what is wrong, the strip says "(off)"
    let mut gone = made.clone();
    let mut o = match gone.raw.get("plugin") {
        Some(yamaar_core::Value::Obj(o)) => o.clone(),
        _ => panic!("no plugin object"),
    };
    let zeros = "0".repeat(32);
    o.set(
        "identifier",
        format!("VST3-Gone Plug-in-{zeros}").as_str().into(),
    );
    o.set("description", "Gone Plug-in".into());
    gone.raw.set("plugin", yamaar_core::Value::Obj(o));
    gone.id = 5;
    gone.name = "Gone Plug-in".into();
    let mut p2 = Project::new("ins-2", "Missing");
    p2.version = yamaar_project::migrate::TARGET_VERSION; // a current-format project: saving it asks nothing (ADR-0006)
    let mut tr = Track::new(1, "Vox", TrackKind::Audio);
    tr.effects.push(gone);
    p2.tracks.push(tr);
    p2.tracks.push(Track::new(2, "Master", TrackKind::Master));
    sh.show_project(&p2);
    sh.pump(None);
    let lane = &sh.app.studio.tracks[0].lane;
    assert_eq!(lane.inserts, vec!["plugin:5".to_string()]);
    assert_eq!(lane.insert_label(0), "Gone Plug-in");
    let why = lane.hosted[0].problem.clone();
    assert!(why.contains("not in the scan list"), "{why}");
    let _r3 = reg.live_renderer(&p2, &srcs, &rs);
    assert!(
        !reg.keys().contains(&(1, 5)),
        "a missing plug-in must not create an instance"
    );
    // and saving that project keeps the effect (the project is not damaged by a missing plug-in)
    let saved2 = read_back(&mut sh, &path);
    assert!(saved2
        .tracks
        .iter()
        .find(|t| t.id == 1)
        .unwrap()
        .effects
        .iter()
        .any(|e| e.id == 5 && e.kind == EffectKind::Plugin));
}
