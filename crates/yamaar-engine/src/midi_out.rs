//! What a MIDI track sends to its MIDI output device while the project plays (`EngineCore::collectMidiFrom` +
//! `EngineCore::collectMidiInto` of the original): the clips' notes and controllers as short channel messages, with the
//! original's rules —
//! * a note-on at the note's start, a note-off at its end (or the last frame before the render limit);
//! * after a jump (seek, loop wrap, first block) every sounding note is released and CC123 is sent, then the controllers
//!   are chased (each CC, the pitch bend and the channel pressure take the value they have at the new position);
//! * when the transport is not playing nothing is left sounding (`release`).
//!
//! Pure data → events, no device, no clock. Nothing here allocates once the plan is built: events are written into a
//! caller-owned `Vec` that was given its capacity beforehand, and an event that does not fit is counted as dropped.

use crate::legacy_synth::PlaybackNote;
use std::sync::{Arc, Mutex};

/// One short MIDI message for the output a track is routed to. `route` indexes [`OutRoutes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct MidiOutEvent {
    pub route: u16,
    pub bytes: [u8; 3],
    /// 2 for program change / channel pressure, 3 for the rest.
    pub len: u8,
}

/// A controller event as the bytes of the track's channel (`controlFor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutControl {
    pub frame: i64,
    pub status: u8,
    pub d1: u8,
    pub d2: u8,
}

/// Append-only table of output device ids. The audio side only ever holds the index; the control side turns an index back
/// into the id. It never shrinks, so an index stays valid for as long as any renderer that holds it lives.
#[derive(Clone, Default)]
pub struct OutRoutes(Arc<Mutex<Vec<String>>>);

impl OutRoutes {
    pub fn new() -> OutRoutes {
        OutRoutes::default()
    }
    /// The index of `id` (added when new). Control thread only (it locks and may allocate).
    pub fn intern(&self, id: &str) -> u16 {
        let mut v = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = v.iter().position(|s| s == id) {
            return i as u16;
        }
        v.push(id.to_string());
        (v.len() - 1).min(u16::MAX as usize) as u16
    }
    /// The device id of an index.
    pub fn name(&self, route: u16) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(route as usize)
            .cloned()
    }
}

/// Where the track's output was last left.
#[derive(Clone)]
struct Run {
    /// The position the next block is expected at; anything else is a jump. -1 = nothing played yet.
    next: i64,
    held: [u8; 128],
    held_count: u32,
    /// The clips left the sustain pedal or the sostenuto pedal down / the pitch wheel away from the centre on the output.
    pedal: bool,
    sostenuto: bool,
    bent: bool,
}

/// One MIDI track routed to an output: its notes (sorted by start) and controllers (sorted by frame).
pub struct OutTrack {
    pub track_id: i64,
    route: u16,
    channel: u8,
    notes: Vec<PlaybackNote>,
    controls: Vec<OutControl>,
    run: Run,
    /// Notes the track's hosted plug-in started on the output and has not ended (per pitch).
    plug_held: [u8; 128],
    /// The plug-in left the pitch wheel away from the centre / a pedal down on the output (undone on release).
    plug_bend: bool,
    plug_sustain: bool,
    plug_sostenuto: bool,
}

/// Where events go: a vector with a fixed capacity and a counter for what did not fit.
pub struct Sink<'a> {
    pub events: &'a mut Vec<MidiOutEvent>,
    pub dropped: &'a mut u64,
}

impl Sink<'_> {
    fn push(&mut self, e: MidiOutEvent) {
        if self.events.len() < self.events.capacity() {
            self.events.push(e);
        } else {
            *self.dropped += 1;
        }
    }
}

fn length_of(status: u8) -> u8 {
    match status & 0xF0 {
        0xC0 | 0xD0 => 2,
        _ => 3,
    }
}

/// Order of messages at the same frame: controllers first (a controller is in place before the note that needs it), then
/// releases, then note-ons (a repeated note retriggers).
fn rank(e: &(i64, [u8; 3])) -> u8 {
    match e.1[0] & 0xF0 {
        0x90 => 2,
        0x80 => 1,
        0xB0 if e.1[1] == 123 => 1,
        _ => 0,
    }
}

impl OutTrack {
    pub fn new(
        track_id: i64,
        route: u16,
        channel_1_based: i64,
        mut notes: Vec<PlaybackNote>,
        mut controls: Vec<OutControl>,
    ) -> OutTrack {
        notes.sort_by_key(|n| n.start_frame);
        controls.sort_by_key(|c| c.frame);
        OutTrack {
            track_id,
            route,
            channel: (channel_1_based.clamp(1, 16) - 1) as u8,
            notes,
            controls,
            run: Run {
                next: -1,
                held: [0; 128],
                held_count: 0,
                pedal: false,
                sostenuto: false,
                bent: false,
            },
            plug_held: [0; 128],
            plug_bend: false,
            plug_sustain: false,
            plug_sostenuto: false,
        }
    }

    /// Sends what a hosted plug-in produced in a block to this track's output, on the track's channel: notes, CCs, pitch bend,
    /// channel / key pressure and program changes. A note-off for a note that is not sounding is dropped (the output never gets
    /// a stray note-off), and so is key pressure for a note that is not sounding.
    pub fn plugin_events(&mut self, evs: &[crate::HostEvent], sink: &mut Sink) {
        use crate::HostEventKind as K;
        let ch = self.channel;
        for e in evs {
            match e.kind {
                K::NoteOn { pitch, velocity } => {
                    let p = pitch.min(127);
                    let v = (velocity.clamp(0.0, 1.0) * 127.0).round().clamp(1.0, 127.0) as u8;
                    self.plug_held[p as usize] = self.plug_held[p as usize].saturating_add(1);
                    sink.push(self.event([0x90 | ch, p, v]));
                }
                K::NoteOff { pitch, velocity } => {
                    let p = pitch.min(127);
                    if self.plug_held[p as usize] > 0 {
                        self.plug_held[p as usize] -= 1;
                        let v = (velocity.clamp(0.0, 1.0) * 127.0).round() as u8;
                        sink.push(self.event([0x80 | ch, p, v]));
                    }
                }
                K::ControlChange { cc, value } => {
                    match cc {
                        64 => self.plug_sustain = value >= 64,
                        66 => self.plug_sostenuto = value >= 64,
                        _ => {}
                    }
                    sink.push(self.event([0xB0 | ch, cc.min(127), value.min(127)]));
                }
                K::PitchBend { value } => {
                    let v = value.min(16383);
                    self.plug_bend = v != 8192;
                    sink.push(self.event([0xE0 | ch, (v & 0x7f) as u8, (v >> 7) as u8]));
                }
                K::ChannelPressure { value } => {
                    sink.push(self.event([0xD0 | ch, value.min(127), 0]));
                }
                K::ProgramChange { program } => {
                    sink.push(self.event([0xC0 | ch, program.min(127), 0]));
                }
                K::PolyPressure { pitch, value } => {
                    let p = pitch.min(127);
                    if self.plug_held[p as usize] > 0 {
                        sink.push(self.event([0xA0 | ch, p, value.min(127)]));
                    }
                }
                K::AllNotesOff => self.release_plugin(sink),
            }
        }
    }

    /// Ends every note the plug-in started and left sounding on the output.
    pub fn release_plugin(&mut self, sink: &mut Sink) {
        let ch = self.channel;
        for p in 0..128usize {
            while self.plug_held[p] > 0 {
                sink.push(self.event([0x80 | ch, p as u8, 0]));
                self.plug_held[p] -= 1;
            }
        }
        if std::mem::take(&mut self.plug_sustain) {
            sink.push(self.event([0xB0 | ch, 64, 0]));
        }
        if std::mem::take(&mut self.plug_sostenuto) {
            sink.push(self.event([0xB0 | ch, 66, 0]));
        }
        if std::mem::take(&mut self.plug_bend) {
            sink.push(self.event([0xE0 | ch, 0, 64])); // centre = 8192
        }
    }

    pub fn plugin_holds_notes(&self) -> bool {
        self.plug_sustain
            || self.plug_sostenuto
            || self.plug_bend
            || self.plug_held.iter().any(|&n| n > 0)
    }

    pub fn route(&self) -> u16 {
        self.route
    }

    pub fn holds_notes(&self) -> bool {
        self.run.held_count > 0
    }

    fn event(&self, b: [u8; 3]) -> MidiOutEvent {
        MidiOutEvent {
            route: self.route,
            bytes: b,
            len: length_of(b[0]),
        }
    }

    fn release_all(&mut self, scratch: &mut Vec<(i64, [u8; 3])>, at: i64) {
        let ch = self.channel;
        for p in 0..128usize {
            while self.run.held[p] > 0 {
                scratch.push((at, [0x80 | ch, p as u8, 0]));
                self.run.held[p] -= 1;
            }
        }
        self.run.held_count = 0;
    }

    /// Everything still sounding is released (transport stopped or paused) and the next block counts as a jump.
    pub fn release(&mut self, sink: &mut Sink) {
        if self.run.held_count > 0 {
            let ch = self.channel;
            for p in 0..128usize {
                while self.run.held[p] > 0 {
                    sink.push(self.event([0x80 | ch, p as u8, 0]));
                    self.run.held[p] -= 1;
                }
            }
            self.run.held_count = 0;
        }
        let ch = self.channel;
        if std::mem::take(&mut self.run.pedal) {
            sink.push(self.event([0xB0 | ch, 64, 0]));
        }
        if std::mem::take(&mut self.run.sostenuto) {
            sink.push(self.event([0xB0 | ch, 66, 0]));
        }
        if std::mem::take(&mut self.run.bent) {
            sink.push(self.event([0xE0 | ch, 0, 64]));
        }
        self.run.next = -1;
    }

    /// The messages of the block `[position, position + frames)`. `stop` = the last frame the render may sound (a note
    /// never sounds past it). `scratch` is caller-owned working space with a fixed capacity.
    pub fn collect(
        &mut self,
        position: i64,
        frames: usize,
        stop: i64,
        scratch: &mut Vec<(i64, [u8; 3])>,
        sink: &mut Sink,
    ) {
        scratch.clear();
        let end = position + frames as i64;
        let ch = self.channel;
        let jump = self.run.next != position;
        if jump {
            self.release_all(scratch, position);
            // (before the chase, which puts back what the clips have at the new position)
            if std::mem::take(&mut self.run.pedal) {
                scratch.push((position, [0xB0 | ch, 64, 0]));
            }
            if std::mem::take(&mut self.run.sostenuto) {
                scratch.push((position, [0xB0 | ch, 66, 0]));
            }
            if std::mem::take(&mut self.run.bent) {
                scratch.push((position, [0xE0 | ch, 0, 64]));
            }
            if self.run.next >= 0 {
                scratch.push((position, [0xB0 | ch, 123, 0]));
            }
            // chase: the controllers start from the values they have at the new position
            let mut cc = [-1i16; 120];
            let (mut bend, mut pressure) = (-1i32, -1i16);
            // program changes are tracked per channel (a clip event may name its own)
            let mut program = [-1i16; 16];
            for c in &self.controls {
                if c.frame >= position {
                    break;
                }
                match c.status & 0xF0 {
                    0xB0 if (c.d1 as usize) < 120 => cc[c.d1 as usize] = c.d2 as i16,
                    0xE0 => bend = c.d1 as i32 | ((c.d2 as i32) << 7),
                    0xD0 => pressure = c.d1 as i16,
                    0xC0 => program[(c.status & 0x0F) as usize] = c.d1 as i16,
                    _ => {}
                }
            }
            for (n, v) in cc.iter().enumerate() {
                if *v >= 0 && scratch.len() < scratch.capacity() {
                    scratch.push((position, [0xB0 | ch, n as u8, *v as u8]));
                }
            }
            // the program after the bank-select controllers above (bank first, then program)
            for (c, v) in program.iter().enumerate() {
                if *v >= 0 && scratch.len() < scratch.capacity() {
                    scratch.push((position, [0xC0 | c as u8, *v as u8, 0]));
                }
            }
            if bend >= 0 {
                scratch.push((
                    position,
                    [0xE0 | ch, (bend & 0x7F) as u8, ((bend >> 7) & 0x7F) as u8],
                ));
            }
            if pressure >= 0 {
                scratch.push((position, [0xD0 | ch, pressure as u8, 0]));
            }
        }
        self.run.next = end;

        // controllers of this block (binary search for the first)
        let first = self.controls.partition_point(|c| c.frame < position);
        for c in self.controls[first..].iter().take_while(|c| c.frame < end) {
            if scratch.len() < scratch.capacity() {
                scratch.push((c.frame, [c.status, c.d1, c.d2]));
            }
        }
        for n in &self.notes {
            if n.start_frame >= end {
                break; // sorted by start
            }
            if n.end_frame < position && n.start_frame < position {
                continue;
            }
            let pitch = n.pitch.clamp(0, 127) as usize;
            let off = n.end_frame.min(stop - 1);
            let starts_here =
                n.start_frame >= position && n.start_frame < end && off > n.start_frame;
            if starts_here && scratch.len() + 2 <= scratch.capacity() {
                let v = if n.velocity.is_finite() {
                    n.velocity
                } else {
                    0.0
                };
                let vel = ((v * 127.0).round() as i32).clamp(1, 127) as u8;
                scratch.push((n.start_frame, [0x90 | ch, pitch as u8, vel]));
                if self.run.held[pitch] < 255 {
                    self.run.held[pitch] += 1;
                    self.run.held_count += 1;
                }
            }
            if off >= position
                && off < end
                && self.run.held[pitch] > 0
                && (starts_here || n.start_frame < position)
                && scratch.len() < scratch.capacity()
            {
                scratch.push((off, [0x80 | ch, pitch as u8, 0]));
                self.run.held[pitch] -= 1;
                self.run.held_count -= 1;
            }
        }
        // stable insertion sort (no allocation): by frame, then by rank
        for i in 1..scratch.len() {
            let e = scratch[i];
            let mut j = i;
            while j > 0 && (scratch[j - 1].0, rank(&scratch[j - 1])) > (e.0, rank(&e)) {
                scratch[j] = scratch[j - 1];
                j -= 1;
            }
            scratch[j] = e;
        }
        for (_, b) in scratch.iter() {
            match b[0] & 0xF0 {
                0xB0 if b[1] == 64 => self.run.pedal = b[2] >= 64,
                0xB0 if b[1] == 66 => self.run.sostenuto = b[2] >= 64,
                0xE0 => self.run.bent = (b[1], b[2]) != (0, 64),
                _ => {}
            }
            sink.push(self.event(*b));
        }
    }
}

#[cfg(test)]
mod tests;
