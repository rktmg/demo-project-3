//! Live MIDI-instrument input: note-on/off events from a keyboard, on-screen piano or MIDI device are queued lock-free and played inside
//! the audio callback, each by the instrument of the MIDI track it is addressed to (ADR-0031). A note without an address is played by the
//! keyboard's instrument or, without one, by the built-in note renderer (32 voices, voice stealing, 30 ms release).
//! Events take effect at the start of the next audio buffer (no sub-buffer timestamps yet).

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex};
use yamaar_engine::live_keys::LiveKeys;

pub use yamaar_engine::live_keys::MAX_VOICES;

/// Room for a few big chords on many tracks between two audio buffers.
const RING: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteEvent {
    On {
        pitch: u8,
        velocity: u8,
    },
    Off {
        pitch: u8,
    },
    AllOff,
    /// Controller / pressure messages (CP09e). Only a hosted VST3 instrument uses them; the built-in live voices ignore them.
    Cc {
        channel: u8,
        cc: u8,
        value: u8,
    },
    /// 14 bit pitch bend, 8192 = centre.
    Bend {
        channel: u8,
        value: u16,
    },
    /// Channel pressure.
    Pressure {
        channel: u8,
        value: u8,
    },
    PolyPressure {
        channel: u8,
        pitch: u8,
        value: u8,
    },
    /// Program change (0..=127). Only a hosted instrument with a program-change parameter uses it.
    Program {
        channel: u8,
        program: u8,
    },
}

fn pack(e: NoteEvent) -> u32 {
    match e {
        NoteEvent::On { pitch, velocity } => {
            (1 << 24) | ((pitch as u32 & 0x7f) << 8) | (velocity as u32 & 0x7f)
        }
        NoteEvent::Off { pitch } => (2 << 24) | ((pitch as u32 & 0x7f) << 8),
        NoteEvent::AllOff => 3 << 24,
        NoteEvent::Cc { channel, cc, value } => {
            (4 << 24)
                | ((channel as u32 & 0xf) << 16)
                | ((cc as u32 & 0x7f) << 8)
                | (value as u32 & 0x7f)
        }
        NoteEvent::Bend { channel, value } => {
            (5 << 24) | ((channel as u32 & 0xf) << 16) | (value as u32 & 0x3fff)
        }
        NoteEvent::Pressure { channel, value } => {
            (6 << 24) | ((channel as u32 & 0xf) << 16) | (value as u32 & 0x7f)
        }
        NoteEvent::PolyPressure {
            channel,
            pitch,
            value,
        } => {
            (7 << 24)
                | ((channel as u32 & 0xf) << 16)
                | ((pitch as u32 & 0x7f) << 8)
                | (value as u32 & 0x7f)
        }
        NoteEvent::Program { channel, program } => {
            (8 << 24) | ((channel as u32 & 0xf) << 16) | (program as u32 & 0x7f)
        }
    }
}

fn unpack(w: u32) -> Option<NoteEvent> {
    let (p, v) = (((w >> 8) & 0x7f) as u8, (w & 0x7f) as u8);
    let ch = ((w >> 16) & 0xf) as u8;
    match w >> 24 {
        1 => Some(NoteEvent::On {
            pitch: p,
            velocity: v,
        }),
        2 => Some(NoteEvent::Off { pitch: p }),
        3 => Some(NoteEvent::AllOff),
        4 => Some(NoteEvent::Cc {
            channel: ch,
            cc: p,
            value: v,
        }),
        5 => Some(NoteEvent::Bend {
            channel: ch,
            value: (w & 0x3fff) as u16,
        }),
        6 => Some(NoteEvent::Pressure {
            channel: ch,
            value: v,
        }),
        7 => Some(NoteEvent::PolyPressure {
            channel: ch,
            pitch: p,
            value: v,
        }),
        8 => Some(NoteEvent::Program {
            channel: ch,
            program: v,
        }),
        _ => None,
    }
}

pub(crate) struct NoteRing {
    /// The address in the upper half, the event in the lower one.
    cells: [AtomicU64; RING],
    head: AtomicU64,
    tail: AtomicU64,
    producer: Mutex<()>,
    dropped: AtomicU64,
}

impl NoteRing {
    pub(crate) fn new() -> Arc<NoteRing> {
        Arc::new(NoteRing {
            cells: std::array::from_fn(|_| AtomicU64::new(0)),
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            producer: Mutex::new(()),
            dropped: AtomicU64::new(0),
        })
    }
    /// The next event and the track it is for (0 = no address).
    pub(crate) fn pop(&self) -> Option<(i64, NoteEvent)> {
        let h = self.head.load(Relaxed);
        if h == self.tail.load(Acquire) {
            return None;
        }
        let w = self.cells[(h as usize) % RING].load(Relaxed);
        self.head.store(h + 1, Release);
        Some(((w >> 32) as i64, unpack(w as u32)?))
    }
}

/// Control-side sender for live notes.
#[derive(Clone)]
pub struct NoteSender {
    pub(crate) ring: Arc<NoteRing>,
}

impl NoteSender {
    pub fn send(&self, e: NoteEvent) -> bool {
        self.send_to(0, e)
    }
    /// Sends an event to the instrument of the MIDI track `track`. (An id no track of this program has is no address.)
    pub fn send_to(&self, track: i64, e: NoteEvent) -> bool {
        let to = u64::from(u32::try_from(track).unwrap_or(0));
        let _g = self.ring.producer.lock().unwrap_or_else(|x| x.into_inner());
        let t = self.ring.tail.load(Relaxed);
        if t - self.ring.head.load(Acquire) >= RING as u64 {
            self.ring.dropped.fetch_add(1, Relaxed);
            return false;
        }
        self.ring.cells[(t as usize) % RING].store((to << 32) | u64::from(pack(e)), Relaxed);
        self.ring.tail.store(t + 1, Release);
        true
    }
    pub fn note_on(&self, pitch: u8, velocity: u8) -> bool {
        self.send(NoteEvent::On { pitch, velocity })
    }
    pub fn note_off(&self, pitch: u8) -> bool {
        self.send(NoteEvent::Off { pitch })
    }
    pub fn all_off(&self) -> bool {
        self.send(NoteEvent::AllOff)
    }
    pub fn dropped(&self) -> u64 {
        self.ring.dropped.load(Relaxed)
    }
}

/// The built-in voices for notes nothing else plays; no allocation after construction.
pub(crate) struct LiveVoices {
    keys: LiveKeys,
}

impl LiveVoices {
    pub(crate) fn new(sample_rate: f64) -> LiveVoices {
        LiveVoices {
            keys: LiveKeys::new(sample_rate),
        }
    }

    pub(crate) fn apply(&mut self, e: NoteEvent, now: i64) {
        match e {
            NoteEvent::On { pitch, velocity } => {
                let velocity = f32::from(velocity.min(127)) / 127.0;
                self.keys.press(pitch, velocity, now);
            }
            NoteEvent::Off { pitch } => self.keys.release(pitch, now),
            NoteEvent::AllOff => self.keys.release_all(now),
            NoteEvent::Cc { cc, value, .. } => self.keys.control(cc, value, now),
            NoteEvent::Bend { .. }
            | NoteEvent::Pressure { .. }
            | NoteEvent::PolyPressure { .. }
            | NoteEvent::Program { .. } => {}
        }
    }

    /// Add the voices' sound for `[chunk_start, chunk_start + n)` into `l`/`r`. Returns true if any voice sounded.
    pub(crate) fn render(
        &mut self,
        rate: f64,
        chunk_start: i64,
        n: usize,
        l: &mut [f32],
        r: &mut [f32],
    ) -> bool {
        self.keys
            .render(rate, chunk_start, &mut l[..n], &mut r[..n])
    }

    #[cfg(test)]
    pub(crate) fn active_count(&self) -> usize {
        self.keys.active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_packing() {
        for e in [
            NoteEvent::On {
                pitch: 60,
                velocity: 100,
            },
            NoteEvent::Off { pitch: 127 },
            NoteEvent::AllOff,
            NoteEvent::Cc {
                channel: 15,
                cc: 64,
                value: 127,
            },
            NoteEvent::Bend {
                channel: 3,
                value: 16383,
            },
            NoteEvent::Bend {
                channel: 0,
                value: 0,
            },
            NoteEvent::Pressure {
                channel: 9,
                value: 77,
            },
            NoteEvent::PolyPressure {
                channel: 2,
                pitch: 61,
                value: 5,
            },
        ] {
            assert_eq!(unpack(pack(e)), Some(e));
        }
        assert_eq!(unpack(0), None);
    }
    #[test]
    fn note_lifecycle_release_and_retire() {
        let mut v = LiveVoices::new(48000.0);
        v.apply(
            NoteEvent::On {
                pitch: 69,
                velocity: 100,
            },
            0,
        );
        let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
        assert!(v.render(48000.0, 0, 512, &mut l, &mut r));
        assert!(l.iter().any(|x| x.abs() > 0.01));
        assert_eq!(v.active_count(), 1);
        v.apply(NoteEvent::Off { pitch: 69 }, 512);
        // release lasts 30 ms = 1440 frames after the note-off
        let (mut l2, mut r2) = (vec![0.0; 2000], vec![0.0; 2000]);
        v.render(48000.0, 512, 2000, &mut l2, &mut r2);
        assert!(l2[1440..].iter().all(|x| *x == 0.0));
        assert!(l2[1430].abs() < 5e-3);
        v.render(
            48000.0,
            2512,
            16,
            &mut l2[..16].to_vec(),
            &mut r2[..16].to_vec(),
        );
        assert_eq!(v.active_count(), 0);
    }
    #[test]
    fn voice_stealing_takes_the_oldest() {
        let mut v = LiveVoices::new(48000.0);
        for i in 0..MAX_VOICES as i64 {
            v.apply(
                NoteEvent::On {
                    pitch: 30 + i as u8,
                    velocity: 90,
                },
                i,
            );
        }
        assert_eq!(v.active_count(), MAX_VOICES);
        v.apply(
            NoteEvent::On {
                pitch: 100,
                velocity: 90,
            },
            1000,
        );
        assert_eq!(v.active_count(), MAX_VOICES);
        assert!(!v.keys.is_down(30), "oldest voice (pitch 30) was stolen");
        assert!(v.keys.is_down(100));
    }
    #[test]
    fn velocity_zero_is_note_off_and_retrigger_releases_old() {
        let mut v = LiveVoices::new(48000.0);
        v.apply(
            NoteEvent::On {
                pitch: 60,
                velocity: 80,
            },
            0,
        );
        v.apply(
            NoteEvent::On {
                pitch: 60,
                velocity: 0,
            },
            100,
        );
        assert!(!v.keys.is_down(60) && v.active_count() == 1);
        v.apply(
            NoteEvent::On {
                pitch: 62,
                velocity: 80,
            },
            200,
        );
        v.apply(
            NoteEvent::On {
                pitch: 62,
                velocity: 80,
            },
            300,
        );
        assert!(v.keys.is_down(62));
        assert_eq!(v.active_count(), 3, "two are fading out");
    }

    #[test]
    fn an_event_keeps_its_address() {
        let ring = NoteRing::new();
        let s = NoteSender { ring: ring.clone() };
        assert!(s.note_on(60, 100));
        assert!(s.send_to(7, NoteEvent::Off { pitch: 61 }));
        assert!(s.send_to(i64::from(u32::MAX), NoteEvent::AllOff));
        assert!(s.send_to(-5, NoteEvent::AllOff));
        let on = NoteEvent::On {
            pitch: 60,
            velocity: 100,
        };
        assert_eq!(ring.pop(), Some((0, on)));
        assert_eq!(ring.pop(), Some((7, NoteEvent::Off { pitch: 61 })));
        assert_eq!(ring.pop(), Some((i64::from(u32::MAX), NoteEvent::AllOff)));
        assert_eq!(ring.pop(), Some((0, NoteEvent::AllOff)));
        assert_eq!(ring.pop(), None);
    }
}
