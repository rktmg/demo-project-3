//! The boundary between the mixer and hosted (third-party) plug-ins — CP09d.
//!
//! The engine knows nothing about VST3: it only sees [`HostedFx`] objects that a [`PluginProvider`] creates for the
//! `plugin` insert effects of a project. The live provider (`yamaar-plugin-engine`) binds them to persistent plug-in
//! instances that survive renderer rebuilds; the offline provider creates independent instances.
//!
//! A plug-in effect that cannot be created is **never** replaced by a built-in effect: the engine reports a warning and
//! leaves the signal unprocessed (effect) or silent (instrument).

use yamaar_model::Effect;

/// Longest delay compensation the engine will apply on one path (frames; ≈ 5.4 s at 48 kHz). Longer reported latencies
/// are clamped and a warning is issued.
pub const MAX_PDC_FRAMES: i64 = 262_144;

/// Most plug-in events that can be handed to one instrument in one block; the rest are counted and dropped.
pub const MAX_HOST_EVENTS: usize = 4096;

/// What a note event does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostEventKind {
    NoteOn {
        pitch: u8,
        velocity: f32,
    },
    NoteOff {
        pitch: u8,
        velocity: f32,
    },
    /// Silence everything this instrument is holding (transport stop / seek / bypass).
    AllNotesOff,
    /// A MIDI CC (sustain pedal = 64, mod wheel = 1 ...). Reaches the plug-in through its own controller mapping.
    ControlChange {
        cc: u8,
        value: u8,
    },
    /// 14 bit pitch bend (0..=16383, 8192 = centre).
    PitchBend {
        value: u16,
    },
    /// Channel pressure (aftertouch), 0..=127.
    ChannelPressure {
        value: u8,
    },
    /// Polyphonic key pressure, 0..=127.
    PolyPressure {
        pitch: u8,
        value: u8,
    },
    /// Program change, 0..=127 (see `MidiKind::ProgramChange`).
    ProgramChange {
        program: u8,
    },
}

/// A MIDI-like event at a frame offset inside the block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostEvent {
    pub offset: u32,
    pub channel: u8,
    pub kind: HostEventKind,
}

impl HostEvent {
    /// Ordering inside one offset: note-offs first (a repeated pitch retriggers cleanly), then controllers (a bend or pedal sent
    /// together with a note applies to that note), then note-ons.
    pub fn order_key(&self) -> (u32, u8) {
        let rank = match self.kind {
            HostEventKind::AllNotesOff => 0,
            HostEventKind::NoteOff { .. } => 1,
            HostEventKind::ControlChange { .. }
            | HostEventKind::PitchBend { .. }
            | HostEventKind::ChannelPressure { .. }
            | HostEventKind::ProgramChange { .. } => 2,
            HostEventKind::NoteOn { .. } => 3,
            HostEventKind::PolyPressure { .. } => 4, // after the note-on it belongs to
        };
        (self.offset, rank)
    }
}

/// A normalised parameter value at a frame offset. Points of one parameter are in non-decreasing offset order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamPoint {
    pub id: u32,
    pub offset: u32,
    pub value: f64,
}

/// Everything a hosted plug-in needs to know about one block (separate from the built-in DSP `ProcessContext`).
pub struct HostBlock<'a> {
    /// Absolute project frame of the block's first sample.
    pub position: i64,
    pub playing: bool,
    pub bpm: f64,
    /// Quarter notes from the start of the song to `position`; `None` = the song has one tempo, so it follows from `bpm`.
    pub beat: Option<f64>,
    pub events: &'a [HostEvent],
    pub params: &'a [ParamPoint],
    /// The side-chain key for this block (left, right), already aligned to the block's input, when the effect listens to a
    /// track and has a key input; `None` otherwise (a plug-in with an active key input then hears silence on it).
    pub key: Option<(&'a [f32], &'a [f32])>,
}

/// A plug-in effect or instrument as the mixer drives it. Implementations must not allocate or block in
/// `process_hosted` and must never destroy plug-in code on the calling (audio) thread.
pub trait HostedFx: Send {
    /// Processes the strip's stereo buffer in place. An instrument ignores/overwrites the input.
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock);
    /// Latency the plug-in reports, in frames.
    fn latency_frames(&self) -> u32;
    /// Frames the plug-in rings on after its input stops (0 = unknown / none).
    fn tail_frames(&self) -> u32;
    /// How long what it was given keeps mattering, where that was measured (see [`crate::probe`]). Read on the audio
    /// thread: it must only load a value.
    fn memory(&self) -> Option<crate::probe::Memory> {
        None
    }
    /// It has stopped working and is out of the signal path. Read on the audio thread.
    fn failed(&self) -> bool {
        false
    }
    /// Clears the plug-in's internal state and releases held notes.
    fn reset(&mut self);
    /// The engine is done with what it holds (its tail was closed, its track removed) and will not run it unless an edit
    /// brings it back: what it holds must not be heard then. Audio thread. Where clearing means calling into foreign code,
    /// this only notes the request; the default is [`reset`](Self::reset).
    fn clear_when_idle(&mut self) {
        self.reset();
    }
    fn is_instrument(&self) -> bool;
    /// Stable parameter id of the parameter at list position `index` (for automation lanes stored by position).
    fn param_id_at(&self, index: usize) -> Option<u32>;
    /// True when `id` is a parameter of this plug-in.
    fn has_param(&self, id: u32) -> bool;
    /// True when the plug-in has an active side-chain (auxiliary audio) input that [`HostBlock::key`] feeds.
    fn has_key_input(&self) -> bool {
        false
    }
    /// The notes the plug-in produced in the last `process_hosted` (note-on / note-off with block-local offsets), valid until
    /// the next call. Empty for a plug-in without MIDI output. Must not allocate.
    fn midi_out(&self) -> &[HostEvent] {
        &[]
    }
    /// Names the running plug-in behind this handle: two renderers that drive the same one return the same number, so the
    /// one an edit builds knows that the plug-in still holds its notes. 0 = not known to be shared with anything.
    fn instance_id(&self) -> usize {
        0
    }
    /// Whether the running plug-in has processed audio before. A renderer that is built around such a plug-in cannot
    /// know which notes, pedals and wheel positions it still holds, unless it takes over from the renderer that gave them.
    fn ran_before(&self) -> bool {
        false
    }
    /// Whether it is worth running on after its input has stopped. Such a plug-in, taken out or bypassed while it plays,
    /// is heard until its tail is over; one that is not is faded out. The default goes by [`tail_frames`](Self::tail_frames).
    fn keeps_tail(&self) -> bool {
        self.tail_frames() != 0
    }
    /// Told when a plug-in that was taken out of the chain (or bypassed) has rung out and is not run any more. Called on
    /// the audio thread: it must only note the fact.
    fn retire_done(&self) {}
}

/// What the engine asks the provider for.
pub struct HostedRequest<'a> {
    pub track_id: i64,
    pub effect: &'a Effect,
    pub sample_rate: u32,
    /// Largest block the engine will ever pass (`CHUNK_FRAMES`).
    pub max_block: usize,
}

/// Creates hosted plug-ins for a renderer being built. Called on the control thread (never the audio thread).
pub trait PluginProvider {
    fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String>;
    /// Non-fatal problems found while creating (damaged saved state, ...); the engine adds them to the render warnings
    /// after every `create`. The default has none.
    fn take_warnings(&self) -> Vec<String> {
        Vec::new()
    }
    /// Offline renders: a plug-in could not be started or stopped working, so what is rendered is not what the project
    /// describes. Asked after the renderer is built and after every block; the render then ends with this text instead of
    /// writing a file. The default never fails.
    fn failure(&self) -> Option<String> {
        None
    }
}

/// A note that arrives from the live keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveNote {
    pub on: bool,
    pub pitch: u8,
    pub velocity: f32,
}

impl LiveNote {
    pub fn kind(self) -> HostEventKind {
        let (pitch, velocity) = (self.pitch, self.velocity);
        match self.on {
            true => HostEventKind::NoteOn { pitch, velocity },
            false => HostEventKind::NoteOff { pitch, velocity },
        }
    }
}
