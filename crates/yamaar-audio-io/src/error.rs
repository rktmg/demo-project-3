use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum AudioError {
    /// No audio back-end exists for this operating system / build.
    NoBackend,
    /// The back-end could not be loaded (library missing, service not running).
    BackendUnavailable(String),
    /// No output device (none present, or the requested id does not exist).
    DeviceNotFound(String),
    /// The stream configuration is invalid or not supported by the device.
    InvalidConfig(String),
    /// The device refused to open (busy, permission, driver error).
    OpenFailed(String),
    /// The device failed or disappeared while streaming.
    StreamFailed(String),
    /// The audio callback panicked; the stream outputs silence.
    CallbackPanicked,
    /// This back-end cannot do what was asked (for example list the sample rates of a device).
    Unsupported(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AudioError::NoBackend => write!(f, "no audio back-end for this platform"),
            AudioError::BackendUnavailable(s) => write!(f, "audio back-end unavailable: {s}"),
            AudioError::DeviceNotFound(s) => write!(f, "audio device not found: {s}"),
            AudioError::InvalidConfig(s) => write!(f, "invalid stream configuration: {s}"),
            AudioError::OpenFailed(s) => write!(f, "could not open audio device: {s}"),
            AudioError::StreamFailed(s) => write!(f, "audio stream failed: {s}"),
            AudioError::CallbackPanicked => write!(f, "audio callback panicked"),
            AudioError::Unsupported(s) => write!(f, "not supported by this audio back-end: {s}"),
        }
    }
}

impl std::error::Error for AudioError {}

pub type AudioResult<T> = Result<T, AudioError>;
