//! What the shell does while an input or output is in use and something changes: another input is chosen, the device goes, the
//! system moves the stream, a sound service starts late. The back-end is a TEST DOUBLE whose streams say which device they are
//! on and deliver a constant level per input, so that what is heard and recorded shows where it came from. Nothing here says
//! anything about real devices; the same with real sound servers is in `recording_real_server.rs`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::capture::{CaptureStream, ReadReport, Source};
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::*;
use yamaar_midi_io::scripted::Scripted;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::settings::SettingsRequest as R;

const RECORD: (f32, f32) = (518.0 + 17.0, 9.0 + 17.0);

struct World {
    outputs: Vec<DeviceInfo>,
    inputs: Vec<DeviceInfo>,
    /// Inputs opened so far, and how many are open.
    opened: Vec<String>,
    open_now: usize,
    /// Where the output stream says it is (`None` = where it was opened; the default output is `default_is`).
    output_moved: Option<String>,
    default_is: String,
    /// Where every capture stream says it is, and is.
    input_moved: Option<String>,
    /// The next period of every capture stream fails.
    lose_input: bool,
    input_rates: Vec<u32>,
    outputs_opened: usize,
}

#[derive(Clone)]
struct Os(Arc<Mutex<World>>, ManualBackend);

fn level(id: &str) -> f32 {
    if id == "A" {
        0.2
    } else {
        0.7
    }
}

struct Input {
    id: String,
    w: Arc<Mutex<World>>,
    channels: usize,
}
impl Source for Input {
    fn prepare(&mut self) -> AudioResult<()> {
        Ok(())
    }
    fn read_period(&mut self, out: &mut [f32]) -> AudioResult<ReadReport> {
        let frames = out.len() / self.channels;
        std::thread::sleep(Duration::from_micros(frames as u64 * 1_000_000 / 48000));
        let w = self.w.lock().unwrap();
        if w.lose_input {
            return Err(AudioError::StreamFailed("the device was reset".into()));
        }
        out.fill(level(w.input_moved.as_deref().unwrap_or(&self.id)));
        Ok(ReadReport::default())
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        self.w.lock().unwrap().open_now -= 1;
    }
}

struct Output(Box<dyn OutputStream>, Arc<Mutex<World>>, Option<String>);
impl OutputStream for Output {
    fn start(&mut self) -> AudioResult<()> {
        self.0.start()
    }
    fn stop(&mut self) -> AudioResult<()> {
        self.0.stop()
    }
    fn config(&self) -> StreamConfig {
        self.0.config()
    }
    fn latency_frames(&self) -> u32 {
        self.0.latency_frames()
    }
    fn device_id(&self) -> Option<String> {
        let w = self.1.lock().unwrap();
        w.output_moved.clone().or_else(|| self.2.clone())
    }
    fn xruns(&self) -> u64 {
        0
    }
    fn take_error(&mut self) -> Option<AudioError> {
        self.0.take_error()
    }
}

impl AudioBackend for Os {
    fn name(&self) -> &'static str {
        "double"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.0.lock().unwrap().outputs.clone())
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.0.lock().unwrap().inputs.clone())
    }
    fn capabilities(&self, _: Option<&str>) -> AudioResult<Capabilities> {
        self.1.capabilities(None)
    }
    fn input_capabilities(&self, _: &str) -> AudioResult<Capabilities> {
        Ok(Capabilities {
            sample_rates: self.0.lock().unwrap().input_rates.clone(),
            buffer_sizes: vec![],
        })
    }
    fn open_input(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        let id = id.expect("never the default input").to_string();
        let mut w = self.0.lock().unwrap();
        w.opened.push(id.clone());
        w.open_now += 1;
        let source = Input {
            id: id.clone(),
            w: self.0.clone(),
            channels: c.channels as usize,
        };
        let world = self.0.clone();
        let info = StreamInfo {
            driver: "double-in",
            device: Some(Arc::new(move || {
                let w = world.lock().unwrap();
                Some(w.input_moved.clone().unwrap_or_else(|| id.clone()))
            })),
            ..Default::default()
        };
        Ok(Box::new(
            CaptureStream::new(c, Box::new(source), cb).with_info(info),
        ))
    }
    fn open_output(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        let s = self.1.open_output(None, c, cb)?;
        let mut w = self.0.lock().unwrap();
        w.outputs_opened += 1;
        let on = id.map_or_else(|| w.default_is.clone(), str::to_string);
        Ok(Box::new(Output(s, self.0.clone(), Some(on))))
    }
}

fn dev(id: &str, name: &str, is_default: bool) -> DeviceInfo {
    DeviceInfo {
        id: id.into(),
        name: name.into(),
        backend: "double",
        is_default,
        ..Default::default()
    }
}

struct Rig {
    sh: StudioShell,
    os: Os,
    dir: PathBuf,
}

/// A project with one armed audio track; `Mic A` is the chosen input.
fn rig(name: &str, monitor: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-trans-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let os = Os(
        Arc::new(Mutex::new(World {
            outputs: vec![dev("spk", "Speakers", true), dev("usb", "Interface", false)],
            inputs: vec![dev("A", "Mic A", true), dev("B", "Mic B", false)],
            opened: vec![],
            open_now: 0,
            output_moved: None,
            default_is: "spk".into(),
            input_moved: None,
            lose_input: false,
            input_rates: vec![44100, 48000],
            outputs_opened: 0,
        })),
        ManualBackend::default(),
    );
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(os.clone()),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    let mut p = Project::new("trans", "Trans");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    vox.monitor_input = monitor;
    vox.input_channel = 0;
    p.tracks = vec![vox, Track::new(2, "Master", TrackKind::Master)];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut r = Rig { sh, os, dir };
    r.request(R::SetInput(Some(0)));
    r.sh.load_project(path.to_str().unwrap(), true).unwrap();
    r.sh.pump(Some(Duration::ZERO));
    r
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn world<T>(&self, f: impl FnOnce(&mut World) -> T) -> T {
        f(&mut self.os.0.lock().unwrap())
    }
    fn request(&mut self, r: R) {
        self.sh.app.studio.settings.requests.push(r);
        self.sh.pump_settings();
    }
    /// Runs the window's frames and the output device in real time; returns the last peak that was heard.
    fn run(&mut self, time: Duration) -> f32 {
        let end = Instant::now() + time;
        let (mut last, mut owed, mut peak) = (Instant::now(), 0.0, 0.0f32);
        while Instant::now() < end {
            self.sh.pump(Some(Duration::ZERO));
            owed += last.elapsed().as_secs_f64() * 48000.0;
            last = Instant::now();
            let cb = self.os.1.last.lock().unwrap().clone().expect("a stream");
            let mut out = vec![0.0f32; 512];
            while owed >= 256.0 {
                owed -= 256.0;
                cb.lock().unwrap().process(&mut out, 2);
                peak = out.iter().fold(0.0, |a, b| a.max(b.abs()));
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        peak
    }
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Rig, f32) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let peak = self.run(Duration::from_millis(30));
            if done(self, peak) {
                return;
            }
            assert!(
                Instant::now() < end,
                "timed out: {what}; heard {peak}; {}",
                self.status()
            );
        }
    }
    fn hears(&mut self, id: &str) {
        self.until(id, |_, p| (p - level(id)).abs() < 0.05);
    }
    fn record(&mut self) {
        self.sh.app.mouse_down(RECORD.0, RECORD.1);
        self.sh.app.mouse_up_at(Some(RECORD));
        self.sh.pump(Some(Duration::ZERO));
        assert!(self.sh.is_recording(), "{}", self.status());
        self.run(Duration::from_millis(1200));
    }
    fn status(&self) -> String {
        self.sh.app.studio.status_message.clone()
    }
    fn shown_input(&self) -> (String, String) {
        let a = &self.sh.app.studio.settings.audio;
        (a.input_name(), a.inputs_text())
    }
    fn info(&self) -> String {
        self.sh.app.studio.settings.audio.info.clone()
    }
    /// The recording ends by itself, says `why`, and the one take in the project holds only `Mic A`.
    fn ended_with_a_take_of_a(&mut self, why: &str) {
        self.until("the recording ends by itself", |r, _| !r.sh.is_recording());
        assert!(self.status().contains(why), "{}", self.status());
        assert!(!self.sh.app.studio.header.recording, "the button is off");
        let clips = &self.sh.project().unwrap().clips;
        assert_eq!(clips.len(), 1, "the take is in the project");
        assert!(clips[0].length > 1.0, "{} beats", clips[0].length);
        let files = wavs(&self.dir);
        assert_eq!(files.len(), 1);
        let w = yamaar_media::wav::read(&std::fs::read(&files[0]).unwrap()).unwrap();
        let x = &w.channels[0];
        assert!(x.len() > 24000, "{} samples", x.len());
        let foreign = x.iter().filter(|v| **v > 0.4).count();
        assert_eq!(foreign, 0, "nothing of another input is in the file");
        assert!(x.iter().filter(|v| (**v - 0.2).abs() < 0.01).count() > 24000);
    }
}

fn wavs(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(wavs(&p));
        } else if p.extension().is_some_and(|x| x == "wav") {
            v.push(p);
        }
    }
    v
}

// ---- monitoring ----

#[test]
fn choosing_another_input_while_monitoring_switches_to_it_at_once() {
    let mut r = rig("mon-switch", true);
    r.hears("A");
    assert!(r
        .shown_input()
        .1
        .starts_with("Active input: Mic A (driver: double-in)."));
    r.request(R::SetInput(Some(1)));
    r.hears("B");
    assert_eq!(r.shown_input().0, "Mic B");
    assert!(r
        .shown_input()
        .1
        .starts_with("Active input: Mic B (driver: double-in)."));
    assert_eq!(
        r.world(|w| (w.opened.clone(), w.open_now)),
        (vec!["A".into(), "B".into()], 1)
    );
    // and back, and to nothing, and on again: never touching the monitor switch
    r.request(R::SetInput(Some(0)));
    r.hears("A");
    r.request(R::SetInput(None));
    r.until("silence", |_, p| p == 0.0);
    assert_eq!(r.world(|w| w.open_now), 0, "No Input closes the device");
    assert!(r.shown_input().1.starts_with("Active input: No Input"));
    r.request(R::SetInput(Some(1)));
    r.hears("B");
}

#[test]
fn a_monitored_input_that_goes_is_silent_and_comes_back_by_itself() {
    let mut r = rig("mon-gone", true);
    r.hears("A");
    // the server goes on delivering, from the other microphone
    let a = r.world(|w| {
        w.input_moved = Some("B".into());
        w.inputs.remove(0)
    });
    r.sh.pump_devices();
    r.run(Duration::from_millis(200));
    assert_eq!(
        r.run(Duration::from_millis(100)),
        0.0,
        "never the other one"
    );
    assert_eq!(r.world(|w| w.open_now), 0);
    r.world(|w| {
        w.input_moved = None;
        w.inputs.insert(0, a);
    });
    r.sh.pump_devices();
    r.hears("A");
}

#[test]
fn a_monitored_input_that_was_reset_is_opened_again() {
    let mut r = rig("mon-reset", true);
    r.hears("A");
    r.world(|w| w.lose_input = true);
    r.until("the loss is said", |r, _| {
        r.status().contains("the input device was lost")
    });
    r.world(|w| w.lose_input = false);
    r.hears("A");
    assert_eq!(r.world(|w| w.open_now), 1);
}

// ---- recording ----

#[test]
fn choosing_another_input_ends_the_recording_and_keeps_the_take() {
    let mut r = rig("rec-switch", false);
    r.record();
    r.request(R::SetInput(Some(1)));
    // the page never says B while A is recorded: the input is closed in the same step
    assert_eq!(r.world(|w| w.open_now), 0);
    assert!(
        r.shown_input().1.starts_with("Chosen input: Mic B."),
        "{:?}",
        r.shown_input()
    );
    r.ended_with_a_take_of_a("the input was changed to \"Mic B\"");
    assert_eq!(r.world(|w| w.opened.clone()), ["A"], "B was not recorded");
}

#[test]
fn with_monitoring_on_the_new_input_is_heard_after_the_recording_ended() {
    let mut r = rig("rec-mon", true);
    r.hears("A");
    r.record();
    r.request(R::SetInput(Some(1)));
    r.ended_with_a_take_of_a("the input was changed to \"Mic B\"");
    r.hears("B");
}

#[test]
fn choosing_no_input_ends_the_recording() {
    let mut r = rig("rec-none", false);
    r.record();
    r.request(R::SetInput(None));
    r.ended_with_a_take_of_a("No Input was chosen");
}

#[test]
fn an_input_that_leaves_the_list_ends_the_recording_although_its_stream_reports_no_error() {
    let mut r = rig("rec-gone", false);
    r.record();
    r.world(|w| w.inputs.remove(0));
    r.sh.pump_devices();
    r.ended_with_a_take_of_a("the input \"Mic A\" was disconnected");
    assert_eq!(r.world(|w| w.open_now), 0);
}

/// The system moves the stream while the chosen input is still there (somebody did it in the sound settings).
#[test]
fn a_stream_the_system_moved_to_another_input_ends_the_recording() {
    let mut r = rig("rec-moved", false);
    r.record();
    r.world(|w| w.input_moved = Some("B".into()));
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.world(|w| w.open_now), 0, "closed with the next frame");
    r.until("the recording ends", |r, _| !r.sh.is_recording());
    assert!(
        r.status()
            .contains("the system switched from \"Mic A\" to another input"),
        "{}",
        r.status()
    );
    assert_eq!(r.sh.project().unwrap().clips.len(), 1);
}

#[test]
fn an_input_that_fails_ends_the_recording_with_the_reason() {
    let mut r = rig("rec-fail", false);
    r.record();
    r.world(|w| w.lose_input = true);
    r.ended_with_a_take_of_a("the audio device stopped or changed");
    assert!(
        r.status().contains("the device was reset"),
        "{}",
        r.status()
    );
}

#[test]
fn changing_the_output_or_the_rate_ends_the_recording_and_says_why() {
    for (name, change) in [
        ("rec-out", R::SetOutput(Some(1))),
        ("rec-rate", R::SetRate(44100)),
    ] {
        let mut r = rig(name, false);
        r.record();
        r.request(change);
        r.ended_with_a_take_of_a("the audio settings were changed");
    }
    // a change that is refused leaves the recording alone
    let mut r = rig("rec-refused", false);
    r.world(|w| w.input_rates = vec![48000]);
    r.request(R::RefreshAudio);
    r.record();
    r.request(R::SetRate(44100));
    assert!(r.sh.is_recording());
    let status = &r.sh.devices().unwrap().status;
    assert!(
        status.contains("\"Mic A\" does not accept 44100 Hz"),
        "{status}"
    );
    assert_eq!(r.world(|w| w.open_now), 1);
}

// ---- which output really plays ----

#[test]
fn the_page_names_the_output_the_stream_is_on() {
    let mut r = rig("out-name", false);
    r.run(Duration::from_millis(50));
    assert!(
        r.info().starts_with("Running on \"Speakers\""),
        "{}",
        r.info()
    );
    // the default changed, but the stream could not follow: the page does not claim that it did
    r.world(|w| {
        w.outputs[0].is_default = false;
        w.outputs[1].is_default = true;
    });
    r.sh.pump_devices();
    assert!(
        r.info().starts_with("Running on \"Speakers\""),
        "{}",
        r.info()
    );
    // now it did, without a change of the list
    r.world(|w| w.output_moved = Some("usb".into()));
    r.run(Duration::from_millis(50));
    assert!(
        r.info().starts_with("Running on \"Interface\""),
        "{}",
        r.info()
    );
    assert!(!r.info().contains("not the chosen device"));
    // a chosen output that the system put elsewhere is not shown as if it played
    r.world(|w| w.output_moved = None);
    r.request(R::SetOutput(Some(0)));
    assert!(
        r.info().starts_with("Running on \"Speakers\""),
        "{}",
        r.info()
    );
    r.world(|w| w.output_moved = Some("usb".into()));
    r.run(Duration::from_millis(50));
    assert!(
        r.info().starts_with("Running on \"Interface\""),
        "{}",
        r.info()
    );
    assert!(
        r.info().contains(
            "not the chosen device: the system put the sound there instead of \"Speakers\""
        ),
        "{}",
        r.info()
    );
}

/// The program started before the sound server: `Default Output` plays through ALSA's own default. When the server is there,
/// the stream goes to it, but not in the middle of playback.
#[test]
fn a_sound_server_that_starts_later_takes_over_when_nothing_plays() {
    let mut r = rig("late", false);
    r.world(|w| {
        w.outputs.clear();
        w.default_is = "default".into();
        w.output_moved = Some("default".into());
    });
    r.sh.pump_devices();
    r.run(Duration::from_millis(50));
    assert!(
        r.info()
            .starts_with("Running on \"the system default device\""),
        "{}",
        r.info()
    );
    assert!(r.sh.app.key(yamaar_ui::app::AppKey::Space));
    r.run(Duration::from_millis(200));
    assert!(r.sh.app.studio.header.playing);
    let before = r.world(|w| {
        w.outputs = vec![dev("pulse:x", "Server Speakers", true)];
        w.default_is = "pulse:x".into();
        w.outputs_opened
    });
    r.sh.pump_devices();
    r.run(Duration::from_millis(200));
    assert!(
        r.sh.app.studio.header.playing,
        "playback was not interrupted"
    );
    assert_eq!(r.world(|w| w.outputs_opened), before);
    assert!(
        r.info()
            .starts_with("Running on \"the system default device\""),
        "and the page does not name the server's device: {}",
        r.info()
    );
    assert!(r.sh.app.key(yamaar_ui::app::AppKey::Space));
    r.world(|w| w.output_moved = None);
    r.until("the stream moves", |r, _| {
        r.info().starts_with("Running on \"Server Speakers\"")
    });
    assert!(r.world(|w| w.outputs_opened) >= before);
}
