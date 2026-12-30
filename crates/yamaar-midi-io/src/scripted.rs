//! TEST DOUBLE. A back-end whose ports and bytes are put in by a test. It proves the code around it, nothing about real
//! MIDI hardware, and the application never constructs it.

use crate::backend::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct World {
    pub inputs: Vec<PortInfo>,
    pub outputs: Vec<PortInfo>,
    pub fail_list: Option<String>,
    pub fail_open: Vec<String>,
    sinks: HashMap<String, Arc<Mutex<ByteSink>>>,
    lost: HashMap<String, Arc<Mutex<bool>>>,
    pub opens: usize,
    /// Everything sent to an output: (port id, bytes).
    pub sent: Vec<(String, Vec<u8>)>,
    pub out_opens: usize,
    pub fail_send: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Scripted(pub Arc<Mutex<World>>);

pub fn port(id: &str, name: &str) -> PortInfo {
    PortInfo {
        id: id.into(),
        name: name.into(),
    }
}

impl Scripted {
    pub fn new() -> Scripted {
        Scripted::default()
    }
    pub fn add_input(&self, id: &str, name: &str) {
        self.0.lock().unwrap().inputs.push(port(id, name));
    }
    pub fn remove_input(&self, id: &str) -> Option<PortInfo> {
        let mut w = self.0.lock().unwrap();
        let i = w.inputs.iter().position(|p| p.id == id)?;
        if let Some(l) = w.lost.get(id) {
            *l.lock().unwrap() = true;
        }
        Some(w.inputs.remove(i))
    }
    pub fn readd_input(&self, p: PortInfo) {
        self.0.lock().unwrap().inputs.push(p);
    }
    /// Bytes arriving from the port, if it is open. False when nobody listens.
    pub fn inject(&self, id: &str, bytes: &[u8]) -> bool {
        let sink = self.0.lock().unwrap().sinks.get(id).cloned();
        match sink {
            Some(s) => {
                (s.lock().unwrap())(bytes);
                true
            }
            None => false,
        }
    }
    pub fn is_open(&self, id: &str) -> bool {
        self.0.lock().unwrap().sinks.contains_key(id)
    }
    pub fn opens(&self) -> usize {
        self.0.lock().unwrap().opens
    }
    pub fn add_output(&self, id: &str, name: &str) {
        self.0.lock().unwrap().outputs.push(port(id, name));
    }
    /// The output disappears from the list (unplugged); an open handle reports itself lost.
    pub fn remove_output(&self, id: &str) -> Option<PortInfo> {
        let mut w = self.0.lock().unwrap();
        let i = w.outputs.iter().position(|p| p.id == id)?;
        Some(w.outputs.remove(i))
    }
    pub fn readd_output(&self, p: PortInfo) {
        self.0.lock().unwrap().outputs.push(p);
    }
    /// Makes `send` to the output fail (`on`) or work again.
    pub fn fail_sends(&self, id: &str, on: bool) {
        let mut w = self.0.lock().unwrap();
        w.fail_send.retain(|p| p != id);
        if on {
            w.fail_send.push(id.into());
        }
    }
    /// What was sent to the output `id` so far.
    pub fn sent_to(&self, id: &str) -> Vec<Vec<u8>> {
        let w = self.0.lock().unwrap();
        w.sent
            .iter()
            .filter(|(p, _)| p == id)
            .map(|(_, b)| b.clone())
            .collect()
    }
}

struct OutHandle {
    world: Arc<Mutex<World>>,
    id: String,
}

impl OutputHandle for OutHandle {
    fn send(&mut self, bytes: &[u8]) -> bool {
        let mut w = self.world.lock().unwrap();
        if w.fail_send.contains(&self.id) {
            return false;
        }
        w.sent.push((self.id.clone(), bytes.to_vec()));
        true
    }
    fn lost(&self) -> bool {
        !self
            .world
            .lock()
            .unwrap()
            .outputs
            .iter()
            .any(|p| p.id == self.id)
    }
}

struct Handle {
    world: Arc<Mutex<World>>,
    id: String,
    lost: Arc<Mutex<bool>>,
}

impl InputHandle for Handle {
    fn lost(&self) -> bool {
        *self.lost.lock().unwrap()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut w = self.world.lock().unwrap();
        w.sinks.remove(&self.id);
        w.lost.remove(&self.id);
    }
}

impl MidiBackend for Scripted {
    fn name(&self) -> &'static str {
        "scripted"
    }
    fn list_inputs(&self) -> Result<Vec<PortInfo>, String> {
        let w = self.0.lock().unwrap();
        match &w.fail_list {
            Some(e) => Err(e.clone()),
            None => Ok(w.inputs.clone()),
        }
    }
    fn list_outputs(&self) -> Result<Vec<PortInfo>, String> {
        Ok(self.0.lock().unwrap().outputs.clone())
    }
    fn open_output(&self, id: &str) -> Result<Box<dyn OutputHandle>, String> {
        let mut w = self.0.lock().unwrap();
        w.out_opens += 1;
        if !w.outputs.iter().any(|p| p.id == id) {
            return Err("no such port".into());
        }
        Ok(Box::new(OutHandle {
            world: self.0.clone(),
            id: id.into(),
        }))
    }
    fn open_input(&self, id: &str, sink: ByteSink) -> Result<Box<dyn InputHandle>, String> {
        let mut w = self.0.lock().unwrap();
        w.opens += 1;
        if w.fail_open.iter().any(|f| f == id) {
            return Err("device is busy".into());
        }
        if !w.inputs.iter().any(|p| p.id == id) {
            return Err("no such port".into());
        }
        let lost = Arc::new(Mutex::new(false));
        w.sinks.insert(id.into(), Arc::new(Mutex::new(sink)));
        w.lost.insert(id.into(), lost.clone());
        Ok(Box::new(Handle {
            world: self.0.clone(),
            id: id.into(),
            lost,
        }))
    }
}
