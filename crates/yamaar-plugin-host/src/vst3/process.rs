//! CP09b step 3: running audio through the plug-in. `Instance::process` is the audio-thread entry point.
//!
//! Real-time rules kept here: no allocation, no lock, no file or log access inside `process` - every buffer, pointer table and
//! the transport structure were made by `prepare`. The caller's slices are never given to the plug-in: input is copied into
//! the plug-in's own input buffers and its output is checked, mapped and copied back, so a misbehaving plug-in can only
//! damage buffers this module owns. A block the plug-in fails, or fills with NaN / infinity, becomes silence and sets the
//! problem flag (`take_problem`), like the original's hosted effect. What happens inside the plug-in is up to the plug-in.
//!
//! Channels: the caller passes one or two channels in and out; a mono plug-in is fed the average of two channels and its
//! output is copied to both. An instrument (no audio input) ignores the input.
//!
//! Silence flags: a silent input channel (all zero) is flagged; an output channel the plug-in flags as silent is written as
//! zeros whatever the plug-in left in its buffer.
//! Unsafe: calls through the plug-in's tables, raw pointers into buffers owned here.
#![allow(unsafe_code)]

use super::abi::*;
use super::events::EventList;
use super::instance::Instance;
use super::param_changes::ParamChanges;
use super::params::ParamShared;
use super::prepare::Prepared;
use crate::midi::{MidiEvent, MidiKind};
use std::sync::Arc;

/// Transport information for one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    pub playing: bool,
    pub tempo: f64,
    /// Position of the block's first frame, in frames from the project start.
    pub position_frames: i64,
    /// Quarter notes from the start of the song to that frame; `None` = the song has one tempo, so it follows from the tempo.
    pub beat: Option<f64>,
    pub numerator: i32,
    pub denominator: i32,
}

impl Transport {
    /// Quarter notes from the start of the song.
    pub fn quarter_notes(&self, rate: f64) -> f64 {
        self.beat
            .unwrap_or(self.position_frames as f64 / rate * self.tempo / 60.0)
    }
}

impl Default for Transport {
    fn default() -> Self {
        Transport {
            playing: false,
            tempo: 120.0,
            position_frames: 0,
            beat: None,
            numerator: 4,
            denominator: 4,
        }
    }
}

/// One block: `input` and `output` hold one slice per channel (1 or 2), all of the same length.
pub struct Block<'a, 'b> {
    pub input: &'a [&'a [f32]],
    pub output: &'a mut [&'b mut [f32]],
    pub transport: Transport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessError {
    NotPrepared,
    /// Channel counts the adaptation does not cover (more than two, or unequal slice lengths).
    BadBlock,
    /// More frames than `prepare` was told; split the block.
    BlockTooLarge,
    /// The plug-in returned this result code; the block is silence.
    PluginFailed(TResult),
    /// The plug-in produced NaN or infinity; the block is silence.
    BadOutput,
}

/// Everything `process` touches, made once by `prepare`.
pub(super) struct ProcessBuffers {
    max_block: usize,
    in_ch: usize,
    out_ch: usize,
    /// Channel-major: channel `c` starts at `c * max_block`.
    in_data: Box<[f32]>,
    out_data: Box<[f32]>,
    /// Channel pointer tables the bus structures point to (kept alive here, read by the plug-in).
    #[allow(dead_code)]
    in_ptrs: Box<[*mut f32]>,
    // Kept alive for the plug-in (see `in_ptrs`); never read by Rust.
    #[allow(dead_code)]
    out_ptrs: Box<[*mut f32]>,
    in_buses: Box<[AudioBusBuffers]>,
    /// The side-chain key: channel-major like `in_data`; `key_ch` is 0 without an active auxiliary input.
    key_ch: usize,
    key_data: Box<[f32]>,
    // Kept alive for the plug-in like `in_ptrs`; never read by Rust.
    #[allow(dead_code)]
    key_ptrs: Box<[*mut f32]>,
    /// Position of the key bus in `in_buses`.
    key_bus: Option<usize>,
    out_buses: Box<[AudioBusBuffers]>,
    context: Box<ProcessContext>,
    shared: Arc<ParamShared>,
    changes_in: ParamChanges,
    changes_out: ParamChanges,
    events_in: EventList,
    events_out: EventList,
    /// Notes the plug-in produced in the last block (note-on / note-off only), valid until the next `process`.
    out_midi: Vec<MidiEvent>,
    /// Per channel and pitch: the id of the sounding note, or -1 (the host pairs every note-off with its note-on).
    sounding: Box<[i32]>,
    next_note_id: i32,
    /// The plug-in has an event input bus.
    takes_events: bool,
    /// `[channel * MIDI_CONTROLLERS + controller]` -> parameter position (`u32::MAX` = the plug-in maps nothing there). Made by
    /// `prepare` from the plug-in's `IMidiMapping`; empty when it has none.
    midi_map: Box<[u32]>,
    /// The plug-in's program-change parameter: `(position, step count)`; `None` when it has none.
    program_param: Option<(u32, i32)>,
    stats: EventStats,
    pub(super) processing: bool,
    pub(super) problem: bool,
}

// SAFETY: the raw pointers point into this struct's own boxes; the struct is used by one thread at a time.
unsafe impl Send for ProcessBuffers {}

impl ProcessBuffers {
    fn fill_events(&mut self, events: &[MidiEvent], n: usize) {
        if !self.takes_events {
            self.stats.ignored = self.stats.ignored.saturating_add(events.len() as u32);
            return;
        }
        let mut last = 0i32;
        let last_frame = n as i32 - 1;
        // a full list counts what it refuses itself (`take_event_stats` reads it)
        let mut push = |this: &mut ProcessBuffers, e: Event| {
            this.events_in.push(e);
        };
        for ev in events {
            let at = (ev.offset.min(last_frame as u32) as i32).max(last);
            last = at;
            let ch = ev.channel.min(15);
            match ev.kind {
                MidiKind::NoteOn { pitch, velocity: 0 } => {
                    self.note_off(at, ch, pitch.min(127), 0, &mut push);
                }
                MidiKind::NoteOn { pitch, velocity } => {
                    let pitch = pitch.min(127);
                    let slot = ch as usize * 128 + pitch as usize;
                    if self.sounding[slot] >= 0 {
                        self.note_off(at, ch, pitch, 0, &mut push);
                    }
                    let id = self.next_note_id;
                    self.next_note_id = (id + 1) & i32::MAX;
                    self.sounding[slot] = id;
                    let e = Event::note_on(
                        at,
                        ch as i16,
                        pitch as i16,
                        velocity.min(127) as f32 / 127.0,
                        id,
                    );
                    push(self, e);
                }
                MidiKind::NoteOff { pitch, velocity } => {
                    self.note_off(at, ch, pitch.min(127), velocity.min(127), &mut push);
                }
                MidiKind::ControlChange { cc, value } => {
                    let v = value.min(127) as f64 / 127.0;
                    self.controller_point(at, ch, cc.min(127) as usize, v);
                }
                MidiKind::PitchBend { value } => {
                    let v = value.min(16383) as f64 / 16383.0;
                    self.controller_point(at, ch, CTRL_PITCH_BEND, v);
                }
                MidiKind::ChannelPressure { value } => {
                    let v = value.min(127) as f64 / 127.0;
                    self.controller_point(at, ch, CTRL_AFTER_TOUCH, v);
                }
                MidiKind::ProgramChange { program } => match self.program_param {
                    Some((pos, steps)) => {
                        let v = (program as f64).min(steps as f64) / steps as f64;
                        if !self.changes_in.push_point(pos as usize, at, v) {
                            self.stats.dropped_in = self.stats.dropped_in.saturating_add(1);
                        }
                    }
                    None => self.stats.unmapped = self.stats.unmapped.saturating_add(1),
                },
                MidiKind::PolyPressure { pitch, value } => {
                    let pitch = pitch.min(127);
                    let id = self.sounding[ch as usize * 128 + pitch as usize];
                    if id < 0 {
                        self.stats.unmapped = self.stats.unmapped.saturating_add(1);
                    } else {
                        let e = Event::poly_pressure(
                            at,
                            ch as i16,
                            pitch as i16,
                            value.min(127) as f32 / 127.0,
                            id,
                        );
                        push(self, e);
                    }
                }
                MidiKind::AllNotesOff => {
                    for slot in 0..self.sounding.len() {
                        if self.sounding[slot] >= 0 {
                            let (c, p) = ((slot / 128) as u8, (slot % 128) as u8);
                            self.note_off(at, c, p, 0, &mut push);
                        }
                    }
                }
            }
        }
    }

    /// A controller value as a parameter point through the plug-in's `IMidiMapping`.
    fn controller_point(&mut self, at: i32, ch: u8, controller: usize, value: f64) {
        let pos = self
            .midi_map
            .get(ch as usize * MIDI_CONTROLLERS + controller)
            .copied()
            .unwrap_or(u32::MAX);
        if pos == u32::MAX {
            self.stats.unmapped = self.stats.unmapped.saturating_add(1);
        } else if !self.changes_in.push_point(pos as usize, at, value) {
            self.stats.dropped_in = self.stats.dropped_in.saturating_add(1);
        }
    }

    pub(super) fn set_program_param(&mut self, p: Option<(u32, i32)>) {
        self.program_param = p;
    }

    pub(super) fn set_midi_map(&mut self, map: Box<[u32]>) {
        self.midi_map = map;
    }

    fn note_off(
        &mut self,
        at: i32,
        ch: u8,
        pitch: u8,
        velocity: u8,
        push: &mut impl FnMut(&mut ProcessBuffers, Event),
    ) {
        let slot = ch as usize * 128 + pitch as usize;
        let id = std::mem::replace(&mut self.sounding[slot], -1);
        let e = Event::note_off(at, ch as i16, pitch as i16, velocity as f32 / 127.0, id);
        push(self, e);
    }

    /// Reads what the plug-in added to its output list into `out_midi`.
    fn collect_output_events(&mut self) {
        for i in 0..self.events_out.len() {
            let Some(e) = self.events_out.get(i) else {
                break;
            };
            let (ch, pitch) = (
                e.channel().clamp(0, 15) as u8,
                e.pitch().clamp(0, 127) as u8,
            );
            let offset = e.sample_offset.max(0) as u32;
            let vel = (e.velocity().clamp(0.0, 1.0) * 127.0).round() as u8;
            match e.kind {
                EVENT_NOTE_ON if self.out_midi.len() < self.out_midi.capacity() => {
                    self.out_midi.push(MidiEvent {
                        offset,
                        channel: ch,
                        kind: MidiKind::NoteOn {
                            pitch,
                            velocity: vel.max(1),
                        },
                    });
                }
                EVENT_NOTE_OFF if self.out_midi.len() < self.out_midi.capacity() => {
                    self.out_midi.push(MidiEvent {
                        offset,
                        channel: ch,
                        kind: MidiKind::NoteOff {
                            pitch,
                            velocity: vel,
                        },
                    });
                }
                EVENT_LEGACY_CC_OUT => {
                    match decode_legacy_cc_out(e.body[0], e.body[1], e.body[2], e.body[3]) {
                        Some((channel, kind)) if self.out_midi.len() < self.out_midi.capacity() => {
                            self.out_midi.push(MidiEvent {
                                offset,
                                channel,
                                kind,
                            });
                        }
                        Some(_) => {
                            self.stats.dropped_out = self.stats.dropped_out.saturating_add(1);
                        }
                        // not a message MIDI can carry: counted, not invented
                        None => self.stats.other_out = self.stats.other_out.saturating_add(1),
                    }
                }
                EVENT_NOTE_ON | EVENT_NOTE_OFF => {
                    self.stats.dropped_out = self.stats.dropped_out.saturating_add(1);
                }
                _ => self.stats.other_out = self.stats.other_out.saturating_add(1),
            }
        }
    }

    pub(super) fn new(p: &Prepared, shared: &Arc<ParamShared>) -> ProcessBuffers {
        let max_block = p.settings.max_block as usize;
        let (in_ch, out_ch) = (
            p.main_in_channels() as usize,
            p.main_out_channels() as usize,
        );
        let mut in_data = vec![0.0f32; in_ch * max_block].into_boxed_slice();
        let mut out_data = vec![0.0f32; out_ch * max_block].into_boxed_slice();
        let mut in_ptrs: Box<[*mut f32]> = (0..in_ch)
            .map(|c| in_data[c * max_block..].as_mut_ptr())
            .collect();
        let mut out_ptrs: Box<[*mut f32]> = (0..out_ch)
            .map(|c| out_data[c * max_block..].as_mut_ptr())
            .collect();
        // Every bus is listed; only the first main bus of each direction is active and carries the channel pointers.
        let make = |buses: &[super::prepare::BusDesc],
                    ptrs: &mut Box<[*mut f32]>|
         -> Box<[AudioBusBuffers]> {
            let mut first = true;
            buses
                .iter()
                .map(|b| {
                    let live = b.active && b.main && first;
                    first &= !live;
                    AudioBusBuffers {
                        num_channels: if live { b.channels as i32 } else { 0 },
                        silence_flags: 0,
                        channel_buffers32: if live {
                            ptrs.as_mut_ptr()
                        } else {
                            std::ptr::null_mut()
                        },
                    }
                })
                .collect()
        };
        let mut in_buses = make(&p.inputs, &mut in_ptrs);
        let key_ch = p.key_channels() as usize;
        let mut key_data = vec![0.0f32; key_ch * max_block].into_boxed_slice();
        let mut key_ptrs: Box<[*mut f32]> = (0..key_ch)
            .map(|c| key_data[c * max_block..].as_mut_ptr())
            .collect();
        let key_bus = p.key_bus();
        if let Some(k) = key_bus {
            in_buses[k].num_channels = key_ch as i32;
            in_buses[k].channel_buffers32 = key_ptrs.as_mut_ptr();
        }
        let out_buses = make(&p.outputs, &mut out_ptrs);
        ProcessBuffers {
            max_block,
            in_ch,
            out_ch,
            in_data,
            out_data,
            in_ptrs,
            out_ptrs,
            in_buses,
            key_ch,
            key_data,
            key_ptrs,
            key_bus,
            out_buses,
            context: Box::new(ProcessContext::default()),
            shared: Arc::clone(shared),
            changes_in: ParamChanges::new(shared, INPUT_POINTS),
            changes_out: ParamChanges::new(shared, OUTPUT_POINTS),
            events_in: EventList::new(INPUT_EVENTS),
            events_out: EventList::new(OUTPUT_EVENTS),
            out_midi: Vec::with_capacity(OUTPUT_EVENTS),
            sounding: vec![-1; 16 * 128].into_boxed_slice(),
            next_note_id: 0,
            takes_events: p.event_inputs > 0,
            midi_map: Box::new([]),
            program_param: None,
            stats: EventStats::default(),
            processing: false,
            problem: false,
        }
    }
}

/// Points one parameter can get per block from the host / from the plug-in.
const INPUT_POINTS: usize = 64;
const OUTPUT_POINTS: usize = 4;
/// Events one block can carry into / out of the plug-in.
const INPUT_EVENTS: usize = 1024;
const OUTPUT_EVENTS: usize = 256;

/// What happened to events that could not be delivered (read and reset by `Instance::take_event_stats`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventStats {
    /// Events given to a plug-in that has no event input (an effect): dropped.
    pub ignored: u32,
    /// Events dropped because the block's list was full.
    pub dropped_in: u32,
    /// Events the plug-in tried to add while its output list was full.
    pub dropped_out: u32,
    /// Output events that were not note-on / note-off (not passed on).
    pub other_out: u32,
    /// Controller / pressure events the plug-in has no mapping for (or a pressure for a note that is not sounding): dropped.
    pub unmapped: u32,
}

fn is_silent(x: &[f32]) -> bool {
    x.iter().all(|v| *v == 0.0)
}

impl Instance {
    /// Starts processing if it has not started (`setProcessing(true)`), then runs one block. Audio thread: the caller owns
    /// `&mut self` for the call, so no control call can overlap.
    pub fn process(&mut self, block: &mut Block<'_, '_>) -> Result<(), ProcessError> {
        self.process_with_events(block, &[])
    }

    /// `process` with notes for the block. Events are in playing order (a later event never has a smaller offset; one that
    /// does is moved to the previous event's frame), offsets at or beyond the block length go to its last frame. Every note-on
    /// gets a note id and its note-off carries it; a note-on for a sounding note first ends the old one;
    /// `MidiKind::AllNotesOff` ends all sounding notes. A plug-in with no event input ignores the events (counted).
    pub fn process_with_events(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
    ) -> Result<(), ProcessError> {
        self.process_with_key(block, events, &[])
    }

    /// `process_with_events` with the side-chain key for the block: one slice per channel (1 or 2), as long as the block. An
    /// empty `key` (or a plug-in whose key input is not active) means silence on the key bus / no key bus; the key is read,
    /// never written.
    pub fn process_with_key(
        &mut self,
        block: &mut Block<'_, '_>,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        let n = block.output.first().map_or(0, |c| c.len());
        if let Some(b) = self.buffers.as_mut() {
            b.events_in.clear();
            b.events_out.clear();
            b.out_midi.clear();
        }
        let result = self.process_inner(block, n, events, key);
        if let Some(b) = self.buffers.as_mut() {
            if result.is_ok() {
                let shared = &b.shared;
                b.changes_out
                    .for_each_last(|pos, v| shared.post_from_plugin(pos, v.clamp(0.0, 1.0)));
            }
            b.changes_in.clear();
            b.changes_out.clear();
        }
        if result.is_err() {
            for c in block.output.iter_mut() {
                c.fill(0.0);
            }
            if let Some(b) = self.buffers.as_mut() {
                b.problem |= matches!(
                    result,
                    Err(ProcessError::PluginFailed(_) | ProcessError::BadOutput)
                );
            }
        }
        result
    }

    fn process_inner(
        &mut self,
        block: &mut Block<'_, '_>,
        n: usize,
        events: &[MidiEvent],
        key: &[&[f32]],
    ) -> Result<(), ProcessError> {
        let prepared = self.prepared.as_ref().ok_or(ProcessError::NotPrepared)?;
        let rate = prepared.settings.sample_rate;
        let offline = prepared.settings.offline;
        let buf = self.buffers.as_mut().ok_or(ProcessError::NotPrepared)?;
        if block.output.is_empty()
            || block.output.len() > 2
            || block.input.len() > 2
            || block.output.iter().any(|c| c.len() != n)
            || block.input.iter().any(|c| c.len() != n)
            || key.len() > 2
            || key.iter().any(|c| c.len() != n)
        {
            return Err(ProcessError::BadBlock);
        }
        if n == 0 {
            return Ok(());
        }
        if n > buf.max_block {
            return Err(ProcessError::BlockTooLarge);
        }
        if !buf.processing {
            // SAFETY: live processor.
            let r = unsafe { (self.processor.vtbl().set_processing)(self.processor.as_ptr(), 1) };
            if r != RESULT_OK {
                return Err(ProcessError::PluginFailed(r));
            }
            buf.processing = true;
        }

        // input: caller -> the plug-in's own buffers
        let mb = buf.max_block;
        let mut flags = 0u64;
        for c in 0..buf.in_ch {
            let dst = &mut buf.in_data[c * mb..c * mb + n];
            match (block.input.len(), buf.in_ch) {
                (0, _) => dst.fill(0.0),
                (a, b) if a == b => dst.copy_from_slice(block.input[c]),
                (2, 1) => {
                    for ((d, l), r) in dst.iter_mut().zip(block.input[0]).zip(block.input[1]) {
                        *d = (l + r) * 0.5;
                    }
                }
                _ => dst.copy_from_slice(block.input[0]), // one channel to two
            }
            if is_silent(dst) {
                flags |= 1 << c;
            }
        }
        let mut key_flags = 0u64;
        for c in 0..buf.key_ch {
            let dst = &mut buf.key_data[c * mb..c * mb + n];
            match (key.len(), buf.key_ch) {
                (0, _) => dst.fill(0.0),
                (a, b) if a == b => dst.copy_from_slice(key[c]),
                (2, 1) => {
                    for ((d, l), r) in dst.iter_mut().zip(key[0]).zip(key[1]) {
                        *d = (l + r) * 0.5;
                    }
                }
                _ => dst.copy_from_slice(key[0]), // one channel to two
            }
            if is_silent(dst) {
                key_flags |= 1 << c;
            }
        }
        for c in 0..buf.out_ch {
            buf.out_data[c * mb..c * mb + n].fill(0.0);
        }

        let t = block.transport;
        let ctx = &mut *buf.context;
        ctx.state = CTX_TEMPO_VALID
            | CTX_TIME_SIG_VALID
            | CTX_PROJECT_TIME_MUSIC_VALID
            | if t.playing { CTX_PLAYING } else { 0 };
        ctx.sample_rate = rate;
        ctx.project_time_samples = t.position_frames;
        ctx.continuous_time_samples = t.position_frames;
        ctx.tempo = t.tempo;
        ctx.time_sig_numerator = t.numerator;
        ctx.time_sig_denominator = t.denominator;
        ctx.project_time_music = t.quarter_notes(rate);

        // pending host values become one point at the block start, unless explicit points (automation) exist
        {
            let changes = &mut buf.changes_in;
            buf.shared.drain_to_plugin(|pos, v| {
                if !changes.has_points(pos) {
                    changes.push_point(pos, 0, v);
                }
            });
        }
        buf.fill_events(events, n);
        for b in buf.in_buses.iter_mut() {
            b.silence_flags = flags;
        }
        if let Some(k) = buf.key_bus {
            buf.in_buses[k].silence_flags = key_flags;
        }
        for b in buf.out_buses.iter_mut() {
            b.silence_flags = 0;
        }
        let mut data = ProcessData {
            process_mode: if offline { MODE_OFFLINE } else { MODE_REALTIME },
            symbolic_sample_size: SAMPLE_32,
            num_samples: n as i32,
            num_inputs: buf.in_buses.len() as i32,
            num_outputs: buf.out_buses.len() as i32,
            inputs: buf.in_buses.as_mut_ptr(),
            outputs: buf.out_buses.as_mut_ptr(),
            input_parameter_changes: buf.changes_in.as_ptr(),
            output_parameter_changes: buf.changes_out.as_ptr(),
            input_events: buf.events_in.as_ptr(),
            output_events: buf.events_out.as_ptr(),
            process_context: &mut *buf.context,
        };
        // SAFETY: live processor; `data` and everything it points to are owned by `buf` or this frame and outlive the call.
        let r = unsafe {
            (self.processor.vtbl().process)(
                self.processor.as_ptr(),
                (&mut data as *mut ProcessData).cast(),
            )
        };
        if r != RESULT_OK {
            return Err(ProcessError::PluginFailed(r));
        }

        buf.collect_output_events();
        // output: honour the silence flags, refuse NaN / infinity, map to the caller's channels
        let out_flags = buf
            .out_buses
            .iter()
            .find(|b| b.num_channels > 0)
            .map_or(0, |b| b.silence_flags);
        for c in 0..buf.out_ch {
            let ch = &mut buf.out_data[c * mb..c * mb + n];
            if out_flags >> c & 1 == 1 {
                ch.fill(0.0);
            } else if ch.iter().any(|v| !v.is_finite()) {
                return Err(ProcessError::BadOutput);
            }
        }
        let (oc, pc) = (block.output.len(), buf.out_ch);
        for (c, dst) in block.output.iter_mut().enumerate() {
            match (oc, pc) {
                (a, b) if a == b => dst.copy_from_slice(&buf.out_data[c * mb..c * mb + n]),
                (2, 1) => dst.copy_from_slice(&buf.out_data[..n]),
                _ => {
                    // two plug-in channels to one caller channel
                    for (i, d) in dst.iter_mut().enumerate() {
                        *d = (buf.out_data[i] + buf.out_data[mb + i]) * 0.5;
                    }
                }
            }
        }
        Ok(())
    }

    /// Control side: hands the processor the parameter values it has not taken yet, in the shortest `process` call there is:
    /// **one frame** of silence carrying nothing but the parameter changes. A value only reaches a processor inside
    /// `process`, and the engine processes nothing at all while the transport is stopped, so without this a change made then
    /// would be missing from the saved state.
    ///
    /// VST3 reserves `numSamples = 0` for exactly this handover, and that is what this did first - but not one of the 36
    /// third-party plug-ins tried (all built on DPF) applied a parameter from such a call, while every one of them applied it
    /// from a frame of audio. One frame (0.02 ms at 48 kHz) is the smallest step that really works; the caller
    /// ([`Instance::save_state`] through the engine) first lets the audio thread take the values whenever blocks are
    /// flowing, so a save during playback normally costs no frame at all.
    ///
    /// The audio thread is not involved (the caller holds the instance, as it does for every control call). Nothing happens
    /// when no value is waiting or the plug-in was never prepared, and a plug-in that was not processing is left so.
    pub(super) fn flush_parameters(&mut self) -> Result<(), String> {
        if !self.shared.has_pending_to_plugin() {
            return Ok(());
        }
        let Some(prepared) = self.prepared.as_ref() else {
            return Ok(());
        };
        let offline = prepared.settings.offline;
        let buf = match self.buffers.as_mut() {
            Some(b) => b,
            None => return Ok(()),
        };
        buf.changes_in.clear();
        buf.changes_out.clear();
        // the one frame is silence, in every bus the plug-in may read or write
        for c in 0..buf.in_ch {
            buf.in_data[c * buf.max_block] = 0.0;
        }
        for c in 0..buf.key_ch {
            buf.key_data[c * buf.max_block] = 0.0;
        }
        for c in 0..buf.out_ch {
            buf.out_data[c * buf.max_block] = 0.0;
        }
        {
            let changes = &mut buf.changes_in;
            buf.shared.drain_to_plugin(|pos, v| {
                changes.push_point(pos, 0, v);
            });
        }
        // VST3 wants a plug-in to be processing when `process` is called; a flush of a stopped plug-in starts and stops it
        // again, which is what happens around playback anyway and moves no audio
        let started_here = !buf.processing;
        if started_here {
            // SAFETY: live processor.
            let r = unsafe { (self.processor.vtbl().set_processing)(self.processor.as_ptr(), 1) };
            if r != RESULT_OK {
                return Err(format!(
                    "the waiting parameter changes could not be applied (setProcessing failed, result {r})"
                ));
            }
        }
        let buf = self.buffers.as_mut().expect("checked above");
        let mut data = ProcessData {
            process_mode: if offline { MODE_OFFLINE } else { MODE_REALTIME },
            symbolic_sample_size: SAMPLE_32,
            num_samples: 1,
            num_inputs: buf.in_buses.len() as i32,
            num_outputs: buf.out_buses.len() as i32,
            inputs: buf.in_buses.as_mut_ptr(),
            outputs: buf.out_buses.as_mut_ptr(),
            input_parameter_changes: buf.changes_in.as_ptr(),
            output_parameter_changes: buf.changes_out.as_ptr(),
            input_events: buf.events_in.as_ptr(),
            output_events: buf.events_out.as_ptr(),
            process_context: &mut *buf.context,
        };
        // SAFETY: live processor; `data` and everything it points to are owned by `buf` and outlive the call. No frames are
        // asked for, so the plug-in reads and writes no audio.
        let r = unsafe {
            (self.processor.vtbl().process)(
                self.processor.as_ptr(),
                (&mut data as *mut ProcessData).cast(),
            )
        };
        let buf = self.buffers.as_mut().expect("checked above");
        if r == RESULT_OK {
            let shared = &buf.shared;
            buf.changes_out
                .for_each_last(|pos, v| shared.post_from_plugin(pos, v.clamp(0.0, 1.0)));
        }
        buf.changes_in.clear();
        buf.changes_out.clear();
        if started_here {
            // SAFETY: live processor.
            unsafe { (self.processor.vtbl().set_processing)(self.processor.as_ptr(), 0) };
        }
        self.flushes += 1;
        if r != RESULT_OK {
            return Err(format!(
                "the waiting parameter changes could not be applied (the plug-in refused the flush, result {r})"
            ));
        }
        Ok(())
    }

    /// How often this host had to hand parameter values to the plug-in itself, each costing it one frame of silence. It
    /// stays 0 while blocks are flowing, because the audio thread takes the values first.
    pub fn parameter_flushes(&self) -> u64 {
        self.flushes
    }

    /// Audio thread: adds an explicit parameter point for the next block (sample-accurate automation hook). `offset` is the
    /// frame inside the block; points of one parameter must be added in order. `false` when the id is unknown, the plug-in
    /// is not prepared, or the queue is full.
    pub fn queue_param_point(&mut self, id: u32, offset: u32, normalized: f64) -> bool {
        let Some(p) = self.prepared.as_ref() else {
            return false;
        };
        if offset >= p.settings.max_block || normalized.is_nan() {
            return false;
        }
        let (Some(pos), Some(b)) = (self.shared.position_of(id), self.buffers.as_mut()) else {
            return false;
        };
        b.changes_in
            .push_point(pos, offset as i32, normalized.clamp(0.0, 1.0))
    }

    /// The notes the plug-in produced in the last block (valid until the next `process`).
    pub fn output_events(&self) -> &[MidiEvent] {
        self.buffers.as_ref().map_or(&[], |b| &b.out_midi)
    }

    /// Notes started and not yet ended, as the host tracks them.
    pub fn sounding_notes(&self) -> usize {
        self.buffers
            .as_ref()
            .map_or(0, |b| b.sounding.iter().filter(|id| **id >= 0).count())
    }

    /// Counts of events that could not be delivered since the last call.
    pub fn take_event_stats(&mut self) -> EventStats {
        let Some(b) = self.buffers.as_mut() else {
            return EventStats::default();
        };
        b.stats.dropped_in += b.events_in.take_refused();
        b.stats.dropped_out += b.events_out.take_refused();
        std::mem::take(&mut b.stats)
    }

    /// True once if a block was replaced by silence because the plug-in failed or produced NaN / infinity.
    pub fn take_problem(&mut self) -> bool {
        self.buffers
            .as_mut()
            .is_some_and(|b| std::mem::take(&mut b.problem))
    }

    /// `setProcessing(false)` if processing was started. Control side: only while no `process` call can run.
    pub fn stop_processing(&mut self) {
        if let Some(b) = self.buffers.as_mut() {
            if b.processing {
                // SAFETY: live processor.
                unsafe { (self.processor.vtbl().set_processing)(self.processor.as_ptr(), 0) };
                b.processing = false;
            }
        }
    }
}

/// A `kLegacyMIDICCOutEvent` as MIDI: `(channel, message)`, or `None` when it cannot be one (a data byte above 127 - a negative
/// `int8` in the plug-in's struct - or a control number MIDI has no message for). The channel is clamped to 0..=15.
pub fn decode_legacy_cc_out(control: u8, channel: u8, v1: u8, v2: u8) -> Option<(u8, MidiKind)> {
    let kind = match control {
        0..=127 if v1 < 128 => MidiKind::ControlChange {
            cc: control,
            value: v1,
        },
        128 if v1 < 128 => MidiKind::ChannelPressure { value: v1 },
        129 if v1 < 128 && v2 < 128 => MidiKind::PitchBend {
            value: (u16::from(v2) << 7) | u16::from(v1),
        },
        130 if v1 < 128 => MidiKind::ProgramChange { program: v1 },
        _ => return None,
    };
    Some((channel.min(15), kind))
}

#[cfg(test)]
mod legacy_cc_out_tests {
    use super::*;

    #[test]
    fn legacy_cc_out_events_become_midi_and_invalid_ones_do_not() {
        assert_eq!(
            decode_legacy_cc_out(7, 2, 100, 0),
            Some((2, MidiKind::ControlChange { cc: 7, value: 100 }))
        );
        assert_eq!(
            decode_legacy_cc_out(128, 0, 50, 0),
            Some((0, MidiKind::ChannelPressure { value: 50 }))
        );
        assert_eq!(
            decode_legacy_cc_out(129, 0, 0, 0),
            Some((0, MidiKind::PitchBend { value: 0 }))
        );
        assert_eq!(
            decode_legacy_cc_out(129, 0, 127, 127),
            Some((0, MidiKind::PitchBend { value: 16383 }))
        );
        assert_eq!(
            decode_legacy_cc_out(129, 0, 0, 64),
            Some((0, MidiKind::PitchBend { value: 8192 }))
        );
        assert_eq!(
            decode_legacy_cc_out(130, 0, 5, 0),
            Some((0, MidiKind::ProgramChange { program: 5 }))
        );
        // channel beyond 15 is clamped, a data byte >= 128 (a negative int8) is refused, 131.. has no message here
        assert_eq!(decode_legacy_cc_out(1, 99, 1, 0).unwrap().0, 15);
        assert!(decode_legacy_cc_out(1, 0, 128, 0).is_none());
        assert!(decode_legacy_cc_out(129, 0, 0, 200).is_none());
        assert!(decode_legacy_cc_out(131, 0, 1, 0).is_none());
        assert!(decode_legacy_cc_out(255, 0, 1, 0).is_none());
    }
}
