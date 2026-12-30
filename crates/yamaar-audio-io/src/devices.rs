//! Audio device management (the part of JUCE's `AudioDeviceManager` the Settings page uses): the devices the back-end
//! reports, which one is selected with which sample rate and buffer size, what the device accepts, and how a device that
//! disappears or a saved choice that no longer exists is handled. Pure logic over [`AudioBackend`]: no threads, no
//! files (the choice is saved by the host), no stream (the host opens it with the validated setup).
//!
//! Rules (from `AudioSection`, `AudioEngine::initialise`): the list comes from the system and nothing else; an unknown
//! device is never selectable; a rate or buffer size the device does not accept is refused; a saved device that is gone
//! falls back to the default device and `Resolved::note` says so (the saved choice is not overwritten until the user picks
//! something). A saved choice is its id; the name saved with it only says which device is missing. A missing input is never
//! replaced by another one.
//!
//! What the boxes show is [`Manager::rows`]: the first entry (`Default Output` / `No Input`) is not in it, then come the
//! devices under the names [`crate::labels`] gives them on this system.
//!
//! Everything here runs on the control thread. No audio thread ever calls into this file.

use crate::device::{AudioBackend, Canonical, Capabilities, DeviceInfo, DeviceKind, Direction};
use crate::error::AudioError;
use crate::labels;
use std::cell::RefCell;

/// What the user chose. `device: None` = the system default device. `sample_rate` / `buffer` of 0 = "the engine's own
/// default" (48 000 Hz / 512 frames).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Setup {
    pub device: Option<String>,
    /// The capture device (`None` = no input, the original's "None" entry).
    pub input: Option<String>,
    pub sample_rate: u32,
    pub buffer: u32,
    /// The names the two devices had when they were chosen: shown while a device is missing, never used to find it.
    pub device_name: Option<String>,
    pub input_name: Option<String>,
}

impl Setup {
    /// The saved id of one direction.
    pub fn id(&self, d: Direction) -> Option<&String> {
        match d {
            Direction::Output => self.device.as_ref(),
            Direction::Input => self.input.as_ref(),
        }
    }
    fn saved_name(&self, d: Direction) -> Option<&String> {
        match d {
            Direction::Output => self.device_name.as_ref(),
            Direction::Input => self.input_name.as_ref(),
        }
    }
}

pub const DEFAULT_RATE: u32 = 48_000;
pub const DEFAULT_BUFFER: u32 = 512;

/// A device in the list. The chosen device stays in it while it is gone (`present = false`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// The name it is shown under.
    pub name: String,
    pub present: bool,
    pub is_default: bool,
    /// The name the operating system gives it.
    pub system_name: String,
    pub kind: DeviceKind,
    /// False for a device this system's box does not list (it is still shown while it is the chosen one).
    pub offered: bool,
}

/// One line of a device box after its first entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What to choose; `None` = there is no such device now (the place of a built-in device this computer does not have).
    pub id: Option<String>,
    pub label: String,
    /// Can be chosen now.
    pub available: bool,
}

/// What the manager decided to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub device: Option<String>,
    /// The capture device to open when recording; `None` = none chosen, or the chosen one is not connected.
    pub input: Option<String>,
    pub sample_rate: u32,
    pub buffer: u32,
    /// Set when something of the saved choice could not be used (device gone, rate / buffer not accepted, input missing). All
    /// of it is in there, not only the first.
    pub note: Option<String>,
}

pub struct Manager {
    backend: Box<dyn AudioBackend>,
    outputs: Vec<Entry>,
    inputs: Vec<Entry>,
    /// The system has a default output of its own although it may list no device (ALSA's `default`).
    default_alias: bool,
    caps: Result<Capabilities, String>,
    /// What each device answered when it could be asked. A device that plays our own stream can refuse to be asked again (ALSA
    /// hardware has one user at a time); what it accepts has not changed because of that.
    answers: RefCell<Vec<(Option<String>, Capabilities)>>,
    /// What the chosen input accepts, when it could be asked.
    input_caps: Option<(String, Capabilities)>,
    /// The user's saved choice (what `resolve` starts from).
    pub wanted: Setup,
    /// Last error from listing the devices (back-end unavailable, service not running).
    pub list_error: Option<String>,
    /// The same for the inputs.
    pub input_error: Option<String>,
}

impl Manager {
    pub fn new(backend: Box<dyn AudioBackend>, wanted: Setup) -> Manager {
        let mut m = Manager {
            backend,
            outputs: Vec::new(),
            inputs: Vec::new(),
            default_alias: false,
            caps: Err("no device is selected".into()),
            answers: RefCell::new(Vec::new()),
            input_caps: None,
            wanted,
            list_error: None,
            input_error: None,
        };
        m.refresh();
        m
    }

    pub fn backend(&self) -> &dyn AudioBackend {
        self.backend.as_ref()
    }
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
    pub fn outputs(&self) -> &[Entry] {
        &self.outputs
    }
    pub fn inputs(&self) -> &[Entry] {
        &self.inputs
    }
    /// Sample rates and buffer sizes of the device the setup points at, or why they are not known.
    pub fn capabilities(&self) -> &Result<Capabilities, String> {
        &self.caps
    }

    /// Asks the back-end again. Returns true when the list (or what the selected device accepts) changed.
    pub fn refresh(&mut self) -> bool {
        self.relist(true)
    }

    /// The periodic look (hot-plug): like [`refresh`](Self::refresh), but what the device accepts is only asked again when the
    /// list changed or the last answer was an error. Asking opens the device on some systems.
    pub fn poll(&mut self) -> bool {
        self.relist(false)
    }

    fn relist(&mut self, ask_caps: bool) -> bool {
        let before = (self.outputs.clone(), self.inputs.clone());
        let caps_before = self.caps.clone();
        let effective_before = self.effective_device_id();
        let outputs = match self.backend.list_devices() {
            Ok(list) => {
                self.list_error = None;
                list
            }
            Err(e) => {
                self.list_error = Some(e.to_string());
                Vec::new()
            }
        };
        let inputs = match self.backend.list_inputs() {
            Ok(list) => {
                self.input_error = None;
                list
            }
            Err(e) => {
                self.input_error = Some(e.to_string());
                Vec::new()
            }
        };
        self.default_alias = outputs.iter().any(|d| d.kind == DeviceKind::DefaultAlias);
        self.follow_renamed(&outputs, &inputs);
        let naming = self.backend.naming();
        self.outputs = update(
            &self.outputs,
            labels::arrange(naming, Direction::Output, &outputs),
            Direction::Output,
            &self.wanted,
        );
        self.inputs = update(
            &self.inputs,
            labels::arrange(naming, Direction::Input, &inputs),
            Direction::Input,
            &self.wanted,
        );
        let id = self.effective_device_id();
        let same_list = before == (self.outputs.clone(), self.inputs.clone());
        if ask_caps || self.caps.is_err() || !same_list || id != effective_before {
            self.caps = match id.as_deref() {
                None if !self.default_alias && self.outputs.iter().all(|e| !e.present) => {
                    Err("no audio output device was found".into())
                }
                id => self.ask(id),
            };
        }
        self.ask_input(ask_caps || !same_list);
        !same_list || caps_before != self.caps
    }

    /// A chosen id the system does not list may be another name of a device it does list (an id saved by an earlier version,
    /// or by another sound service). Only the back-end can say so; nothing is matched by name.
    fn follow_renamed(&mut self, outputs: &[DeviceInfo], inputs: &[DeviceInfo]) {
        for (dir, list) in [(Direction::Output, outputs), (Direction::Input, inputs)] {
            let Some(id) = self.wanted.id(dir).cloned() else {
                continue;
            };
            let listed = |id: &str| {
                list.iter()
                    .any(|d| d.id == id && d.kind != DeviceKind::DefaultAlias)
            };
            if listed(&id) {
                continue;
            }
            let next = match (dir, self.backend.canonical_id(dir, &id)) {
                (Direction::Output, Some(Canonical::Default)) => None,
                (_, Some(Canonical::Device(new))) if listed(&new) => Some(new),
                _ => continue,
            };
            match dir {
                Direction::Output => {
                    self.wanted.device = next;
                    self.wanted.device_name = None;
                }
                Direction::Input => {
                    self.wanted.input = next;
                    self.wanted.input_name = None;
                }
            }
        }
    }

    /// True when two ids mean the same physical device (one can be its name at another sound service).
    pub fn same_device(&self, d: Direction, a: &str, b: &str) -> bool {
        let known_as = |a: &str, b: &str| matches!(self.backend.canonical_id(d, a), Some(Canonical::Device(x)) if x == b);
        a == b || known_as(a, b) || known_as(b, a)
    }

    pub fn entries(&self, d: Direction) -> &[Entry] {
        match d {
            Direction::Output => &self.outputs,
            Direction::Input => &self.inputs,
        }
    }

    /// The lines of a device box after `Default Output` / `No Input`.
    pub fn rows(&self, d: Direction) -> Vec<Row> {
        let chosen = self.wanted.id(d);
        let mut v: Vec<Row> = self
            .entries(d)
            .iter()
            .filter(|e| e.offered || Some(&e.id) == chosen)
            .map(|e| Row {
                id: Some(e.id.clone()),
                label: e.name.clone(),
                available: e.present,
            })
            .collect();
        if let Some(name) = labels::expected(self.backend.naming(), d) {
            if !v.iter().any(|r| r.label == name) {
                v.insert(
                    0,
                    Row {
                        id: None,
                        label: name.into(),
                        available: false,
                    },
                );
            }
        }
        v
    }

    /// The device the system uses by default now, if it is one of the listed devices.
    pub fn default_entry(&self, d: Direction) -> Option<&Entry> {
        self.entries(d).iter().find(|e| e.is_default && e.present)
    }

    pub fn name_of(&self, d: Direction, id: &str) -> String {
        self.entries(d)
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.name.clone())
            .or_else(|| self.wanted.saved_name(d).cloned())
            .unwrap_or_else(|| id.to_string())
    }

    fn is_present(&self, id: &str) -> bool {
        self.outputs.iter().any(|e| e.id == id && e.present)
    }

    /// The device that would be opened: the wanted one when it is present, otherwise the default.
    pub fn effective_device_id(&self) -> Option<String> {
        match &self.wanted.device {
            Some(id) if self.is_present(id) => Some(id.clone()),
            _ => None,
        }
    }

    /// Checks a setup against the device list and what the device accepts.
    pub fn validate(&self, s: &Setup) -> Result<(), String> {
        if let Some(id) = &s.device {
            match self.outputs.iter().find(|e| &e.id == id) {
                None => return Err(format!("unknown audio device \"{id}\"")),
                Some(e) if !e.present => return Err(format!("\"{}\" is not connected", e.name)),
                Some(_) => {}
            }
        }
        let caps = self.caps_for(s.device.as_deref())?;
        let (rate, buffer) = (
            if s.sample_rate == 0 {
                DEFAULT_RATE
            } else {
                s.sample_rate
            },
            if s.buffer == 0 {
                DEFAULT_BUFFER
            } else {
                s.buffer
            },
        );
        if !caps.sample_rates.contains(&rate) {
            return Err(format!("the device does not accept {rate} Hz"));
        }
        if !caps.buffer_sizes.contains(&buffer) {
            return Err(format!(
                "the device does not accept a buffer of {buffer} samples"
            ));
        }
        Ok(())
    }

    fn caps_for(&self, device: Option<&str>) -> Result<Capabilities, String> {
        if device == self.effective_device_id().as_deref() {
            return self.caps.clone();
        }
        self.ask(device)
    }

    /// Learns what the chosen input accepts (once per choice, and again when the list changed).
    fn ask_input(&mut self, again: bool) {
        let Some(id) = self.wanted.input.clone().filter(|i| self.input_present(i)) else {
            self.input_caps = None;
            return;
        };
        let known = self.input_caps.as_ref().is_some_and(|c| c.0 == id);
        if known && !again {
            return;
        }
        match self.backend.input_capabilities(&id) {
            Ok(c) => self.input_caps = Some((id, c)),
            // it records for us: what it accepts has not changed
            Err(AudioError::OpenFailed(_)) if known => {}
            Err(_) => self.input_caps = None,
        }
    }

    fn input_present(&self, id: &str) -> bool {
        self.inputs.iter().any(|e| e.id == id && e.present)
    }

    /// Why the chosen input cannot run at `rate`; `None` when it can, or nothing is known.
    fn input_refuses(&self, rate: u32) -> Option<String> {
        let id = self.wanted.input.as_ref()?;
        let (_, c) = self.input_caps.as_ref().filter(|c| &c.0 == id)?;
        (!c.sample_rates.is_empty() && !c.sample_rates.contains(&rate)).then(|| {
            format!(
                "the input \"{}\" does not accept {rate} Hz",
                self.name_of(Direction::Input, id)
            )
        })
    }

    fn ask(&self, id: Option<&str>) -> Result<Capabilities, String> {
        let mut known = self.answers.borrow_mut();
        let at = known.iter().position(|k| k.0.as_deref() == id);
        match (self.backend.capabilities(id), at) {
            (Ok(c), at) => {
                if let Some(i) = at {
                    known.remove(i);
                }
                known.push((id.map(str::to_string), c.clone()));
                Ok(c)
            }
            // it is there but busy
            (Err(AudioError::OpenFailed(_)), Some(i)) => Ok(known[i].1.clone()),
            (Err(e), _) => Err(e.to_string()),
        }
    }

    /// The setup to open now: the wanted one where the device accepts it; the default device when the wanted one is gone;
    /// the nearest accepted rate / buffer otherwise. `note` says what was changed and why.
    pub fn resolve(&self) -> Resolved {
        let mut problems: Vec<String> = Vec::new();
        let mut device = self.wanted.device.clone();
        if let Some(id) = &device {
            if !self.is_present(id) {
                let name = self.name_of(Direction::Output, id);
                problems.push(format!(
                    "\"{name}\" is not available; using the default device."
                ));
                device = None;
            }
        }
        let mut rate = effective(self.wanted.sample_rate, DEFAULT_RATE);
        let mut buffer = effective(self.wanted.buffer, DEFAULT_BUFFER);
        if let Ok(caps) = self.caps_for(device.as_deref()) {
            if !caps.sample_rates.is_empty() && !caps.sample_rates.contains(&rate) {
                let near = nearest(&caps.sample_rates, rate);
                problems.push(format!(
                    "the device does not accept {rate} Hz; using {near} Hz."
                ));
                rate = near;
            }
            if !caps.buffer_sizes.is_empty() && !caps.buffer_sizes.contains(&buffer) {
                let near = nearest(&caps.buffer_sizes, buffer);
                problems.push(format!(
                    "the device does not accept a buffer of {buffer} samples; using {near}."
                ));
                buffer = near;
            }
        }
        let mut input = self.wanted.input.clone();
        if let Some(id) = &input {
            if !self.input_present(id) {
                let name = self.name_of(Direction::Input, id);
                problems.push(format!("the input \"{name}\" is not connected."));
                input = None;
            } else if let Some(why) = self.input_refuses(rate) {
                problems.push(format!("{why}; it cannot be used at this rate."));
            }
        }
        Resolved {
            device,
            input,
            sample_rate: rate,
            buffer,
            note: (!problems.is_empty()).then(|| problems.join(" Also, ")),
        }
    }

    /// The user picked a device (an id from `outputs()`), a rate or a buffer. Refused (and nothing changes) when the
    /// result would not validate.
    pub fn choose(&mut self, change: Choice) -> Result<Setup, String> {
        let mut next = self.wanted.clone();
        match change {
            Choice::Input(id) => {
                // the capture device is independent of the output device's rates and buffers
                if let Some(id) = &id {
                    match self.inputs.iter().find(|e| &e.id == id) {
                        None => return Err(format!("unknown audio input \"{id}\"")),
                        Some(e) if !e.present => {
                            return Err(format!("\"{}\" is not connected", e.name))
                        }
                        Some(e) => {
                            // the input runs at the output's rate, so it has to accept it (when it can be asked)
                            let rate = self.resolve().sample_rate;
                            if let Ok(c) = self.backend.input_capabilities(id) {
                                if !c.sample_rates.is_empty() && !c.sample_rates.contains(&rate) {
                                    return Err(format!(
                                        "\"{}\" does not accept {rate} Hz; choose another sample rate first",
                                        e.name
                                    ));
                                }
                            }
                        }
                    }
                }
                next.input_name = id.as_deref().map(|i| self.name_of(Direction::Input, i));
                next.input = id;
                self.wanted = next.clone();
                self.inputs
                    .retain(|e| e.present || Some(&e.id) == next.input.as_ref());
                self.ask_input(false);
                return Ok(next);
            }
            Choice::Device(id) => {
                next.device_name = id.as_deref().map(|i| self.name_of(Direction::Output, i));
                next.device = id;
                // a new device starts from the engine defaults unless the old numbers are accepted
                let probe = self.ask(next.device.as_deref()).ok();
                if let Some(c) = probe {
                    if !c
                        .sample_rates
                        .contains(&effective(next.sample_rate, DEFAULT_RATE))
                    {
                        next.sample_rate = 0;
                    }
                    if !c
                        .buffer_sizes
                        .contains(&effective(next.buffer, DEFAULT_BUFFER))
                    {
                        next.buffer = 0;
                    }
                }
            }
            Choice::Rate(r) => {
                // input and output run at one rate
                if let Some(why) = self.input_refuses(effective(r, DEFAULT_RATE)) {
                    return Err(format!("{why}; choose another input or No Input first"));
                }
                next.sample_rate = r
            }
            Choice::Buffer(b) => next.buffer = b,
        }
        if let Some(id) = &next.device {
            match self.outputs.iter().find(|e| &e.id == id) {
                None => return Err(format!("unknown audio device \"{id}\"")),
                Some(e) if !e.present => return Err(format!("\"{}\" is not connected", e.name)),
                Some(_) => {}
            }
        }
        let caps = self.ask(next.device.as_deref())?;
        let (rate, buffer) = (
            effective(next.sample_rate, DEFAULT_RATE),
            effective(next.buffer, DEFAULT_BUFFER),
        );
        if !caps.sample_rates.contains(&rate) {
            return Err(format!("the device does not accept {rate} Hz"));
        }
        if !caps.buffer_sizes.contains(&buffer) {
            return Err(format!(
                "the device does not accept a buffer of {buffer} samples"
            ));
        }
        self.wanted = next.clone();
        self.refresh();
        Ok(next)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Device(Option<String>),
    /// The capture device (`None` = none).
    Input(Option<String>),
    Rate(u32),
    Buffer(u32),
}

fn effective(v: u32, default: u32) -> u32 {
    if v == 0 {
        default
    } else {
        v
    }
}

fn nearest(list: &[u32], want: u32) -> u32 {
    list.iter()
        .copied()
        .min_by_key(|v| v.abs_diff(want))
        .unwrap_or(want)
}

/// The new list, in the system's order. The chosen device keeps its place while it is gone.
fn update(have: &[Entry], now: Vec<labels::Labelled>, d: Direction, wanted: &Setup) -> Vec<Entry> {
    let mut v: Vec<Entry> = now
        .into_iter()
        .map(|l| Entry {
            id: l.info.id,
            name: l.label,
            present: true,
            is_default: l.info.is_default,
            system_name: l.info.name,
            kind: l.info.kind,
            offered: l.offered,
        })
        .collect();
    if let Some(id) = wanted.id(d) {
        if !v.iter().any(|e| &e.id == id) {
            let (at, mut e) = match have.iter().position(|e| &e.id == id) {
                Some(i) => (i, have[i].clone()),
                None => {
                    let name = wanted.saved_name(d).unwrap_or(id).clone();
                    let gone = Entry {
                        id: id.clone(),
                        system_name: name.clone(),
                        name,
                        present: false,
                        is_default: false,
                        kind: DeviceKind::Unknown,
                        offered: true,
                    };
                    (v.len(), gone)
                }
            };
            e.present = false;
            e.is_default = false;
            v.insert(at.min(v.len()), e);
        }
    }
    v
}

#[cfg(test)]
mod tests;
