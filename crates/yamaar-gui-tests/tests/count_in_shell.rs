//! Metronome, Record-button menu and count-in through the real shell (checkpoint 08bf).
//!
//! AUTOMATED tests only. Back-end = `ManualBackend` + a scripted capture source (TEST DOUBLES): they prove the wiring
//! (header button / menu -> project settings -> engine click, count-in -> transport start -> take position) and say
//! NOTHING about sound cards, the audibility of the click or real timing.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

mod support;
use support::mic::Mic;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);
const PLAY: (f32, f32) = (404.0 + 17.0, 9.0 + 17.0);
const METRONOME: (f32, f32) = (988.0 + 15.0, 10.0 + 16.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    dir: PathBuf,
}

fn rig(name: &str, metronome: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-cnt-{name}-{}", std::process::id()));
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
    let mut p = Project::new("cnt", "Cnt");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    p.settings.metronome_on = metronome;
    if name == "btn" {
        // something on the timeline, so that the transport does not stop at once (an empty project has no length)
        p.clips
            .push(yamaar_model::Clip::new_audio(30, 1, "", 0.0, 16.0));
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, manual, dir }
}

impl Rig {
    fn click(&mut self, at: (f32, f32)) {
        self.sh.app.mouse_down(at.0, at.1);
        self.sh.app.mouse_up_at(Some(at));
        self.sh.pump(Some(Duration::ZERO));
    }

    /// Pulls `blocks` periods of 256 frames from the output stream; the largest sample seen.
    fn pull(&self, blocks: usize) -> f32 {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        let mut peak = 0.0f32;
        for _ in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
            peak = out.iter().fold(peak, |a, x| a.max(x.abs()));
        }
        peak
    }

    /// Opens the Record button's menu and chooses the entry whose text starts with `text`.
    fn record_menu(&mut self, text: &str) {
        assert!(
            self.sh.app.context_click(RECORD.0, RECORD.1),
            "the menu opens"
        );
        let e = self
            .sh
            .app
            .popup_entries()
            .into_iter()
            .find(|e| e.0.starts_with(text))
            .unwrap_or_else(|| panic!("no entry {text}"));
        self.click((e.3, e.4));
    }

    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut StudioShell) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        let mut last = Instant::now();
        let mut owed = 0.0f64;
        while !done(&mut self.sh) {
            assert!(
                Instant::now() < end,
                "timed out: {what} (playhead {}, {})",
                self.sh.app.studio.view.playhead_beats,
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

    /// Records from bar 3 (beat 8) until the playhead passes beat 9, stops, waits for the files; returns the clip start.
    fn record_from_beat_8(&mut self) -> f64 {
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
        let p = self.sh.project().unwrap();
        assert!(!p.clips.is_empty(), "{}", self.sh.app.studio.status_message);
        p.clips.iter().map(|c| c.start).fold(f64::MAX, f64::min)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_metronome_button_is_a_project_setting_and_the_click_is_heard_while_playing() {
    let mut r = rig("btn", false);
    assert!(!r.sh.project().unwrap().settings.metronome_on);
    r.click(PLAY);
    assert!(r.pull(8) < 1e-6, "no metronome, nothing to hear");
    r.click(PLAY); // pause
    r.pull(8); // the engine takes the command at its next buffer; let it
    r.sh.pump(Some(Duration::ZERO));
    r.click(METRONOME);
    r.sh.settle_engine(); // the renderer with the click is built on the builder thread
    assert!(r.sh.app.studio.header.metronome_on);
    assert!(
        r.sh.project().unwrap().settings.metronome_on,
        "saved with the project"
    );
    r.click(PLAY);
    assert!(
        r.pull(400) > 0.01,
        "the click sounds (a beat is 0.5 s at 120 bpm)"
    );
}

#[test]
fn the_record_menu_sets_the_count_in_and_pre_roll() {
    let mut r = rig("menu", true);
    r.record_menu("Count-in: none");
    assert_eq!(r.sh.app.studio.header.count_in_bars, 0);
    assert_eq!(r.sh.app.studio.status_message, "No count-in.");
    assert_eq!(
        r.sh.project().unwrap().settings.count_in_bars,
        0,
        "saved with the project"
    );
    r.record_menu("Count-in: 2 bars");
    assert_eq!(
        r.sh.app.studio.status_message,
        "Count-in: 2 bars of clicks before recording starts."
    );
    assert_eq!(r.sh.project().unwrap().settings.count_in_bars, 2);
    assert!(!r.sh.app.studio.header.preroll_on);
    r.record_menu("Pre-roll");
    assert!(r.sh.app.studio.header.preroll_on);
    let punch = r.sh.app.context_click(RECORD.0, RECORD.1);
    assert!(punch);
    let e = r.sh.app.popup_entries();
    let punch = e.iter().find(|e| e.0.starts_with("Punch")).unwrap();
    assert!(punch.2 && !punch.1, "punch is available and off");
    assert!(
        e.iter().any(|e| e.0.starts_with("Pre-roll") && e.1),
        "pre-roll is ticked"
    );
    if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
        r.sh.render();
        r.sh.save_png(&format!("{dir}/record-menu.png")).unwrap();
    }
}

#[test]
fn with_the_metronome_on_the_transport_starts_a_bar_early_and_the_take_still_begins_at_the_playhead(
) {
    let mut r = rig("count", true);
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Recording after a 1-bar count-in ..."
    );
    assert!(
        (r.sh.app.studio.view.playhead_beats - 4.0).abs() < 0.3,
        "the transport starts at bar 2"
    );
    r.click(RECORD); // stop at once
    r.run_until("the files are written", |sh| !sh.is_recording());
}

#[test]
fn the_recorded_clip_starts_at_the_playhead_not_in_the_count_in() {
    let mut r = rig("take", true);
    let start = r.record_from_beat_8();
    assert!(
        start >= 8.0 - 1e-6,
        "the take starts at beat 8, not in the count-in: {start}"
    );
    assert!(start < 8.5, "and soon after it: {start}");
}

#[test]
fn pre_roll_without_the_metronome_starts_one_bar_early_without_the_count_in_text() {
    let mut r = rig("preroll", false);
    r.record_menu("Pre-roll");
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording());
    assert_eq!(r.sh.app.studio.status_message, "Recording ...");
    assert!((r.sh.app.studio.view.playhead_beats - 4.0).abs() < 0.3);
    r.click(RECORD);
    r.run_until("the files are written", |sh| !sh.is_recording());
}

#[test]
fn without_either_the_transport_starts_at_the_playhead() {
    let mut r = rig("plain", false);
    r.sh.app.set_playhead(8.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording());
    assert!((r.sh.app.studio.view.playhead_beats - 8.0).abs() < 0.3);
    r.click(RECORD);
    r.run_until("the files are written", |sh| !sh.is_recording());
}

#[test]
fn punch_records_only_the_loop_range() {
    let mut r = rig("punch", false);
    r.sh.app.studio.view.loop_start = 8.0;
    r.sh.app.studio.view.loop_end = 12.0;
    r.record_menu("Punch in / out");
    assert!(r.sh.app.studio.header.punch_on);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Punch on: only the loop range is recorded (set it with the loop markers)."
    );
    r.sh.app.set_playhead(6.0, false);
    r.click(RECORD);
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Recording (punch in / out at the loop range) ..."
    );
    r.run_until("the transport passes the punch-out point", |sh| {
        sh.app.studio.view.playhead_beats > 13.0
    });
    r.click(RECORD);
    r.run_until("the files are written", |sh| !sh.is_recording());
    let p = r.sh.project().unwrap();
    assert!(!p.clips.is_empty(), "{}", r.sh.app.studio.status_message);
    for c in &p.clips {
        assert!(c.start >= 8.0 - 1e-6, "starts at the punch-in: {}", c.start);
        assert!(
            c.start + c.length <= 12.0 + 1e-3,
            "ends at the punch-out: {}",
            c.start + c.length
        );
    }
}

#[test]
fn punch_refuses_a_playhead_after_the_loop_end_and_off_records_everything() {
    let mut r = rig("punch2", false);
    r.sh.app.studio.view.loop_start = 8.0;
    r.sh.app.studio.view.loop_end = 12.0;
    r.record_menu("Punch in / out");
    r.sh.app.set_playhead(13.0, false);
    r.click(RECORD);
    assert!(!r.sh.is_recording());
    assert!(!r.sh.app.studio.header.recording);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Punch recording: the playhead is after the punch-out point (loop end). Move it before the loop range."
    );
    r.record_menu("Punch in / out");
    assert_eq!(r.sh.app.studio.status_message, "Punch off.");
    assert!(!r.sh.app.studio.header.punch_on);
}

#[test]
fn the_options_menu_has_working_punch_and_pre_roll() {
    use yamaar_ui::appmenu::cmd;
    let mut r = rig("opts", false);
    r.sh.app.menu_command(cmd::OPT_PUNCH);
    r.sh.app.menu_command(cmd::OPT_PREROLL);
    assert!(r.sh.app.studio.header.punch_on && r.sh.app.studio.header.preroll_on);
    let st = r.sh.app.menu_state();
    assert!(st.punch && st.preroll, "ticked in the menu");
    r.sh.app.menu_command(cmd::OPT_PUNCH);
    assert!(!r.sh.app.studio.header.punch_on);
}

// CP08bk: "Show the recordings folder" and the header's pre-roll button.

static SHOWN: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

fn remember_shown(p: &std::path::Path) -> Result<(), String> {
    SHOWN.lock().unwrap().push(p.to_path_buf());
    Ok(())
}
fn cannot_show(_: &std::path::Path) -> Result<(), String> {
    Err("no file manager".into())
}

#[test]
fn show_the_recordings_folder_says_where_before_the_first_recording_and_opens_it_after() {
    let mut r = rig("folder", false);
    r.sh.set_folder_opener(remember_shown);
    r.record_menu("Show the recordings folder");
    let said = r.sh.app.studio.status_message.clone();
    assert!(
        said.starts_with("Nothing has been recorded in this project yet (recordings go to "),
        "{said}"
    );
    assert!(said.contains("Recordings"), "{said}");
    let folder = r.dir.join("Recordings").join("cnt");
    assert!(
        !SHOWN.lock().unwrap().contains(&folder),
        "no folder yet, nothing opened"
    );

    std::fs::create_dir_all(&folder).unwrap();
    r.record_menu("Show the recordings folder");
    assert!(SHOWN.lock().unwrap().contains(&folder), "the folder opens");

    r.sh.set_folder_opener(cannot_show);
    r.record_menu("Show the recordings folder");
    assert_eq!(
        r.sh.app.studio.status_message,
        "The recordings folder could not be shown: no file manager"
    );
}

#[test]
fn the_preroll_button_appears_when_the_header_has_room_and_toggles_pre_roll() {
    // at 1480 the original has no room for it
    let mut narrow = StudioShell::headless(1480, 900).expect("a system font");
    narrow.pump(Some(Duration::ZERO));
    narrow.app.mouse_down(1124.0 + 15.0, 26.0);
    narrow.app.mouse_up_at(Some((1124.0 + 15.0, 26.0)));
    assert!(!narrow.app.studio.header.preroll_on, "no button at 1480");

    let mut wide = StudioShell::headless(1560, 900).expect("a system font");
    wide.pump(Some(Duration::ZERO));
    for expect in [true, false] {
        wide.app.mouse_down(1124.0 + 15.0, 26.0);
        wide.app.mouse_up_at(Some((1124.0 + 15.0, 26.0)));
        assert_eq!(wide.app.studio.header.preroll_on, expect);
    }
    if let Ok(dir) = std::env::var("YAMAAR_SHOTS") {
        wide.app.studio.header.preroll_on = true;
        wide.render();
        wide.save_png(&format!("{dir}/header-preroll-1560.png"))
            .unwrap();
    }
}
