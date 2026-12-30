//! Sidebar completion: the sample preview and the Settings test tone play on the output device that is SELECTED, through the
//! real engine bridge, without leaking streams; and the Preview Loop behaves (start, end, switch, stop, invalid sample).
//!
//! AUTOMATED with a spy audio back-end (it wraps `ManualBackend`): it proves WHICH device is opened, how many streams are
//! alive, and what the engine renders into the stream. It says NOTHING about sound coming out of real hardware.

use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::*;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_midi_io::scripted::Scripted;
use yamaar_ui::browser::{PlayerState, PreviewRequest};
use yamaar_ui::settings::SettingsRequest as R;

#[derive(Clone)]
struct Spy {
    inner: Arc<Mutex<ManualBackend>>,
    opened: Arc<Mutex<Vec<Option<String>>>>,
    live: Arc<AtomicIsize>,
    max_live: Arc<AtomicIsize>,
}

struct SpyStream(Box<dyn OutputStream>, Arc<AtomicIsize>);
impl OutputStream for SpyStream {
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
    fn xruns(&self) -> u64 {
        self.0.xruns()
    }
    fn take_error(&mut self) -> Option<AudioError> {
        self.0.take_error()
    }
}
impl Drop for SpyStream {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::SeqCst);
    }
}

impl AudioBackend for Spy {
    fn name(&self) -> &'static str {
        "manual"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        self.inner.lock().unwrap().list_devices()
    }
    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        self.inner.lock().unwrap().capabilities(id)
    }
    fn open_output(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        let s = self.inner.lock().unwrap().open_output(id, c, cb)?;
        self.opened.lock().unwrap().push(id.map(String::from));
        let n = self.live.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_live.fetch_max(n, Ordering::SeqCst);
        Ok(Box::new(SpyStream(s, self.live.clone())))
    }
}

struct Rig {
    sh: StudioShell,
    spy: Spy,
    dir: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-pdl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let spy = Spy {
        inner: Arc::new(Mutex::new(ManualBackend::default())),
        opened: Arc::default(),
        live: Arc::default(),
        max_live: Arc::default(),
    };
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(spy.clone()),
        Box::new(Scripted::new()),
        Some(dir.join("cfg")),
    ));
    Rig { sh, spy, dir }
}

impl Rig {
    fn wav(&self, name: &str, seconds: f32, amp: f32) -> String {
        let rate = 48000u32;
        let n = (seconds * rate as f32) as usize;
        let mut b = AudioBuffer::new(rate, 1, n);
        for i in 0..n {
            b.channels[0][i] = (i as f32 * 0.05).sin() * amp;
        }
        let p = self.dir.join(name);
        std::fs::write(&p, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
        p.to_string_lossy().to_string()
    }
    fn play(&mut self, file: &str) {
        self.sh.app.studio.browser.player.file = file.to_string();
        self.sh
            .app
            .preview_requests
            .push(PreviewRequest::Play(file.to_string()));
        self.sh.pump(Some(Duration::ZERO));
    }
    fn live(&self) -> isize {
        self.spy.live.load(Ordering::SeqCst)
    }
    fn opened(&self) -> Vec<Option<String>> {
        self.spy.opened.lock().unwrap().clone()
    }
    /// What the newest stream's engine renders (the preview stream when one is open).
    fn pull(&self, frames: usize) -> Vec<f32> {
        let cb = self
            .spy
            .inner
            .lock()
            .unwrap()
            .last
            .lock()
            .unwrap()
            .clone()
            .expect("a stream was opened");
        let mut out = vec![0.0f32; frames * 2];
        let mut done = 0;
        while done < frames {
            let n = 256.min(frames - done);
            cb.lock()
                .unwrap()
                .process(&mut out[done * 2..(done + n) * 2], 2);
            done += n;
        }
        out
    }
    fn state(&self) -> PlayerState {
        self.sh.app.studio.browser.player.state
    }
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn the_test_tone_plays_on_the_selected_output_and_its_stream_is_closed_afterwards() {
    let mut r = rig("tone");
    r.sh.app
        .studio
        .settings
        .requests
        .push(R::SetOutput(Some(1)));
    r.sh.pump_settings();
    assert_eq!(
        r.sh.devices()
            .unwrap()
            .running()
            .unwrap()
            .setup
            .device
            .as_deref(),
        Some("manual:1")
    );
    let base = r.live();
    r.sh.app.studio.settings.requests.push(R::PlayTestTone);
    r.sh.pump_settings();
    assert_eq!(
        r.opened().last().unwrap().as_deref(),
        Some("manual:1"),
        "the tone opened the SELECTED device: {:?}",
        r.opened()
    );
    assert_eq!(r.live(), base + 1, "one extra stream while it plays");
    let audio = r.pull(24000);
    assert!(
        peak(&audio) > 0.05 && peak(&audio) < 0.5,
        "a real tone of about 0.25: {}",
        peak(&audio)
    );
    // let it play to the end (the manual back-end is pulled by the test), then the shell closes the stream
    let _ = r.pull(48000);
    for _ in 0..5 {
        r.sh.pump(Some(Duration::ZERO));
    }
    assert_eq!(r.live(), base, "the finished tone leaked no stream");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_test_tone_follows_a_changed_selection() {
    let mut r = rig("tone2");
    r.sh.app.studio.settings.requests.push(R::PlayTestTone);
    r.sh.pump_settings();
    assert_eq!(
        r.opened().last().unwrap(),
        &None,
        "the system default when nothing was chosen"
    );
    r.sh.app
        .studio
        .settings
        .requests
        .push(R::SetOutput(Some(2)));
    r.sh.pump_settings();
    r.sh.app.studio.settings.requests.push(R::PlayTestTone);
    r.sh.pump_settings();
    let dev =
        r.sh.devices()
            .unwrap()
            .running()
            .unwrap()
            .setup
            .device
            .clone();
    assert_eq!(r.opened().last().unwrap(), &dev);
    // no pile-up: at most the project stream, the notes stream being replaced, and one preview alive at once
    assert!(
        r.spy.max_live.load(Ordering::SeqCst) <= 3,
        "max live {}",
        r.spy.max_live.load(Ordering::SeqCst)
    );
}

#[test]
fn a_sample_preview_uses_the_selected_device_switching_replaces_and_stop_closes() {
    let mut r = rig("sw");
    r.sh.app
        .studio
        .settings
        .requests
        .push(R::SetOutput(Some(1)));
    r.sh.pump_settings();
    let base = r.live();
    let a = r.wav("a.wav", 2.0, 0.6);
    let b = r.wav("b.wav", 2.0, 0.2);
    r.play(&a);
    assert_eq!(r.opened().last().unwrap().as_deref(), Some("manual:1"));
    assert_eq!(r.live(), base + 1);
    let pa = peak(&r.pull(4800));
    assert!(pa > 0.4, "sample A rendered: {pa}");
    r.play(&b); // switching: the first stream goes, the second opens
    assert_eq!(
        r.live(),
        base + 1,
        "switching samples keeps ONE preview stream"
    );
    let pb = peak(&r.pull(4800));
    assert!(pb > 0.1 && pb < 0.3, "sample B rendered, not A: {pb}");
    r.sh.app.preview_requests.push(PreviewRequest::Stop);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.live(), base, "Stop closed the stream");
    // pressing stop again, with nothing playing, is harmless
    r.sh.app.preview_requests.push(PreviewRequest::Stop);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.live(), base);
}

#[test]
fn an_invalid_or_missing_sample_reports_and_leaves_nothing_open() {
    let mut r = rig("bad");
    let base = r.live();
    r.play("/no/such/sample.wav");
    assert_eq!(r.live(), base, "nothing was opened");
    assert!(!matches!(r.state(), PlayerState::Playing));
    let junk = r.dir.join("junk.wav");
    std::fs::write(&junk, b"this is not audio at all").unwrap();
    r.play(&junk.to_string_lossy());
    assert_eq!(r.live(), base);
    assert!(!matches!(r.state(), PlayerState::Playing));
    assert!(
        r.sh.app
            .studio
            .browser
            .player
            .message
            .contains("Cannot preview"),
        "{}",
        r.sh.app.studio.browser.player.message
    );
    // a good sample still plays afterwards
    let ok = r.wav("ok.wav", 1.0, 0.5);
    r.play(&ok);
    assert_eq!(r.live(), base + 1);
}

#[test]
fn loop_restarts_from_the_start_at_the_end_follows_a_new_sample_and_stop_ends_it() {
    let mut r = rig("loop");
    let base = r.live();
    let a = r.wav("short.wav", 0.5, 0.6);
    r.sh.app.studio.browser.player.looping = true;
    r.play(&a);
    let first_opens = r.opened().len();
    assert_eq!(r.live(), base + 1);
    // play it to the end: with Loop on a NEW stream opens and the sample starts over
    for _ in 0..3 {
        let _ = r.pull(24000);
        r.sh.pump(Some(Duration::ZERO));
        if r.opened().len() > first_opens {
            break;
        }
    }
    assert!(
        r.opened().len() > first_opens,
        "the loop restarted the sample"
    );
    assert_eq!(
        r.live(),
        base + 1,
        "the old stream was closed when the loop restarted"
    );
    assert!(peak(&r.pull(2400)) > 0.4, "audio again from the beginning");
    // a second end, still looping
    let n2 = r.opened().len();
    for _ in 0..3 {
        let _ = r.pull(24000);
        r.sh.pump(Some(Duration::ZERO));
        if r.opened().len() > n2 {
            break;
        }
    }
    assert!(r.opened().len() > n2);
    // switching sample while looping: the loop now repeats the NEW one
    let b = r.wav("other.wav", 0.5, 0.2);
    r.play(&b);
    assert_eq!(r.sh.app.studio.browser.player.file, b);
    let n_b = r.opened().len();
    for _ in 0..4 {
        let _ = r.pull(24000);
        r.sh.pump(Some(Duration::ZERO));
        if r.opened().len() > n_b {
            break;
        }
    }
    assert!(r.opened().len() > n_b, "the loop restarted sample B");
    let p = peak(&r.pull(2400));
    assert!(p > 0.1 && p < 0.3, "the loop plays sample B: {p}");
    // Stop ends the loop for good
    r.sh.app.preview_requests.push(PreviewRequest::Stop);
    r.sh.pump(Some(Duration::ZERO));
    let n3 = r.opened().len();
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.live(), base);
    assert_eq!(r.opened().len(), n3, "no restart after Stop");
    // Loop off: a file that ends just ends
    r.sh.app.studio.browser.player.looping = false;
    r.play(&a);
    let n4 = r.opened().len();
    for _ in 0..4 {
        let _ = r.pull(24000);
        r.sh.pump(Some(Duration::ZERO));
    }
    assert_eq!(r.opened().len(), n4, "without Loop nothing reopens");
    assert_eq!(r.live(), base, "the finished preview closed its stream");
    assert!(matches!(r.state(), PlayerState::Idle));
}
