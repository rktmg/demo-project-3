//! The Windows back-end: endpoints from the MMDevice API, streams through WASAPI, and winmm where WASAPI does not open a device.
//! One device list, one identity (the endpoint id), whichever way the sound goes. No unsafe code here.

use crate::capture::CaptureStream;
use crate::device::*;
use crate::error::{AudioError, AudioResult};
use crate::pump::PumpStream;
use crate::wasapi::{self, Kept};
use crate::win_devices::ENDPOINT;
use crate::winmm::WinmmBackend;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Windows converts in shared mode, so every usual rate is accepted.
const RATES: [u32; 9] = [
    8000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000,
];
const BUFFERS: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

#[derive(Default)]
pub struct WindowsBackend {
    winmm: WinmmBackend,
    /// The last output went through winmm because WASAPI did not open it (shown as the driver).
    fell_back: AtomicBool,
    /// Open outputs, which are kept playing when their device is reset or the default changes.
    open: Mutex<Vec<Kept>>,
    /// When a broken output was last looked after.
    tended: Mutex<Option<Instant>>,
}

/// How an id is opened.
enum Way<'a> {
    /// `None` = the default device.
    Endpoint(Option<&'a str>),
    /// winmm's own numbers and names.
    Winmm,
}

fn way(id: Option<&str>) -> Way<'_> {
    match id {
        None => Way::Endpoint(None),
        Some(i) => i
            .strip_prefix(ENDPOINT)
            .map_or(Way::Winmm, |e| Way::Endpoint(Some(e))),
    }
}

impl WindowsBackend {
    pub fn new() -> WindowsBackend {
        WindowsBackend::default()
    }

    /// Every open output goes where it belongs: back to its device, or to the default there is now.
    fn look_after(&self, outputs: &[DeviceInfo]) {
        let mut v = self.open.lock().unwrap_or_else(|e| e.into_inner());
        v.retain(Kept::is_open);
        let id = |d: &DeviceInfo| d.id.strip_prefix(ENDPOINT).map(str::to_string);
        let present: Vec<String> = outputs.iter().filter_map(id).collect();
        let present: Vec<&str> = present.iter().map(String::as_str).collect();
        let default = outputs.iter().find(|d| d.is_default).and_then(id);
        let now = Instant::now();
        for k in v.iter() {
            k.tend(now, &present, default.as_deref());
        }
    }

    fn known(&self, d: Direction, id: Option<&str>) -> AudioResult<()> {
        let list = match d {
            Direction::Output => self.winmm.list_devices()?,
            Direction::Input => self.winmm.list_inputs()?,
        };
        let there = match id {
            None => !list.is_empty(),
            Some(i) => list.iter().any(|x| x.id == i),
        };
        if there {
            Ok(())
        } else {
            Err(AudioError::DeviceNotFound(
                id.unwrap_or("no audio device").to_string(),
            ))
        }
    }

    fn caps(&self, d: Direction, id: Option<&str>) -> AudioResult<Capabilities> {
        self.known(d, id)?;
        Ok(Capabilities {
            sample_rates: RATES.to_vec(),
            buffer_sizes: BUFFERS.to_vec(),
        })
    }
}

impl AudioBackend for WindowsBackend {
    fn name(&self) -> &'static str {
        if self.fell_back.load(Relaxed) {
            "winmm"
        } else {
            "wasapi"
        }
    }

    fn naming(&self) -> crate::labels::Naming {
        self.winmm.naming()
    }

    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        let v = self.winmm.list_devices()?;
        self.look_after(&v);
        Ok(v)
    }

    fn list_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        self.winmm.list_inputs()
    }

    fn capabilities(&self, id: Option<&str>) -> AudioResult<Capabilities> {
        match way(id) {
            Way::Endpoint(_) if !self.fell_back.load(Relaxed) => self.caps(Direction::Output, id),
            _ => self.winmm.capabilities(id),
        }
    }

    fn input_capabilities(&self, id: &str) -> AudioResult<Capabilities> {
        match way(Some(id)) {
            Way::Endpoint(_) => self.caps(Direction::Input, Some(id)),
            Way::Winmm => self.winmm.input_capabilities(id),
        }
    }

    /// An output that waits for its device is looked after at once, not at the next search for devices.
    fn tend(&self) {
        let broken = {
            let v = self.open.lock().unwrap_or_else(|e| e.into_inner());
            v.iter().any(|k| k.is_open() && k.is_broken())
        };
        if !broken {
            return;
        }
        {
            let mut last = self.tended.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
                return;
            }
            *last = Some(Instant::now());
        }
        let _ = self.list_devices();
    }

    fn canonical_id(&self, d: Direction, id: &str) -> Option<Canonical> {
        self.winmm.canonical_id(d, id)
    }

    fn input_channel_names(&self, id: Option<&str>) -> AudioResult<Vec<String>> {
        if let Way::Endpoint(e) = way(id) {
            if let Some(n) = wasapi::mix_channels(Direction::Input, e) {
                return Ok((1..=n.clamp(1, MAX_CAPTURE_CHANNELS))
                    .map(|k| format!("channel {k}"))
                    .collect());
            }
        }
        self.winmm.input_channel_names(id)
    }

    fn open_input(
        &self,
        id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn InputCallback>,
    ) -> AudioResult<Box<dyn InputStream>> {
        config.validate()?;
        let Way::Endpoint(e) = way(id) else {
            return self.winmm.open_input(id, config, callback);
        };
        match wasapi::open_source(e, config) {
            Ok((s, info)) => Ok(Box::new(
                CaptureStream::new(config, Box::new(s), callback).with_info(info),
            )),
            Err(e @ AudioError::DeviceNotFound(_)) => Err(e),
            // the first reason is the useful one
            Err(e) => self.winmm.open_input(id, config, callback).map_err(|_| e),
        }
    }

    fn open_output(
        &self,
        id: Option<&str>,
        config: StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> AudioResult<Box<dyn OutputStream>> {
        config.validate()?;
        let Way::Endpoint(e) = way(id) else {
            return self.winmm.open_output(id, config, callback);
        };
        match wasapi::open_sink(e, config) {
            Ok((sink, kept, info)) => {
                self.fell_back.store(false, Relaxed);
                self.open
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(kept);
                Ok(Box::new(
                    PumpStream::new(config, Box::new(sink), callback, None).with_info(info),
                ))
            }
            Err(e @ AudioError::DeviceNotFound(_)) => Err(e),
            Err(e) => {
                let s = self
                    .winmm
                    .open_output(id, config, callback)
                    .map_err(|_| e)?;
                self.fell_back.store(true, Relaxed);
                Ok(s)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_says_which_way_it_is_opened() {
        assert!(matches!(way(None), Way::Endpoint(None)));
        assert!(matches!(
            way(Some("winmm:ep:{0}.{a}")),
            Way::Endpoint(Some("{0}.{a}"))
        ));
        assert!(matches!(way(Some("winmm:3")), Way::Winmm));
        assert!(matches!(way(Some("winmm:in:0")), Way::Winmm));
    }
}
