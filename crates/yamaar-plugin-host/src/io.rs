//! What the LV2 and Audio Unit hosts share around the plug-in's own `process`: buffers of our own between the caller and the
//! plug-in, mono / stereo mapping, the check for samples that are not numbers, notes that sound, and a ring for messages
//! between threads. The rules are those of the VST3 host (`vst3/process.rs`). Safe code; nothing here allocates after `new`.
use crate::hosted::{Block, ProcessError};
use crate::midi::{MidiEvent, MidiKind};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Channel-major buffers: channel `c` starts at `c * max`.
pub struct Channels {
    pub max: usize,
    pub in_ch: usize,
    pub out_ch: usize,
    pub key_ch: usize,
    pub input: Box<[f32]>,
    pub key: Box<[f32]>,
    pub output: Box<[f32]>,
}

/// One or two channels of the caller to one or two of the plug-in: a mono plug-in gets the average, a stereo one a copy.
fn feed(dst: &mut [f32], n: usize, max: usize, ch: usize, src: &[&[f32]]) {
    for c in 0..ch {
        let d = &mut dst[c * max..c * max + n];
        match (src.len(), ch) {
            (0, _) => d.fill(0.0),
            (a, b) if a == b => d.copy_from_slice(src[c]),
            (2, 1) => {
                for ((d, l), r) in d.iter_mut().zip(src[0]).zip(src[1]) {
                    *d = (l + r) * 0.5;
                }
            }
            _ => d.copy_from_slice(src[0]),
        }
    }
}

impl Channels {
    pub fn new(max: usize, in_ch: usize, out_ch: usize, key_ch: usize) -> Channels {
        let z = |n: usize| vec![0.0f32; n * max].into_boxed_slice();
        Channels {
            max,
            in_ch,
            out_ch,
            key_ch,
            input: z(in_ch),
            key: z(key_ch),
            output: z(out_ch),
        }
    }

    /// Checks the block and copies its input in; the output buffer is cleared. Returns the frames.
    pub fn load(&mut self, b: &Block<'_, '_>, key: &[&[f32]]) -> Result<usize, ProcessError> {
        let n = b.output.first().map_or(0, |c| c.len());
        if !(1..=2).contains(&b.output.len())
            || b.input.len() > 2
            || key.len() > 2
            || b.output.iter().any(|c| c.len() != n)
            || b.input.iter().chain(key).any(|c| c.len() != n)
        {
            return Err(ProcessError::BadBlock);
        }
        if n > self.max {
            return Err(ProcessError::BlockTooLarge);
        }
        feed(&mut self.input, n, self.max, self.in_ch, b.input);
        feed(&mut self.key, n, self.max, self.key_ch, key);
        for c in 0..self.out_ch {
            self.output[c * self.max..c * self.max + n].fill(0.0);
        }
        Ok(n)
    }

    /// Hands the plug-in's output to the caller, unless it holds something that is not a number.
    pub fn store(&self, b: &mut Block<'_, '_>, n: usize) -> Result<(), ProcessError> {
        let ch = |c: usize| &self.output[c * self.max..c * self.max + n];
        if (0..self.out_ch).any(|c| ch(c).iter().any(|v| !v.is_finite())) {
            return Err(ProcessError::BadOutput);
        }
        let mono = b.output.len() == 1;
        for (c, dst) in b.output.iter_mut().enumerate() {
            match (mono, self.out_ch) {
                (true, 2) => {
                    for ((d, l), r) in dst.iter_mut().zip(ch(0)).zip(ch(1)) {
                        *d = (l + r) * 0.5;
                    }
                }
                (_, 1) => dst.copy_from_slice(ch(0)),
                _ => dst.copy_from_slice(ch(c)),
            }
        }
        Ok(())
    }
}

/// Points of automation for the next block. A block is cut at them into pieces of at least [`PIECE`] frames (except the last),
/// so that a dense curve does not end in runs of a few frames.
pub struct Points(Vec<Point>);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub offset: u32,
    /// Which parameter, in the host's own numbering.
    pub index: u32,
    pub value: f32,
    order: u32,
}
pub const PIECE: u32 = 32;
const MAX_POINTS: usize = 4096;

impl Default for Points {
    fn default() -> Points {
        Points(Vec::with_capacity(MAX_POINTS))
    }
}

impl Points {
    /// False when the list is full.
    pub fn add(&mut self, offset: u32, index: u32, value: f32) -> bool {
        let order = self.0.len() as u32;
        let ok = self.0.len() < MAX_POINTS;
        if ok {
            self.0.push(Point {
                offset,
                index,
                value,
                order,
            });
        }
        ok
    }
    pub fn has(&self, index: u32) -> bool {
        self.0.iter().any(|p| p.index == index)
    }
    /// By time; points of one time stay in the order they came. (The standard library's stable sort would allocate.)
    pub fn sort(&mut self) {
        self.0.sort_unstable_by_key(|p| (p.offset, p.order));
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// Applies the points due at frame `at` through `f`, and returns where the piece that starts there ends. `next` is the
    /// caller's place in the list.
    pub fn piece(&self, next: &mut usize, at: u32, n: u32, mut f: impl FnMut(u32, f32)) -> u32 {
        while let Some(p) = self.0.get(*next) {
            let cut = p.offset - p.offset % PIECE;
            if cut > at {
                return n.min(cut);
            }
            f(p.index, p.value);
            *next += 1;
        }
        n
    }
}

/// Which notes sound, so that "all notes off" can end each of them, whatever the plug-in makes of controller 123.
pub struct Notes(Box<[bool]>);

impl Default for Notes {
    fn default() -> Notes {
        Notes(vec![false; 16 * 128].into_boxed_slice())
    }
}

impl Notes {
    pub fn count(&self) -> usize {
        self.0.iter().filter(|n| **n).count()
    }
    /// Calls `f` with the MIDI messages of an event: one, or a note-off for each sounding note.
    pub fn messages(&mut self, e: &MidiEvent, mut f: impl FnMut(&[u8])) {
        if e.kind == MidiKind::AllNotesOff {
            for (slot, on) in self.0.iter_mut().enumerate() {
                if std::mem::take(on) {
                    f(&[0x80 | (slot / 128) as u8, (slot % 128) as u8, 0]);
                }
            }
            return;
        }
        let (bytes, len) = to_midi(e);
        let (status, pitch) = (bytes[0] & 0xF0, bytes[1] as usize);
        let slot = (bytes[0] & 0x0F) as usize * 128 + pitch;
        match status {
            0x90 => self.0[slot] = true,
            0x80 => self.0[slot] = false,
            _ => {}
        }
        f(&bytes[..len]);
    }
}

/// An event as a MIDI message (not `AllNotesOff`, which has no single one: see [`Notes::messages`]).
pub fn to_midi(e: &MidiEvent) -> ([u8; 3], usize) {
    let c = e.channel.min(15);
    let d = |v: u8| v.min(127);
    match e.kind {
        MidiKind::NoteOn { pitch, velocity: 0 } => ([0x80 | c, d(pitch), 0], 3),
        MidiKind::NoteOn { pitch, velocity } => ([0x90 | c, d(pitch), d(velocity)], 3),
        MidiKind::NoteOff { pitch, velocity } => ([0x80 | c, d(pitch), d(velocity)], 3),
        MidiKind::PolyPressure { pitch, value } => ([0xA0 | c, d(pitch), d(value)], 3),
        MidiKind::ControlChange { cc, value } => ([0xB0 | c, d(cc), d(value)], 3),
        MidiKind::ProgramChange { program } => ([0xC0 | c, d(program), 0], 2),
        MidiKind::ChannelPressure { value } => ([0xD0 | c, d(value), 0], 2),
        MidiKind::PitchBend { value } => {
            let v = value.min(16383);
            ([0xE0 | c, (v & 127) as u8, (v >> 7) as u8], 3)
        }
        MidiKind::AllNotesOff => ([0xB0 | c, 123, 0], 3),
    }
}

/// A MIDI message as an event; `None` for what this host has no event for (system messages, damaged data).
pub fn from_midi(offset: u32, m: &[u8]) -> Option<MidiEvent> {
    let (s, a) = (*m.first()?, *m.get(1)?);
    let b = m.get(2).copied();
    if a > 127 || b.is_some_and(|b| b > 127) {
        return None;
    }
    let kind = match s & 0xF0 {
        0x90 if b? == 0 => MidiKind::NoteOff {
            pitch: a,
            velocity: 0,
        },
        0x90 => MidiKind::NoteOn {
            pitch: a,
            velocity: b?,
        },
        0x80 => MidiKind::NoteOff {
            pitch: a,
            velocity: b?,
        },
        0xA0 => MidiKind::PolyPressure {
            pitch: a,
            value: b?,
        },
        0xB0 => MidiKind::ControlChange { cc: a, value: b? },
        0xC0 => MidiKind::ProgramChange { program: a },
        0xD0 => MidiKind::ChannelPressure { value: a },
        0xE0 => MidiKind::PitchBend {
            value: u16::from(b?) << 7 | u16::from(a),
        },
        _ => return None,
    };
    Some(MidiEvent {
        offset,
        channel: s & 0x0F,
        kind,
    })
}

/// Messages of bytes from one thread to one other, without a lock or an allocation on either side. A message that does not
/// fit is refused whole.
pub struct Ring {
    words: Box<[AtomicU32]>,
    /// Words written / read since the start.
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl Ring {
    pub fn new(bytes: usize) -> Ring {
        Ring {
            words: (0..(bytes / 4).next_power_of_two())
                .map(|_| AtomicU32::new(0))
                .collect(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }
    /// Writer's side: `tag` and the bytes. False when there is no room.
    pub fn push(&self, tag: u32, data: &[u8]) -> bool {
        let need = 2 + data.len().div_ceil(4);
        let head = self.head.load(Ordering::Relaxed);
        let used = head.wrapping_sub(self.tail.load(Ordering::Acquire));
        if need > self.words.len() - used {
            return false;
        }
        let put = |i: usize, w: u32| {
            self.words[head.wrapping_add(i) & (self.words.len() - 1)].store(w, Ordering::Relaxed)
        };
        put(0, tag);
        put(1, data.len() as u32);
        for (i, c) in data.chunks(4).enumerate() {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            put(2 + i, u32::from_ne_bytes(w));
        }
        self.head.store(head.wrapping_add(need), Ordering::Release);
        true
    }
    /// Reader's side: the next message, copied into `buf` (as long as the ring to hold any message).
    pub fn pop<'b>(&self, buf: &'b mut [u32]) -> Option<(u32, &'b [u32], usize)> {
        let tail = self.tail.load(Ordering::Relaxed);
        if tail == self.head.load(Ordering::Acquire) {
            return None;
        }
        let get = |i: usize| {
            self.words[tail.wrapping_add(i) & (self.words.len() - 1)].load(Ordering::Relaxed)
        };
        let (tag, len) = (get(0), get(1) as usize);
        let n = len.div_ceil(4);
        for (i, w) in buf[..n].iter_mut().enumerate() {
            *w = get(2 + i);
        }
        self.tail.store(tail.wrapping_add(2 + n), Ordering::Release);
        Some((tag, &buf[..n], len))
    }
    pub fn is_empty(&self) -> bool {
        self.head.load(Ordering::Acquire) == self.tail.load(Ordering::Acquire)
    }
    /// A buffer [`pop`](Self::pop) can use for any message.
    pub fn buffer(&self) -> Box<[u32]> {
        vec![0; self.words.len()].into_boxed_slice()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosted::Transport;

    #[test]
    fn channels_are_mapped_and_bad_samples_are_refused() {
        let (l, r) = ([1.0f32, 3.0], [3.0f32, 5.0]);
        let mut c = Channels::new(4, 1, 1, 0);
        let (mut a, mut b) = ([9.0f32; 2], [9.0f32; 2]);
        let input: [&[f32]; 2] = [&l, &r];
        let mut out: [&mut [f32]; 2] = [&mut a, &mut b];
        let mut block = Block {
            input: &input,
            output: &mut out,
            transport: Transport::default(),
        };
        assert_eq!(c.load(&block, &[]), Ok(2));
        assert_eq!(c.input[..2], [2.0, 4.0], "a mono plug-in gets the average");
        c.output[..2].copy_from_slice(&[7.0, 8.0]);
        c.store(&mut block, 2).unwrap();
        c.output[1] = f32::NAN;
        assert_eq!(c.store(&mut block, 2), Err(ProcessError::BadOutput));
        assert_eq!((a, b), ([7.0, 8.0], [7.0, 8.0]));
        let long = [0.0f32; 5];
        let mut o = [0.0f32; 5];
        let mut out: [&mut [f32]; 1] = [&mut o];
        let big = Block {
            input: &[&long],
            output: &mut out,
            transport: Transport::default(),
        };
        assert_eq!(c.load(&big, &[]), Err(ProcessError::BlockTooLarge));
    }

    #[test]
    fn a_block_is_cut_at_its_points_in_order() {
        let mut p = Points::default();
        for (o, i, v) in [
            (70, 1, 0.1),
            (5, 1, 0.2),
            (95, 2, 0.3),
            (70, 1, 0.4),
            (200, 1, 0.5),
        ] {
            assert!(p.add(o, i, v));
        }
        assert!(p.has(2) && !p.has(3));
        p.sort();
        let (mut next, mut at, mut seen) = (0, 0, Vec::new());
        while at < 100 {
            let end = p.piece(&mut next, at, 100, |i, v| seen.push((at, i, v)));
            assert!(end > at);
            at = end;
        }
        // 5 is rounded to 0, 70 and 95 to 64; the point behind the block's end is not due
        assert_eq!(
            seen,
            [(0, 1, 0.2), (64, 1, 0.1), (64, 1, 0.4), (64, 2, 0.3)]
        );
        p.clear();
        while p.add(0, 0, 0.0) {}
        assert_eq!(p.0.len(), p.0.capacity(), "it never grows");
    }

    #[test]
    fn midi_goes_there_and_back_and_all_notes_off_ends_each_note() {
        let mut n = Notes::default();
        let mut sent = Vec::new();
        for e in [
            MidiEvent::note_on(0, 2, 60, 100),
            MidiEvent::note_on(0, 5, 61, 90),
            MidiEvent::note_off(1, 2, 60),
            MidiEvent::pitch_bend(2, 1, 8192),
            MidiEvent::control_change(3, 0, 64, 127),
            MidiEvent::program_change(4, 0, 9),
        ] {
            n.messages(&e, |m| {
                assert_eq!(from_midi(e.offset, m), Some(e));
                sent.push(m.to_vec());
            });
        }
        assert_eq!(n.count(), 1);
        sent.clear();
        let off = MidiEvent {
            offset: 0,
            channel: 0,
            kind: MidiKind::AllNotesOff,
        };
        n.messages(&off, |m| sent.push(m.to_vec()));
        assert_eq!(sent, [[0x85, 61, 0]]);
        assert_eq!(n.count(), 0);
        for bad in [&[0xF8u8][..], &[0x90, 200, 1], &[0x90], &[], &[0x90, 60]] {
            assert_eq!(from_midi(0, bad), None);
        }
    }

    #[test]
    fn the_ring_keeps_messages_whole_and_in_order_across_threads() {
        let r = std::sync::Arc::new(Ring::new(1024));
        assert!(!r.push(0, &[0; 2000]), "larger than the ring");
        let w = r.clone();
        let t = std::thread::spawn(move || {
            for i in 0..20_000u32 {
                let m = vec![i as u8; (i % 37) as usize];
                while !w.push(i, &m) {
                    std::thread::yield_now();
                }
            }
        });
        let mut buf = r.buffer();
        let mut next = 0u32;
        while next < 20_000 {
            if let Some((tag, words, len)) = r.pop(&mut buf) {
                assert_eq!((tag, len), (next, (next % 37) as usize));
                let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
                assert!(bytes[..len].iter().all(|b| *b == next as u8));
                next += 1;
            } else {
                std::thread::yield_now();
            }
        }
        t.join().unwrap();
        assert!(r.is_empty());
    }
}
