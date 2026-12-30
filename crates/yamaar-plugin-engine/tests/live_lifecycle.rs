//! The life of a loaded plug-in while the project is open: saving during playback, controlling it without holding up the
//! audio, crashes one after another, scanning while it is loaded, replacing its files, opening another project. Real worker
//! processes and signals; our own fixture; Linux only.
mod common;
use common::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_engine::hosted::{HostBlock, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::probe::Memory;
use yamaar_engine::{MemorySources, Renderer};
use yamaar_model::Project;
use yamaar_plugin_engine::{
    Backend, Level, PluginManager, PluginRegistry, RemoteProcessor, RemoteSettings, ScanRequest,
};
use yamaar_plugin_host::project_ref::HostedPluginRef;
use yamaar_plugin_host::vst3::process::Transport;
use yamaar_plugin_sandbox::client::WorkerConfig;
use yamaar_plugin_sandbox::store::{Store, TAG_CRASHED, TAG_OK};

fn one_insert(reg: &PluginRegistry, uid: &str) -> (Project, MemorySources) {
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 400.0);
    track_mut(&mut p, 1).effects.push(new_fx(reg, 1, uid));
    let t: Vec<f32> = (0..FS as usize)
        .map(|i| (i as f32 * 0.021).sin() * 0.5)
        .collect();
    (p, sources("a", stereo(t.clone(), t)))
}

/// The gain the project holds for the Gain insert (normalised), read from the fixture's own state: bytes 1..9.
fn saved_gain(p: &Project) -> f64 {
    saved_gain_of(p, 0)
}
fn saved_gain_of(p: &Project, insert: usize) -> f64 {
    let fx = &p.tracks.iter().find(|t| t.id == 1).unwrap().effects[insert];
    let text = HostedPluginRef::read(&fx.raw).unwrap().state;
    let s = yamaar_plugin_host::state::PluginState::from_base64(&text).unwrap();
    f64::from_le_bytes(s.component[1..9].try_into().unwrap())
}

/// `new` takes the place of `old`, which is loaded. Windows does not replace a loaded module but lets it be moved away, which
/// is what installers do there.
fn put_in_place(new: &Path, old: &Path) {
    if cfg!(windows) {
        let n = std::process::id();
        let away = std::env::temp_dir().join(
            format!("yamaar-old-{n}-{:?}", Instant::now()).replace([' ', ':', '{', '}', ','], ""),
        );
        std::fs::rename(old, away).unwrap();
    }
    std::fs::rename(new, old).unwrap();
}

fn pid(reg: &PluginRegistry, key: (i64, i64)) -> u32 {
    reg.report(key).unwrap().backend.unwrap().worker_pid
}

/// Renders on a thread of its own, as an audio callback does, until told to stop. Returns the longest single call.
struct Player {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<(Renderer<'static>, Duration)>,
}

impl Player {
    fn start(mut r: Renderer<'static>) -> Player {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::spawn(move || {
            let (mut l, mut rr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
            let (mut at, mut worst) = (0i64, Duration::ZERO);
            while !s.load(Ordering::Relaxed) {
                let t = Instant::now();
                r.render_chunk(at, 256, &mut l, &mut rr);
                worst = worst.max(t.elapsed());
                at += 256;
                std::thread::sleep(Duration::from_millis(3));
            }
            (r, worst)
        });
        Player { stop, thread }
    }
    fn finish(self) -> (Renderer<'static>, Duration) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().unwrap()
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A save right after a parameter change holds the new value, playing or stopped, and costs the audio nothing: no block
/// passes dry and no frame is flushed out of turn.
#[test]
fn a_save_right_after_a_change_has_the_new_value_and_does_not_disturb_playback() {
    let (reg, _, _) = out_of_process("live-save", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let player = Player::start(reg.live_renderer(&p, &srcs, &settings(0.0)));
    std::thread::sleep(Duration::from_millis(60));
    for i in 0..150 {
        let v = 0.2 + (i % 7) as f64 * 0.1;
        reg.set_parameter((1, 1), P_GAIN, v).unwrap();
        // at every distance from the next block, "just taken by the audio thread" included
        std::thread::sleep(Duration::from_micros(i * 37 % 4000));
        if i % 2 == 0 {
            assert!(reg.capture_state(&mut p).is_empty());
        } else {
            reg.capture_changed(&mut p); // what auto-save uses
        }
        assert!(
            (saved_gain(&p) - v).abs() < 1e-9,
            "save {i}: {} instead of {v}",
            saved_gain(&p)
        );
    }
    let rep = reg.report((1, 1)).unwrap();
    assert_eq!(rep.busy_skips, 0, "no block passed dry");
    assert_eq!(rep.parameter_flushes, 0, "no silent frame was needed");
    let (r, _) = player.finish();
    // stopped: nothing is processed, the value must be saved all the same
    std::thread::sleep(Duration::from_millis(200));
    reg.set_parameter((1, 1), P_GAIN, 0.9).unwrap();
    assert!(reg.capture_state(&mut p).is_empty());
    assert!((saved_gain(&p) - 0.9).abs() < 1e-9);
    drop(r);
    reg.shutdown();
}

/// Reading values, polling and saving go on beside the audio: the instance is never taken away from it.
#[test]
fn control_work_never_takes_the_plugin_from_the_audio_thread() {
    let (reg, _, _) = out_of_process("live-ctl", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let player = Player::start(reg.live_renderer(&p, &srcs, &settings(0.0)));
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        reg.service();
        assert!(reg.parameter_value((1, 1), P_GAIN).is_some());
        assert!(reg.parameter_text((1, 1), P_GAIN, 0.5).is_some());
        reg.capture_state(&mut p);
    }
    let rep = reg.report((1, 1)).unwrap();
    assert!(rep.blocks > 100, "{}", rep.blocks);
    assert_eq!(rep.busy_skips, 0);
    drop(player.finish());
    reg.shutdown();
}

/// A transport stop or seek resets the plug-ins on the audio thread. With a frozen worker that used to take the whole
/// command time limit (3 s measured).
#[test]
fn a_reset_does_not_wait_for_a_worker_that_does_not_answer() {
    use yamaar_plugin_engine::PluginProcessor;
    let b = bundle(&test_dir("live-reset-b"), "Fixture");
    let s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 256);
    let mut p = RemoteProcessor::create(s, "Gain", false).unwrap();
    let id = p.worker_pid();
    kill(id, "-STOP");
    let t = Instant::now();
    p.reset();
    let (mut l, mut r) = ([0.5f32; 256], [0.5f32; 256]);
    let _ = p.process(&mut l, &mut r, Transport::default(), &[], &[]);
    let took = t.elapsed();
    kill(id, "-CONT");
    assert!(took < Duration::from_millis(100), "{took:?}");
}

/// What was playing before a reset is not heard after it.
#[test]
fn nothing_from_before_a_reset_is_played_after_it() {
    use yamaar_plugin_engine::PluginProcessor;
    let b = bundle(&test_dir("live-reset2-b"), "Fixture");
    let s = RemoteSettings::new(worker(), b, *b"YamAarTestGain01", FS, 256);
    let mut p = RemoteProcessor::create(s, "Gain", false).unwrap();
    let block = |p: &mut RemoteProcessor, x: f32| {
        let (mut l, mut r) = ([x; 256], [x; 256]);
        p.process(&mut l, &mut r, Transport::default(), &[], &[])
            .unwrap();
        std::thread::sleep(Duration::from_millis(5));
        l
    };
    for _ in 0..6 {
        block(&mut p, 0.5);
    }
    assert!(
        block(&mut p, 0.5).iter().any(|x| *x != 0.0),
        "it was playing"
    );
    p.reset();
    for _ in 0..8 {
        let out = block(&mut p, 0.0);
        assert!(out.iter().all(|x| *x == 0.0), "an old block came through");
    }
}

/// Crash, Reactivate, crash, ... : each time the bundle is recorded, the settings survive, the record is cleared by the
/// reactivation, and no worker is left over.
#[test]
fn crash_and_reactivate_ten_times_keeps_the_settings_and_leaves_one_worker() {
    let (reg, cfg, b) = out_of_process("live-cycles", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let player = Player::start(reg.live_renderer(&p, &srcs, &settings(0.0)));
    let key = b[0].to_string_lossy().to_string();
    let tag = || Store::load(&cfg).0.find(&key).unwrap().tag.clone();
    let mut pids = Vec::new();
    for i in 0..10 {
        let v = 0.1 + i as f64 * 0.05;
        reg.set_parameter((1, 1), P_GAIN, v).unwrap();
        if i % 2 == 0 {
            reg.capture_state(&mut p); // in the odd rounds the value is only known here, not saved
        } else {
            std::thread::sleep(Duration::from_millis(20));
        }
        let id = pid(&reg, (1, 1));
        pids.push(id);
        kill(id, if i % 3 == 0 { "-ABRT" } else { "-KILL" });
        until("the crash was not noticed", || {
            !reg.service().crashed.is_empty()
        });
        assert_eq!(tag(), TAG_CRASHED);
        assert_eq!(reg.current_problems().len(), 1);
        // a save now asks the dead instance nothing and keeps what is known
        reg.capture_state(&mut p);
        reg.reactivate((1, 1)).unwrap();
        assert_eq!(tag(), TAG_OK);
        assert!(reg.current_problems().is_empty(), "nothing stale is shown");
        assert!(reg.capture_state(&mut p).is_empty());
        assert!(
            (saved_gain(&p) - v).abs() < 1e-9,
            "round {i}: {}",
            saved_gain(&p)
        );
    }
    pids.sort_unstable();
    pids.dedup();
    assert_eq!(pids.len(), 10, "a new process each time");
    let mine = pid(&reg, (1, 1));
    assert!(
        !pids.contains(&mine) && pids.iter().all(|p| !alive(*p)),
        "the old workers are gone and reaped"
    );
    assert!(!reg.report((1, 1)).unwrap().faulted);
    drop(player.finish());
    reg.shutdown();
}

/// A save while the worker is down says so when a change is lost, and the project keeps the settings last read.
#[test]
fn a_save_after_a_worker_failure_keeps_the_last_settings_and_names_what_is_missing() {
    let (reg, _, _) = out_of_process("live-lostsave", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let mut r = reg.live_renderer(&p, &srcs, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.4).unwrap();
    assert!(reg.capture_state(&mut p).is_empty());
    reg.set_parameter((1, 1), P_GAIN, 0.6).unwrap(); // never read back
    let (mut l, mut rr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    r.render_chunk(0, 256, &mut l, &mut rr);
    kill(pid(&reg, (1, 1)), "-KILL");
    until("the crash was not noticed", || {
        !reg.service().crashed.is_empty()
    });
    let notes = reg.capture_state(&mut p);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("changes made after that"), "{notes:?}");
    assert!((saved_gain(&p) - 0.4).abs() < 1e-9);
    // Reactivate knows the change
    reg.reactivate((1, 1)).unwrap();
    for c in 1..4 {
        r.render_chunk(c * 256, 256, &mut l, &mut rr);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(reg.capture_state(&mut p).is_empty());
    assert!((saved_gain(&p) - 0.6).abs() < 1e-9, "{}", saved_gain(&p));
    drop(r);
    reg.shutdown();
}

/// Two instances of one bundle: the crash of one does not take the other one's `in use` mark away.
#[test]
fn a_crash_of_one_instance_leaves_the_mark_of_the_other() {
    let (reg, cfg, b) = out_of_process("live-two", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let second = new_fx(&reg, 2, &gain_uid());
    track_mut(&mut p, 1).effects.push(second);
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let key = b[0].to_string_lossy().to_string();
    let entry = || Store::load(&cfg).0.find(&key).unwrap().clone();
    kill(pid(&reg, (1, 1)), "-KILL");
    until("the crash was not noticed", || {
        reg.service().crashed.contains(&(1, 1))
    });
    assert_eq!((entry().tag.as_str(), entry().in_use), (TAG_CRASHED, true));
    // the other one is removed: only now is the bundle free
    track_mut(&mut p, 1).effects.pop();
    let r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(!entry().in_use);
    reg.reactivate((1, 1)).unwrap();
    assert_eq!((entry().tag.as_str(), entry().in_use), (TAG_OK, true));
    drop((r, r2));
    reg.shutdown();
    assert!(!entry().in_use);
}

fn manager(cfg: &Path) -> PluginManager {
    PluginManager::open(cfg, Some(WorkerConfig::new(worker())))
}

fn full_rescan(cfg: &Path, reg: &PluginRegistry, bundles: &[std::path::PathBuf]) {
    let p = manager(cfg)
        .start_scan(ScanRequest {
            force: true,
            rescan_suspects: true,
            bundles: bundles.to_vec(),
            loaded: reg.with_catalog(|c| c.in_use_bundles()),
            ..Default::default()
        })
        .unwrap()
        .wait();
    assert_eq!(p.done, bundles.len(), "{:?}", p.lines);
    assert!(p.skipped_in_use.is_empty() && p.persist_errors.is_empty());
    reg.with_catalog(|c| c.refresh());
}

/// Full rescan with plug-ins loaded and playing: the healthy one keeps its worker and its sound, the crashed one comes back
/// with its settings, in the build that follows.
#[test]
fn a_full_rescan_during_playback_leaves_the_healthy_plugin_alone_and_brings_the_crashed_one_back() {
    let (reg, cfg, b) = out_of_process("live-rescan", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let second = new_fx(&reg, 2, &gain_uid());
    track_mut(&mut p, 1).effects.push(second);
    let player = Player::start(reg.live_renderer(&p, &srcs, &settings(0.0)));
    reg.set_parameter((1, 1), P_GAIN, 0.3).unwrap();
    reg.set_parameter((1, 2), P_GAIN, 0.7).unwrap();
    reg.capture_state(&mut p);
    reg.set_parameter((1, 1), P_GAIN, 0.45).unwrap(); // after the save: only known here when the worker goes
    std::thread::sleep(Duration::from_millis(30));
    let (healthy, crashed) = (pid(&reg, (1, 2)), pid(&reg, (1, 1)));
    kill(crashed, "-KILL");
    until("the crash was not noticed", || {
        !reg.service().crashed.is_empty()
    });
    full_rescan(&cfg, &reg, &b);
    let e = Store::load(&cfg).0.entries[0].clone();
    assert_eq!((e.tag.as_str(), e.in_use), (TAG_OK, true));
    let after = reg.after_scan();
    assert_eq!(after.renewed.len(), 1, "{after:?}");
    assert!(after.notes.is_empty(), "{after:?}");
    assert_eq!(pid(&reg, (1, 2)), healthy, "untouched by the scan");
    assert_eq!(reg.report((1, 2)).unwrap().busy_skips, 0);
    let r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    drop(player.finish());
    assert_eq!(pid(&reg, (1, 2)), healthy, "the same instance plays on");
    let rep = reg.report((1, 1)).unwrap();
    assert!(!rep.faulted && rep.backend.unwrap().worker_pid != crashed);
    assert!(reg.capture_state(&mut p).is_empty());
    assert!((saved_gain_of(&p, 0) - 0.45).abs() < 1e-9);
    assert!((saved_gain_of(&p, 1) - 0.7).abs() < 1e-9);
    assert!(
        reg.after_scan().renewed.is_empty(),
        "nothing is left to renew"
    );
    drop(r2);
    reg.shutdown();
    assert!(!Store::load(&cfg).0.entries[0].in_use);
}

/// The files of a loaded plug-in were replaced: after the scan the new version takes over with the old settings, the old one
/// playing until then. A new version that cannot run leaves the old one in place.
#[test]
fn a_replaced_plugin_is_swapped_after_the_scan_and_a_broken_new_version_is_not() {
    let (reg, cfg, b) = out_of_process("live-replace", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.35).unwrap();
    let old = pid(&reg, (1, 1));
    // an update as an installer does it: a new file in the place of the old one
    let so = b[0]
        .join("Contents")
        .join(ARCH_DIR)
        .join(module_file("Fixture"));
    let mut bytes = std::fs::read(&so).unwrap();
    bytes.extend_from_slice(b"new version");
    let tmp = so.with_extension("tmp");
    std::fs::write(&tmp, bytes).unwrap();
    put_in_place(&tmp, &so);
    full_rescan(&cfg, &reg, &b);
    assert_eq!(reg.after_scan().renewed.len(), 1);
    assert_eq!(pid(&reg, (1, 1)), old, "nothing happens before the build");
    let r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    let new = pid(&reg, (1, 1));
    assert_ne!(new, old);
    assert!((reg.parameter_value((1, 1), P_GAIN).unwrap() - 0.35).abs() < 1e-9);
    assert!(alive(old), "the old one lives as long as the old renderer");
    drop(r);
    until("the old worker stayed", || !alive(old));
    // now an update that no longer loads
    std::fs::write(&tmp, b"not a module").unwrap();
    put_in_place(&tmp, &so);
    full_rescan(&cfg, &reg, &b);
    let after = reg.after_scan();
    assert!(after.renewed.is_empty(), "{after:?}");
    assert!(after.notes[0].contains("left running"), "{after:?}");
    let r3 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(pid(&reg, (1, 1)), new);
    assert!(!reg.report((1, 1)).unwrap().faulted);
    drop((r2, r3));
    reg.shutdown();
}

/// A crash recorded while a scan of the same list is running survives the scan's writes, and the scan's results survive the
/// crash record.
#[test]
fn a_crash_during_a_scan_of_other_bundles_is_not_overwritten() {
    let (reg, cfg, b) = out_of_process("live-race", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let d = test_dir("live-race-more");
    let more: Vec<_> = (0..5).map(|i| bundle(&d, &format!("Other{i}"))).collect();
    let job = manager(&cfg)
        .start_scan(ScanRequest {
            force: true,
            bundles: more.clone(),
            ..Default::default()
        })
        .unwrap();
    until("the scan did not start", || job.progress().done >= 1);
    kill(pid(&reg, (1, 1)), "-KILL");
    until("the crash was not noticed", || {
        !reg.service().crashed.is_empty()
    });
    let done = job.wait();
    assert_eq!(done.done, more.len());
    let s = Store::load(&cfg).0;
    assert_eq!(s.find(&b[0].to_string_lossy()).unwrap().tag, TAG_CRASHED);
    for m in &more {
        assert_eq!(s.find(&m.to_string_lossy()).unwrap().tag, TAG_OK);
    }
    drop(r);
    reg.shutdown();
}

/// Track and effect numbers start at 1 in every project. A project opened after another one must get its own settings, not
/// the instance (or the kept settings) of the other project's insert with the same numbers.
#[test]
fn another_project_with_the_same_ids_gets_its_own_settings() {
    for remote in [true, false] {
        let (reg, _, _) = out_of_process(&format!("live-project-{remote}"), &["Fixture"]);
        if !remote {
            reg.set_backend(Backend::InProcess);
        }
        let (mut first, srcs) = one_insert(&reg, &gain_uid());
        let r = reg.live_renderer(&first, &srcs, &settings(0.0));
        reg.set_parameter((1, 1), P_GAIN, 0.1).unwrap();
        reg.capture_state(&mut first);
        let second = first.clone(); // holds 0.1
        reg.set_parameter((1, 1), P_GAIN, 0.9).unwrap();
        reg.capture_state(&mut first);
        reg.new_project();
        let r2 = reg.live_renderer(&second, &srcs, &settings(0.0));
        let v = reg.parameter_value((1, 1), P_GAIN).unwrap();
        assert!((v - 0.1).abs() < 1e-9, "remote {remote}: {v}");
        let mut again = second.clone();
        reg.capture_state(&mut again);
        assert!((saved_gain(&again) - 0.1).abs() < 1e-9);
        drop((r, r2));
        reg.shutdown();
    }
}

/// A plug-in that takes its worker down while it is loaded is tried once, not at every edit of the project.
#[test]
fn a_plugin_that_crashes_while_loading_is_not_started_again_by_every_build() {
    let (reg, cfg, b) = out_of_process("live-loadcrash", &["Tripwire"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    trip(&b[0], "load");
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(
        r.warnings[0].contains("ended while starting"),
        "{:?}",
        r.warnings
    );
    let key = b[0].to_string_lossy().to_string();
    assert_eq!(Store::load(&cfg).0.find(&key).unwrap().tag, TAG_CRASHED);
    // from now on the gate answers; no worker is started
    trip(&b[0], "");
    for _ in 0..3 {
        let r = reg.live_renderer(&p, &srcs, &settings(0.0));
        assert!(r.warnings[0].contains("suspect"), "{:?}", r.warnings);
        assert!(reg.keys().is_empty());
    }
    assert_eq!(reg.current_problems().len(), 1);
    assert!(!reg.problem((1, 1), &gain_uid()).is_empty());
    reg.shutdown();
}

/// A setting changed in the panel or by the plug-in is an unsaved change until it is saved; a meter that moves is not, and
/// neither is a recovery copy a save.
#[test]
fn changed_settings_count_as_unsaved_until_a_real_save() {
    let (reg, _, _) = out_of_process("live-unsaved", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let player = Player::start(reg.live_renderer(&p, &srcs, &settings(0.0)));
    let mut meter = 0;
    until("the level meter never moved", || {
        meter += reg.service().edits.len();
        meter > 2
    });
    assert!(!reg.has_unsaved_settings(), "a meter is not a setting");
    reg.set_parameter((1, 1), P_GAIN, 0.8).unwrap();
    assert!(reg.has_unsaved_settings());
    let mut copy = p.clone();
    reg.capture_changed(&mut copy);
    assert!((saved_gain(&copy) - 0.8).abs() < 1e-9);
    assert!(reg.has_unsaved_settings(), "a recovery copy is not a save");
    // nothing changed since: the next copy still has it, although the project does not
    let mut copy = p.clone();
    reg.capture_changed(&mut copy);
    assert!((saved_gain(&copy) - 0.8).abs() < 1e-9);
    reg.capture_state(&mut p);
    assert!(!reg.has_unsaved_settings());
    drop(player.finish());
    let errors: Vec<_> = reg
        .take_messages()
        .into_iter()
        .filter(|m| m.level == Level::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    reg.shutdown();
}

/// A worker from another build is refused before it has loaded any plug-in, and it is the worker that is blamed.
#[cfg(unix)] // the stand-ins are shell scripts
#[test]
fn a_worker_that_does_not_say_it_is_from_this_build_is_refused_and_the_plugin_is_not_blamed() {
    use std::os::unix::fs::PermissionsExt;
    use yamaar_plugin_engine::StartError;
    let (reg, cfg, b) = out_of_process("live-oldworker", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let dir = test_dir("live-oldworker-w");
    // what an older worker does with a link it cannot read, and a program that is something else
    for (name, body) in [("old", "exit 2"), ("other", "exit 0")] {
        let w = dir.join(name);
        std::fs::write(&w, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&w, std::fs::Permissions::from_mode(0o755)).unwrap();
        let s = RemoteSettings::new(w.clone(), b[0].clone(), *b"YamAarTestGain01", FS, 256);
        match RemoteProcessor::start(s, "Gain", false).err() {
            Some(StartError::Worker(e)) => {
                assert!(e.contains(name) && e.contains("build"), "{e}")
            }
            other => panic!("{other:?}"),
        }
        reg.set_backend(Backend::OutOfProcess { worker: w });
        let r = reg.live_renderer(&p, &srcs, &settings(0.0));
        assert!(!r.warnings.is_empty());
        assert_eq!(Store::load(&cfg).0.entries[0].tag, TAG_OK);
    }
    reg.shutdown();
}

/// The worker falls behind so far that blocks cannot be sent: a value set and a note ended meanwhile are not lost with them.
#[test]
fn a_change_made_while_the_worker_is_far_behind_still_arrives() {
    use yamaar_plugin_engine::PluginProcessor;
    use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
    let b = bundle(&test_dir("live-behind-b"), "Fixture");
    let run = |uid: &[u8; 16], name: &str, instrument: bool| {
        let s = RemoteSettings::new(worker(), b.clone(), *uid, FS, 256);
        RemoteProcessor::create(s, name, instrument).unwrap()
    };
    let ev = |kind| MidiEvent {
        offset: 0,
        channel: 0,
        kind,
    };
    let block = |p: &mut RemoteProcessor, e: &[MidiEvent]| {
        let (mut l, mut r) = ([0.5f32; 256], [0.5f32; 256]);
        let _ = p.process(&mut l, &mut r, Transport::default(), e, &[]);
    };
    let catch_up = |p: &mut RemoteProcessor| {
        kill(p.worker_pid(), "-CONT");
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(5));
            block(p, &[]);
        }
    };
    let mut gain = run(b"YamAarTestGain01", "Gain", false);
    block(&mut gain, &[]);
    kill(gain.worker_pid(), "-STOP");
    for _ in 0..12 {
        block(&mut gain, &[]);
    }
    assert!(gain.backend_stats().unwrap().saturated > 0);
    gain.param_handle().set_normalized(P_GAIN, 0.65);
    block(&mut gain, &[]); // cannot be sent
    catch_up(&mut gain);
    let s = gain.save_state().unwrap();
    let v = f64::from_le_bytes(s.component[1..9].try_into().unwrap());
    assert!((v - 0.65).abs() < 1e-9, "{v}");

    let mut synth = run(b"YamAarTestSynth1", "Synth", true);
    let on = MidiKind::NoteOn {
        pitch: 60,
        velocity: 100,
    };
    let off = MidiKind::NoteOff {
        pitch: 60,
        velocity: 0,
    };
    block(&mut synth, &[ev(on)]);
    until("the note", || {
        block(&mut synth, &[]);
        synth.sounding_notes() == 1
    });
    kill(synth.worker_pid(), "-STOP");
    for _ in 0..12 {
        block(&mut synth, &[]);
    }
    block(&mut synth, &[ev(off)]); // cannot be sent
    catch_up(&mut synth);
    assert_eq!(synth.sounding_notes(), 0, "a note hangs");
}

/// A plug-in taken out of the project is kept while a renderer may still run its tail: an undo gets the same instance
/// back, and once nothing holds it the control thread releases it.
#[test]
fn a_removed_plugin_is_kept_while_it_can_be_heard_and_then_released() {
    let (reg, _cfg, _b) = out_of_process("live-retire", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let mut without = p.clone();
    without.tracks.iter_mut().for_each(|t| t.effects.clear());
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let old = pid(&reg, (1, 1));
    let r2 = reg.live_renderer(&without, &srcs, &settings(0.0));
    assert_eq!(reg.retiring_instances(), 1);
    assert!(alive(old), "a renderer still holds it");
    reg.service();
    assert_eq!(reg.retiring_instances(), 1);
    // the undo
    let r3 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(pid(&reg, (1, 1)), old, "the same instance, not a new one");
    assert_eq!(reg.retiring_instances(), 0);
    let r4 = reg.live_renderer(&without, &srcs, &settings(0.0));
    drop((r, r3));
    reg.service();
    assert_eq!(reg.retiring_instances(), 0);
    until("the worker stayed", || !alive(old));
    drop((r2, r4));
    reg.shutdown();
}

/// A worker that dies in the middle of an edit, one in the chain and then one that is ringing out: the audio goes on
/// without waiting, stays finite, and the loss is reported.
#[test]
fn a_worker_that_dies_during_an_edit_does_not_hold_up_the_audio() {
    let (reg, _cfg, _b) = out_of_process("live-edit-crash", &["Fixture"]);
    let (mut p, srcs) = one_insert(&reg, &gain_uid());
    let second = new_fx(&reg, 2, &gain_uid());
    track_mut(&mut p, 1).effects.push(second);
    let mut swapped = p.clone();
    track_mut(&mut swapped, 1).effects.reverse();
    let mut one = swapped.clone();
    track_mut(&mut one, 1).effects.pop();

    let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    let mut at = 0i64;
    let mut worst = Duration::ZERO;
    let mut play = |renderer: &mut Renderer<'static>, blocks: usize| {
        for _ in 0..blocks {
            let t = Instant::now();
            renderer.render_chunk(at, 256, &mut l, &mut r);
            worst = worst.max(t.elapsed());
            assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 1.0));
            at += 256;
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let mut old = reg.live_renderer(&p, &srcs, &settings(0.0));
    play(&mut old, 8);
    let first = pid(&reg, (1, 1));
    // the reorder, and the worker dies with its fades and pipelines under way
    let mut new = reg.live_renderer(&swapped, &srcs, &settings(0.0));
    new.take_hosted(&mut old);
    kill(first, "-KILL");
    play(&mut new, 8);
    until("the crash was not noticed", || {
        !reg.service().crashed.is_empty()
    });
    // one is removed and dies while it rings
    reg.reactivate((1, 1)).unwrap();
    let mut back = reg.live_renderer(&swapped, &srcs, &settings(0.0));
    back.take_hosted(&mut new);
    play(&mut back, 8);
    let leaving = pid(&reg, (1, 1));
    let mut without = reg.live_renderer(&one, &srcs, &settings(0.0));
    without.take_hosted(&mut back);
    kill(leaving, "-KILL");
    play(&mut without, 16);
    drop((old, new, back));
    reg.service();
    play(&mut without, 8);
    assert!(worst < Duration::from_millis(100), "{worst:?}");
    drop(without);
    reg.service();
    until("a worker stayed", || !alive(first) && !alive(leaving));
    reg.shutdown();
}

/// When the engine is done with what a plug-in holds (its tail closed) it says so on the audio thread. In this process,
/// clearing means a call into the plug-in: only the request is noted there, the plug-in is not run until the control thread
/// has done the clearing, and then it processes again. With a worker process the audio thread only marks what the worker
/// is to do, so it goes on processing.
#[test]
fn a_plugin_in_this_process_is_cleared_by_the_control_thread_not_the_audio_thread() {
    for remote in [false, true] {
        let (reg, _cfg, _b) = out_of_process(&format!("live-clear-{remote}"), &["Fixture"]);
        if !remote {
            reg.set_backend(Backend::InProcess);
        }
        let effect = new_fx(&reg, 1, &gain_uid());
        let live = reg.live_provider();
        let mut fx = live
            .create(&HostedRequest {
                track_id: 1,
                effect: &effect,
                sample_rate: FS,
                max_block: 256,
            })
            .unwrap();
        reg.set_parameter((1, 1), P_GAIN, 0.1).unwrap();
        // the level that comes out for a level of 0.5 going in (a worker is a few blocks behind)
        let level = |fx: &mut Box<dyn HostedFx>| {
            let mut last = 0.0;
            for _ in 0..40 {
                let (mut l, mut r) = ([0.5f32; 256], [0.5f32; 256]);
                fx.process_hosted(
                    &mut l,
                    &mut r,
                    &HostBlock {
                        position: 0,
                        playing: true,
                        bpm: 120.0,
                        beat: None,
                        events: &[],
                        params: &[],
                        key: None,
                    },
                );
                last = l[255];
                std::thread::sleep(Duration::from_millis(2));
            }
            last
        };
        let processed = level(&mut fx);
        assert!(
            (processed - 0.5).abs() > 0.1,
            "the gain is heard: {processed}"
        );
        fx.clear_when_idle();
        let waiting = level(&mut fx);
        if remote {
            assert_eq!(waiting, processed, "remote");
        } else {
            assert_eq!(waiting, 0.5, "passed through: the plug-in is not run");
        }
        reg.service();
        assert_eq!(
            level(&mut fx),
            processed,
            "remote {remote}: cleared and back"
        );
        let traits = reg.traits();
        assert_eq!(traits.len(), 1);
        drop(fx);
        reg.shutdown();
    }
}

/// The second instance of a new order (`renew`): it starts from the running one's settings, the running one stays for the
/// renderer that is heard, a setting changed meanwhile reaches both, and it is released with that renderer. One that has
/// crashed is refused and reported instead.
#[test]
fn a_second_instance_for_a_new_order_runs_beside_the_first() {
    let (reg, _cfg, _b) = out_of_process("live-renew", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    reg.set_parameter((1, 1), P_GAIN, 0.3).ok();
    let mut old = reg.live_renderer(&p, &srcs, &settings(0.0));
    reg.set_parameter((1, 1), P_GAIN, 0.3).unwrap();
    // the level a renderer gives once what is on its way has arrived
    let level = |r: &mut Renderer<'static>| {
        let (mut l, mut rr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        let mut peak = 0.0f32;
        for k in 0..60 {
            r.render_chunk(k * 256, 256, &mut l, &mut rr);
            if k >= 40 {
                peak = l.iter().fold(peak, |m, x| m.max(x.abs()));
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        peak
    };
    let quiet = level(&mut old);
    assert!(quiet > 0.0);
    let first = pid(&reg, (1, 1));

    assert_eq!(reg.renew(&[(1, 1)]), 0, "nothing is refused");
    let mut new = reg.live_renderer(&p, &srcs, &settings(0.0));
    let second = pid(&reg, (1, 1));
    assert_ne!(first, second, "an instance of its own");
    assert!(alive(first) && alive(second));
    assert!(
        (level(&mut new) - quiet).abs() < 1e-4,
        "the same settings as the running one"
    );
    reg.set_parameter((1, 1), P_GAIN, 0.6).unwrap();
    let (a, b) = (level(&mut old), level(&mut new));
    assert!(
        a > quiet * 1.2,
        "the one that is heard took the setting: {a} {quiet}"
    );
    assert!((a - b).abs() < 1e-4, "both took it: {a} {b}");

    // (the next build without a new order keeps the second one)
    let again = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(pid(&reg, (1, 1)), second);
    drop(old);
    reg.service();
    until("the first instance stayed", || !alive(first));

    kill(second, "-KILL");
    let _ = level(&mut new);
    until("the crash was not noticed", || {
        !reg.service().crashed.is_empty()
    });
    let _ = reg.take_messages();
    assert_eq!(reg.renew(&[(1, 1)]), 1, "a crashed one cannot be doubled");
    assert!(reg
        .take_messages()
        .iter()
        .any(|m| m.level == Level::Error && m.text.contains("no second copy")));
    drop((new, again));
    reg.service();
    reg.shutdown();
}

/// When the second instance for a new order cannot be made (the module on disk is no longer usable), the running one goes on
/// in its new place and the user is told that the change may be heard. Nothing is asked for again at the next build.
#[test]
fn without_a_second_instance_the_running_one_is_kept_and_it_is_said() {
    let (reg, _cfg, b) = out_of_process("live-renew-none", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let r = reg.live_renderer(&p, &srcs, &settings(0.0));
    let first = pid(&reg, (1, 1));
    let so = b[0]
        .join("Contents")
        .join(ARCH_DIR)
        .join(module_file("Fixture"));
    let tmp = so.with_extension("tmp");
    std::fs::write(&tmp, b"not a module").unwrap();
    put_in_place(&tmp, &so);
    let _ = reg.take_messages();
    assert_eq!(reg.renew(&[(1, 1)]), 0);
    let r2 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(pid(&reg, (1, 1)), first, "the running instance is kept");
    assert!(alive(first));
    assert!(!reg.report((1, 1)).unwrap().faulted);
    let said = reg.take_messages();
    assert!(
        said.iter()
            .any(|m| m.level == Level::Error && m.text.contains("second copy could not be made")),
        "{:?}",
        said.iter().map(|m| &m.text).collect::<Vec<_>>()
    );
    let r3 = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(!reg.take_messages().iter().any(|m| m.level == Level::Error));
    drop((r, r2, r3));
    reg.shutdown();
}

/// The second instance of a new order is measured by two more instances on a thread of their own: the answer reaches
/// it, those two are released, and the ones that play are left alone. The same settings are not measured twice.
#[test]
fn a_second_instance_is_measured_beside_the_ones_that_play() {
    let (reg, _cfg, _b) = out_of_process("live-probe", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let old = reg.live_renderer(&p, &srcs, &settings(0.0));
    let first = pid(&reg, (1, 1));
    assert_eq!(reg.measured((1, 1)), None, "only second instances");
    assert_eq!(reg.renew(&[(1, 1)]), 0);
    let new = reg.live_renderer(&p, &srcs, &settings(0.0));
    let second = pid(&reg, (1, 1));
    until("the measurement did not end", || !reg.probing());
    // a gain holds nothing
    assert_eq!(reg.measured((1, 1)), Some(Memory::Frames(0)));
    assert_eq!(pid(&reg, (1, 1)), second);
    assert!(alive(first) && alive(second));
    drop(old);
    reg.service();
    until("the first instance stayed", || !alive(first));
    // again, with the same settings: answered at once
    assert_eq!(reg.renew(&[(1, 1)]), 0);
    let third = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert!(!reg.probing());
    assert_eq!(reg.measured((1, 1)), Some(Memory::Frames(0)));
    // a setting changed while it warms: what was measured with the old one is not gone by
    reg.set_parameter((1, 1), P_GAIN, 0.7).unwrap();
    assert_eq!(reg.measured((1, 1)), None);
    drop((new, third));
    reg.shutdown();
}

/// A second instance that dies while it warms: the one that is heard is the project's instance again, a rebuild is
/// asked for, and it keeps the settings.
#[test]
fn a_second_instance_that_dies_gives_way_to_the_running_one() {
    let (reg, _cfg, _b) = out_of_process("live-renew-dies", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let mut old = reg.live_renderer(&p, &srcs, &settings(0.0));
    let level = |r: &mut Renderer<'static>| {
        let (mut l, mut rr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        let mut peak = 0.0f32;
        for k in 0..60 {
            r.render_chunk(k * 256, 256, &mut l, &mut rr);
            if k >= 40 {
                peak = l.iter().fold(peak, |m, x| m.max(x.abs()));
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        peak
    };
    reg.set_parameter((1, 1), P_GAIN, 0.3).unwrap();
    let quiet = level(&mut old);
    let first = pid(&reg, (1, 1));
    assert_eq!(reg.renew(&[(1, 1)]), 0);
    let new = reg.live_renderer(&p, &srcs, &settings(0.0));
    let second = pid(&reg, (1, 1));
    until("the measurement did not end", || !reg.probing());
    reg.set_parameter((1, 1), P_GAIN, 0.6).unwrap();
    kill(second, "-KILL");
    let mut rebuild = false;
    until("the crash was not noticed", || {
        let report = reg.service();
        rebuild |= report.rebuild_needed;
        !report.crashed.is_empty()
    });
    assert!(rebuild);
    assert_eq!(pid(&reg, (1, 1)), first, "the running one is back");
    assert!(reg
        .take_messages()
        .iter()
        .any(|m| m.level == Level::Error && m.text.contains("second copy")));
    let mut again = reg.live_renderer(&p, &srcs, &settings(0.0));
    assert_eq!(pid(&reg, (1, 1)), first, "nothing else is made");
    assert!(!reg.report((1, 1)).unwrap().faulted);
    // the setting made while both ran is what the one that is back plays with
    let now = level(&mut again);
    assert!(now > quiet * 1.2, "{now} {quiet}");
    drop((old, new, again));
    reg.service();
    reg.shutdown();
}

/// Closing while a measurement runs ends it and waits for it; nothing is left behind.
#[test]
fn shutting_down_ends_a_measurement_that_runs() {
    let (reg, _cfg, _b) = out_of_process("live-probe-stop", &["Fixture"]);
    let (p, srcs) = one_insert(&reg, &gain_uid());
    let old = reg.live_renderer(&p, &srcs, &settings(0.0));
    let first = pid(&reg, (1, 1));
    assert_eq!(reg.renew(&[(1, 1)]), 0);
    let new = reg.live_renderer(&p, &srcs, &settings(0.0));
    let second = pid(&reg, (1, 1));
    drop((old, new));
    reg.shutdown();
    assert!(!reg.probing());
    until("a worker stayed", || !alive(first) && !alive(second));
}
