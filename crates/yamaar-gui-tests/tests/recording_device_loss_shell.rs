//! Campaign 8: the input device disappears in the middle of a recording (SIMULATED).
//!
//! AUTOMATED tests only. Back-end = `ManualBackend` + a scripted capture source (TEST DOUBLES): they prove the undo
//! wiring between the finished recording, the Studio history and the project. They say nothing about sound cards.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

mod support;
use support::mic::Mic;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    dir: PathBuf,
}

/// A project with an armed track and an old clip (id 30, beats 0..16) that a take at beat 8 will cut in two.
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-rundo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    sh.app.studio.settings.requests.push(R::SetInput(Some(0)));
    sh.pump_settings();
    let mut p = Project::new("rundo", "Rundo");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    p.clips.push(Clip::new_audio(30, 1, "old-asset", 0.0, 16.0));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history(); // as the File > Open path does
    Rig { sh, manual, dir }
}

impl Rig {
    fn click(&mut self, at: (f32, f32)) {
        self.sh.app.mouse_down(at.0, at.1);
        self.sh.app.mouse_up_at(Some(at));
        self.sh.pump(Some(Duration::ZERO));
    }

    fn pull(&self, blocks: usize) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        for _ in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
        }
    }

    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(&mut self.sh) {
            assert!(
                Instant::now() < end,
                "timed out: {what} ({})",
                self.sh.app.studio.status_message
            );
            owed += last.elapsed().as_secs_f64() * 48000.0;
            last = Instant::now();
            let blocks = (owed / 256.0) as usize;
            owed -= (blocks * 256) as f64;
            self.pull(blocks);
            self.sh.pump(Some(Duration::ZERO));
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// (id, start, length, asset) of the project's clips, by start.
    fn clips(&self) -> Vec<(i64, f64, f64, String)> {
        let mut v: Vec<_> = self
            .sh
            .project()
            .unwrap()
            .clips
            .iter()
            .map(|c| (c.id, c.start, c.length, c.asset_id.clone()))
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn losing_the_input_device_mid_recording_keeps_what_was_captured_as_one_undo_step() {
    let mut r = rig("lost");
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    r.run_until("the transport passes beat 8.5", |sh| {
        sh.app.studio.view.playhead_beats > 8.5
    });
    support::mic::unplug_input(true); // the device disappears; the Record button is still on
    r.run_until("the recording ends by itself", |sh| !sh.is_recording());
    support::mic::unplug_input(false);
    let msg = r.sh.app.studio.status_message.clone();
    assert!(
        msg.contains("audio device stopped or changed"),
        "the loss is said to the user, not swallowed: {msg}"
    );
    assert!(
        !r.sh.app.studio.header.recording,
        "the Record button is off"
    );
    let after = r.clips();
    let take = after
        .iter()
        .find(|c| c.0 != 30 && c.3 != "old-asset")
        .expect("what was captured before the loss is kept as a take");
    assert!(!take.3.is_empty(), "the take has its audio asset");
    assert!(
        r.sh.project()
            .unwrap()
            .assets
            .iter()
            .any(|a| a.id == take.3),
        "the asset is in the project"
    );
    // exactly one undo step, and the exact project comes back
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.clips(), vec![(30, 0.0, 16.0, "old-asset".to_string())]);
    assert!(!r.sh.app.studio.header.can_undo);
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.clips(), after);
    assert_eq!(
        r.sh.app.manager.as_ref().unwrap().unnamed_steps(),
        0,
        "no unnamed history step"
    );
}
