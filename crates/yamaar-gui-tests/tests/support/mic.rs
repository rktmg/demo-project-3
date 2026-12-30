//! Test doubles shared by the input / recording tests: a ManualBackend that also lists two capture devices and delivers
//! a scripted ramp from them (NOT real hardware).

use std::time::{Duration, Instant};
use yamaar_audio_io::capture::{CaptureStream, ReadReport, Source};
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{
    AudioBackend, AudioCallback, AudioError, AudioResult, Capabilities, DeviceInfo, InputCallback,
    InputStream, OutputStream, StreamConfig,
};

/// ManualBackend plus two capture devices; "line" refuses to open.
pub struct Mic(pub ManualBackend, pub u64);
// .1 = milliseconds one capture period takes (the device's pace)

/// Test hook: once set, every capture source made by `Mic` fails its next read as if the device had been unplugged
/// (a TEST DOUBLE of a mid-recording device loss; not a real driver).
static UNPLUGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[allow(dead_code)]
pub fn unplug_input(gone: bool) {
    UNPLUGGED.store(gone, std::sync::atomic::Ordering::SeqCst);
}

/// Delivers frame k of channel c as (k + c * 0.5) / 100000, like a device would, one period at a time.
struct Ramp {
    pace_ms: u64,
    /// When the next period is complete. A device has a clock: it does not fall behind because a sleep ran long (Windows
    /// sleeps in steps, so sleeping one period after the other delivered a tenth less audio than the time that passed).
    due: Option<Instant>,
    frame: u64,
    channels: usize,
}
impl Source for Ramp {
    fn prepare(&mut self) -> AudioResult<()> {
        Ok(())
    }
    fn read_period(&mut self, out: &mut [f32]) -> AudioResult<ReadReport> {
        if UNPLUGGED.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(self.pace_ms.max(1)));
            return Err(AudioError::StreamFailed("input device unplugged".into()));
        }
        for fr in out.chunks_mut(self.channels) {
            for (c, v) in fr.iter_mut().enumerate() {
                *v = (self.frame as f32 + c as f32 * 0.5) / 100_000.0;
            }
            self.frame += 1;
        }
        let now = Instant::now();
        let period = Duration::from_millis(self.pace_ms);
        // (after a pause of the stream the clock starts again instead of delivering what was missed)
        let due = match self.due {
            Some(d) if d + period * 8 > now => d + period,
            _ => now + period,
        };
        self.due = Some(due);
        std::thread::sleep(due.saturating_duration_since(now));
        Ok(ReadReport::default())
    }
}

impl AudioBackend for Mic {
    fn name(&self) -> &'static str {
        "manual"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        self.0.list_devices()
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        let d = |id: &str, name: &str, default| DeviceInfo {
            id: id.into(),
            name: name.into(),
            backend: "manual",
            is_default: default,
            ..Default::default()
        };
        Ok(vec![
            d("mic", "Microphone", true),
            d("line", "Line In", false),
        ])
    }
    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        self.0.capabilities(id)
    }
    fn input_channel_names(&self, id: Option<&str>) -> AudioResult<Vec<String>> {
        self.0.input_channel_names(id)
    }
    fn open_output(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        self.0.open_output(id, c, cb)
    }
    fn open_input(
        &self,
        id: Option<&str>,
        c: StreamConfig,
        cb: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        if id == Some("line") {
            return Err(AudioError::DeviceNotFound("Line In refused to open".into()));
        }
        Ok(Box::new(CaptureStream::new(
            c,
            Box::new(Ramp {
                pace_ms: self.1,
                due: None,
                frame: 0,
                channels: c.channels as usize,
            }),
            cb,
        )))
    }
}
