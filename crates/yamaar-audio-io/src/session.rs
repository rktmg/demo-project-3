//! A playback session: one output stream + one [`LiveEngine`], wired together.

use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::live::{LiveControl, LiveEngine};
use yamaar_engine::Renderer;

pub struct LiveSession {
    stream: Box<dyn OutputStream>,
    pub control: LiveControl,
}

impl LiveSession {
    /// Open `device_id` (None = default) and connect a live engine for `renderer` (None = live notes only).
    /// The renderer must have been built at `config.sample_rate`. The stream is opened but not started.
    pub fn open(
        backend: &dyn AudioBackend,
        device_id: Option<&str>,
        config: StreamConfig,
        renderer: Option<Renderer<'static>>,
    ) -> AudioResult<LiveSession> {
        config.validate()?;
        if let Some(r) = &renderer {
            if r.sample_rate() as u32 != config.sample_rate {
                return Err(AudioError::InvalidConfig(format!(
                    "project rendered at {} Hz but the stream runs at {} Hz",
                    r.sample_rate(),
                    config.sample_rate
                )));
            }
        }
        let (engine, control) = LiveEngine::new(renderer, config.sample_rate);
        let stream = backend.open_output(device_id, config, Box::new(engine))?;
        Ok(LiveSession { stream, control })
    }

    /// Start the device. The transport stays stopped until `control.transport.play()`; live notes sound immediately.
    pub fn start(&mut self) -> AudioResult<()> {
        self.stream.start()
    }
    pub fn stop_stream(&mut self) -> AudioResult<()> {
        self.stream.stop()
    }
    /// Call regularly from the control thread: forwards the device's latency to the playhead and returns a fatal stream error, if any.
    pub fn update(&mut self) -> Option<AudioError> {
        self.control
            .transport
            .shared
            .set_latency(self.stream.latency_frames());
        self.stream.take_error()
    }
    pub fn xruns(&self) -> u64 {
        self.stream.xruns()
    }
    /// Output latency the device reports, in frames.
    pub fn latency_frames(&self) -> u32 {
        self.stream.latency_frames()
    }
    /// Whether that latency was measured on the device or estimated by the backend.
    pub fn latency_source(&self) -> LatencySource {
        self.stream.latency_source()
    }
    /// The device the stream really plays on now, when the backend can tell.
    pub fn device_id(&self) -> Option<String> {
        self.stream.device_id()
    }
    pub fn config(&self) -> StreamConfig {
        self.stream.config()
    }
}
