//! Notes an Audio Unit plays itself. Version 2 units hand them over through `kAudioUnitProperty_MIDIOutputCallback`: during a
//! render the unit calls the host with a list of MIDI packets whose time stamps are frames after the start of that render.
//! The callback puts them into a list of fixed size and the audio thread takes them out after the render; nothing here
//! allocates or waits. A call outside a render (which the interface does not allow) is ignored.
//! Unsafe: reads the packet list the unit passes, which is packed to four bytes and has no other size than what it states.
#![allow(unsafe_code)]
use super::ffi::{Status, TimeStamp};
use crate::io::from_midi;
use crate::midi::MidiEvent;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Messages one render may hand over.
pub const ROOM: usize = 1024;
/// A packet list a unit can mean; a larger count is damage.
const MAX_PACKETS: u32 = 65_536;

/// `MIDIPacketNext`: packets follow each other directly on Intel and at multiples of four on Apple Silicon.
const STEP: usize = if cfg!(target_arch = "aarch64") { 4 } else { 1 };

pub struct MidiOut {
    /// Frame << 32 | length << 24 | the bytes, first one lowest.
    items: Box<[AtomicU64]>,
    len: AtomicU32,
    /// Messages there was no room for / that this host has no event for.
    lost: AtomicU32,
    other: AtomicU32,
    open: AtomicBool,
}

impl MidiOut {
    pub fn new() -> MidiOut {
        MidiOut {
            items: (0..ROOM).map(|_| AtomicU64::new(0)).collect(),
            len: AtomicU32::new(0),
            lost: AtomicU32::new(0),
            other: AtomicU32::new(0),
            open: AtomicBool::new(false),
        }
    }
    /// Before a render.
    pub fn begin(&self) {
        self.len.store(0, Ordering::Relaxed);
        self.open.store(true, Ordering::Release);
    }
    fn put(&self, frame: u32, m: &[u8]) {
        if from_midi(0, m).is_none() {
            self.other.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let i = self.len.load(Ordering::Relaxed);
        let Some(slot) = self.items.get(i as usize) else {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut v = u64::from(frame) << 32 | (m.len() as u64) << 24;
        for (k, b) in m.iter().enumerate() {
            v |= u64::from(*b) << (8 * k);
        }
        slot.store(v, Ordering::Relaxed);
        self.len.store(i + 1, Ordering::Release);
    }
    /// After the render of `frames` frames that began at frame `at` of the block: adds its messages to `out`, in the order of
    /// their time. Returns how many were lost and how many were of a kind there is no event for.
    pub fn finish(&self, at: u32, frames: u32, out: &mut Vec<MidiEvent>) -> (u32, u32) {
        self.open.store(false, Ordering::Release);
        let n = self.len.swap(0, Ordering::AcqRel) as usize;
        let mut lost = self.lost.swap(0, Ordering::Relaxed);
        for v in self.items.iter().take(n) {
            let v = v.load(Ordering::Relaxed);
            let bytes = [v as u8, (v >> 8) as u8, (v >> 16) as u8];
            let offset = at + ((v >> 32) as u32).min(frames.saturating_sub(1));
            let Some(e) = from_midi(offset, &bytes[..(v >> 24 & 3) as usize]) else {
                continue;
            };
            if out.len() == out.capacity() {
                lost += 1;
                continue;
            }
            // units give them in order; one that does not costs a few steps here
            let mut i = out.len();
            while i > 0 && out[i - 1].offset > offset {
                i -= 1;
            }
            out.insert(i, e);
        }
        (lost, self.other.swap(0, Ordering::Relaxed))
    }
}

/// Calls `f` with every MIDI message in the bytes of a packet. A packet may hold several; system exclusive data is one message
/// however long it is, and what continues it in the next packet has no status byte and is passed over.
fn each_message(b: &[u8], mut f: impl FnMut(&[u8])) {
    let mut i = 0;
    while i < b.len() {
        let len = match b[i] {
            0..=0x7F => {
                i += 1;
                continue;
            }
            0x80..=0xBF | 0xE0..=0xEF | 0xF2 => 3,
            0xC0..=0xDF | 0xF1 | 0xF3 => 2,
            0xF0 => b[i..]
                .iter()
                .position(|x| *x == 0xF7)
                .map_or(b.len() - i, |n| n + 1),
            _ => 1,
        };
        let end = (i + len).min(b.len());
        f(&b[i..end]);
        i = end;
    }
}

/// `AUMIDIOutputCallback`. `me` is the [`MidiOut`]; `list` is a `MIDIPacketList`: the count (u32), then for each packet its time
/// (u64), length (u16) and bytes.
pub unsafe extern "C" fn midi_out_cb(
    me: *mut c_void,
    _: *const TimeStamp,
    _: u32,
    list: *const c_void,
) -> Status {
    // SAFETY: `me` is the `MidiOut` of the unit that calls, which outlives it; the list is valid for what it states and
    // nothing in it needs more than four-byte alignment, so every field is read unaligned.
    unsafe {
        let Some(out) = (me as *const MidiOut).as_ref() else {
            return -1;
        };
        if list.is_null() || !out.open.load(Ordering::Acquire) {
            return 0;
        }
        let count = list.cast::<u32>().read_unaligned().min(MAX_PACKETS);
        let mut p = list.cast::<u8>().add(4);
        for i in 0..count {
            if i > 0 {
                p = p.add(p.align_offset(STEP));
            }
            let time = p.cast::<u64>().read_unaligned();
            let len = p.add(8).cast::<u16>().read_unaligned() as usize;
            let data = std::slice::from_raw_parts(p.add(10), len);
            let frame = u32::try_from(time).unwrap_or(u32::MAX);
            each_message(data, |m| out.put(frame, m));
            p = p.add(10 + len);
        }
        0
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A packet list as a unit builds it, for this processor.
    pub fn packet_list(packets: &[(u64, &[u8])]) -> Vec<u32> {
        let mut b = (packets.len() as u32).to_ne_bytes().to_vec();
        for (i, (time, data)) in packets.iter().enumerate() {
            if i > 0 {
                b.resize(b.len().next_multiple_of(STEP), 0);
            }
            b.extend(time.to_ne_bytes());
            b.extend((data.len() as u16).to_ne_bytes());
            b.extend_from_slice(data);
        }
        b.resize(b.len().next_multiple_of(4), 0);
        b.chunks(4)
            .map(|c| u32::from_ne_bytes(c.try_into().unwrap()))
            .collect()
    }
    fn call(m: &MidiOut, packets: &[(u64, &[u8])]) {
        let l = packet_list(packets);
        let t = TimeStamp::default();
        // SAFETY: a live `MidiOut` and a well-formed list.
        let r = unsafe {
            midi_out_cb(
                (m as *const MidiOut).cast_mut().cast(),
                &t,
                0,
                l.as_ptr().cast(),
            )
        };
        assert_eq!(r, 0);
    }

    #[test]
    fn packets_become_events_at_their_frame_in_order() {
        let m = MidiOut::new();
        let mut out = Vec::with_capacity(8);
        call(&m, &[(0, &[0x90, 1, 1])]); // outside a render
        m.begin();
        call(
            &m,
            &[
                (10, &[0x90, 60, 100, 0xC1, 5]), // two messages in one packet
                (3, &[0x80, 60, 0]),             // late in the list, early in time
                (9999, &[0xE2, 0, 64]),          // past the end: the last frame
            ],
        );
        call(&m, &[(10, &[0x90, 61, 0])]); // a second call in the same render; velocity 0 is a note-off
        assert_eq!(m.finish(100, 64, &mut out), (0, 0));
        assert_eq!(
            out,
            [
                MidiEvent::note_off(103, 0, 60),
                MidiEvent::note_on(110, 0, 60, 100),
                MidiEvent::program_change(110, 1, 5),
                MidiEvent::note_off(110, 0, 61),
                MidiEvent::pitch_bend(163, 2, 8192),
            ]
        );
        assert_eq!(m.finish(0, 64, &mut out), (0, 0));
        assert_eq!(out.len(), 5, "handed over once");
    }

    #[test]
    fn system_messages_damage_and_a_flood_are_counted_and_never_grow_the_list() {
        let m = MidiOut::new();
        let mut out = Vec::with_capacity(ROOM + 1);
        m.begin();
        let long: Vec<u8> = std::iter::once(0xF0).chain([1; 300]).collect();
        call(
            &m,
            &[
                (0, &long),               // system exclusive that goes on ...
                (0, &[2, 3, 0xF7]),       // ... in the next packet
                (0, &[0xF8, 0x91, 5, 6]), // clock, then a note
                (0, &[0x90, 60]),         // cut off
                (0, &[]),
            ],
        );
        // the exclusive message, its end mark, the clock and the note without a velocity
        assert_eq!(m.finish(0, 1, &mut out), (0, 4));
        assert_eq!(out, [MidiEvent::note_on(0, 1, 5, 6)]);
        m.begin();
        for _ in 0..ROOM + 7 {
            call(&m, &[(0, &[0x90, 60, 1])]);
        }
        assert_eq!(m.finish(0, 1, &mut out), (7, 0));
        m.begin();
        call(&m, &[(0, &[0x90, 60, 1])]);
        assert_eq!(m.finish(0, 1, &mut out), (1, 0), "the block's list is full");
        assert_eq!(out.len(), out.capacity());
    }
}
