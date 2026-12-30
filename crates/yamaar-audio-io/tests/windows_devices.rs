//! The Windows back-end against the Windows API of the computer it runs on. Nothing is assumed about the devices: without any,
//! only the "no device" answers are checked. (Under Wine this exercises Wine's own implementation, which is not Windows.)
#![cfg(target_os = "windows")]

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_audio_io::devices::{Manager, Setup};
use yamaar_audio_io::windows::WindowsBackend;
use yamaar_audio_io::winmm::WinmmBackend;
use yamaar_audio_io::*;

struct Count(Arc<AtomicU64>);
impl AudioCallback for Count {
    fn process(&mut self, out: &mut [f32], _: usize) {
        out.fill(0.0);
        self.0.fetch_add(1, Relaxed);
    }
}
impl InputCallback for Count {
    fn process(&mut self, _: &[f32], _: usize) {
        self.0.fetch_add(1, Relaxed);
    }
}

const CFG: StreamConfig = StreamConfig {
    sample_rate: 48000,
    channels: 2,
    period_frames: 512,
};

fn wait(n: &AtomicU64) {
    let end = Instant::now() + Duration::from_secs(10);
    while n.load(Relaxed) < 10 {
        assert!(Instant::now() < end, "the device asks for no audio");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Checks one back-end at a time: a device may have only one user.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn every_listed_device_opens_through_wasapi() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let b = WindowsBackend::new();
    every_listed_device_has_a_stable_id_and_opens(&b);
    assert_eq!(b.name(), "wasapi", "nothing had to fall back to winmm");
}

#[test]
fn every_listed_device_opens_through_winmm() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    every_listed_device_has_a_stable_id_and_opens(&WinmmBackend::new());
}

/// What the box shows for the devices of this computer. A Realtek speaker or microphone endpoint has the fixed name and is
/// first; every other endpoint keeps the full name Windows gives it.
#[test]
fn the_boxes_show_the_real_endpoints() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let m = Manager::new(Box::new(WindowsBackend::new()), Setup::default());
    for (d, fixed) in [
        (Direction::Output, "Speakers (Realtek (R) Audio)"),
        (Direction::Input, "Microphone (Realtek (R) Audio)"),
    ] {
        let rows = m.rows(d);
        println!(
            "{d:?}: {:?}",
            rows.iter().map(|r| &r.label).collect::<Vec<_>>()
        );
        for (i, e) in m.entries(d).iter().enumerate() {
            if e.name == fixed {
                assert_eq!(i, 0);
            } else {
                assert!(e.name.starts_with(&e.system_name));
            }
        }
        if std::env::var_os("YAMAAR_EXPECT_REALTEK").is_some() {
            assert_eq!(rows[0].label, fixed);
        }
    }
}

/// Plays a tone and listens on every input until it comes back. Only where the person says that it does (a loopback).
#[test]
fn a_tone_comes_back_through_a_loopback() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (Ok(out), Ok(input)) = (
        std::env::var("YAMAAR_LOOPBACK_OUT"),
        std::env::var("YAMAAR_LOOPBACK_IN"),
    ) else {
        println!("skipped: YAMAAR_LOOPBACK_OUT and YAMAAR_LOOPBACK_IN name no devices");
        return;
    };
    struct Tone(f32);
    impl AudioCallback for Tone {
        fn process(&mut self, out: &mut [f32], ch: usize) {
            for f in out.chunks_mut(ch) {
                self.0 += 0.05;
                f.fill(self.0.sin() * 0.5);
            }
        }
    }
    struct Peak(Arc<AtomicU64>);
    impl InputCallback for Peak {
        fn process(&mut self, x: &[f32], _: usize) {
            let p = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            self.0.fetch_max((p * 1e6) as u64, Relaxed);
        }
    }
    let b = WindowsBackend::new();
    let id = |v: Vec<DeviceInfo>, n: &str| v.into_iter().find(|d| d.name == n).expect("listed").id;
    let out = id(b.list_devices().unwrap(), &out);
    let input = id(b.list_inputs().unwrap(), &input);
    for period_frames in [2048, 128, 480, 1024, 2048, 4096] {
        let cfg = StreamConfig {
            period_frames,
            ..CFG
        };
        let peak = Arc::new(AtomicU64::new(0));
        let mut o = b.open_output(Some(&out), cfg, Box::new(Tone(0.0))).unwrap();
        let mut i = b
            .open_input(Some(&input), cfg, Box::new(Peak(peak.clone())))
            .unwrap();
        o.start().unwrap();
        i.start().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while peak.load(Relaxed) < 400_000 {
            assert!(
                Instant::now() < end,
                "{period_frames}: heard only {}; {:?} {:?} {} {}",
                peak.load(Relaxed),
                o.take_error(),
                i.take_error(),
                o.latency_frames(),
                i.latency_frames()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert!(peak.load(Relaxed) < 600_000, "the level is kept");
        assert!(o.take_error().is_none() && i.take_error().is_none());
        println!(
            "{period_frames}: latency {} + {} frames, lost {} + {}",
            o.latency_frames(),
            i.latency_frames(),
            o.xruns(),
            i.xruns()
        );
    }
}

fn every_listed_device_has_a_stable_id_and_opens(b: &dyn AudioBackend) {
    let outs = b.list_devices().unwrap();
    let ins = b.list_inputs().unwrap();
    for d in outs.iter().chain(&ins) {
        println!("{d:?}");
        assert!(!d.name.is_empty());
    }
    assert_eq!(outs, b.list_devices().unwrap(), "the same twice");
    let gone = b.open_output(
        Some("winmm:ep:{nothing}"),
        CFG,
        Box::new(Count(Arc::default())),
    );
    assert!(matches!(gone, Err(AudioError::DeviceNotFound(_))));
    if outs.is_empty() {
        println!("no output device: nothing more to check");
        assert!(b.capabilities(None).is_err());
        return;
    }
    assert_eq!(outs.iter().filter(|d| d.is_default).count(), 1);
    let ids = outs.iter().map(|d| Some(d.id.as_str())).chain([None]);
    for id in ids {
        let caps = b.capabilities(id).unwrap();
        assert!(caps.sample_rates.contains(&48000), "{id:?} {caps:?}");
        let n = Arc::new(AtomicU64::new(0));
        let mut s = b.open_output(id, CFG, Box::new(Count(n.clone()))).unwrap();
        s.start().unwrap();
        wait(&n);
        assert!(s.take_error().is_none());
        // the stream says what it goes through and which device it is on
        assert_eq!(s.driver(), b.name());
        match (id, b.name()) {
            (Some(id), _) => assert_eq!(s.device_id().as_deref(), Some(id)),
            (None, "wasapi") => {
                let default = outs.iter().find(|d| d.is_default).unwrap();
                assert_eq!(s.device_id().as_ref(), Some(&default.id));
            }
            // the wave mapper does not say it
            (None, _) => assert_eq!(s.device_id(), None),
        }
    }
    // an id saved by an earlier version finds its device
    if outs[0].id.starts_with("winmm:ep:") {
        match b.canonical_id(Direction::Output, "winmm:0") {
            Some(Canonical::Device(id)) => assert!(outs.iter().any(|d| d.id == id)),
            x => panic!("{x:?}"),
        }
    }
    assert_eq!(
        b.canonical_id(Direction::Output, "winmm:default"),
        Some(Canonical::Default)
    );
    for d in &ins {
        let ch = b.input_channel_names(Some(&d.id)).unwrap().len() as u16;
        let n = Arc::new(AtomicU64::new(0));
        let cfg = StreamConfig {
            channels: ch,
            ..CFG
        };
        let mut s = b
            .open_input(Some(&d.id), cfg, Box::new(Count(n.clone())))
            .unwrap();
        s.start().unwrap();
        wait(&n);
        assert!(s.take_error().is_none());
        assert_eq!(s.driver(), b.name(), "what the page shows for the input");
        assert_eq!(s.device_id().as_ref(), Some(&d.id));
    }
}
