//! The MIDI device model. Rules follow the original application's `MidiDevices`:
//! * a device keeps its position in the list when it disappears, and gets the same position back when it returns;
//! * only inputs that are enabled AND present are open;
//! * when a device goes away or is switched off, every note it still holds is released, its pedals come up and its pitch
//!   wheel goes back to the centre (no stuck notes, no stuck pedals);
//! * non-channel messages never reach the sink.

use crate::backend::{InputHandle, MidiBackend};
use crate::msg::{Message, Parser};
use std::sync::{Arc, Mutex};

/// Receives every channel message with the position (in `MidiDevices::inputs`) of the input it came from. `None` = no
/// single input: the note-offs sent when a device goes away or is switched off (the held notes are counted for all inputs
/// together).
pub type MessageSink = Arc<dyn Fn(Option<usize>, Message) + Send + Sync>;

pub struct InputEntry {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub present: bool,
    /// Why the port could not be opened, if it could not.
    pub error: Option<String>,
    open: Option<Box<dyn InputHandle>>,
}

impl InputEntry {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputEntry {
    pub id: String,
    pub name: String,
    pub present: bool,
}

/// Notes currently held, per channel and pitch, shared by all open inputs.
struct Held {
    count: Mutex<Vec<u16>>,
    /// Per channel (one bit each): the sustain pedal is down, the sostenuto pedal is down, the pitch wheel is off centre.
    moved: Mutex<[u16; 3]>,
    sink: MessageSink,
}

/// Sustain and sostenuto: the two pedals that keep notes sounding.
const PEDALS: [u8; 2] = [64, 66];

impl Held {
    fn dispatch(&self, device: usize, m: Message) {
        {
            let mut c = self.count.lock().unwrap_or_else(|e| e.into_inner());
            let i = (m.channel() as usize) * 128 + (m.d1 & 0x7f) as usize;
            if m.is_note_on() {
                c[i] = c[i].saturating_add(1);
            } else if m.is_note_off() {
                c[i] = c[i].saturating_sub(1);
            }
        }
        {
            let mut moved = self.moved.lock().unwrap_or_else(|e| e.into_inner());
            let bit = 1u16 << m.channel();
            let mut set = |which: usize, on: bool| {
                if on {
                    moved[which] |= bit;
                } else {
                    moved[which] &= !bit;
                }
            };
            match (m.status & 0xf0, m.d1) {
                (0xb0, 64) => set(0, m.d2 >= 64),
                (0xb0, 66) => set(1, m.d2 >= 64),
                (0xe0, _) => set(2, (m.d1, m.d2) != (0, 64)),
                _ => {}
            }
        }
        (self.sink)(Some(device), m);
    }

    fn release_all(&self) -> usize {
        let mut offs = Vec::new();
        {
            let mut c = self.count.lock().unwrap_or_else(|e| e.into_inner());
            for (i, n) in c.iter_mut().enumerate() {
                if *n > 0 {
                    offs.push(Message::new(0x80 | (i / 128) as u8, (i % 128) as u8, 0));
                    *n = 0;
                }
            }
        }
        let notes = offs.len();
        {
            let mut moved = self.moved.lock().unwrap_or_else(|e| e.into_inner());
            for channel in 0..16u8 {
                let bit = 1u16 << channel;
                for (which, cc) in PEDALS.iter().enumerate() {
                    if moved[which] & bit != 0 {
                        offs.push(Message::new(0xb0 | channel, *cc, 0));
                    }
                }
                if moved[2] & bit != 0 {
                    offs.push(Message::new(0xe0 | channel, 0, 64));
                }
            }
            *moved = [0; 3];
        }
        for m in &offs {
            (self.sink)(None, *m);
        }
        notes
    }

    fn held(&self) -> usize {
        self.count
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|n| **n > 0)
            .count()
    }
}

pub struct MidiDevices {
    backend: Box<dyn MidiBackend>,
    inputs: Vec<InputEntry>,
    outputs: Vec<OutputEntry>,
    disabled: Vec<String>,
    list_error: Option<String>,
    held: Arc<Held>,
}

impl MidiDevices {
    /// `disabled` = ids the user switched off earlier (from preferences). Nothing is opened until `refresh`.
    pub fn new(
        backend: Box<dyn MidiBackend>,
        disabled: Vec<String>,
        sink: MessageSink,
    ) -> MidiDevices {
        MidiDevices {
            backend,
            inputs: Vec::new(),
            outputs: Vec::new(),
            disabled,
            list_error: None,
            held: Arc::new(Held {
                count: Mutex::new(vec![0; 16 * 128]),
                moved: Mutex::new([0; 3]),
                sink,
            }),
        }
    }

    /// Opens an output port for sending (the caller keeps the handle; dropping it closes the port).
    pub fn open_output(&self, id: &str) -> Result<Box<dyn crate::backend::OutputHandle>, String> {
        self.backend.open_output(id)
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
    pub fn inputs(&self) -> &[InputEntry] {
        &self.inputs
    }
    pub fn outputs(&self) -> &[OutputEntry] {
        &self.outputs
    }
    pub fn list_error(&self) -> Option<&str> {
        self.list_error.as_deref()
    }
    /// Notes (channel x pitch) currently held by all inputs.
    pub fn held_notes(&self) -> usize {
        self.held.held()
    }
    pub fn disabled_ids(&self) -> &[String] {
        &self.disabled
    }

    fn key(&self) -> Vec<(String, bool, bool, Option<String>)> {
        self.inputs
            .iter()
            .map(|d| (d.id.clone(), d.enabled, d.present, d.error.clone()))
            .collect::<Vec<_>>()
    }

    /// Re-list the ports, open what should be open, close what should not. True when anything visible changed.
    pub fn refresh(&mut self) -> bool {
        let before = (self.key(), self.outputs.clone(), self.list_error.clone());
        match self.backend.list_inputs() {
            Err(e) => {
                self.list_error = Some(e);
                for d in &mut self.inputs {
                    d.present = false;
                }
            }
            Ok(list) => {
                self.list_error = None;
                for d in &mut self.inputs {
                    d.present = list.iter().any(|p| p.id == d.id);
                }
                for p in list {
                    if let Some(d) = self.inputs.iter_mut().find(|d| d.id == p.id) {
                        d.name = p.name;
                    } else {
                        let enabled = !self.disabled.contains(&p.id);
                        self.inputs.push(InputEntry {
                            id: p.id,
                            name: p.name,
                            enabled,
                            present: true,
                            error: None,
                            open: None,
                        });
                    }
                }
            }
        }
        // outputs: listed here, opened on demand by `open_output`
        match self.backend.list_outputs() {
            Ok(list) => {
                for o in &mut self.outputs {
                    o.present = list.iter().any(|p| p.id == o.id);
                }
                for p in list {
                    if let Some(o) = self.outputs.iter_mut().find(|o| o.id == p.id) {
                        o.name = p.name;
                    } else {
                        self.outputs.push(OutputEntry {
                            id: p.id,
                            name: p.name,
                            present: true,
                        });
                    }
                }
            }
            Err(_) => {
                for o in &mut self.outputs {
                    o.present = false;
                }
            }
        }
        self.reconcile();
        let after = (self.key(), self.outputs.clone(), self.list_error.clone());
        before != after
    }

    /// Open / close so that exactly the enabled and present inputs are open.
    fn reconcile(&mut self) {
        let mut released = false;
        for d in &mut self.inputs {
            if d.open.as_ref().is_some_and(|h| h.lost()) {
                d.open = None;
                released = true;
            }
            if d.open.is_some() && !(d.enabled && d.present) {
                d.open = None;
                released = true;
            }
        }
        if released {
            self.held.release_all();
        }
        for (index, d) in self.inputs.iter_mut().enumerate() {
            if d.open.is_none() && d.enabled && d.present {
                let held = self.held.clone();
                let mut parser = Parser::new();
                let sink = Box::new(move |bytes: &[u8]| {
                    parser.push_all(bytes, |m| held.dispatch(index, m))
                });
                match self.backend.open_input(&d.id, sink) {
                    Ok(h) => {
                        d.open = Some(h);
                        d.error = None;
                    }
                    Err(e) => d.error = Some(e),
                }
            }
        }
    }

    /// Switch an input on or off. Returns the ids to persist as disabled.
    pub fn set_enabled(&mut self, index: usize, on: bool) -> Result<&[String], String> {
        let d = self
            .inputs
            .get_mut(index)
            .ok_or_else(|| format!("no MIDI input number {index}"))?;
        if on && !d.present {
            return Err("this MIDI input is not connected".into());
        }
        d.enabled = on;
        let id = d.id.clone();
        self.disabled.retain(|x| *x != id);
        if !on {
            self.disabled.push(id);
        }
        self.reconcile();
        Ok(&self.disabled)
    }

    /// Release every held note (focus change, device teardown, project close).
    pub fn release_all(&self) -> usize {
        self.held.release_all()
    }
}

impl Drop for MidiDevices {
    fn drop(&mut self) {
        for d in &mut self.inputs {
            d.open = None;
        }
        self.held.release_all();
    }
}

#[cfg(test)]
mod tests;
