//! The macOS back-end against the CoreAudio of the computer it runs on. Nothing is assumed about the devices. Outputs play
//! silence. Inputs are only opened when YAMAAR_TEST_INPUTS is set, because macOS then asks a person for microphone access.
//! NEVER RUN SO FAR (no Mac was available); it is type-checked only.
#![cfg(target_os = "macos")]

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_audio_io::coreaudio::CoreAudioBackend;
use yamaar_audio_io::devices::{Manager, Setup};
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
    // more than the buffers that are filled before the start
    while n.load(Relaxed) < 10 {
        assert!(Instant::now() < end, "the device asks for no audio");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn every_listed_device_has_a_stable_id_and_opens() {
    let b = CoreAudioBackend::new();
    let outs = b.list_devices().unwrap_or_default();
    let ins = b.list_inputs().unwrap_or_default();
    for d in outs.iter().chain(&ins) {
        println!("{d:?}");
        assert!(d.id.starts_with("coreaudio:") && !d.name.is_empty());
    }
    let ids = |v: &[DeviceInfo]| v.iter().map(|d| d.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&outs), ids(&b.list_devices().unwrap_or_default()));
    let gone = b.open_output(
        Some("coreaudio:nothing"),
        CFG,
        Box::new(Count(Arc::default())),
    );
    assert!(matches!(gone, Err(AudioError::DeviceNotFound(_))));
    if outs.is_empty() {
        println!("no output device: nothing more to check");
        return;
    }
    for id in outs.iter().map(|d| Some(d.id.as_str())).chain([None]) {
        let caps = b.capabilities(id).unwrap();
        let cfg = StreamConfig {
            sample_rate: if caps.sample_rates.contains(&48000) {
                48000
            } else {
                caps.sample_rates[0]
            },
            ..CFG
        };
        let n = Arc::new(AtomicU64::new(0));
        let mut s = b.open_output(id, cfg, Box::new(Count(n.clone()))).unwrap();
        s.start().unwrap();
        wait(&n);
        // longer than the watchdog waits: a healthy device is not called stalled
        let end = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < end {
            assert!(s.take_error().is_none(), "{id:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(s.device_id().as_deref(), id);
    }
    if std::env::var_os("YAMAAR_TEST_INPUTS").is_none() {
        println!("inputs were not opened: YAMAAR_TEST_INPUTS is not set");
        return;
    }
    for d in &ins {
        let n = Arc::new(AtomicU64::new(0));
        let cfg = StreamConfig {
            channels: b.input_channel_names(Some(&d.id)).unwrap().len() as u16,
            ..CFG
        };
        let mut s = b
            .open_input(Some(&d.id), cfg, Box::new(Count(n.clone())))
            .unwrap();
        s.start().unwrap();
        wait(&n);
        assert!(s.take_error().is_none(), "{}", d.name);
    }
}

#[test]
fn the_boxes_start_with_the_built_in_devices_and_hold_every_other_one() {
    let b = CoreAudioBackend::new();
    let count = |d| match d {
        Direction::Output => b.list_devices().unwrap_or_default(),
        Direction::Input => b.list_inputs().unwrap_or_default(),
    };
    let m = Manager::new(Box::new(CoreAudioBackend::new()), Setup::default());
    for (d, first) in [
        (Direction::Output, "Built-in Output"),
        (Direction::Input, "Built-in Microphone"),
    ] {
        let rows = m.rows(d);
        println!("{d:?}: {rows:?}");
        assert_eq!(rows[0].label, first);
        let real = rows.iter().filter(|r| r.id.is_some()).count();
        assert_eq!(real, count(d).len(), "every device is offered");
    }
}
