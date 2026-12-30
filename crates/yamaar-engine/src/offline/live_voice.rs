//! What live notes play (ADR-0024, ADR-0031): the instrument of every MIDI track that listens, or one Beat Station channel. The sound
//! enters the strip of the track or channel before that strip's effects, and also sounds while the transport is stopped. Everything is
//! made when the renderer is built; playing allocates nothing.

use super::*;
use crate::live_keys::LiveKeys;
use crate::nebula::NebulaSynth;
use std::hash::{Hash, Hasher};

/// Hits of a sample or drum that can sound at once; the oldest gives way.
const VOICES: usize = 24;
/// Frames in which "all notes off" fades a hit out.
const FADE: f32 = 256.0;

/// One thing that live notes play: a MIDI track that listens (armed, or "play the input without arming"), or the Beat Station channel
/// chosen for the keyboard.
pub(super) struct LiveSlot {
    /// What events are addressed to: the track's id, or the channel's.
    pub(super) id: i64,
    pub(super) strip: usize,
    pub(super) plays: Plays,
    /// What it played in the last block, before the strip: the renderer that an edit is fading out takes the same signal
    /// (see [`Renderer::render_live_fading`]). Empty for a hosted instrument, which plays in its effect slot.
    pub(super) dry: (Vec<f32>, Vec<f32>),
}

pub(super) enum Plays {
    /// The hosted instrument in this effect slot of the strip; its events wait for the next block (fixed capacity).
    Hosted {
        slot: usize,
        waiting: Vec<HostEvent>,
        /// The keys that are down, as the note-ons that pressed them (fixed capacity).
        held: Vec<HostEvent>,
        /// Where the pedals and the pitch wheels are.
        moved: Controls,
    },
    Synth(Box<NebulaSynth>),
    Hits(Box<Hits>),
    /// The built-in note sound of a track without an instrument.
    Keys(Box<LiveKeys>),
    /// The instrument is missing or switched off: the track is as silent as its clips are.
    Nothing,
}

/// A sample or drum played by keys: one shot for each key press, as in a pattern.
pub(super) struct Hits {
    audio: AudioBuffer,
    /// The part of `audio` that plays, in frames.
    start: f64,
    end: f64,
    /// The key at which it sounds as recorded; `None` = every key plays it as recorded.
    root: Option<f64>,
    gains: (f32, f32),
    playing: [Hit; VOICES],
    serial: u64,
    /// Names what is played (the frames, the range, the root): hits go on through an edit that leaves this as it was.
    sound: u64,
}

#[derive(Clone, Copy, Default)]
struct Hit {
    at: f64,
    step: f64,
    level: f32,
    /// Level lost with each frame (0 = plays to its end).
    fall: f32,
    /// Order of the key presses; 0 = silent.
    serial: u64,
}

impl Hits {
    pub(super) fn new(
        audio: AudioBuffer,
        range: (i64, i64),
        root: Option<f64>,
        gains: (f32, f32),
    ) -> Hits {
        let frames = audio.frames() as i64;
        let start = range.0.clamp(0, frames);
        let end = match range.1 {
            0 => frames,
            n => (start + n).min(frames),
        };
        let mut sound = std::collections::hash_map::DefaultHasher::new();
        (start, end, root.map(f64::to_bits), audio.sample_rate).hash(&mut sound);
        for c in &audio.channels {
            c.len().hash(&mut sound);
            for x in c {
                sound.write_u32(x.to_bits());
            }
        }
        Hits {
            sound: sound.finish(),
            audio,
            start: start as f64,
            end: end as f64,
            root,
            gains,
            playing: [Hit::default(); VOICES],
            serial: 0,
        }
    }

    fn press(&mut self, pitch: u8, velocity: f32) {
        self.serial += 1;
        let step = self
            .root
            .map_or(1.0, |r| 2f64.powf((f64::from(pitch) - r) / 12.0));
        // the oldest one; a silent one has serial 0
        if let Some(h) = self.playing.iter_mut().min_by_key(|h| h.serial) {
            *h = Hit {
                at: self.start,
                step,
                level: velocity,
                fall: 0.0,
                serial: self.serial,
            };
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let Some(left) = self.audio.channels.first() else {
            return;
        };
        let right = self.audio.channels.get(1).unwrap_or(left);
        // straight lines between the frames: right enough for a key press, and cheap at any pitch
        let read = |c: &[f32], at: f64| {
            let i = at as usize;
            let t = (at - i as f64) as f32;
            let a = c.get(i).copied().unwrap_or(0.0);
            a + (c.get(i + 1).copied().unwrap_or(0.0) - a) * t
        };
        for h in self.playing.iter_mut().filter(|h| h.serial > 0) {
            for (ol, or) in l.iter_mut().zip(r.iter_mut()) {
                if h.at >= self.end || h.level <= 0.0 {
                    h.serial = 0;
                    break;
                }
                *ol += read(left, h.at) * h.level * self.gains.0;
                *or += read(right, h.at) * h.level * self.gains.1;
                h.at += h.step;
                h.level -= h.fall;
            }
        }
    }
}

/// Adds the first frames of a slot's dry signal to `l` / `r`.
pub(super) fn mix_into(dry: &(Vec<f32>, Vec<f32>), l: &mut [f32], r: &mut [f32]) {
    for (o, x) in l.iter_mut().zip(&dry.0) {
        *o += x;
    }
    for (o, x) in r.iter_mut().zip(&dry.1) {
        *o += x;
    }
}

/// Events of one block that can wait for a hosted instrument.
pub(super) const WAITING: usize = 256;
/// Held keys of a hosted instrument that are remembered.
const HELD_KEYS: usize = 128;

/// Whether `e` is a note-on of the key that `channel` / `pitch` names.
pub(super) fn presses(e: &HostEvent, channel: u8, pitch: u8) -> bool {
    e.channel == channel && matches!(e.kind, HostEventKind::NoteOn { pitch: p, .. } if p == pitch)
}

impl Plays {
    pub(super) fn hosted(slot: usize) -> Plays {
        Plays::Hosted {
            slot,
            waiting: Vec::with_capacity(WAITING),
            held: Vec::with_capacity(HELD_KEYS),
            moved: Controls::default(),
        }
    }
}

impl LiveSlot {
    /// Plays an event at the start of the next block. False when it had to be dropped (the queue is full).
    pub(super) fn handle(&mut self, channel: u8, kind: HostEventKind, now: i64) -> bool {
        match &mut self.plays {
            Plays::Hosted {
                waiting,
                held,
                moved,
                ..
            } => {
                let channel = channel.min(15);
                let event = HostEvent {
                    offset: 0,
                    channel,
                    kind,
                };
                match kind {
                    HostEventKind::NoteOn { pitch, .. } => {
                        held.retain(|e| !presses(e, channel, pitch));
                        if held.len() < held.capacity() {
                            held.push(event);
                        }
                    }
                    HostEventKind::NoteOff { pitch, .. } => {
                        held.retain(|e| !presses(e, channel, pitch));
                    }
                    HostEventKind::AllNotesOff => {
                        held.clear();
                        *moved = Controls::default();
                    }
                    kind => moved.follow(channel, kind),
                }
                if waiting.len() >= WAITING {
                    return false;
                }
                waiting.push(event);
            }
            Plays::Synth(s) => {
                if kind == HostEventKind::AllNotesOff {
                    // (the synth's "all notes off" leaves the pedal and the wheel where they are)
                    s.handle(NebulaEventKind::Cc {
                        number: 64,
                        value: 0,
                    });
                    s.handle(NebulaEventKind::Bend(0));
                }
                let to7 = |v: f32| (v * 127.0).round().clamp(1.0, 127.0) as u8;
                s.handle(match kind {
                    HostEventKind::NoteOn { pitch, velocity } => NebulaEventKind::NoteOn {
                        pitch,
                        velocity: to7(velocity),
                    },
                    HostEventKind::NoteOff { pitch, .. } => NebulaEventKind::NoteOff { pitch },
                    HostEventKind::ControlChange { cc, value } => {
                        NebulaEventKind::Cc { number: cc, value }
                    }
                    HostEventKind::PitchBend { value } => {
                        NebulaEventKind::Bend(i32::from(value) - 8192)
                    }
                    HostEventKind::AllNotesOff => NebulaEventKind::Cc {
                        number: 123,
                        value: 0,
                    },
                    _ => return true,
                });
            }
            Plays::Hits(h) => match kind {
                HostEventKind::NoteOn { pitch, velocity } => h.press(pitch, velocity),
                HostEventKind::AllNotesOff => {
                    for hit in &mut h.playing {
                        hit.fall = (hit.level / FADE).max(1e-6);
                    }
                }
                _ => {}
            },
            Plays::Keys(k) => match kind {
                HostEventKind::NoteOn { pitch, velocity } => k.press(pitch, velocity, now),
                HostEventKind::NoteOff { pitch, .. } => k.release(pitch, now),
                HostEventKind::ControlChange { cc, value } => k.control(cc, value, now),
                HostEventKind::AllNotesOff => k.release_all(now),
                _ => {}
            },
            Plays::Nothing => {}
        }
        true
    }

    pub(super) fn new(id: i64, strip: usize, plays: Plays) -> LiveSlot {
        let frames = match plays {
            Plays::Synth(_) | Plays::Hits(_) | Plays::Keys(_) => CHUNK_FRAMES,
            Plays::Hosted { .. } | Plays::Nothing => 0,
        };
        LiveSlot {
            id,
            strip,
            plays,
            dry: (vec![0.0; frames], vec![0.0; frames]),
        }
    }

    /// Adds the sound of the next block to the strip; a hosted instrument sounds in its effect slot. `now` counts the frames that
    /// were rendered, also while the transport stands still.
    pub(super) fn render(
        &mut self,
        (position, now, rate): (i64, i64, f64),
        l: &mut [f32],
        r: &mut [f32],
    ) {
        let n = l.len().min(r.len()).min(self.dry.0.len());
        if n == 0 {
            return;
        }
        let (a, b) = (&mut self.dry.0[..n], &mut self.dry.1[..n]);
        a.fill(0.0);
        b.fill(0.0);
        match &mut self.plays {
            Plays::Synth(s) => {
                if s.active_voices() > 0 {
                    s.render(position, a, b, &[]);
                }
            }
            Plays::Hits(h) => h.render(a, b),
            Plays::Keys(k) => {
                k.render(rate, now, a, b);
            }
            Plays::Hosted { .. } | Plays::Nothing => {}
        }
        mix_into(&self.dry, l, r);
    }

    /// Takes over the keys that are held in `old`, when it is the same sound. Swaps only.
    pub(super) fn adopt(&mut self, old: &mut LiveSlot, same_sounds: bool) {
        match (&mut self.plays, &mut old.plays) {
            (Plays::Synth(a), Plays::Synth(b)) if a.params() == b.params() => std::mem::swap(a, b),
            (Plays::Keys(a), Plays::Keys(b)) => std::mem::swap(a, b),
            (Plays::Hits(a), Plays::Hits(b)) if same_sounds => std::mem::swap(a, b),
            (Plays::Hits(a), Plays::Hits(b)) if a.sound == b.sound => {
                // the levels are the new ones
                std::mem::swap(&mut a.playing, &mut b.playing);
                std::mem::swap(&mut a.serial, &mut b.serial);
            }
            (
                Plays::Hosted {
                    held: a, moved: p, ..
                },
                Plays::Hosted {
                    held: b, moved: q, ..
                },
            ) => {
                std::mem::swap(a, b);
                std::mem::swap(p, q);
            }
            _ => {}
        }
    }
}
