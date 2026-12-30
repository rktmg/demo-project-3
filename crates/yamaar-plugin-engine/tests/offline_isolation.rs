//! Renders (export, freeze, bounce) run their plug-ins in worker processes: a plug-in that crashes, aborts, hangs or gives
//! rubbish ends the render with a reason, never the program that renders. Everything is real: the fixture module, the worker
//! binary, shared memory, signals. That these tests report a result at all after a crash is the proof that the crash stayed
//! outside this process. Linux only; not third-party plug-ins (see `third_party.rs`).
mod common;
use common::*;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use yamaar_engine::export::{
    run_export_with, run_stem_export_with, ExportControl, ExportSettings, StemSettings,
};
use yamaar_engine::{render_project_with, MemorySources, PluginProvider};
use yamaar_model::Project;
use yamaar_plugin_engine::{Backend, OfflineState, PluginRegistry};
use yamaar_plugin_sandbox::store::{Store, TAG_CRASHED, TAG_OK};

/// The tests count this process's workers, so they take turns.
fn alone() -> MutexGuard<'static, ()> {
    static M: Mutex<()> = Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}

fn tone(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (i as f32 * 0.021).sin() * 0.5)
        .collect()
}

/// One second of audio on track 1 with `uid` as its insert.
fn project(reg: &PluginRegistry, uid: &str) -> (Project, MemorySources) {
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 2.0);
    track_mut(&mut p, 1).effects.push(new_fx(reg, 1, uid));
    let t = tone(FS as usize);
    (p, sources("a", stereo(t.clone(), t)))
}

fn export_to(file: &Path) -> ExportSettings {
    let mut s = ExportSettings::new(file.to_path_buf());
    s.sample_rate = FS;
    s.sample_format = yamaar_media::SampleFormat::Float32;
    s.normalise = false;
    s.include_tail = false;
    s.overwrite = true;
    s
}

/// No worker and no half-written file is left.
fn nothing_left(dir: &Path) {
    let t = Instant::now();
    while !workers_of_this_process().is_empty() {
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "a worker outlived its render"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(files.is_empty(), "{files:?}");
}

#[test]
fn a_render_out_of_process_is_sample_for_sample_the_in_process_one_and_the_same_every_time() {
    let _g = alone();
    let (reg, _cfg, _) = out_of_process("off-same", &["Fixture"]);
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 2.0);
    // an effect with a delay of its own, one with a lane, and an instrument: compensation, points and notes all cross over
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &latency_uid()));
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 2, &gain_uid()));
    midi_track(&mut p, 2, &[(60, 0.1, 0.5), (67, 0.7, 0.9)]);
    track_mut(&mut p, 2)
        .effects
        .push(new_fx(&reg, 1, &synth_uid()));
    let t = tone(FS as usize);
    let srcs = sources("a", stereo(t.clone(), t));
    let render = || {
        let prov = reg.offline_provider(OfflineState::FromProject);
        let r = render_project_with(&p, &srcs, &settings(0.5), Some(&prov));
        assert_eq!(r.failure, None);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        r.audio.channels
    };
    let remote = render();
    assert_eq!(remote, render(), "two renders are the same");
    reg.set_backend(Backend::InProcess);
    let local = render();
    assert_eq!(remote[0].len(), local[0].len(), "same latency and tail");
    let worst = remote
        .iter()
        .flatten()
        .zip(local.iter().flatten())
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert_eq!(worst, 0.0, "the process boundary changes no sample");
    assert!(
        remote[0].iter().any(|x| x.abs() > 0.05),
        "it is not silence"
    );
}

#[test]
fn a_plugin_that_crashes_or_aborts_ends_the_export_with_a_reason_and_leaves_nothing_behind() {
    let _g = alone();
    for what in ["crash", "abort"] {
        let (reg, cfg, b) = out_of_process(&format!("off-{what}"), &["Tripwire"]);
        let (p, srcs) = project(&reg, &gain_uid());
        let used = reg.with_catalog(|c| c.check(&gain_uid()).unwrap().bundle);
        assert_eq!(
            used,
            b.iter()
                .find(|x| x.ends_with("Tripwire.vst3"))
                .unwrap()
                .clone()
        );
        let out = test_dir(&format!("off-{what}-out"));
        let file = out.join("mix.wav");
        trip(&used, what);
        let prov = reg.offline_provider(OfflineState::FromProject);
        let t = Instant::now();
        let e = run_export_with(
            &p,
            &srcs,
            &export_to(&file),
            &ExportControl::new(),
            Some(&prov),
        )
        .unwrap_err();
        assert!(t.elapsed() < Duration::from_secs(10), "it does not wait");
        assert!(
            e.contains("YamAar Test Gain") && e.contains("ended unexpectedly"),
            "{e}"
        );
        nothing_left(&out);
        // recorded for that bundle alone
        let saved = Store::load(&cfg).0;
        let tag = |b: &Path| saved.find(&b.to_string_lossy()).unwrap().tag.clone();
        for x in &b {
            assert_eq!(tag(x), if *x == used { TAG_CRASHED } else { TAG_OK });
        }
        // trying again does not quietly render without the plug-in
        let prov = reg.offline_provider(OfflineState::FromProject);
        let e = run_export_with(
            &p,
            &srcs,
            &export_to(&file),
            &ExportControl::new(),
            Some(&prov),
        )
        .unwrap_err();
        assert!(e.contains("suspect"), "{e}");
        nothing_left(&out);
        // the plug-in was repaired and scanned again: the same project renders
        trip(&used, "");
        let mut o = scan_options();
        o.validate = true;
        o.rescan_suspects = true;
        let mut store = Store::load(&cfg).0;
        yamaar_plugin_sandbox::scan::scan_bundles(
            std::slice::from_ref(&used),
            &o,
            Some((&mut store, &cfg)),
            &AtomicBool::new(false),
        );
        reg.with_catalog(|c| c.refresh());
        let prov = reg.offline_provider(OfflineState::FromProject);
        let o = run_export_with(
            &p,
            &srcs,
            &export_to(&file),
            &ExportControl::new(),
            Some(&prov),
        )
        .unwrap();
        assert!(!o.silent && o.warnings.is_empty(), "{:?}", o.warnings);
        drop(prov);
        std::fs::remove_file(&file).unwrap();
        nothing_left(&out);
    }
}

#[test]
fn a_plugin_that_hangs_ends_the_export_after_the_time_limit() {
    let _g = alone();
    let (reg, _, b) = out_of_process("off-hang", &["Tripwire"]);
    let (p, srcs) = project(&reg, &gain_uid());
    let out = test_dir("off-hang-out");
    trip(&b[0], "hang");
    let prov = reg
        .offline_provider(OfflineState::FromProject)
        .with_block_timeout(Duration::from_millis(700));
    let t = Instant::now();
    let e = run_export_with(
        &p,
        &srcs,
        &export_to(&out.join("mix.wav")),
        &ExportControl::new(),
        Some(&prov),
    )
    .unwrap_err();
    let took = t.elapsed();
    assert!(e.contains("did not finish a block"), "{e}");
    assert!(
        took > Duration::from_millis(700) && took < Duration::from_secs(8),
        "{took:?}"
    );
    nothing_left(&out);
}

#[test]
fn a_cancel_reaches_a_render_that_waits_for_a_plugin_that_hangs() {
    let _g = alone();
    let (reg, cfg, b) = out_of_process("off-cancel", &["Tripwire"]);
    let (p, srcs) = project(&reg, &gain_uid());
    let out = test_dir("off-cancel-out");
    trip(&b[0], "hang");
    let control = Arc::new(ExportControl::new());
    let c = control.clone();
    let prov = reg
        .offline_provider(OfflineState::FromProject)
        .with_block_timeout(Duration::from_secs(60))
        .with_cancel(move || c.cancelled());
    let c = control.clone();
    let user = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        c.request_cancel();
        Instant::now()
    });
    let o = run_export_with(
        &p,
        &srcs,
        &export_to(&out.join("mix.wav")),
        &control,
        Some(&prov),
    )
    .unwrap();
    let waited = user.join().unwrap().elapsed();
    assert!(o.cancelled);
    assert!(waited < Duration::from_secs(3), "{waited:?}");
    nothing_left(&out);
    let e = Store::load(&cfg).0.entries[0].clone();
    assert_eq!(e.tag, TAG_OK, "a cancel is not the plug-in's fault");
}

#[test]
fn a_cancel_in_the_middle_of_a_stem_batch_is_seen_at_once() {
    let _g = alone();
    let mut p = base_project();
    for id in 1..=3 {
        audio_track(&mut p, id, "a", 1200.0); // ten minutes: far longer than the test waits
    }
    let srcs = sources("a", impulse(0, 0.5, 48000));
    let out = test_dir("off-stems-out");
    let s = StemSettings {
        folder: out.clone(),
        prefix: String::new(),
        export: export_to(&out.join("unused.wav")),
        track_ids: None,
    };
    let control = Arc::new(ExportControl::new());
    let c = control.clone();
    let t = std::thread::spawn(move || {
        let r = run_stem_export_with(&p, &srcs, &s, &c, None).unwrap();
        (r, Instant::now())
    });
    // inside the first stem: the bar moves while a stem is rendered, too
    let t0 = Instant::now();
    while control.progress() <= 0.0 {
        assert!(t0.elapsed() < Duration::from_secs(20), "no progress seen");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(control.progress() < 1.0 / 3.0);
    control.request_cancel();
    let asked = Instant::now();
    let (r, ended) = t.join().unwrap();
    assert!(r.cancelled && r.stems.is_empty(), "{r:?}");
    assert!(
        ended.saturating_duration_since(asked) < Duration::from_secs(1),
        "the stem in progress was rendered to its end"
    );
    nothing_left(&out);
}

#[test]
fn a_stem_batch_with_a_crashing_plugin_ends_and_says_which_track() {
    let _g = alone();
    let (reg, _, b) = out_of_process("off-stem-crash", &["Tripwire"]);
    let (p, srcs) = project(&reg, &gain_uid());
    let out = test_dir("off-stem-crash-out");
    trip(&b[0], "crash");
    let s = StemSettings {
        folder: out.clone(),
        prefix: String::new(),
        export: export_to(&out.join("unused.wav")),
        track_ids: None,
    };
    let prov = reg.offline_provider(OfflineState::FromProject);
    let e = run_stem_export_with(&p, &srcs, &s, &ExportControl::new(), Some(&prov)).unwrap_err();
    assert!(
        e.contains("Track 'T1'") && e.contains("ended unexpectedly"),
        "{e}"
    );
    drop(prov);
    nothing_left(&out);
}

/// Freeze and bounce use the settings the running instance has now, and rendering leaves that instance alone.
#[test]
fn a_render_beside_playback_uses_the_live_settings_and_a_crash_in_it_does_not_touch_the_live_plugin(
) {
    let _g = alone();
    let (reg, _, b) = out_of_process("off-live", &["Tripwire"]);
    let (p, srcs) = project(&reg, &gain_uid());
    let mut live = reg.live_renderer(&p, &srcs, &settings(0.0));
    let pid = reg.report((1, 1)).unwrap().backend.unwrap().worker_pid;
    reg.set_parameter((1, 1), P_GAIN, 0.75).unwrap(); // gain 1.5; the project says 0.5
    let peak = |r: &yamaar_engine::RenderResult| {
        r.audio.channels[0]
            .iter()
            .fold(0.0f32, |m, x| m.max(x.abs()))
    };
    let from = |how| {
        let prov = reg.offline_provider(how);
        render_project_with(&p, &srcs, &settings(0.0), Some(&prov))
    };
    let (now, saved) = (
        peak(&from(OfflineState::FromLive)),
        peak(&from(OfflineState::FromProject)),
    );
    assert!(
        (now / saved - 3.0).abs() < 0.01,
        "live settings: {now} against {saved}"
    );
    // the live worker must not see the trip file: it processes nothing while the render runs
    trip(&b[0], "crash");
    let r = from(OfflineState::FromLive);
    trip(&b[0], "");
    assert!(r.failure.unwrap().contains("ended unexpectedly"));
    let rep = reg.report((1, 1)).unwrap();
    assert!(!rep.faulted && rep.backend.unwrap().worker_pid == pid);
    let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let mut heard = 0.0f32;
    for c in 0..12 {
        live.render_chunk(c * 1024, 1024, &mut l, &mut rr);
        heard = heard.max(l.iter().fold(0.0, |m, x| m.max(x.abs())));
        std::thread::sleep(Duration::from_millis(6));
    }
    assert!(heard > 0.1, "the live plug-in plays on");
    drop(live);
    reg.shutdown();
}

#[test]
fn a_plugin_that_only_gives_not_a_number_ends_the_render_instead_of_writing_silence() {
    let _g = alone();
    // such a class fails validation; the development switch lets it through to the render
    let d = test_dir("off-nan-bundles");
    let b = bundle(&d, "Fixture");
    let cfg = test_dir("off-nan-cfg");
    let mut store = Store::default();
    yamaar_plugin_sandbox::scan::scan_bundles(
        &[b],
        &scan_options(),
        Some((&mut store, &cfg)),
        &AtomicBool::new(false),
    );
    let reg = PluginRegistry::new(yamaar_plugin_engine::Catalog::load(
        &cfg,
        yamaar_plugin_engine::ValidationPolicy::AllowUnvalidated,
    ));
    reg.set_backend(Backend::OutOfProcess { worker: worker() });
    let (p, srcs) = project(&reg, &nan_uid());
    let out = test_dir("off-nan-out");
    let prov = reg.offline_provider(OfflineState::FromProject);
    let e = run_export_with(
        &p,
        &srcs,
        &export_to(&out.join("mix.wav")),
        &ExportControl::new(),
        Some(&prov),
    )
    .unwrap_err();
    assert!(e.contains("not a number"), "{e}");
    drop(prov);
    nothing_left(&out);
}

/// Without a usable worker a render refuses. It never runs the plug-in inside this process and never leaves it out silently.
#[test]
fn a_render_without_a_usable_worker_is_refused_and_never_runs_the_plugin_here() {
    let _g = alone();
    let (reg, _, _) = out_of_process("off-noworker", &["Fixture"]);
    let (p, srcs) = project(&reg, &gain_uid());
    let out = test_dir("off-noworker-out");
    let refused = |b: Backend| {
        reg.set_backend(b);
        let prov = reg.offline_provider(OfflineState::FromProject);
        let e = run_export_with(
            &p,
            &srcs,
            &export_to(&out.join("mix.wav")),
            &ExportControl::new(),
            Some(&prov),
        )
        .unwrap_err();
        nothing_left(&out);
        assert!(prov.failure().is_some());
        e
    };
    let e = refused(Backend::Unavailable {
        reason: "no worker (test)".into(),
    });
    assert!(e.contains("no worker (test)"), "{e}");
    let e = refused(Backend::OutOfProcess {
        worker: "/nowhere/yamaar-plugin-worker".into(),
    });
    assert!(e.contains("cannot start the plug-in worker"), "{e}");
    // and nobody loaded the module into this program
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    assert!(
        !maps.contains("off-noworker-bundles"),
        "the plug-in was loaded in this process"
    );
}

/// A registry nobody chose a backend for runs nothing.
#[test]
fn a_new_registry_never_starts_in_process() {
    let _g = alone();
    let (_, cfg, _) = out_of_process("off-default", &["Fixture"]);
    let reg = PluginRegistry::new(yamaar_plugin_engine::Catalog::load(
        &cfg,
        yamaar_plugin_engine::ValidationPolicy::RequirePassed,
    ));
    let (p, srcs) = project(&reg, &gain_uid());
    let prov = reg.offline_provider(OfflineState::FromProject);
    let r = render_project_with(&p, &srcs, &settings(0.0), Some(&prov));
    assert!(r.failure.is_some());
    let live = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(reg.keys().is_empty(), "nothing was loaded");
    assert!(!live.warnings.is_empty());
}
