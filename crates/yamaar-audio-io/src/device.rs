use crate::error::{AudioError, AudioResult};

/// How a device is attached, as far as the operating system says. Never guessed: what is not known is `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DeviceKind {
    #[default]
    Unknown,
    /// Part of the computer itself.
    BuiltIn,
    Usb,
    Bluetooth,
    /// A display or receiver on HDMI / DisplayPort.
    Hdmi,
    /// Attached some other way (Thunderbolt, FireWire, network, an expansion card).
    External,
    /// Software (a loopback, an aggregate, a PCM defined in a configuration file).
    Virtual,
    /// Not a device: the operating system's own entry for "whatever is the default now". Never listed as a device; the
    /// `Default Output` entry stands for it.
    DefaultAlias,
    /// Not a device: a converter or sink of the driver library (ALSA's `null`, rate converters). Usable by its id, never offered.
    Pseudo,
}

/// What the endpoint is for, when the operating system says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DeviceRole {
    #[default]
    Other,
    Speaker,
    Microphone,
}

/// One device as the operating system reports it. `id` is the back-end's identity and is what is saved and opened; `name` is
/// the system's own name and is only ever shown. The two are never derived from each other.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DeviceInfo {
    /// Back-end specific identity; pass to `open_output`. Stable across restarts where the system has a stable one.
    pub id: String,
    pub name: String,
    pub backend: &'static str,
    pub is_default: bool,
    pub kind: DeviceKind,
    pub role: DeviceRole,
    /// The hardware the endpoint belongs to (Windows: the adapter's name and hardware id), empty when not known.
    pub adapter: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Output,
    Input,
}

/// What a saved id that is not in the list any more stands for now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Canonical {
    /// The system default device.
    Default,
    /// The same physical device under the id it has now.
    Device(String),
}

/// What a device really accepts (asked from the device, never assumed).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// Sample rates (Hz) the device accepts, ascending.
    pub sample_rates: Vec<u32>,
    /// Buffer (period) sizes in frames the device accepts, ascending.
    pub buffer_sizes: Vec<u32>,
}

/// The most channels one stream carries (the original opens up to 256; here 32 until a wider need shows up).
pub const MAX_CAPTURE_CHANNELS: u16 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    pub sample_rate: u32,
    pub channels: u16,
    /// Frames the callback is asked for at a time (the device may use a different size internally).
    pub period_frames: u32,
}

impl Default for StreamConfig {
    fn default() -> Self {
        StreamConfig {
            sample_rate: 48000,
            channels: 2,
            period_frames: 512,
        }
    }
}

impl StreamConfig {
    pub fn validate(&self) -> AudioResult<()> {
        use crate::error::AudioError::InvalidConfig;
        if !(8000..=384_000).contains(&self.sample_rate) {
            return Err(InvalidConfig(format!(
                "sample rate {} Hz",
                self.sample_rate
            )));
        }
        if self.channels == 0 || self.channels > MAX_CAPTURE_CHANNELS {
            return Err(InvalidConfig(format!("{} channels", self.channels)));
        }
        if !(16..=16384).contains(&self.period_frames) {
            return Err(InvalidConfig(format!(
                "period of {} frames",
                self.period_frames
            )));
        }
        Ok(())
    }
}

/// What a stream on its own thread knows about its device besides the audio.
#[derive(Clone, Default)]
pub struct StreamInfo {
    pub driver: &'static str,
    /// Asked on the control thread.
    #[allow(clippy::type_complexity)]
    pub device: Option<std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>>,
    /// Set when the stream is being closed, so that a sink or source that waits for its device stops waiting.
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl StreamInfo {
    /// A stream that stays on one device.
    pub fn fixed(driver: &'static str, id: &str) -> StreamInfo {
        let id = id.to_string();
        StreamInfo {
            driver,
            device: Some(std::sync::Arc::new(move || Some(id.clone()))),
            ..Default::default()
        }
    }
}

/// Real-time audio callback. **Must not** allocate, block on a lock, or do file/network I/O.
/// `out` is interleaved f32, `out.len() == frames * channels`; the callback overwrites all of it.
pub trait AudioCallback: Send {
    fn process(&mut self, out: &mut [f32], channels: usize);
}

/// Real-time capture callback. **Must not** allocate, block on a lock, or do file/network I/O.
/// `input` is interleaved f32, `input.len() == frames * channels`.
pub trait InputCallback: Send {
    fn process(&mut self, input: &[f32], channels: usize);
}

/// An open input (capture) stream. Dropping it stops the stream and closes the device.
/// Where a stream's latency figure comes from. Only `Measured` is what the device itself reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatencySource {
    /// Read from the device or driver while the stream runs (for example ALSA's pending-frame count).
    Measured,
    /// Computed by the backend from its buffer sizes, not asked of the device.
    Estimated,
    /// No figure is known (the backend does not report one).
    Unknown,
}

pub trait InputStream: Send {
    fn start(&mut self) -> AudioResult<()>;
    fn stop(&mut self) -> AudioResult<()>;
    /// The configuration actually in use.
    fn config(&self) -> StreamConfig;
    /// Input latency in frames as last reported by the device (0 = unknown).
    fn latency_frames(&self) -> u32;
    /// Where `latency_frames` comes from. Defaults to `Unknown`: a backend says `Measured` or `Estimated` only when it knows.
    fn latency_source(&self) -> LatencySource {
        LatencySource::Unknown
    }
    /// The id of the device the stream really uses now, when the back-end can tell. The system can move a stream; this follows.
    fn device_id(&self) -> Option<String> {
        None
    }
    /// The interface the stream goes through ("wasapi", "winmm"...); empty when there is only one possibility.
    fn driver(&self) -> &'static str {
        ""
    }
    /// Over-runs (lost input) recovered so far.
    fn xruns(&self) -> u64;
    /// The first fatal error since the last call (device unplugged, driver failure, callback panic).
    fn take_error(&mut self) -> Option<crate::error::AudioError>;
}

/// An open output stream. Dropping it stops the stream and closes the device.
pub trait OutputStream: Send {
    fn start(&mut self) -> AudioResult<()>;
    fn stop(&mut self) -> AudioResult<()>;
    /// The configuration actually in use.
    fn config(&self) -> StreamConfig;
    /// Output latency in frames as last reported by the device (0 = unknown).
    fn latency_frames(&self) -> u32;
    /// Where `latency_frames` comes from. Defaults to `Unknown`: a backend says `Measured` or `Estimated` only when it knows.
    fn latency_source(&self) -> LatencySource {
        LatencySource::Unknown
    }
    /// The id of the device the stream really uses now, when the back-end can tell. The system can move a stream; this follows.
    fn device_id(&self) -> Option<String> {
        None
    }
    /// The interface the stream goes through ("wasapi", "winmm"...); empty when there is only one possibility.
    fn driver(&self) -> &'static str {
        ""
    }
    /// Under-runs recovered so far.
    fn xruns(&self) -> u64;
    /// The first fatal error since the last call (device unplugged, driver failure, callback panic).
    fn take_error(&mut self) -> Option<crate::error::AudioError>;
}

pub trait AudioBackend {
    fn name(&self) -> &'static str;
    /// Output devices.
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>>;
    /// Input (capture) devices. Back-ends that cannot list them say so with an empty list.
    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Ok(Vec::new())
    }
    /// Sample rates and buffer sizes the output device accepts (`None` = the default device).
    fn capabilities(&self, _device_id: Option<&str>) -> AudioResult<Capabilities> {
        Err(AudioError::Unsupported(
            "device capabilities are not available".into(),
        ))
    }
    /// Sample rates and buffer sizes the input device accepts. An error means "not known": nothing is refused because of it.
    fn input_capabilities(&self, _device_id: &str) -> AudioResult<Capabilities> {
        Err(AudioError::Unsupported(
            "input capabilities are not available".into(),
        ))
    }
    /// How this system's devices are named and ordered in the device boxes.
    fn naming(&self) -> crate::labels::Naming {
        crate::labels::Naming::Native
    }
    /// What an id that is not listed means now: an id saved by an earlier version, or another name of a listed device.
    /// `None` = nothing known; the device then counts as not connected.
    fn canonical_id(&self, _direction: Direction, _id: &str) -> Option<Canonical> {
        None
    }
    /// Called often (every frame of the application) on the control thread: looks after open streams whose device was reset.
    fn tend(&self) {}
    /// One name per capture channel of an input device, in device order; an empty text means the back-end knows no
    /// name for that channel. The count is how many channels the device offers (at most [`MAX_CAPTURE_CHANNELS`]).
    /// Default: two unnamed channels (a back-end that cannot ask its device).
    fn input_channel_names(&self, _device_id: Option<&str>) -> AudioResult<Vec<String>> {
        Ok(vec![String::new(); 2])
    }
    /// Opens an input (capture) device; `device_id = None` opens the default input.
    fn open_input(
        &self,
        _device_id: Option<&str>,
        _config: StreamConfig,
        _callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        Err(AudioError::Unsupported(
            "audio input is not available on this back-end".into(),
        ))
    }
    /// `device_id = None` opens the default device.
    fn open_output(
        &self,
        device_id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>>;
}
