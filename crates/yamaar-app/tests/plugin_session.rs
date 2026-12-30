//! One working session with a hosted plug-in through the real shell: the real engine on a deterministic manual device, the
//! real scan list, real worker processes, our fixture plug-in. Unsaved flag, auto-save, Save, opening another project, a
//! crash during Freeze and the way back. AUTOMATED and headless: no window, no sound card, no third-party plug-in.
//! One test, because the plug-in registry belongs to the process.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_plugin_engine::store::{Store, TAG_CRASHED};
use yamaar_plugin_engine::{
    HostedPluginRef, PluginManager, PluginRegistry, PluginState, ScanRequest,
};
use yamaar_ui::app::{PluginRequest, TrackRenderRequest};

const P_GAIN: u32 = 100;
const GAIN_UID: &str = "59616d416172546573744761696e3031"; // "YamAarTestGain01"

fn worker() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile = exe
        .ancestors()
        .find(|d| d.ends_with("debug") || d.ends_with("release"))
        .expect("a test runs from target/<profile>")
        .to_path_buf();
    let mut c = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
    c.args([
        "build",
        "--offline",
        "-p",
        "yamaar-plugin-worker",
        "--target-dir",
    ])
    .arg(profile.parent().unwrap());
    if profile.file_name().unwrap() == "release" {
        c.arg("--release");
    }
    assert!(c.status().unwrap().success(), "could not build the worker");
    profile.join("yamaar-plugin-worker")
}

/// `Tripwire.vst3`: works until `Tripwire.vst3.trip` says otherwise.
fn plugin(dir: &Path) -> PathBuf {
    let arch = format!("{}-linux", std::env::consts::ARCH);
    let b = dir.join("Tripwire.vst3");
    let d = b.join("Contents").join(arch);
    std::fs::create_dir_all(&d).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/src/lib.rs");
    let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
        .args(["--crate-type", "cdylib", "--edition", "2021", "-O"])
        .args(["-A", "warnings", "--cfg", "yamaar_variants", "-o"])
        .arg(d.join("Tripwire.so"))
        .arg(&src)
        .status()
        .unwrap();
    assert!(st.success(), "the fixture did not compile");
    b
}

fn gain_in(p: &Project) -> Option<f64> {
    let fx = &p.tracks[0].effects[0];
    let r = HostedPluginRef::read(&fx.raw)?;
    let s = PluginState::from_base64(&r.state).ok()?;
    Some(f64::from_le_bytes(s.component.get(1..9)?.try_into().ok()?))
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

fn read(path: &Path) -> Project {
    yamaar_project::read_project_bytes(&std::fs::read(path).unwrap()).unwrap()
}

fn until(sh: &mut StudioShell, what: &str, mut f: impl FnMut(&mut StudioShell) -> bool) {
    let t = Instant::now();
    while !f(sh) {
        assert!(
            t.elapsed() < Duration::from_secs(40),
            "timed out: {what}; status: {}",
            sh.app.studio.status_message
        );
        sh.pump(None);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn set_gain(sh: &mut StudioShell, v: f64) {
    sh.app.plugin_requests.push(PluginRequest::SetParam {
        row: 0,
        effect_id: 1,
        id: P_GAIN,
        value: v,
    });
    sh.pump(None);
}

fn recovery_copies(cfg: &Path) -> Vec<Project> {
    let mut v: Vec<_> = std::fs::read_dir(cfg.join("recovery"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let b = std::fs::read(e.path()).ok()?;
            yamaar_project::recovery::decode(&b).ok()
        })
        .collect();
    v.sort_by_key(|e| e.sequence);
    v.iter()
        .map(|e| yamaar_project::read_project_str(&e.document_json).unwrap())
        .collect()
}

fn live_gain(reg: &PluginRegistry) -> Option<f64> {
    reg.parameter_value((1, 1), P_GAIN)
}

#[test]
fn a_session_with_a_hosted_plugin_loses_no_setting_and_survives_a_crash_while_freezing() {
    let root = std::env::temp_dir().join(format!("yamaar-app-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    std::env::set_var("YAMAAR_PLUGIN_WORKER", worker());
    std::env::set_var("YAMAAR_VST3_FOLDERS", "");
    let bundle = plugin(&root);
    let wire = root.join("Tripwire.vst3.trip");
    let scan = || {
        let p = PluginManager::open_default(&cfg)
            .start_scan(ScanRequest {
                rescan_suspects: true,
                bundles: vec![bundle.clone()],
                ..Default::default()
            })
            .unwrap()
            .wait();
        assert_eq!((p.done, p.aborted), (1, None), "{:?}", p.lines);
    };
    scan();

    // two projects with the same track and effect numbers, as every new project has
    let wav = root.join("tone.wav");
    let tone: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.03).sin() * 0.4).collect();
    let audio = yamaar_media::AudioBuffer {
        sample_rate: 48000,
        channels: vec![tone.clone(), tone],
    };
    let bytes = yamaar_media::wav::write(&audio, yamaar_media::SampleFormat::Float32, None);
    std::fs::write(&wav, bytes.unwrap()).unwrap();
    let make = |id: &str| {
        let mut p = Project::new(id, id);
        p.version = yamaar_project::migrate::TARGET_VERSION;
        p.tracks.push(Track::new(1, "Vox", TrackKind::Audio));
        p.tracks.push(Track::new(2, "Master", TrackKind::Master));
        p.assets.push(yamaar_model::Asset {
            id: "a".into(),
            storage: "absolute".into(),
            path: wav.display().to_string(),
            relative_path: String::new(),
            sample_rate: 48000.0,
            duration_seconds: 1.0,
            channels: 2,
            raw: Default::default(),
        });
        p.clips.push(Clip::new_audio(1, 1, "a", 0.0, 2.0));
        let fx = yamaar_app::plugins::ensure().new_effect(1, GAIN_UID);
        p.tracks[0].effects.push(fx.unwrap());
        let path = root.join(format!("{id}.yamaar"));
        std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        path
    };
    let (one, two) = (make("one"), make("two"));

    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(cfg.clone()));
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        yamaar_midi_io::default_backend(),
        Some(cfg.clone()),
    ));
    sh.app.studio.settings.auto_save = false;
    sh.load_project(one.to_str().unwrap(), true).unwrap();
    sh.settle_engine();
    let reg = yamaar_app::plugins::existing().unwrap();
    until(&mut sh, "the plug-in to load", |_| reg.keys() == [(1, 1)]);
    for _ in 0..10 {
        sh.pump(None);
    }
    assert!(
        !sh.app.has_unsaved_changes(),
        "opening a project changes nothing"
    );

    // 1. a parameter of the plug-in is a change of the project
    set_gain(&mut sh, 0.8);
    until(&mut sh, "the project to count as unsaved", |sh| {
        sh.app.has_unsaved_changes()
    });

    // 2. auto-save: the recovery copy has it, the project file does not, and it is still unsaved
    sh.app.studio.settings.auto_save = true;
    sh.app.studio.settings.auto_save_secs = 1;
    until(&mut sh, "the recovery copy", |_| {
        recovery_copies(&cfg)
            .last()
            .is_some_and(|p| near(gain_in(p), 0.8))
    });
    assert_eq!(gain_in(&read(&one)), None);
    assert!(sh.app.has_unsaved_changes());

    // 3. Save
    sh.app.save_requested = true;
    until(&mut sh, "the save", |sh| !sh.app.has_unsaved_changes());
    assert!(near(gain_in(&read(&one)), 0.8));

    // 4. another project: its own plug-in settings, and what was not saved here is kept in a recovery copy
    sh.app.studio.settings.auto_save = false;
    set_gain(&mut sh, 0.6);
    sh.load_project(two.to_str().unwrap(), true).unwrap();
    sh.settle_engine();
    until(&mut sh, "the other project's plug-in", |_| {
        near(live_gain(&reg), 0.25)
    });
    assert!(
        recovery_copies(&cfg)
            .iter()
            .any(|p| p.id == "one" && near(gain_in(p), 0.6)),
        "the unsaved setting was lost with the project"
    );
    // back again: the saved settings, not the ones that were discarded
    sh.load_project(one.to_str().unwrap(), true).unwrap();
    sh.settle_engine();
    until(&mut sh, "the first project's plug-in", |_| {
        near(live_gain(&reg), 0.8)
    });

    // 5. the plug-in crashes while the track is frozen: said, nothing changed, the program and the live plug-in go on
    let before = sh.app.manager.as_ref().unwrap().project().clone();
    let pid = reg.report((1, 1)).unwrap().backend.unwrap().worker_pid;
    std::fs::write(&wire, "crash").unwrap();
    sh.app
        .track_render_requests
        .push(TrackRenderRequest::Freeze(1));
    // no pump of the manual device happens here, so the live instance processes nothing and does not meet the wire
    until(&mut sh, "the failed freeze", |sh| {
        sh.app
            .studio
            .status_message
            .starts_with("The render failed")
    });
    let said = sh.app.studio.status_message.clone();
    assert!(
        said.contains("YamAar Test Gain") && said.contains("ended unexpectedly"),
        "{said}"
    );
    assert_eq!(sh.app.manager.as_ref().unwrap().project(), &before);
    assert_eq!(
        reg.report((1, 1)).unwrap().backend.unwrap().worker_pid,
        pid,
        "the live plug-in is another process and was not touched"
    );
    let entry = Store::load(&cfg).0.entries[0].clone();
    assert_eq!(entry.tag, TAG_CRASHED);
    let mut renders = Vec::new();
    fn files(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                files(&e.path(), out)
            } else {
                out.push(e.path())
            }
        }
    }
    files(&root.join("Renders"), &mut renders);
    assert!(renders.is_empty(), "{renders:?}");

    // 6. repaired and scanned again: the freeze works, with the settings the plug-in has now
    std::fs::remove_file(&wire).unwrap();
    scan();
    reg.with_catalog(|c| c.refresh());
    assert_eq!(reg.after_scan(), Default::default());
    sh.app
        .track_render_requests
        .push(TrackRenderRequest::Freeze(1));
    until(&mut sh, "the freeze", |sh| {
        sh.app.manager.as_ref().unwrap().project().tracks[0].is_frozen()
    });

    drop(sh);
    yamaar_app::plugins::shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
