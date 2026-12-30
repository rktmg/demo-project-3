use crate::automation::{strip_targets, Curve, Param, Shape};
use crate::clip_edit::ClipEdit;
use crate::hosted::{
    HostBlock, HostEvent, HostEventKind, HostedFx, HostedRequest, LiveNote, ParamPoint,
    PluginProvider, MAX_HOST_EVENTS,
};
use crate::legacy_synth::{make_playback_note, render_note, PlaybackNote};
use crate::nebula::{params_from_stored, NebulaEvent, NebulaEventKind, NebulaTrack};
use crate::pdc::{self, DelayLine};
use crate::sources::SourceProvider;
use crate::synth_controls::{
    apply_sustain, apply_synth_level, synth_level_points, SynthLevelPoint,
};
use std::ops::Deref;
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_dsp::{
    make_effect,
    params::{default_params, param_glides},
    Effect, ProcessContext,
};
use yamaar_media::AudioBuffer;
use yamaar_model::tempo::Clock;
use yamaar_model::{compute_mixer_gains, ClipKind, MixerGains, MixerTrack, Project, TrackKind};

mod build;
mod fork;
mod trails;
pub use trails::{Ghost, Trails};
mod cache;
mod hosting;
mod live;
mod retire;
use retire::{Fade, Retiring};
mod live_voice;
mod streams;
mod taps;
pub use cache::*;
use hosting::*;
use live_voice::{LiveSlot, Plays};

#[derive(Clone, Debug)]
pub struct RenderSettings {
    pub sample_rate: u32,
    /// First beat rendered (usually 0).
    pub start_beat: f64,
    /// Last beat rendered (exclusive). `None` = end of the last clip.
    pub end_beat: Option<f64>,
    /// Extra seconds rendered after the end so effect tails (reverb, delay) ring out.
    pub tail_seconds: f64,
    /// The Beat Station channel the live keyboard plays (live playback only; ADR-0024), instead of any armed MIDI track.
    pub live_channel: Option<i64>,
}

impl Default for RenderSettings {
    fn default() -> Self {
        RenderSettings {
            sample_rate: 48000,
            start_beat: 0.0,
            end_beat: None,
            tail_seconds: 0.0,
            live_channel: None,
        }
    }
}

#[derive(Debug)]
pub struct RenderResult {
    pub audio: AudioBuffer,
    pub warnings: Vec<String>,
    /// Samples whose magnitude exceeded 1.0 at the master output (not clipped in the float buffer).
    pub over_samples: u64,
    /// A hosted plug-in failed: the audio ends there and must not be used
    /// ([`PluginProvider::failure`](crate::hosted::PluginProvider::failure)).
    pub failure: Option<String>,
}

struct FxSlot {
    /// Position among the track's insert effects as the GUI lists them (synths excluded), for the live meters.
    ui_index: usize,
    /// Peaks since the last `drain_fx_peaks`: input, output (max of both channels) and gain reduction in dB.
    peak_in: f32,
    peak_out: f32,
    gain_reduction: f32,
    proc: Proc,
    params: Vec<f32>,
    /// (parameter index, curve) of automated parameters; evaluated every 256 frames.
    lanes: Vec<(usize, Curve)>,
    /// Hosted plug-ins: (stable parameter id, curve); evaluated every 256 frames while playing.
    hlanes: Vec<(u32, Curve)>,
    /// Hosted plug-ins: how far ahead of the engine's block position the lanes are read. The strip's sources start `latency`
    /// frames early (delay compensation) and the effects before this one add their own delay, so the audio at this plug-in's
    /// input is that many frames further along the timeline; its parameters must be read at the same place.
    lane_shift: i64,
    /// Hosted plug-ins: preallocated parameter points / events handed to the plug-in each block.
    pts: Vec<ParamPoint>,
    events: Vec<HostEvent>,
    /// Hosted: the effect is bypassed (an effect passes the dry signal through `dry`; an instrument is silent).
    bypassed: bool,
    instrument: bool,
    /// Latency-matched dry delay used while a hosted effect is bypassed.
    dry: Option<DelayLine>,
    /// Absolute frame the next block must start at when playback is continuous (`i64::MIN` = not continuous).
    expect: i64,
    /// Hosted instruments: the notes the plug-in was given and has not been told to end.
    given: Given,
    /// Sidechain: project track id of the key source (compressor only), resolved to `key` below.
    key_track: Option<i64>,
    /// Strip whose post-insert signal drives the detector.
    key: Option<usize>,
    /// Delay that puts the key signal on the same timeline frame as this effect's input (see `align_sidechains`), and the
    /// scratch the delayed key is written to.
    key_delay: Option<DelayLine>,
    key_buf: (Vec<f32>, Vec<f32>),
    /// Project id of the effect (the parameter lane finds the slot by it).
    effect_id: i64,
    /// Built-in effects: what has to be the same for the running state to go on in another renderer (kind, bypass).
    /// A built-in effect of a chain whose order changed: how long it remembers, once measured (see
    /// [`Renderer::probe_memory`]).
    memory: Option<std::sync::Arc<crate::probe::MemoryCell>>,
    state_key: u64,
    /// A built-in effect that lives on from one renderer to the next: the name both know it by while one fades into the
    /// other (0 = none). See [`Renderer::mark_shared`].
    share: usize,
    /// Built-in effects: the values `params` glide toward (P2 smoothing; equal to `params` when nothing moves), and which
    /// parameters glide at all (switches and selectors jump). Empty for hosted plug-ins.
    target: Vec<f32>,
    glides: Vec<bool>,
    /// Built-in delay or reverb: which of the two (0 = another effect). Its state goes on whether it is bypassed or not.
    family: u64,
    /// Set while the effect is off but kept for its tail.
    trail: Option<trails::Trail>,
    /// Hosted plug-ins: the fade of their input across edits (see `offline/retire.rs`).
    fade: Option<Box<Fade>>,
}

/// What a plug-in instrument holds, as far as the engine told it. One bit for each key. It goes with the plug-in from one
/// renderer to the next.
#[derive(Clone, Copy, Default)]
struct Given {
    /// Live keys, for each MIDI channel.
    live: [u128; 16],
    /// Notes of the clips (channel 0).
    clip: u128,
    /// Where the player's pedals and pitch wheels are, as far as the plug-in was told.
    moved: Controls,
    /// The pedal may be holding notes of the clips that have ended.
    caught: bool,
    /// The plug-in ran under a renderer whose record this one did not take over: it may hold anything.
    unknown: bool,
}

impl Given {
    /// Whether the player holds something that a reset or "all notes off" would take away.
    fn by_player(&self) -> bool {
        self.moved.pedal != 0 || self.moved.sostenuto != 0 || self.live.iter().any(|k| *k != 0)
    }
}

/// The controls of a keyboard that stay where they were put until they are moved back, for each MIDI channel. A plug-in
/// that is not told keeps them: every way a player can go away has to put them back.
#[derive(Clone, Copy, Default)]
struct Controls {
    /// MIDI channels whose sustain pedal (controller 64) is down.
    pedal: u16,
    /// MIDI channels whose sostenuto pedal (controller 66) is down.
    sostenuto: u16,
    /// How far the pitch wheel of each channel is from its centre.
    bend: [i16; 16],
}

impl Controls {
    fn follow(&mut self, channel: u8, kind: HostEventKind) {
        let channel = usize::from(channel & 15);
        let put = |down: &mut u16, value: u8| {
            if value >= 64 {
                *down |= 1 << channel;
            } else {
                *down &= !(1 << channel);
            }
        };
        match kind {
            HostEventKind::ControlChange { cc: 64, value } => put(&mut self.pedal, value),
            HostEventKind::ControlChange { cc: 66, value } => put(&mut self.sostenuto, value),
            HostEventKind::PitchBend { value } => {
                self.bend[channel] = (i32::from(value.min(16383)) - 8192) as i16;
            }
            _ => {}
        }
    }
}

/// How long a gliding effect parameter takes to cover about 63 % of a change.
const GLIDE_SECONDS: f64 = 0.02;

/// Moves `params` toward `target` over `frames` frames (P2 per-parameter smoothing): a parameter that glides covers
/// `1 - e^(-frames / (rate × GLIDE_SECONDS))` of the distance, one that does not (or is close enough) takes the target.
/// Allocation-free.
fn glide_params(params: &mut [f32], target: &[f32], glides: &[bool], frames: usize, rate: f64) {
    let k = (1.0 - (-(frames as f64) / (rate * GLIDE_SECONDS)).exp()) as f32;
    for (i, (p, t)) in params.iter_mut().zip(target).enumerate() {
        if !glides.get(i).copied().unwrap_or(false) || (*t - *p).abs() < 1e-4 {
            *p = *t;
        } else {
            *p += (*t - *p) * k;
        }
    }
}

struct SendPlan {
    /// Project id of the send (the parameter lane finds the send by it).
    send_id: i64,
    target: usize,
    /// factor × static level (used when `curve` is None)
    level: f32,
    /// send on/unmuted/track audible: 0 or 1
    factor: f32,
    pre: bool,
    curve: Option<Curve>,
    /// Delay compensation of this route (None = no delay needed).
    delay: Option<DelayLine>,
    /// Level at the end of the last block / where a ramp after an adoption starts.
    last: f32,
    ramp_from: Option<f32>,
}

/// What processes the signal in one insert slot.
enum Proc {
    Builtin(Box<dyn Effect>),
    Hosted(Box<dyn HostedFx>),
}

impl Proc {
    fn latency_frames(&self) -> u32 {
        match self {
            Proc::Builtin(f) => f.latency_frames() as u32,
            Proc::Hosted(h) => h.latency_frames(),
        }
    }
    fn reset(&mut self) {
        match self {
            Proc::Builtin(f) => f.reset(),
            Proc::Hosted(h) => h.reset(),
        }
    }
}

/// Effects are run in pieces of this many frames when any of their parameters is automated.
const FX_PIECE: usize = 256;
/// Parameter points handed to a hosted plug-in (CP09k). Built-in effects still change per `FX_PIECE`. For a hosted plug-in
/// every breakpoint of a lane that falls inside the block is sent **at its exact sample offset** with its exact value (a
/// `hold` segment also gets the value just before the jump, so a jump lands on the right frame); between breakpoints a point
/// is added every `HOST_PARAM_STEP` frames (more when the block has many breakpoints), at most `HOST_PARAM_MAX_POINTS` points
/// per parameter per block. A plug-in that interpolates linearly between points (the VST3 convention) follows a linear lane
/// exactly; one that applies each point as a step follows it in 16-frame steps. Per-frame values are NOT sent. The lane is read
/// at the position of the audio the plug-in is given (see `FxSlot::lane_shift`), so a plug-in with latency changes on the right frame.
pub const HOST_PARAM_STEP: usize = 16;
pub const HOST_PARAM_MAX_POINTS: usize = 64;

/// The points of one lane for the block `[position, position + m)`: breakpoints at their exact frames, a hold's last value
/// before its jump, and filler points on a grid. Allocation-free (`pts` was made with room). Offsets ascend.
fn host_lane_points(id: u32, c: &Curve, position: i64, m: usize, pts: &mut Vec<ParamPoint>) {
    let end = position + m as i64;
    let first = c.nodes.partition_point(|n| n.frame <= position);
    let last = c.nodes.partition_point(|n| n.frame < end);
    let nb = last.saturating_sub(first);
    // room: every breakpoint may cost two points (a hold's pre-jump value), plus the block start
    let budget = HOST_PARAM_MAX_POINTS.saturating_sub(2 * nb + 1).max(1);
    let step = HOST_PARAM_STEP.max(m.div_ceil(budget));
    let start = pts.len();
    let room = start + HOST_PARAM_MAX_POINTS;
    let push = |pts: &mut Vec<ParamPoint>, off: i64| {
        if off < 0 || off >= m as i64 || pts.len() >= room || pts.len() >= pts.capacity() {
            return;
        }
        if let Some(p) = pts[start..].last() {
            if (p.offset as i64) >= off {
                return; // one point per frame, ascending
            }
        }
        pts.push(ParamPoint {
            id,
            offset: off as u32,
            value: c.evaluate(position + off).clamp(0.0, 1.0) as f64,
        });
    };
    push(pts, 0);
    let mut g = step as i64;
    let mut k = first;
    loop {
        let next_node = (k < last).then(|| c.nodes[k].frame - position);
        let next_grid = (g < m as i64).then_some(g);
        let off = match (next_node, next_grid) {
            (None, None) => break,
            (Some(n), Some(gr)) if gr < n => {
                g += step as i64;
                gr
            }
            (Some(n), _) => {
                let idx = k;
                k += 1;
                if idx > 0 && c.nodes[idx - 1].shape == Shape::Hold {
                    push(pts, n - 1); // the held value up to the frame before the jump
                }
                if next_grid == Some(n) {
                    g += step as i64; // a grid point on the same frame is not repeated
                }
                n
            }
            (None, Some(gr)) => {
                g += step as i64;
                gr
            }
        };
        push(pts, off);
    }
}

struct ClipPlan {
    start_frame: i64,
    frames: i64,
    source: usize,
    source_offset_frames: i64,
    /// Index into `Renderer::streams` when this clip plays a long file from disk (live engine only); `source` is unused then.
    stream: Option<usize>,
    /// Frames over which the clip fades in and out because another take meets it there (`yamaar_model::takes`); mostly 0.
    fades: (i64, i64),
}

impl ClipPlan {
    /// The gain of the clip at a frame inside it. The squares of the two sides of a joint add up to 1.
    fn gain(&self, frame: i64) -> f32 {
        let part = |done: i64, of: i64| match of > 0 && done < of {
            true => ((done as f32 + 0.5) / of as f32 * std::f32::consts::FRAC_PI_2).sin(),
            false => 1.0,
        };
        let from_start = frame - self.start_frame;
        part(from_start, self.fades.0) * part(self.frames - 1 - from_start, self.fades.1)
    }
}

/// Source frame a streamed clip should be positioned at while it is not playing: where the playhead is inside the clip; before
/// the clip, its own start; after the clip (or the file) ended, the frame the loop re-enters it at, when a loop is on.
/// So a play-from-start, a stop-then-play and a loop wrap all find the data already buffered.
fn stream_idle_target(c: &ClipPlan, position: i64, total: i64, lp: Option<(i64, i64)>) -> usize {
    let origin = c.start_frame - c.source_offset_frames;
    let end = c.start_frame + c.frames;
    let inside = position >= c.start_frame && position < end;
    let passed = position >= end || (inside && position - origin >= total);
    let sp = if inside && !passed {
        position - origin
    } else if passed {
        match lp {
            Some((l0, l1)) if c.start_frame < l1 && end > l0 => l0.max(c.start_frame) - origin,
            _ => c.source_offset_frames,
        }
    } else {
        c.source_offset_frames
    };
    sp.clamp(0, total.max(0)) as usize
}

/// Largest absolute sample of both channels.
fn peak_of(l: &[f32], r: &[f32]) -> f32 {
    l.iter().chain(r.iter()).fold(0.0f32, |a, x| a.max(x.abs()))
}

/// A program change of a MIDI clip placed on the timeline (CP09q). `channel` is the wire channel (0..=15) the clip event names,
/// `None` = the track's own channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProgPoint {
    frame: i64,
    channel: Option<u8>,
    program: u8,
}

struct Strip {
    /// Project track id (for the live meters).
    id: i64,
    /// Made for the live keyboard only ([`RenderSettings::live_channel`]): the project itself has nothing for it to play.
    live_only: bool,
    kind: TrackKind,
    /// Post-fader peak (left, right) since the last `drain_peaks`.
    peak: (f32, f32),
    parent_strip: Option<usize>,
    gains: MixerGains,
    /// Frames its sources start earlier (own insert latency + the longest route onward; see [`crate::pdc`]).
    latency: i64,
    /// Delay of the main route (to the folder / master) so it lines up with the strip's longer routes.
    main_delay: Option<DelayLine>,
    /// This track's inserts hold a hosted instrument (or declare one that failed): the built-in note renderer stays off.
    hosted_instr: bool,
    /// The track's Nebula Synth (its MIDI events are rendered by [`NebulaTrack`] instead of the note renderer).
    nebula: Option<NebulaTrack>,
    fx: Vec<FxSlot>,
    clips: Vec<ClipPlan>,
    notes: Vec<PlaybackNote>,
    /// Program changes of the track's MIDI clips, sorted by frame (inside their clips only).
    programs: Vec<ProgPoint>,
    /// CC7 / CC11 / CC10 level and balance steps of the built-in synth on this strip (empty = none).
    synth_level: Vec<SynthLevelPoint>,
    /// Channel Rack drum hits routed into this strip (before its inserts).
    rack: Vec<crate::rack::Hit>,
    /// Rack Channel sample hits routed into this strip (ADR-0016), before its inserts.
    samples: Vec<crate::rack::ResolvedSampleHit>,
    /// (target strip, level, pre_fader) of every active send.
    sends: Vec<SendPlan>,
    vol_curve: Option<Curve>,
    pan_curve: Option<Curve>,
    /// mute/solo factor with volume and pan neutral
    factor: f32,
    static_volume: f32,
    static_pan: f32,
    l: Vec<f32>,
    r: Vec<f32>,
    /// scratch for the send taps
    tl: Vec<f32>,
    tr: Vec<f32>,
    /// Live input heard on this strip (armed track, monitor on); `None` for export and for every other strip.
    monitor: Option<crate::monitor::MonitorTap>,
    /// The gain (left, right) at the end of the last block, and - right after an adoption - where a short ramp starts from.
    last_gain: (f32, f32),
    ramp_from: Option<(f32, f32)>,
    /// While this renderer is played side by side with another one: the effect slot it stands before, and whether the
    /// strip is done (see [`Renderer::render_live_fading`]).
    walked: usize,
    finished: bool,
    /// This renderer copies the state of the strip's built-in effects from the one it takes the place of; they are not
    /// shared (see `offline/fork.rs`).
    copies: bool,
    /// The strip's hosted plug-ins were made anew for a new order: it is heard only after it has run beside the old one
    /// for a while (see [`Renderer::mark_warm`]). Nothing of it is shared or handed over before that.
    warm: bool,
    /// Plug-ins taken out of the chain that are still ringing; room for them is made when the renderer is built.
    retiring: Vec<Retiring>,
}

/// Offline mixer. Build once with [`Renderer::new`] (allocates), then call [`Renderer::render_chunk`] repeatedly (allocation-free).
/// An audio source: borrowed from the provider as-is, or owned after editing / sample-rate conversion.
enum Src<'a> {
    Borrowed(&'a AudioBuffer),
    Shared(std::sync::Arc<AudioBuffer>),
}
impl Deref for Src<'_> {
    type Target = AudioBuffer;
    fn deref(&self) -> &AudioBuffer {
        match self {
            Src::Borrowed(b) => b,
            Src::Shared(b) => b,
        }
    }
}

pub struct Renderer<'a> {
    strips: Vec<Strip>,
    order: Vec<usize>,
    master: Option<usize>,
    sources: Vec<Src<'a>>,
    /// Long files read from disk by a background thread, one per streamed clip (live engine only; see [`crate::disk_stream`]).
    streams: Vec<crate::disk_stream::StreamConsumer>,
    /// The transport loop `(start, end)` in frames while it is on (live engine only); streamed clips use it to loop with no gap.
    loop_range: Option<(i64, i64)>,
    ctx: ProcessContext,
    pub warnings: Vec<String>,
    pub start_frame: i64,
    pub total_frames: i64,
    rate: f64,
    hard_stop: i64,
    /// The five drum voices at the render rate (empty when the project has no rack hits).
    drums: Vec<Vec<f32>>,
    /// Rack Channel sample voices (ADR-0016), decoded and rate-converted at build time; empty when the project has
    /// no sample-channel hits. Indexed by `rack::ResolvedSampleHit::idx`.
    samples: Vec<AudioBuffer>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    gl: Vec<f32>,
    gr: Vec<f32>,
    /// Post-insert copy of every key source strip (empty for the other strips).
    keys: Vec<(Vec<f32>, Vec<f32>)>,
    /// The side-chain key of a plug-in that two renderers drive while one fades out; `fade_key` while it is in use.
    key_fade: (Vec<f32>, Vec<f32>),
    fade_key: bool,
    /// Live metronome: (frames per beat, beats per bar). `None` for export and when the metronome is off.
    metronome: Option<(f64, i64)>,
    /// The tempos of the song. Everything above is already in frames; this is for what depends on the tempo of the moment.
    clock: Clock,
    /// MIDI tracks routed to an output device (live bridge only; empty for an export). See [`crate::midi_out`].
    midi_out: Vec<crate::midi_out::OutTrack>,
    /// Messages of the block just rendered, taken by [`Renderer::drain_midi_out`]; its capacity is fixed.
    out_events: Vec<crate::midi_out::MidiOutEvent>,
    out_scratch: Vec<(i64, [u8; 3])>,
    out_dropped: u64,
    /// Everything live notes can play (ADR-0031).
    live: Vec<LiveSlot>,
    /// Which of them notes without an address play.
    keyboard: Option<usize>,
    /// Frames rendered so far: live notes sound on while the transport stands still.
    live_now: i64,
    /// Frames for which a stopped transport goes on rendering for an instrument that was left holding keys or the pedal.
    ring_out: i64,
    live_dropped: u64,
    /// Events that did not fit a hosted instrument's block buffer.
    host_dropped: u64,
    /// Hash of the project's id: the running state of one project never goes on in another.
    project_key: u64,
    /// Hash of everything in the project except the plain mixer values (see [`structure_fingerprint`]).
    fingerprint: u64,
    /// Same, but mute and solo count as structure (see [`lane_fingerprint`]): what a parameter-lane update must match.
    lane_fingerprint: u64,
}

impl<'a> Renderer<'a> {
    pub fn sample_rate(&self) -> f64 {
        self.rate
    }

    /// Render `frames` (≤ 1024) starting at `position` (absolute frame). Writes stereo into `out_l/out_r`. No allocation.
    pub fn render_chunk(
        &mut self,
        position: i64,
        frames: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        self.render_live(position, frames, &[], true, out_l, out_r);
    }
}

/// Hands a delay line's memory from the renderer that goes (`was`) to the one that stays. A plug-in's latency may have
/// changed between the two builds: each keeps the length it was built with.
fn carry_delay(new: &mut Option<DelayLine>, was: &mut Option<DelayLine>) {
    match (new.as_mut(), was.as_mut()) {
        (Some(a), Some(b)) if a.delay() == b.delay() => std::mem::swap(new, was),
        (Some(a), Some(b)) => a.take_over(b, 0),
        _ => {}
    }
}

/// Frames over which a gain moves from the old value to the new one after an adoption (about 5 ms).
const RAMP_FRAMES: usize = 256;

/// Replaces the first `RAMP_FRAMES` gains of `g` by a straight line from `from` to the gain that was there.
fn ramp_into(g: &mut [f32], from: f32) {
    let n = g.len().min(RAMP_FRAMES);
    if n == 0 {
        return;
    }
    for (k, x) in g.iter_mut().take(n).enumerate() {
        let t = (k + 1) as f32 / n as f32;
        *x = from + (*x - from) * t;
    }
}

impl<'a> Renderer<'a> {
    /// Whether [`adopt_from`](Self::adopt_from) would take over from `old`. Changes and allocates nothing.
    pub fn adopts(&self, old: &Renderer<'a>) -> bool {
        if self.fingerprint != old.fingerprint
            || self.rate != old.rate
            // the live input and the MIDI outputs are attached after the build, so they are not in the fingerprint
            || self.midi_out.len() != old.midi_out.len()
        {
            return false;
        }
        // the strip that only the live keyboard plays comes and goes with the chosen channel; it matches nothing
        let lasting = |r: &Renderer<'a>| r.strips.iter().filter(|s| !s.live_only).count();
        if lasting(self) != lasting(old) {
            return false;
        }
        let news = self.strips.iter().filter(|s| !s.live_only);
        let olds = old.strips.iter().filter(|s| !s.live_only);
        news.zip(olds).all(|(n, o)| {
            n.id == o.id
                && n.fx.len() == o.fx.len()
                && n.sends.len() == o.sends.len()
                && n.clips.len() == o.clips.len()
                && n.notes.len() == o.notes.len()
                && n.nebula.is_some() == o.nebula.is_some()
                && n.monitor.is_some() == o.monitor.is_some()
                && n.fx.iter().zip(&o.fx).all(|(a, b)| {
                    let same_kind = match (&a.proc, &b.proc) {
                        (Proc::Builtin(_), Proc::Builtin(_)) => true,
                        // the same running plug-in: one that was loaded again must not be swapped for the one it replaced
                        (Proc::Hosted(x), Proc::Hosted(y)) => x.instance_id() == y.instance_id(),
                        _ => false,
                    };
                    same_kind && a.instrument == b.instrument
                })
        })
    }

    /// Takes over the running state of `old` when both were built from projects that differ only in plain mixer values:
    /// every effect (a reverb's tail, a compressor's envelope, a hosted plug-in with its position bookkeeping), the delay
    /// lines of the delay compensation, the Nebula voices. Gains start from where `old` was and ramp to the new values.
    /// Returns false (and changes nothing) when the two do not match; the caller then crossfades as before.
    /// Allocation-free: only swaps.
    pub fn adopt_from(&mut self, old: &mut Renderer<'a>) -> bool {
        if !self.adopts(old) {
            return false;
        }
        let news = self.strips.iter_mut().filter(|s| !s.live_only);
        let olds = old.strips.iter_mut().filter(|s| !s.live_only);
        for (n, o) in news.zip(olds) {
            for (a, b) in n.fx.iter_mut().zip(o.fx.iter_mut()) {
                std::mem::swap(&mut a.proc, &mut b.proc);
                std::mem::swap(&mut a.trail, &mut b.trail);
                carry_delay(&mut a.dry, &mut b.dry);
                carry_delay(&mut a.key_delay, &mut b.key_delay);
                a.expect = b.expect;
                a.given = b.given;
                // the effect keeps sounding with the values it had and glides to the new ones (P2 smoothing)
                if a.params.len() == b.params.len() {
                    std::mem::swap(&mut a.params, &mut b.params);
                }
            }
            carry_delay(&mut n.main_delay, &mut o.main_delay);
            std::mem::swap(&mut n.nebula, &mut o.nebula);
            for (a, b) in n.sends.iter_mut().zip(o.sends.iter_mut()) {
                carry_delay(&mut a.delay, &mut b.delay);
                a.ramp_from = (a.last != b.last).then_some(b.last);
            }
            n.ramp_from = (n.last_gain != o.last_gain).then_some(o.last_gain);
        }
        self.live_now = old.live_now;
        self.take_live(old, true); // keys that are held go on sounding
        self.ring_out = old.ring_out; // and what was let go of goes on ringing
        true
    }
}

impl Renderer<'_> {
    /// [`lane_fingerprint`] of the project this renderer was built from.
    pub fn lane_fingerprint(&self) -> u64 {
        self.lane_fingerprint
    }

    /// P2 parameter lane: writes the plain mixer values of `v` into this running renderer, without a rebuild. `v` must
    /// have been made from a project with the same structure, mute and solo ([`lane_fingerprint`]); otherwise nothing
    /// changes and false is returned. Track and send gains ramp from where they are (as after an adoption), built-in
    /// effect parameters glide (switches jump). Allocation-free: only stores, and searches by id.
    pub fn apply_mix(&mut self, v: &crate::param_lane::MixValues) -> bool {
        if v.fingerprint != self.lane_fingerprint {
            return false;
        }
        self.apply_mix_beside(v);
        true
    }

    /// The same values for a renderer that was built from an earlier order of the same chains and is still the one heard
    /// while the new one warms: strips, sends and effects are found by their ids, so the order does not matter, and what
    /// it does not have is passed over.
    pub fn apply_mix_beside(&mut self, v: &crate::param_lane::MixValues) {
        for strip in &mut self.strips {
            let Some(sv) = v.strips.iter().find(|x| x.id == strip.id) else {
                continue;
            };
            if strip.gains != sv.gains
                || strip.static_volume != sv.volume
                || strip.static_pan != sv.pan
            {
                strip.ramp_from.get_or_insert(strip.last_gain);
                strip.gains = sv.gains;
                strip.static_volume = sv.volume;
                strip.static_pan = sv.pan;
            }
            for sp in &mut strip.sends {
                if let Some(&(_, level)) = sv.sends.iter().find(|(id, _)| *id == sp.send_id) {
                    if sp.level != level {
                        sp.ramp_from.get_or_insert(sp.last);
                        sp.level = level;
                    }
                }
            }
            for slot in &mut strip.fx {
                if let Some((_, p)) = sv.fx.iter().find(|(id, _)| *id == slot.effect_id) {
                    if slot.target.len() == p.len() {
                        // (what was measured was measured with the old values)
                        if let Some(cell) = slot.memory.as_ref().filter(|_| slot.target != *p) {
                            cell.forget();
                        }
                        slot.target.copy_from_slice(p);
                    }
                }
            }
        }
    }
}

impl Renderer<'static> {
    /// Like [`Renderer::new`], but the renderer keeps shared ownership of the audio (via [`SourceProvider::shared`]) instead of
    /// borrowing the provider — needed for live playback, where the engine moves into the audio thread.
    /// Assets the provider cannot share are reported as unavailable (clip silent).
    pub fn new_shared(
        project: &Project,
        sources: &dyn SourceProvider,
        settings: &RenderSettings,
    ) -> Renderer<'static> {
        Self::new_shared_with(project, sources, settings, None)
    }

    /// [`Renderer::new_shared`] with a provider for the project's `plugin` effects (see [`crate::hosted`]).
    pub fn new_shared_with(
        project: &Project,
        sources: &dyn SourceProvider,
        settings: &RenderSettings,
        provider: Option<&dyn PluginProvider>,
    ) -> Renderer<'static> {
        Renderer::<'static>::build(
            project,
            settings,
            provider,
            &|id| sources.shared(id).map(Src::Shared),
            &|id| sources.stream_asset(id),
        )
    }
}

/// Longest plug-in tail `render_project_with` will add to the render (seconds).
pub const MAX_HOSTED_TAIL_SECONDS: f64 = 10.0;

impl Renderer<'_> {
    /// Longest tail (frames) any hosted plug-in reports, each limited to `max_seconds`. An unknown tail (`u32::MAX`) counts as 0.
    pub fn hosted_tail_frames(&self, max_seconds: f64) -> i64 {
        let cap = (max_seconds.max(0.0) * self.rate) as i64;
        let mut best = 0i64;
        for st in &self.strips {
            for fx in &st.fx {
                if let Proc::Hosted(h) = &fx.proc {
                    let t = h.tail_frames();
                    if t != u32::MAX {
                        best = best.max((t as i64).min(cap));
                    }
                }
            }
        }
        best
    }

    /// Makes the render at least as long as the range plus the longest hosted plug-in tail (never shorter than before).
    pub fn extend_for_hosted_tails(&mut self, max_seconds: f64) {
        let tail = self.hosted_tail_frames(max_seconds);
        if tail > 0 {
            self.total_frames = self
                .total_frames
                .max(self.hard_stop + tail - self.start_frame);
        }
    }
}

/// Render a whole project to a stereo buffer.
pub fn render_project(
    project: &Project,
    sources: &dyn SourceProvider,
    settings: &RenderSettings,
) -> RenderResult {
    render_project_with(project, sources, settings, None)
}

/// [`render_project`] with a provider for the project's `plugin` effects. The tail is extended by the longest tail
/// the hosted plug-ins report and by the compensation they cause.
pub fn render_project_with(
    project: &Project,
    sources: &dyn SourceProvider,
    settings: &RenderSettings,
    provider: Option<&dyn PluginProvider>,
) -> RenderResult {
    let mut r = Renderer::new_with(project, sources, settings, provider);
    if provider.is_some() {
        r.extend_for_hosted_tails(MAX_HOSTED_TAIL_SECONDS);
    }
    let total = r.total_frames as usize;
    let mut audio = AudioBuffer::new(settings.sample_rate, 2, total);
    let (mut cl, mut cr) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    let mut over = 0u64;
    let mut done = 0usize;
    let failed = || provider.and_then(|p| p.failure());
    let mut failure = failed();
    while done < total && failure.is_none() {
        let n = (total - done).min(CHUNK_FRAMES);
        r.render_chunk(r.start_frame + done as i64, n, &mut cl, &mut cr);
        failure = failed();
        for k in 0..n {
            over += (cl[k].abs() > 1.0) as u64 + (cr[k].abs() > 1.0) as u64;
        }
        audio.channels[0][done..done + n].copy_from_slice(&cl[..n]);
        audio.channels[1][done..done + n].copy_from_slice(&cr[..n]);
        done += n;
    }
    RenderResult {
        audio,
        warnings: r.warnings,
        over_samples: over,
        failure,
    }
}
