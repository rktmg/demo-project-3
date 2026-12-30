//! The no-UI workflow end to end, across separate processes: identify (worker) -> list -> info -> set a parameter and
//! save the state in the project -> render in a new `yamaar-plugin-run` process. Real fixtures, real worker, no mocks.
mod common;
use common::*;
use std::process::Command;

fn run(cfg: &std::path::Path, args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_yamaar-plugin-run"))
        .args(args)
        .arg("--config")
        .arg(cfg)
        .env("YAMAAR_PLUGIN_WORKER", worker())
        .env("YAMAAR_VST3_FOLDERS", "")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

#[test]
fn identify_list_info_and_render_without_a_ui() {
    let dir = test_dir("cli");
    let b = bundle(&dir, "Fixture");
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    // 1. identify: the worker process scans and validates; the result is saved
    let (ok, out, err) = run(&cfg, &["identify", b.to_str().unwrap()]);
    assert!(ok, "{out}\n{err}");
    assert!(
        out.contains(&gain_uid()) && out.contains("YamAar Test Gain"),
        "{out}"
    );
    // 2. list
    let (ok, out, _) = run(&cfg, &["list"]);
    assert!(ok);
    assert!(
        out.contains(&gain_uid()) && out.contains("validated"),
        "{out}"
    );
    assert!(
        out.contains(&synth_uid()) && out.contains("instrument"),
        "{out}"
    );
    // 3. info: created in-process behind the gate
    let (ok, out, err) = run(&cfg, &["info", &latency_uid()]);
    assert!(ok, "{out}\n{err}");
    assert!(out.contains("latency: 64 frames"), "{out}");
    let (ok, _, err) = run(&cfg, &["info", &hex(b"NotInTheScanList")]);
    assert!(!ok && err.contains("not in the scan list"), "{err}");
    // 4. a project with a Gain insert whose state was set to 1.0x and saved
    let reg = yamaar_plugin_engine::PluginRegistry::new(yamaar_plugin_engine::Catalog::load(
        &cfg,
        yamaar_plugin_engine::ValidationPolicy::RequirePassed,
    ));
    reg.set_backend(yamaar_plugin_engine::Backend::InProcess);
    let src: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 4.0);
    p.assets.push(yamaar_model::Asset {
        id: "a".into(),
        storage: "absolute".into(),
        path: dir.join("a.wav").to_string_lossy().into(),
        relative_path: String::new(),
        sample_rate: FS as f64,
        duration_seconds: 0.2,
        channels: 2,
        raw: Default::default(),
    });
    std::fs::write(
        dir.join("a.wav"),
        yamaar_media::wav::write(
            &stereo(src.clone(), src.clone()),
            yamaar_media::SampleFormat::Float32,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    let mut live = reg.live_renderer(
        &p,
        &sources("a", stereo(src.clone(), src.clone())),
        &settings(0.0),
    );
    reg.set_parameter((1, 1), P_GAIN, 0.5).unwrap();
    let (mut l, mut r) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    live.render_chunk(0, 1024, &mut l, &mut r);
    live.render_chunk(1024, 1024, &mut l, &mut r);
    assert!(reg.capture_state(&mut p).is_empty());
    let pf = dir.join("song.json");
    std::fs::write(&pf, yamaar_project::write_project_string(&p)).unwrap();
    drop(live);
    reg.shutdown();
    // 5. a new process renders it: the saved settings (1.0x) must be in force
    let wav = dir.join("out.wav");
    let (ok, out, err) = run(
        &cfg,
        &[
            "render",
            pf.to_str().unwrap(),
            wav.to_str().unwrap(),
            "--tail",
            "0",
        ],
    );
    assert!(ok, "{out}\n{err}");
    assert!(!err.contains("warning"), "{err}");
    let rendered = yamaar_media::wav::read(&std::fs::read(&wav).unwrap()).unwrap();
    for k in 200..5000 {
        assert!(
            (rendered.channels[0][k] - src[k]).abs() < 1e-4,
            "frame {k}: settings were not restored"
        );
    }
    // 6. without the scan list nothing may run: the dry signal and a warning, never a substitute
    let empty = dir.join("empty-cfg");
    std::fs::create_dir_all(&empty).unwrap();
    let (ok, _, err) = run(
        &empty,
        &[
            "render",
            pf.to_str().unwrap(),
            wav.to_str().unwrap(),
            "--tail",
            "0",
        ],
    );
    assert!(ok);
    assert!(err.contains("not in the scan list"), "{err}");
    let dry = yamaar_media::wav::read(&std::fs::read(&wav).unwrap()).unwrap();
    assert!((dry.channels[0][3000] - src[3000]).abs() < 1e-6);
}

#[test]
fn the_manager_commands_scan_list_filter_favourite_and_disable() {
    let dir = test_dir("cli-mgr");
    let folder = dir.join("vst3");
    std::fs::create_dir_all(&folder).unwrap();
    bundle(&folder, "Fixture");
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    let (ok, out, err) = run(
        &cfg,
        &["manager", "scan", "--folder", folder.to_str().unwrap()],
    );
    assert!(ok, "{out}\n{err}");
    assert!(out.contains("1 of 1 bundle(s) scanned"), "{out}");
    let (_, out, _) = run(&cfg, &["manager", "list", "--kind", "instrument"]);
    assert!(
        out.contains(&synth_uid()) && !out.contains(&gain_uid()),
        "{out}"
    );
    let (_, out, _) = run(&cfg, &["manager", "list", "--search", "gain"]);
    assert!(
        out.contains(&gain_uid()) && !out.contains(&synth_uid()),
        "{out}"
    );
    assert!(run(&cfg, &["manager", "favorite", &gain_uid()]).0);
    let (_, out, _) = run(&cfg, &["manager", "list", "--favorites"]);
    assert!(out.contains(&gain_uid()) && out.contains("* "), "{out}");
    // disabled: shown as such, and `info` (which goes through the gate) refuses it
    assert!(run(&cfg, &["manager", "disable", &latency_uid()]).0);
    let (_, out, _) = run(&cfg, &["manager", "list"]);
    assert!(out.contains("disabled"), "{out}");
    let (ok, _, err) = run(&cfg, &["info", &latency_uid()]);
    assert!(!ok && err.contains("disabled"), "{err}");
    assert!(run(&cfg, &["manager", "enable", &latency_uid()]).0);
    assert!(run(&cfg, &["info", &latency_uid()]).0);
}
