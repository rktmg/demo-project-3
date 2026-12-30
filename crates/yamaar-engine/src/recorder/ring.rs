//! Lock-free single-producer / single-consumer pieces of the recorder, built from atomics only (no `unsafe`):
//! the capture ring (audio thread writes, writer thread reads) and the marker queue (where the transport jumped).
//! The audio thread never blocks, allocates or logs here.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

/// Interleaved sample ring over `slots` input channels; positions count frames since the start of the recording.
pub struct Ring {
    cells: Vec<AtomicU32>,
    slots: usize,
    capacity: u64,
    write: AtomicU64,
    read: AtomicU64,
}

impl Ring {
    pub fn new(capacity_frames: usize, slots: usize) -> Ring {
        Ring {
            cells: (0..capacity_frames * slots)
                .map(|_| AtomicU32::new(0))
                .collect(),
            slots,
            capacity: capacity_frames as u64,
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }

    /// Producer: frames that fit right now.
    pub fn free(&self) -> u64 {
        self.capacity - (self.write.load(Relaxed) - self.read.load(Acquire))
    }

    /// Producer: copies `n` frames starting at `first` of each wanted channel (0 where a channel is missing), then
    /// publishes them. The caller checked `free() >= n`.
    pub fn push(&self, inputs: &[&[f32]], slot_channels: &[usize], first: usize, n: usize) {
        let w = self.write.load(Relaxed);
        for i in 0..n {
            let base = ((w + i as u64) % self.capacity) as usize * self.slots;
            for (s, ch) in slot_channels.iter().enumerate() {
                let v = inputs
                    .get(*ch)
                    .and_then(|c| c.get(first + i))
                    .copied()
                    .unwrap_or(0.0);
                self.cells[base + s].store(v.to_bits(), Relaxed);
            }
        }
        self.write.store(w + n as u64, Release);
    }

    /// Position the producer has published up to.
    pub fn published(&self) -> u64 {
        self.write.load(Acquire)
    }

    /// Position the consumer has taken up to.
    pub fn read_pos(&self) -> u64 {
        self.read.load(Relaxed)
    }

    /// Consumer: copies `n` frames from the read position into `planar[slot][..n]` and frees them.
    pub fn take(&self, planar: &mut [Vec<f32>], n: usize) {
        let r = self.read.load(Relaxed);
        for i in 0..n {
            let base = ((r + i as u64) % self.capacity) as usize * self.slots;
            for (s, plane) in planar.iter_mut().enumerate().take(self.slots) {
                plane[i] = f32::from_bits(self.cells[base + s].load(Relaxed));
            }
        }
        self.read.store(r + n as u64, Release);
    }
}

/// The transport jumped (or a block was dropped before this one): the writer starts a new take or fills the gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    /// Ring position of the first frame of the block that follows.
    pub ring_frame: u64,
    pub transport: i64,
    pub after_drop: bool,
}

pub struct Markers {
    cells: Vec<AtomicU64>,
    capacity: u64,
    write: AtomicU64,
    read: AtomicU64,
}

impl Markers {
    pub fn new(capacity: usize) -> Markers {
        Markers {
            cells: (0..capacity * 3).map(|_| AtomicU64::new(0)).collect(),
            capacity: capacity as u64,
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }

    /// Producer. False = the queue is full.
    pub fn push(&self, m: Marker) -> bool {
        let w = self.write.load(Relaxed);
        if w - self.read.load(Acquire) >= self.capacity {
            return false;
        }
        let b = (w % self.capacity) as usize * 3;
        self.cells[b].store(m.ring_frame, Relaxed);
        self.cells[b + 1].store(m.transport as u64, Relaxed);
        self.cells[b + 2].store(m.after_drop as u64, Relaxed);
        self.write.store(w + 1, Release);
        true
    }

    /// Consumer: the oldest marker, if any.
    pub fn peek(&self) -> Option<Marker> {
        let r = self.read.load(Relaxed);
        if r == self.write.load(Acquire) {
            return None;
        }
        let b = (r % self.capacity) as usize * 3;
        Some(Marker {
            ring_frame: self.cells[b].load(Relaxed),
            transport: self.cells[b + 1].load(Relaxed) as i64,
            after_drop: self.cells[b + 2].load(Relaxed) != 0,
        })
    }

    pub fn pop(&self) {
        self.read.fetch_add(1, Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_order_across_the_wrap_and_reports_room() {
        let r = Ring::new(8, 2);
        let a: Vec<f32> = (0..6).map(|i| i as f32).collect();
        let b: Vec<f32> = (0..6).map(|i| -(i as f32)).collect();
        assert_eq!(r.free(), 8);
        r.push(&[&a, &b], &[0, 1], 0, 6);
        assert_eq!((r.free(), r.published()), (2, 6));
        let mut out = vec![vec![0.0; 6]; 2];
        r.take(&mut out, 4);
        assert_eq!(out[0][..4], [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(r.free(), 6);
        r.push(&[&a, &b], &[0, 1], 0, 6); // wraps
        r.take(&mut out, 2);
        assert_eq!(out[0][..2], [4.0, 5.0]);
        r.take(&mut out, 6);
        assert_eq!(out[1][..6], [0.0, -1.0, -2.0, -3.0, -4.0, -5.0]);
        assert_eq!(r.read_pos(), 12);
    }

    #[test]
    fn a_missing_channel_is_silence() {
        let r = Ring::new(4, 2);
        r.push(&[&[1.0, 2.0]], &[0, 3], 0, 2);
        let mut out = vec![vec![9.0; 2]; 2];
        r.take(&mut out, 2);
        assert_eq!(out[0], [1.0, 2.0]);
        assert_eq!(out[1], [0.0, 0.0]);
    }

    #[test]
    fn markers_are_fifo_and_bounded() {
        let m = Markers::new(2);
        assert!(m.peek().is_none());
        let mk = |i| Marker {
            ring_frame: i,
            transport: -(i as i64),
            after_drop: i == 1,
        };
        assert!(m.push(mk(0)) && m.push(mk(1)));
        assert!(!m.push(mk(2)));
        assert_eq!(m.peek(), Some(mk(0)));
        m.pop();
        assert_eq!(m.peek(), Some(mk(1)));
        assert!(m.push(mk(2)));
        m.pop();
        assert_eq!(m.peek(), Some(mk(2)));
    }
}
