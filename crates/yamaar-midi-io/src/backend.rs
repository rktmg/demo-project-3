//! The operating-system boundary for MIDI.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    /// Stable identifier the OS uses to open the port again (kept in preferences).
    pub id: String,
    /// Human-readable name shown in Settings.
    pub name: String,
}

/// Called from the back-end's reader thread with raw MIDI bytes.
pub type ByteSink = Box<dyn FnMut(&[u8]) + Send>;

/// An open input. Dropping it closes the port and stops its reader thread.
pub trait InputHandle: Send {
    /// True once the OS reports that the device is gone or unreadable.
    fn lost(&self) -> bool;
}

/// An open output. Dropping it closes the port.
pub trait OutputHandle: Send {
    /// Sends one complete short message now (status byte first). False when the device did not take it.
    fn send(&mut self, bytes: &[u8]) -> bool;
    /// True once the OS reports that the device is gone.
    fn lost(&self) -> bool;
}

pub trait MidiBackend: Send {
    fn name(&self) -> &'static str;
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String>;
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String>;
    fn open_input(&self, id: &str, sink: ByteSink) -> Result<Box<dyn InputHandle>, String>;
    /// Opens an output port for sending. A back-end without output says so.
    fn open_output(&self, _id: &str) -> Result<Box<dyn OutputHandle>, String> {
        Err("MIDI output is not available in this back-end".into())
    }
}

/// Back-end of a platform that has no MIDI access: lists nothing and says why.
pub struct Unavailable(pub &'static str);

impl MidiBackend for Unavailable {
    fn name(&self) -> &'static str {
        "none"
    }
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String> {
        Err(self.0.into())
    }
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String> {
        Err(self.0.into())
    }
    fn open_input(&self, _: &str, _: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        Err(self.0.into())
    }
    fn open_output(&self, _: &str) -> Result<Box<dyn OutputHandle>, String> {
        Err(self.0.into())
    }
}
