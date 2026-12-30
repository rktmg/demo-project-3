//! Deterministic software back-ends for tests and headless use.
//! * [`ManualBackend`]: pretend devices, optional injected failures; the test pulls audio itself with [`ManualStream::pull`].
//! * [`CaptureSink`] is used with `PumpStream` in tests.

use crate::device::*;
use crate::error::{AudioError, AudioResult};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct ManualBackend {
    pub devices: Vec<DeviceInfo>,
    /// Capture devices it lists (none by default; it cannot open them).
    pub inputs: Vec<DeviceInfo>,
    pub fail_open: Option<AudioError>,
    pub supported_rates: Vec<u32>,
    pub max_channels: u16,
    /// What `input_channel_names` answers (test double): one entry per capture channel.
    pub input_names: Vec<String>,
    /// A failure the next opened or running stream reports from `take_error` (test double of a driver error raised mid-stream,
    /// e.g. a device unplugged while playing). Shared with every stream this backend opened.
    pub stream_error: Arc<Mutex<Option<AudioError>>>,
    /// Filled by `open_output` so tests can reach the stream.
    pub last: Arc<Mutex<Option<Arc<Mutex<Box<dyn AudioCallback>>>>>>,
}

impl Default for ManualBackend {
    fn default() -> Self {
        ManualBackend {
            inputs: Vec::new(),
            devices: vec![
                DeviceInfo {
                    id: "manual:0".into(),
                    name: "Manual Test Device".into(),
                    backend: "manual",
                    is_default: true,
                    ..Default::default()
                },
                DeviceInfo {
                    id: "manual:1".into(),
                    name: "Manual Second Device".into(),
                    backend: "manual",
                    is_default: false,
                    ..Default::default()
                },
            ],
            fail_open: None,
            supported_rates: vec![44100, 48000, 96000],
            max_channels: 8,
            input_names: vec![String::new(); 2],
            stream_error: Arc::new(Mutex::new(None)),
            last: Arc::new(Mutex::new(None)),
        }
    }
}

pub struct ManualStream {
    error: Arc<Mutex<Option<AudioError>>>,
    cfg: StreamConfig,
    cb: Arc<Mutex<Box<dyn AudioCallback>>>,
    started: bool,
}

impl ManualStream {
    /// Run the callback for `frames` frames in buffers of at most `buffer` frames (the last one may be smaller).
    /// Returns interleaved samples. Does nothing (returns silence without calling the callback) while not started.
    pub fn pull(&mut self, frames: usize, buffer: usize) -> Vec<f32> {
        let ch = self.cfg.channels as usize;
        let mut all = vec![0.0f32; frames * ch];
        if !self.started {
            return all;
        }
        let mut cb = self.cb.lock().unwrap();
        let mut done = 0;
        while done < frames {
            let n = buffer.min(frames - done);
            cb.process(&mut all[done * ch..(done + n) * ch], ch);
            done += n;
        }
        all
    }
}

impl OutputStream for ManualStream {
    fn start(&mut self) -> AudioResult<()> {
        self.started = true;
        Ok(())
    }
    fn stop(&mut self) -> AudioResult<()> {
        self.started = false;
        Ok(())
    }
    fn config(&self) -> StreamConfig {
        self.cfg
    }
    fn latency_frames(&self) -> u32 {
        self.cfg.period_frames * 2
    }
    fn latency_source(&self) -> LatencySource {
        LatencySource::Estimated
    }
    fn xruns(&self) -> u64 {
        0
    }
    fn take_error(&mut self) -> Option<AudioError> {
        self.error.lock().ok().and_then(|mut e| e.take())
    }
}

impl AudioBackend for ManualBackend {
    fn name(&self) -> &'static str {
        "manual"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.devices.clone())
    }
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(self.inputs.clone())
    }
    fn input_channel_names(&self, _device_id: Option<&str>) -> AudioResult<Vec<String>> {
        Ok(self.input_names.clone())
    }
    fn capabilities(&self, device_id: Option<&str>) -> AudioResult<Capabilities> {
        match device_id {
            Some(id) if !self.devices.iter().any(|d| d.id == id) => {
                Err(AudioError::DeviceNotFound(id.to_string()))
            }
            _ => Ok(Capabilities {
                sample_rates: self.supported_rates.clone(),
                buffer_sizes: vec![128, 256, 512, 1024],
            }),
        }
    }
    fn open_output(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        if let Some(e) = &self.fail_open {
            return Err(e.clone());
        }
        match device_id {
            Some(id) if !self.devices.iter().any(|d| d.id == id) => {
                return Err(AudioError::DeviceNotFound(id.to_string()))
            }
            None if self.devices.is_empty() => {
                return Err(AudioError::DeviceNotFound("no output devices".into()))
            }
            _ => {}
        }
        if !self.supported_rates.contains(&config.sample_rate) {
            return Err(AudioError::InvalidConfig(format!(
                "{} Hz not supported by the device",
                config.sample_rate
            )));
        }
        if config.channels > self.max_channels {
            return Err(AudioError::InvalidConfig(format!(
                "{} channels not supported (max {})",
                config.channels, self.max_channels
            )));
        }
        let cb = Arc::new(Mutex::new(callback));
        *self.last.lock().unwrap() = Some(cb.clone());
        Ok(Box::new(ManualStream {
            error: self.stream_error.clone(),
            cfg: config,
            cb,
            started: false,
        }))
    }
}
