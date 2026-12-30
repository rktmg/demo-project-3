//! Looping the selected pattern alone (the Beat Station's PAT button) through the real shell with real mouse events (G01).
//!
//! AUTOMATED tests only. Back-end = `ManualBackend` (a TEST DOUBLE): they prove the wiring (buttons -> mode -> transport ->
//! what the engine renders) and say NOTHING about sound cards, audibility on real hardware or real timing.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{ClipKind, Project};
use yamaar_ui::app::TransportRequest;

mod support;
use support::mic::Mic;

const PLAY: (f32, f32) = (404.0 + 17.0, 9.0 + 17.0);
const STOP: (f32, f32) = (480.0 + 17.0, 9.0 + 17.0);
const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    _dir: PathBuf,
}

/// A song whose only pattern clip starts at beat 8 (4 s at 120 bpm): the song is silent for its first 4 s, a playing
/// pattern is not.
fn song() -> Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips.retain(|c| c.kind == ClipKind::Pattern);
    p.clips[0].start = 8.0;
    p.clips[0].length = 8.0;
    p
}

fn rig(name: &str, p: &Project) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-pat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 11)),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig {
        sh,
        manual,
        _dir: dir,
    }
}

impl Rig {
    fn click(&mut self, at: (f32, f32)) {
        self.sh.app.mouse_down(at.0, at.1);
        self.sh.app.mouse_up_at(Some(at));
        self.sh.pump(Some(Duration::ZERO));
    }

    /// Pulls `seconds` of audio (256-frame periods at 48 kHz), pumping the shell in between; the largest sample seen.
    fn run(&mut self, seconds: f64) -> f32 {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let mut out = vec![0.0f32; 512];
        let mut peak = 0.0f32;
        let blocks = (seconds * 48000.0 / 256.0) as usize;
        for i in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
            peak = out.iter().fold(peak, |a, x| a.max(x.abs()));
            if i % 32 == 0 {
                self.sh.pump(Some(Duration::ZERO));
            }
        }
        self.sh.pump(Some(Duration::ZERO));
        peak
    }

    fn beat_station(&mut self) {
        self.sh.app.studio.open_page = 5;
        self.sh.pump(Some(Duration::ZERO));
    }
    /// A click on the Beat Station's PAT button.
    fn toggle_pat(&mut self) {
        let z = yamaar_ui::studio::lower_zone_rect();
        let b = yamaar_ui::beatstation::PAT_BTN;
        self.click((z.x + b.x + b.w * 0.5, z.y + b.y + b.h * 0.5));
    }
    fn mode(&self) -> bool {
        self.sh.app.studio.pattern_mode
    }
    fn playing(&self) -> bool {
        self.sh.app.studio.header.playing
    }
    fn playhead(&self) -> f64 {
        self.sh.app.studio.view.playhead_beats
    }
    fn text(&self) -> String {
        yamaar_project::write_project_string(self.sh.project().unwrap())
    }
}

#[test]
fn song_is_the_default_and_the_buttons_switch_the_mode() {
    let mut r = rig("modes", &song());
    r.beat_station();
    assert!(!r.mode(), "a project opens in SONG");
    r.toggle_pat();
    assert!(r.mode());
    assert!(r.sh.app.studio.status_message.starts_with("PAT"));
    r.toggle_pat();
    assert!(!r.mode());
    assert!(r.sh.app.studio.status_message.starts_with("PAT off"));
    // the mode is not saved: the project text does not change
    let before = r.text();
    r.toggle_pat();
    r.toggle_pat();
    assert_eq!(r.text(), before);
}

#[test]
fn pat_plays_the_selected_pattern_in_a_loop_and_leaves_the_song_alone() {
    let mut r = rig("pat", &song());
    r.beat_station();
    r.toggle_pat();
    r.click(PLAY);
    assert!(r.playing());
    let first = r.run(1.0);
    assert!(first > 0.01, "the pattern plays at once: {first}");
    assert!(r.playing(), "still playing");
    assert_eq!(r.playhead(), 0.0, "the song playhead does not move");
    // the pattern is 2 s long: it loops, still audible after 5 s
    r.run(3.0);
    let later = r.run(1.0);
    assert!(later > 0.01, "the pattern loops: {later}");
    assert!(r.playing());
    assert_eq!(r.playhead(), 0.0);
    // Stop stops the pattern
    r.click(STOP);
    r.run(0.3);
    assert!(!r.playing());
    assert!(r.run(0.5) < 1e-6, "silent after Stop");
    assert_eq!(r.playhead(), 0.0);
}

#[test]
fn the_header_play_button_pauses_the_pattern_and_resumes_it() {
    let mut r = rig("pause", &song());
    r.beat_station();
    r.toggle_pat();
    r.click(PLAY);
    r.run(0.5);
    assert!(r.playing());
    r.click(PLAY);
    r.run(0.3);
    assert!(!r.playing(), "Play while playing pauses the pattern");
    assert!(r.run(0.5) < 1e-6);
    r.click(PLAY);
    assert!(r.run(0.5) > 0.01, "Play again resumes");
    assert!(r.playing());
}

#[test]
fn song_plays_the_project_after_pat_and_switching_stops_what_plays() {
    let mut r = rig("song", &song());
    r.beat_station();
    r.toggle_pat();
    r.click(PLAY);
    assert!(r.run(0.5) > 0.01);
    // SONG stops the pattern
    r.toggle_pat();
    r.run(0.3);
    assert!(!r.playing(), "switching to SONG stops the pattern");
    assert!(r.run(0.5) < 1e-6);
    // the song: silent for its first 4 s (the clip is at beat 8), then audible
    r.click(PLAY);
    assert!(r.playing());
    let early = r.run(3.0);
    assert!(early < 1e-6, "the song is silent before beat 8: {early}");
    assert!(
        r.playhead() > 4.0,
        "the song playhead follows: {}",
        r.playhead()
    );
    let late = r.run(2.0);
    assert!(late > 0.01, "the song plays its clip: {late}");
    // and PAT while the song plays pauses the song
    let at = r.playhead();
    r.toggle_pat();
    r.run(0.3);
    assert!(!r.playing(), "switching to PAT stops the song");
    assert!(
        (r.playhead() - at).abs() < 1.0,
        "the song stays where it was"
    );
}

#[test]
fn pat_without_a_pattern_says_why_and_does_not_play_the_song() {
    let mut r = rig("none", &song());
    r.beat_station();
    // no pattern at all, the way the model allows it: the clips that played one go with them
    r.sh.app.edit_project(|p| {
        let mut rack = yamaar_model::rack::Rack::read(&p.raw).expect("a rack");
        rack.patterns.clear();
        rack.selected_pattern = -1;
        rack.write(&mut p.raw);
        p.clips
            .retain(|c| c.kind != yamaar_model::ClipKind::Pattern);
    });
    r.toggle_pat();
    r.sh.app.requests.clear();
    r.click(PLAY);
    assert!(!r.playing());
    assert_eq!(
        r.sh.app.studio.status_message,
        "Create or select a pattern first."
    );
    assert!(!r.sh.app.requests.contains(&TransportRequest::Play));
}

#[test]
fn record_is_refused_in_pat_and_the_loop_survives_a_change_of_editor_tab() {
    let mut r = rig("rec", &song());
    r.beat_station();
    r.toggle_pat();
    r.click(RECORD);
    assert!(!r.sh.app.studio.header.recording);
    assert_eq!(
        r.sh.app.studio.status_message,
        "Turn PAT off (Beat Station) to record."
    );
    // another editor tab: the pattern still loops (the footer says so), and the Beat Station still shows PAT lit
    r.sh.app.studio.open_page = 0;
    r.click(PLAY);
    assert!(r.run(0.5) > 0.01);
    assert!(r.mode());
    r.click(STOP);
    r.beat_station();
    assert!(yamaar_ui::studio::beat_station_view(&r.sh.app.studio).loop_pattern);
    r.toggle_pat();
    assert!(!r.mode());
}

#[test]
fn the_song_continues_from_where_it_was_after_a_visit_to_pat() {
    let mut r = rig("resume", &song());
    r.beat_station();
    r.click(PLAY);
    r.run(3.0);
    r.click(PLAY); // pause
    r.run(0.3);
    assert!(!r.playing());
    let at = r.playhead();
    assert!(at > 4.0, "{at}");
    r.toggle_pat();
    r.click(PLAY);
    assert!(r.run(0.5) > 0.01);
    assert_eq!(
        r.playhead(),
        at,
        "the pattern does not move the song playhead"
    );
    r.toggle_pat();
    r.run(0.3);
    assert_eq!(r.playhead(), at);
    r.click(PLAY);
    r.run(0.5);
    assert!(
        r.playhead() > at && r.playhead() < at + 2.0,
        "the song resumed at {at}, now {}",
        r.playhead()
    );
}
