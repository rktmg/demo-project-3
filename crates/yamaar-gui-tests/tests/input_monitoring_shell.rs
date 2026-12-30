//! Input monitoring through the real shell (checkpoint 08be): an armed audio track with the monitor switch on opens the
//! input, and what the input delivers comes out of the output stream.
//!
//! AUTOMATED tests only. Back-end = `ManualBackend` + a scripted capture source (TEST DOUBLES): they prove the wiring
//! (track flags -> capture -> ring -> engine -> output buffer) and say NOTHING about real sound cards, microphones or the
//! delay a real pair of devices adds.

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

struct Rig {
    sh: StudioShell,
    manual: ManualBackend,
    dir: PathBuf,
}

fn rig(name: &str, armed: bool, monitor: bool, input_channel: i64) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-mon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manual = ManualBackend::default();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(manual.clone(), 5)),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    sh.app.studio.settings.requests.push(R::SetInput(Some(0)));
    sh.pump_settings();
    let mut p = Project::new("mon", "Mon");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = armed;
    vox.monitor_input = monitor;
    vox.input_channel = input_channel;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, manual, dir }
}

impl Rig {
    /// Pulls `blocks` output periods of 256 frames from the output stream; returns the largest sample and whether the
    /// left and right sides were always equal.
    fn pull(&self, blocks: usize) -> (f32, bool) {
        let cb = self.manual.last.lock().unwrap().clone().expect("a stream");
        let (mut peak, mut same) = (0.0f32, true);
        let mut out = vec![0.0f32; 512];
        for _ in 0..blocks {
            cb.lock().unwrap().process(&mut out, 2);
            for f in out.chunks(2) {
                peak = peak.max(f[0].abs()).max(f[1].abs());
                same &= f[0] == f[1];
            }
        }
        (peak, same)
    }

    /// Runs the shell and the output stream in real time until something is heard (or 10 s pass).
    fn hear(&mut self) -> Option<(f32, bool)> {
        self.hear_for(10)
    }

    /// The same, giving up after `secs` (for the cases where nothing must be heard).
    fn hear_for(&mut self, secs: u64) -> Option<(f32, bool)> {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            self.sh.pump(Some(Duration::ZERO));
            let (peak, same) = self.pull(4);
            if peak > 0.0 {
                return Some((peak, same));
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        None
    }

    fn set_track(&mut self, armed: bool, monitor: bool) {
        let t = &mut self.sh.app.studio.tracks[0];
        t.header.armed = armed;
        t.lane.input.monitor = monitor;
        self.sh.pump(Some(Duration::ZERO));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_armed_monitored_track_plays_the_input_while_the_transport_is_stopped() {
    let mut r = rig("on", true, true, 0);
    let (peak, same) = r.hear().expect("the input is heard");
    assert!(peak > 0.0);
    assert!(same, "a mono input is heard on both sides");
    let text = &r.sh.app.studio.status_message;
    assert!(text.starts_with("Monitoring: about "), "{text}");
}

#[test]
fn a_stereo_pair_keeps_its_two_sides_apart() {
    let mut r = rig("stereo", true, true, 0);
    r.sh.app.studio.tracks[0].lane.input.stereo = true;
    r.sh.pump(Some(Duration::ZERO));
    r.sh.settle_engine();
    let (_, same) = r.hear().expect("the input is heard");
    assert!(
        !same,
        "the scripted device gives channel 1 a different level than channel 0"
    );
}

#[test]
fn nothing_is_heard_when_not_armed_or_not_monitored() {
    for (armed, monitor) in [(false, true), (true, false)] {
        let mut r = rig("off", armed, monitor, 0);
        assert!(r.hear_for(2).is_none(), "armed={armed} monitor={monitor}");
        assert!(!r.sh.app.studio.status_message.starts_with("Monitoring"));
    }
}

#[test]
fn switching_the_monitor_off_silences_it_and_on_again_brings_it_back() {
    let mut r = rig("toggle", true, true, 0);
    assert!(r.hear().is_some());
    r.set_track(true, false);
    r.pull(8); // the rebuilt renderer is swapped in at the next buffer; what was in flight plays out
    r.pull(200);
    assert_eq!(r.pull(8).0, 0.0, "silent");
    r.set_track(true, true);
    assert!(r.hear().is_some(), "heard again");
}

#[test]
fn an_input_the_device_does_not_have_is_not_monitored() {
    let mut r = rig("badch", true, true, 5);
    assert!(r.hear_for(2).is_none());
    assert!(!r.sh.app.studio.status_message.starts_with("Monitoring"));
}

#[test]
fn recording_a_monitored_track_keeps_it_audible_and_still_records() {
    let mut r = rig("rec", true, true, 0);
    assert!(r.hear().is_some());
    r.sh.app.mouse_down(518.0 + 17.0, 9.0 + 17.0);
    r.sh.app.mouse_up_at(Some((518.0 + 17.0, 9.0 + 17.0)));
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.sh.is_recording(), "{}", r.sh.app.studio.status_message);
    assert!(r.hear().is_some(), "still heard while recording");
    let end = Instant::now() + Duration::from_secs(10);
    while r.sh.app.studio.view.playhead_beats < 1.0 && Instant::now() < end {
        r.sh.pump(Some(Duration::ZERO));
        r.pull(4);
        std::thread::sleep(Duration::from_millis(4));
    }
    r.sh.app.mouse_down(518.0 + 17.0, 9.0 + 17.0);
    r.sh.app.mouse_up_at(Some((518.0 + 17.0, 9.0 + 17.0)));
    let end = Instant::now() + Duration::from_secs(10);
    while r.sh.is_recording() && Instant::now() < end {
        r.sh.pump(Some(Duration::ZERO));
        r.pull(4);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(!r.sh.is_recording());
    assert!(
        !r.sh.project().unwrap().clips.is_empty(),
        "the take is a clip: {}",
        r.sh.app.studio.status_message
    );
    assert!(r.hear().is_some(), "monitoring resumes after the recording");
}
