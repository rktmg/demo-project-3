//! Sending MIDI to an output device (`MidiDevices::run` of the original: a thread that takes the events queued by the engine
//! and sends them). One thread owns every open output port; callers only queue short messages (never block, never touch the
//! device), so the audio thread, the UI thread and the MIDI reader threads can all use it.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;
use yamaar_midi_io::OutputHandle;

enum Cmd {
    /// Takes over an opened port.
    Open(String, Box<dyn OutputHandle>),
    /// One short message (status, data1, data2, length 1..=3).
    Send(String, [u8; 3], u8),
    /// Closes a port.
    Close(String),
}

pub struct MidiOut {
    tx: Sender<Cmd>,
    thread: Option<JoinHandle<()>>,
}

impl Default for MidiOut {
    fn default() -> Self {
        MidiOut::new()
    }
}

impl MidiOut {
    pub fn new() -> MidiOut {
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new()
            .name("yamaar-midi-out".into())
            .spawn(move || run(rx))
            .ok();
        MidiOut { tx, thread }
    }

    /// Hands an opened port over; messages for `id` go to it from now on.
    pub fn open(&self, id: &str, port: Box<dyn OutputHandle>) {
        let _ = self.tx.send(Cmd::Open(id.to_string(), port));
    }

    pub fn close(&self, id: &str) {
        let _ = self.tx.send(Cmd::Close(id.to_string()));
    }

    /// Queues one short message (1..=3 bytes) for the port `id`; a port that is not open drops it.
    pub fn send(&self, id: &str, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > 3 {
            return;
        }
        let mut b = [0u8; 3];
        b[..bytes.len()].copy_from_slice(bytes);
        let _ = self
            .tx
            .send(Cmd::Send(id.to_string(), b, bytes.len() as u8));
    }
}

impl Drop for MidiOut {
    fn drop(&mut self) {
        // closing the channel ends the thread, which drops (closes) every port
        let (dead, _) = channel();
        drop(std::mem::replace(&mut self.tx, dead));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(rx: Receiver<Cmd>) {
    let mut ports: HashMap<String, Box<dyn OutputHandle>> = HashMap::new();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Open(id, p) => {
                ports.insert(id, p);
            }
            Cmd::Close(id) => {
                ports.remove(&id);
            }
            Cmd::Send(id, b, n) => {
                if let Some(p) = ports.get_mut(&id) {
                    if !p.send(&b[..n as usize]) && p.lost() {
                        ports.remove(&id); // the device is gone: the host opens it again when it comes back
                    }
                }
            }
        }
    }
}

/// The notes a route has sounding, so that none is left hanging when the route changes or the stream ends
/// (`EngineCore`: "the MIDI outputs never keep a note hanging").
#[derive(Default)]
pub struct Held {
    counts: Vec<u8>,
}

impl Held {
    pub fn note_on(&mut self, pitch: u8) {
        self.counts.resize(128, 0);
        let c = &mut self.counts[(pitch & 0x7F) as usize];
        *c = c.saturating_add(1);
    }
    pub fn note_off(&mut self, pitch: u8) {
        if let Some(c) = self.counts.get_mut((pitch & 0x7F) as usize) {
            *c = c.saturating_sub(1);
        }
    }
    /// The pitches still sounding (each once per time it was started); the counts are cleared.
    pub fn take(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        for (p, c) in self.counts.iter_mut().enumerate() {
            for _ in 0..*c {
                out.push(p as u8);
            }
            *c = 0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_notes_are_counted_per_start_and_cleared_when_taken() {
        let mut h = Held::default();
        h.note_on(60);
        h.note_on(60);
        h.note_on(64);
        h.note_off(60);
        h.note_off(10); // never started: ignored
        assert_eq!(h.take(), vec![60, 64]);
        assert!(h.take().is_empty());
    }
}
