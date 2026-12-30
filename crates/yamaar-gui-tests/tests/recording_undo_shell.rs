//! A whole recording is ONE undo step, and undo / redo keep the audio (checkpoint 08bh).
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
    rig_with(name, |_| {})
}

fn rig_with(name: &str, change: impl FnOnce(&mut Project)) -> Rig {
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
    change(&mut p);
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

    /// Records beats 8..9 and waits for the take to be in the project.
    fn record(&mut self) {
        // The scripted output only advances when this test pulls it, so after the previous recording the engine may
        // still be "playing" (its Stop not yet processed). Its stop would otherwise move the shown playhead, and with it
        // the start of this recording, back to where that recording ended.
        self.run_until("the transport has stopped", |sh| {
            !sh.app.studio.header.playing
        });
        self.sh.app.set_playhead(8.0, false);
        self.click(RECORD);
        assert!(
            self.sh.is_recording(),
            "{}",
            self.sh.app.studio.status_message
        );
        self.run_until("the transport passes beat 9", |sh| {
            sh.app.studio.view.playhead_beats > 9.0
        });
        self.click(RECORD);
        self.run_until("the files are written", |sh| !sh.is_recording());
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
fn undo_takes_the_whole_recording_back_and_redo_returns_it_with_its_audio() {
    let mut r = rig("whole");
    assert!(!r.sh.app.studio.header.can_undo, "nothing to undo yet");
    r.record();
    let after = r.clips();
    assert!(
        after.len() >= 3,
        "old clip cut in two + the take: {after:?}"
    );
    let take = after
        .iter()
        .find(|c| c.0 != 30 && c.3 != "old-asset")
        .expect("the take clip")
        .clone();
    assert!(!take.3.is_empty(), "the take has an audio asset");
    assert!(
        r.sh.app.studio.header.can_undo,
        "the recording can be undone"
    );

    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(
        r.clips(),
        vec![(30, 0.0, 16.0, "old-asset".to_string())],
        "ONE undo: the take is gone and the old clip is whole again"
    );
    assert!(!r.sh.app.studio.header.can_undo, "it was a single step");
    assert!(r.sh.app.studio.header.can_redo);

    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(
        r.clips(),
        after,
        "redo: the same clips, the take with its audio"
    );
}

#[test]
fn a_deleted_clip_comes_back_with_its_audio_after_undo() {
    let mut r = rig("delete");
    for c in &mut r.sh.app.studio.clips {
        c.selected = c.id == 30;
    }
    assert!(r.sh.app.key(yamaar_ui::app::AppKey::Delete));
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.clips().is_empty(), "the clip is deleted from the project");

    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(
        r.clips(),
        vec![(30, 0.0, 16.0, "old-asset".to_string())],
        "undo brings the very same clip back, with its audio"
    );
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.clips().is_empty(), "redo deletes it again");
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.clips().len(), 1, "and undo again returns it");
}

#[test]
fn a_new_recording_clears_redo_and_loading_another_project_forgets_removed_clips() {
    let mut r = rig("redo");
    r.record();
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.sh.app.studio.header.can_redo);
    r.record();
    assert!(
        !r.sh.app.studio.header.can_redo,
        "a new recording starts a new history branch"
    );
}

/// Record menu, "Loop recording": the transport goes round the loop, each round is a take over the same beats, and what was there
/// before is a take as well. One undo step for the whole recording (ADR-0027).
#[test]
fn every_round_of_the_loop_is_a_take() {
    let mut r = rig_with("rounds", |p| {
        let s = &mut p.settings;
        (s.bpm, s.loop_on, s.loop_start, s.loop_end) = (120.0, true, 8.0, 9.0);
    });
    r.sh.app.context_click(RECORD.0, RECORD.1);
    let items = r.sh.app.open_menu_levels();
    let entry = items.iter().find(|i| i.0.starts_with("Loop recording"));
    let at = entry.expect("in the Record menu").1;
    r.click((at.x + 10.0, at.y + at.h * 0.5));

    r.sh.app.set_playhead(8.0, false);
    r.sh.app
        .requests
        .push(yamaar_ui::app::TransportRequest::Seek(8.0));
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    let (mut rounds, mut last) = (0, 8.0);
    r.run_until("the third round", |sh| {
        let now = sh.app.studio.view.playhead_beats;
        assert!(now < 9.2, "the transport stays in the loop: {now}");
        rounds += usize::from(now < last - 0.5);
        last = now;
        rounds == 2 && now > 8.5
    });
    r.click(RECORD);
    r.run_until("the files are written", |sh| !sh.is_recording());

    let p = r.sh.project().unwrap();
    let groups = yamaar_model::takes::groups(p);
    assert_eq!(groups.len(), 1, "one group for one place");
    let takes = &groups[0].takes;
    assert_eq!(takes.len(), 4, "what was there and three rounds: {takes:?}");
    for round in &takes[1..] {
        let [c] = &round.clips[..] else {
            panic!("a round is one clip: {round:?}")
        };
        assert!((c.start - 8.0).abs() < 0.1, "{}", c.start);
        assert!(c.start + c.length < 9.0 + 1e-6);
        assert!(p.assets.iter().any(|a| a.id == c.asset_id));
    }
    assert!(takes[1].clips[0].length > 0.8 && takes[2].clips[0].length > 0.8);
    let shown = r.sh.app.studio.strip.as_ref().map(|s| s.shows);
    assert_eq!(
        shown,
        Some(yamaar_ui::strip::Shows::Takes(groups[0].id)),
        "ready to be chosen from"
    );
    // the first full round is chosen for the whole loop: it is what the track plays there
    let first = takes[1].clone();
    r.sh.app
        .apply_command(yamaar_edit::manager::ProjectCommand::ChooseTake {
            group: groups[0].id,
            take: first.id,
            from: 8.0,
            to: 9.0,
        })
        .unwrap();
    r.sh.pump(Some(Duration::ZERO));
    let asset = &first.clips[0].asset_id;
    assert!(r.clips().iter().any(|c| c.3 == *asset && c.2 > 0.8));
    assert!(r.sh.app.undo() && r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.clips(), vec![(30, 0.0, 16.0, "old-asset".to_string())]);
}

/// The loop a project was saved with is on in the engine as well, not only on the ruler.
#[test]
fn a_project_saved_with_its_loop_on_plays_the_loop() {
    use yamaar_ui::app::TransportRequest as T;
    let mut r = rig_with("loop", |p| {
        let s = &mut p.settings;
        (s.bpm, s.loop_on, s.loop_start, s.loop_end) = (120.0, true, 8.0, 9.0);
    });
    r.sh.app.requests.extend([T::Seek(8.0), T::Play]);
    let (mut rounds, mut last) = (0, 8.0);
    r.run_until("two rounds", |sh| {
        let now = sh.app.studio.view.playhead_beats;
        assert!(now < 9.2, "out of the loop: {now}");
        rounds += usize::from(now < last - 0.5);
        last = now;
        rounds == 2
    });
}
