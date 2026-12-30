//! The hand-over of the MIDI messages a playing project sends to MIDI outputs: the audio callback pushes, a control-side
//! pump pops and gives them to the output thread. Lock-free and allocation-free on the audio side, never logs. One message
//! is one `AtomicU64` (route 16 bits, length 8, three data bytes), so no `unsafe` is needed. A full ring drops the newest
//! message and counts it (a stuck note is then released by the stop / seek release of the renderer).

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::Arc;
use yamaar_engine::midi_out::MidiOutEvent;

const CAP: usize = 4096;

pub struct MidiOutRing {
    cells: Vec<AtomicU64>,
    write: AtomicUsize,
    read: AtomicUsize,
    dropped: AtomicU64,
}

fn pack(e: MidiOutEvent) -> u64 {
    (e.route as u64)
        | ((e.len as u64) << 16)
        | ((e.bytes[0] as u64) << 24)
        | ((e.bytes[1] as u64) << 32)
        | ((e.bytes[2] as u64) << 40)
}

fn unpack(w: u64) -> MidiOutEvent {
    MidiOutEvent {
        route: (w & 0xFFFF) as u16,
        len: ((w >> 16) & 0xFF) as u8,
        bytes: [
            ((w >> 24) & 0xFF) as u8,
            ((w >> 32) & 0xFF) as u8,
            ((w >> 40) & 0xFF) as u8,
        ],
    }
}

impl MidiOutRing {
    pub fn new() -> Arc<MidiOutRing> {
        Arc::new(MidiOutRing {
            cells: (0..CAP).map(|_| AtomicU64::new(0)).collect(),
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
        })
    }

    /// Audio thread (the only producer).
    pub fn push(&self, e: MidiOutEvent) -> bool {
        let w = self.write.load(Relaxed);
        if w.wrapping_sub(self.read.load(Acquire)) >= CAP {
            self.dropped.fetch_add(1, Relaxed);
            return false;
        }
        self.cells[w % CAP].store(pack(e), Relaxed);
        self.write.store(w.wrapping_add(1), Release);
        true
    }

    /// Control thread (the only consumer).
    pub fn pop(&self) -> Option<MidiOutEvent> {
        let r = self.read.load(Relaxed);
        if r == self.write.load(Acquire) {
            return None;
        }
        let e = unpack(self.cells[r % CAP].load(Relaxed));
        self.read.store(r.wrapping_add(1), Release);
        Some(e)
    }

    /// Messages dropped because the ring was full.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(route: u16, b: [u8; 3], len: u8) -> MidiOutEvent {
        MidiOutEvent {
            route,
            bytes: b,
            len,
        }
    }

    #[test]
    fn messages_come_out_in_order_and_intact() {
        let r = MidiOutRing::new();
        assert!(r.pop().is_none());
        r.push(ev(7, [0x94, 60, 100], 3));
        r.push(ev(65535, [0xD0, 5, 0], 2));
        assert_eq!(r.pop(), Some(ev(7, [0x94, 60, 100], 3)));
        assert_eq!(r.pop(), Some(ev(65535, [0xD0, 5, 0], 2)));
        assert!(r.pop().is_none());
    }

    #[test]
    fn a_full_ring_drops_and_counts_and_recovers() {
        let r = MidiOutRing::new();
        for _ in 0..CAP {
            assert!(r.push(ev(0, [0x90, 1, 1], 3)));
        }
        assert!(!r.push(ev(0, [0x90, 2, 2], 3)));
        assert_eq!(r.dropped(), 1);
        assert!(r.pop().is_some());
        assert!(r.push(ev(0, [0x90, 3, 3], 3)));
    }
}
