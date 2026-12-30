//! The shell's side of input monitoring: keeps the capture stream open exactly while an armed audio track has its
//! monitor switch on, and tells the engine whether the live input is there. What is heard and how is decided by
//! `yamaar_engine::monitor` (routing) and `yamaar_audio_io::MonitorRing` / `LiveEngine` (the hand-over and the mix).
//! The stream belongs to the input it was opened on: when another input is chosen it is closed and the new one opened.
//! While a recording runs it owns the device and carries the monitored input itself (`Recording::start`).

use super::*;
use crate::device_host::DeviceHost;
use std::sync::Arc;
use yamaar_audio_io::{InputStream, MonitorRing};
use yamaar_engine::monitor::monitor_taps;

/// How often a monitor input that was lost is opened again by itself, and after which pause.
const RETRIES: u32 = 5;
const RETRY_AFTER: Duration = Duration::from_secs(2);

const DELAY: &str = "Monitoring: about";

/// The delay in words: the frames of the two streams and of the cushion between them.
fn delay_text(devices: &DeviceHost, streams: u32, cushion: u32) -> String {
    let rate = DeviceHost::config_of(&devices.audio.resolve()).sample_rate as f64;
    format!(
        "{DELAY} {:.0} ms delay (the input and output devices run separately).",
        f64::from(streams + cushion) / rate * 1000.0
    )
}

struct OpenMonitor {
    stream: Box<dyn InputStream>,
    ring: Arc<MonitorRing>,
    /// The input it was opened on.
    input: String,
    /// The cushion the delay was last told with.
    told: u32,
}

/// The monitor's capture stream and the state around it.
#[derive(Default)]
pub(super) struct MonitorCapture {
    open: Option<OpenMonitor>,
    /// Opening failed: do not try again until monitoring was switched off and on, or another input was chosen.
    failed: bool,
    /// The input was lost while it was heard (a reset, sleep): it is opened again then.
    retry_at: Option<Instant>,
    retries: u32,
    /// The running recording carries the monitored input.
    pub in_recording: bool,
    /// A recording has just ended: its result (and why it ended) stays in the status line when the monitor goes on.
    pub after_recording: bool,
}

impl MonitorCapture {
    /// Closes the device (the recording is about to open it, or monitoring is off).
    pub fn close(&mut self) {
        self.open = None;
    }

    /// The input it was opened on.
    pub fn input(&self) -> Option<&str> {
        self.open.as_ref().map(|o| o.input.as_str())
    }

    /// The device the stream is on now (as far as it says) and the interface it goes through.
    pub fn capture(&self) -> Option<(String, &'static str)> {
        let o = self.open.as_ref()?;
        let on = o.stream.device_id().unwrap_or_else(|| o.input.clone());
        Some((on, o.stream.driver()))
    }

    /// Another input is chosen, or monitoring was switched off: what happened before does not count any more.
    pub fn start_over(&mut self) {
        self.close();
        self.after_recording = false;
        self.failed = false;
        self.retry_at = None;
        self.retries = 0;
    }
}

impl StudioShell {
    /// Every frame: opens or closes the monitor's capture and keeps the engine's monitored channels in step.
    pub(super) fn drive_monitoring(&mut self) {
        let mut message = None;
        let lost = |o: &mut OpenMonitor| o.stream.take_error().is_some();
        if self.monitor.open.as_mut().is_some_and(lost) {
            self.monitor.failed = true;
            message = Some("Monitoring stopped: the input device was lost.".to_string());
            self.monitor.close();
            self.monitor.retries += 1;
            self.monitor.retry_at =
                (self.monitor.retries <= RETRIES).then(|| Instant::now() + RETRY_AFTER);
            // it may have been unplugged: known now, before anything tries to open it again
            if let Some(h) = self.devices.as_mut() {
                h.audio.poll();
            }
        }
        let (Some(devices), Some(engine), Some(project)) = (
            self.devices.as_ref(),
            self.engine.as_ref(),
            self.app.manager.as_ref().map(|m| m.project()),
        ) else {
            self.monitor.close();
            return;
        };
        let inputs = devices.input_channel_count();
        let wanted = !monitor_taps(project, inputs).is_empty();
        let ring = engine.monitor_ring();

        // a stream opened for an engine that was replaced
        if let Some(o) = &self.monitor.open {
            if !Arc::ptr_eq(&o.ring, &ring) {
                self.monitor.close();
            }
        }
        if self.monitor.retry_at.is_some_and(|t| Instant::now() >= t) {
            self.monitor.retry_at = None;
            self.monitor.failed = false;
        }
        if !wanted {
            self.monitor.start_over();
        } else if self.recording.is_none() && self.monitor.open.is_none() && !self.monitor.failed {
            let input = devices.audio.resolve().input.unwrap_or_default();
            match devices.open_monitor(ring.clone()).and_then(|mut s| {
                s.start().map_err(|e| e.to_string())?;
                Ok(s)
            }) {
                Ok(s) => {
                    let told = ring.cushion_frames();
                    let text =
                        delay_text(devices, s.latency_frames() + engine.latency_frames(), told);
                    message = (!std::mem::take(&mut self.monitor.after_recording)).then_some(text);
                    self.monitor.open = Some(OpenMonitor {
                        stream: s,
                        ring: ring.clone(),
                        input,
                        told,
                    });
                }
                Err(e) => {
                    self.monitor.failed = true;
                    if self.monitor.retries > 0 && self.monitor.retries < RETRIES {
                        self.monitor.retries += 1;
                        self.monitor.retry_at = Some(Instant::now() + RETRY_AFTER);
                    }
                    let result = std::mem::take(&mut self.monitor.after_recording);
                    message = Some(if result {
                        format!("{} Monitoring: {e}", self.app.studio.status_message)
                    } else {
                        format!("Monitoring: {e}")
                    });
                }
            }
        }

        // the cushion was too small for this machine and has grown: the delay that is shown grows with it
        if let Some(o) = self.monitor.open.as_mut() {
            let now = o.ring.cushion_frames();
            if now != std::mem::replace(&mut o.told, now)
                && self.app.studio.status_message.starts_with(DELAY)
            {
                let rest = o.stream.latency_frames() + engine.latency_frames();
                message = Some(delay_text(devices, rest, now));
            }
        }

        // heard = the input reaches the engine now (or in a moment: the monitor stream reopens after a recording)
        let heard = wanted
            && !self.monitor.failed
            && (self.recording.is_none() || self.monitor.in_recording);
        let channels = if heard { inputs } else { 0 };
        if let (Some(engine), Some(project)) = (
            self.engine.as_mut(),
            self.app.manager.as_ref().map(|m| m.project()),
        ) {
            if engine.monitor_inputs() != channels {
                engine.set_monitor_inputs(channels, project);
            }
        }
        if let Some(m) = message {
            self.app.studio.status_message = m;
            self.dirty = true;
        }
    }
}
