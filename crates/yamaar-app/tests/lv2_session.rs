//! One working session with an LV2 plug-in and a VST3 plug-in on one track through the real shell: a live value, Save, Save
//! As, the recovery copy, opening again, another project, Freeze, Bounce and Export - the order of the chain, the bypass, the
//! formats and the settings survive each. The real engine on a deterministic manual device, the real scan list, real worker
//! processes, our fixture plug-ins. AUTOMATED and headless: no window, no sound card, no third-party plug-in.
//! One test, because the plug-in registry belongs to the process. Linux only, as LV2 is.
#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_plugin_engine::{HostedPluginRef, PluginManager, PluginState, ScanRequest};
use yamaar_ui::app::{PluginRequest, TrackRenderRequest};
use yamaar_ui::render_page::{RenderForm, RenderRequest};

const VST3_GAIN: &str = "59616d416172546573744761696e3031"; // "YamAarTestGain01"
/// The port number of the LV2 gain, which is its parameter id.
const GAIN: u32 = 4;
/// Both gains of the return as they come: a half each.
const RETURN: f32 = 0.25;

fn build(args: &[&str], out: &Path, src: &str) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yamaar-test-plugins")
        .join(src);
    let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
        .args(["--crate-type", "cdylib", "--edition", "2021", "-O"])
        .args(["-A", "warnings"])
        .args(args)
        .arg("-o")
        .arg(out)
        .arg(src)
        .status()
        .unwrap();
    assert!(st.success(), "a fixture did not compile");
}

fn worker() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile = exe
        .ancestors()
        .find(|d| d.ends_with("debug") || d.ends_with("release"))
        .expect("a test runs from target/<profile>")
        .to_path_buf();
    let mut c = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
    c.args(["build", "--offline", "-p", "yamaar-plugin-worker"])
        .arg("--target-dir")
        .arg(profile.parent().unwrap());
    if profile.file_name().unwrap() == "release" {
        c.arg("--release");
    }
    assert!(c.status().unwrap().success(), "could not build the worker");
    profile.join("yamaar-plugin-worker")
}

thread_local! {
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}
fn dialog(_: &Kind, _: &str) -> Result<FileDialog, String> {
    let a = ANSWER.with(|a| a.borrow().clone());
    Ok(FileDialog::answered(Ok((!a.is_empty()).then(|| a.into()))))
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

fn read(path: &Path) -> Project {
    yamaar_project::read_project_bytes(&std::fs::read(path).unwrap()).unwrap()
}

/// The chain as the project holds it: format, name and bypass of each insert, and the gain saved for the LV2 one.
fn chain(p: &Project) -> (Vec<(String, String, bool)>, Option<f32>) {
    let mut gain = None;
    let v = p.tracks[0]
        .effects
        .iter()
        .map(|e| {
            let r = HostedPluginRef::read(&e.raw).unwrap();
            if r.format == "LV2" {
                gain = PluginState::from_base64(&r.state).ok().and_then(|s| {
                    // the settings name the port and then its value
                    let b = &s.component;
                    let at = b.windows(4).position(|w| w == b"gain")? + 4;
                    Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
                });
            }
            (r.format, r.description, e.bypassed)
        })
        .collect();
    (v, gain)
}
fn assert_chain(p: &Project, gain: f32) {
    let (v, g) = chain(p);
    let want = [
        ("VST3", "YamAar Test Gain", true),
        ("LV2", "YamAar LV2 Gain", false),
    ]
    .map(|(f, n, b)| (f.to_string(), n.to_string(), b));
    assert_eq!(v, want);
    assert!(
        g.is_some_and(|g| (g - gain).abs() < 1e-6),
        "{g:?}, not {gain}"
    );
    // the send, and the return with a chain of its own in the other order of formats
    let send = &p.tracks[0].sends[0];
    assert_eq!((send.return_id, send.level, send.enabled), (3, 0.5, true));
    let ret = p.tracks.iter().find(|t| t.id == 3).unwrap();
    let there: Vec<(i64, String, bool)> = ret
        .effects
        .iter()
        .map(|e| {
            let r = HostedPluginRef::read(&e.raw).unwrap();
            (e.id, r.format, e.bypassed)
        })
        .collect();
    let want = [
        (1, "LV2".to_string(), false),
        (2, "VST3".to_string(), false),
    ];
    assert_eq!(there, want);
}

fn level(wav: &Path) -> f32 {
    let a = yamaar_media::wav::read(&std::fs::read(wav).unwrap()).unwrap();
    a.channels[0][a.channels[0].len() / 2]
}

fn export(sh: &mut StudioShell, dir: &Path, name: &str) -> f32 {
    sh.app.studio.render.requests.push(RenderRequest::Start {
        form: RenderForm {
            file_name: format!("{name}.wav"),
            destination: dir.display().to_string(),
            format: 0,
            depth: 3,
            rate: 48000,
            mono: false,
            start_beat: 0.0,
            end_beat: Some(2.0),
            normalise: false,
            dither: false,
            tail: false,
            max_tail_seconds: 0,
            stems: false,
        },
        overwrite: true,
    });
    let path = dir.join(format!("{name}.wav"));
    sh.pump_render();
    until(sh, "the export", |sh| {
        sh.pump_render();
        !sh.app.studio.render.running && path.exists()
    });
    level(&path)
}

#[test]
fn an_lv2_plugin_keeps_its_place_its_bypass_and_its_settings_through_a_whole_session() {
    let root = std::env::temp_dir().join(format!("yamaar-lv2-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &cfg);
    std::env::set_var("YAMAAR_PLUGIN_WORKER", worker());
    // the folder of our two bundles stands in for the system's folders of both formats
    let plugs = root.join("plugs");
    std::env::set_var("YAMAAR_LV2_FOLDERS", &plugs);
    let v = plugs.join(format!(
        "Fixture.vst3/Contents/{}-linux",
        std::env::consts::ARCH
    ));
    let l = plugs.join("Fixture.lv2");
    for d in [&v, &l] {
        std::fs::create_dir_all(d).unwrap();
    }
    build(&[], &v.join("Fixture.so"), "src/lib.rs");
    build(&[], &l.join("fixture.so"), "lv2/fixture.rs");
    for f in ["manifest.ttl", "plugins.ttl"] {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/lv2");
        std::fs::copy(src.join(f), l.join(f)).unwrap();
    }
    let p = PluginManager::open_default(&cfg)
        .start_scan(ScanRequest::default())
        .unwrap()
        .wait();
    assert_eq!((p.done, p.aborted), (2, None), "{:?}", p.lines);
    let lv2_gain = PluginManager::open_default(&cfg)
        .rows()
        .into_iter()
        .find(|r| r.name == "YamAar LV2 Gain")
        .unwrap();
    assert_eq!(
        (lv2_gain.format, lv2_gain.vendor.as_str()),
        ("LV2", "YamAar")
    );

    let wav = root.join("dc.wav");
    let audio = yamaar_media::AudioBuffer {
        sample_rate: 48000,
        channels: vec![vec![0.25; 48000]; 2],
    };
    let bytes = yamaar_media::wav::write(&audio, yamaar_media::SampleFormat::Float32, None);
    std::fs::write(&wav, bytes.unwrap()).unwrap();
    let make = |id: &str, plugins: bool| {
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
        if plugins {
            let reg = yamaar_app::plugins::ensure();
            let mut one = reg.new_effect(1, VST3_GAIN).unwrap();
            one.bypassed = true;
            let two = reg.new_effect(2, &lv2_gain.uid).unwrap();
            p.tracks[0].effects = vec![one, two];
            // a send to a return with both formats, active, under the effect numbers of the track
            p.tracks[0]
                .sends
                .push(yamaar_model::Send::new(1, 3, 0.5, false));
            let mut ret = Track::new(3, "Return", TrackKind::Return);
            ret.effects = vec![
                reg.new_effect(1, &lv2_gain.uid).unwrap(),
                reg.new_effect(2, VST3_GAIN).unwrap(),
            ];
            p.tracks.insert(1, ret);
        }
        let path = root.join(format!("{id}.yamaar"));
        std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        path
    };
    let (plain, one, two) = (make("plain", false), make("one", true), make("two", true));

    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(cfg.clone()));
    sh.install_devices(DeviceHost::with_backends(
        Box::new(ManualBackend::default()),
        yamaar_midi_io::default_backend(),
        Some(cfg.clone()),
    ));
    sh.set_file_dialog_starter(dialog);
    sh.app.studio.settings.auto_save = false;
    let out = root.join("out");
    sh.load_project(plain.to_str().unwrap(), true).unwrap();
    let dry = export(&mut sh, &out, "plain");
    assert!(dry > 0.0);

    let open = |sh: &mut StudioShell, path: &Path| {
        sh.load_project(path.to_str().unwrap(), true).unwrap();
        sh.settle_engine();
        let reg = yamaar_app::plugins::existing().unwrap();
        // an insert that was bypassed when the project was opened is not loaded until it is switched on
        until(sh, "the plug-in", |_| {
            let mut k = reg.keys();
            k.sort();
            k == [(1, 2), (3, 1), (3, 2)]
        });
        reg
    };
    let live = |sh: &mut StudioShell, v: f64| {
        let reg = yamaar_app::plugins::existing().unwrap();
        until(sh, "the live value", |_| {
            reg.parameter_value((1, 2), GAIN)
                .is_some_and(|x| (x - v).abs() < 1e-6)
        });
    };
    open(&mut sh, &one);
    live(&mut sh, 0.25);
    let hosted = &sh.app.studio.tracks[0].lane.hosted;
    assert_eq!(hosted[1].format, "LV2", "what the mixer shows");

    // a value, Save
    let set = |sh: &mut StudioShell, v: f64| {
        sh.app.plugin_requests.push(PluginRequest::SetParam {
            row: 0,
            effect_id: 2,
            id: GAIN,
            value: v,
        });
        sh.pump(None);
    };
    set(&mut sh, 0.9);
    until(&mut sh, "unsaved", |sh| sh.app.has_unsaved_changes());
    sh.app.save_requested = true;
    until(&mut sh, "the save", |sh| !sh.app.has_unsaved_changes());
    assert_chain(&read(&one), 1.8);

    // Save As: the new file has the present value, the old file stays
    set(&mut sh, 0.6);
    let copy = root.join("copy.yamaar");
    ANSWER.with(|a| *a.borrow_mut() = copy.display().to_string());
    sh.app
        .project_requests
        .push(yamaar_ui::browser::ProjectRequest::SaveAs);
    sh.pump_project_requests();
    until(&mut sh, "the copy", |sh| {
        sh.pump_dialogs();
        copy.exists() && !sh.app.has_unsaved_changes()
    });
    assert_chain(&read(&copy), 1.2);
    assert_chain(&read(&one), 1.8);

    // the recovery copy
    sh.app.studio.settings.auto_save = true;
    sh.app.studio.settings.auto_save_secs = 1;
    set(&mut sh, 0.7);
    until(&mut sh, "the recovery copy", |_| {
        std::fs::read_dir(cfg.join("recovery"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let e = yamaar_project::recovery::decode(&std::fs::read(e.path()).ok()?).ok()?;
                yamaar_project::read_project_str(&e.document_json).ok()
            })
            .any(|p| chain(&p).1.is_some_and(|g| (g - 1.4).abs() < 1e-6))
    });
    sh.app.studio.settings.auto_save = false;

    // another project with the same numbers has its own settings; back again, what was saved
    open(&mut sh, &two);
    live(&mut sh, 0.25);
    open(&mut sh, &one);
    live(&mut sh, 0.9);

    // an export has the bypassed insert out and the LV2 gain in, 1.8 times the plain project, and through the send at a half
    // the return's own two gains, which were never touched
    let through = 1.8 * (1.0 + 0.5 * RETURN);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4 * b.abs().max(1.0);
    let wet = export(&mut sh, &out, "wet");
    assert!(near(wet, dry * through), "{wet} is not {through} x {dry}");

    // Bounce in place: a new clip with the plug-in's sound
    sh.app
        .track_render_requests
        .push(TrackRenderRequest::Bounce {
            track: 1,
            replace: false,
        });
    until(&mut sh, "the bounce", |sh| {
        sh.app.manager.as_ref().unwrap().project().tracks.len() == 4
    });
    let bounced = sh.app.manager.as_ref().unwrap().project().clone();
    let asset = bounced.assets.iter().find(|a| a.id != "a").unwrap();
    let file = [root.join(&asset.relative_path), PathBuf::from(&asset.path)]
        .into_iter()
        .find(|p| p.is_file())
        .expect("the bounced file");
    assert!(near(level(&file), 0.25 * 1.8), "{}", level(&file));

    // Freeze, with the settings kept for the time after it
    sh.load_project(one.to_str().unwrap(), true).unwrap();
    open(&mut sh, &one);
    live(&mut sh, 0.9);
    sh.app
        .track_render_requests
        .push(TrackRenderRequest::Freeze(1));
    let frozen =
        |sh: &mut StudioShell| sh.app.manager.as_ref().unwrap().project().tracks[0].is_frozen();
    until(&mut sh, "the freeze", frozen);
    let f = export(&mut sh, &out, "frozen");
    assert!(near(f, dry * through), "{f} is not {through} x {dry}");
    assert_chain(sh.app.manager.as_ref().unwrap().project(), 1.8);
    sh.app
        .track_render_requests
        .push(TrackRenderRequest::Unfreeze(1));
    until(&mut sh, "the unfreeze", |sh| !frozen(sh));
    live(&mut sh, 0.9);
    let again = export(&mut sh, &out, "unfrozen");
    assert!(near(again, dry * through), "{again}");

    drop(sh);
    yamaar_app::plugins::shutdown();
    let _ = std::fs::remove_dir_all(&root);
}
