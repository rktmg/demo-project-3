//! The live engine: the audio callback that drives the project renderer from a transport, plus live MIDI notes.
//!
//! Real-time contract of [`LiveEngine::process`]: no allocation, no blocking locks (only a `try_lock` for the renderer and
//! parameter-lane hand-off), no file I/O. Everything it touches is
//! preallocated in [`LiveEngine::new`]; control arrives through lock-free rings; state leaves through atomics.
//!
//! Transport behaviour: Play / Pause / Stop / Seek with 5 ms gain fades (no clicks); Stop returns to the render start and
//! resets effect state; the engine stops by itself at project end + tail; optional loop region (hard wrap, no crossfade yet).
//!
//! A new renderer (after an edit) is crossfaded in over 5 ms. Where the two cannot share their effects (an edit changed the
//! order of two of them), the old one is not run again: how its sound would have gone on is worked out from what was last
//! heard of it (see [`crate::splice`]), and the new one is crossfaded in from that. Each effect runs once, nothing drops out.
//! Output is clamped to ±1 and made finite before it reaches the device.

use crate::device::AudioCallback;
use crate::live_notes::{LiveVoices, NoteEvent, NoteRing, NoteSender};
use crate::midi_out_ring::MidiOutRing;
use crate::monitor_ring::MonitorRing;
use crate::splice::{Smooth, Splice};
use crate::transport::{
    Command, Shared, TransportHandle, TransportState, METERED_EFFECTS, METERED_TRACKS,
};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_engine::{HostEventKind, MixValues, Renderer};

/// Room for the live input in flight between the capture and the playback stream (about 0.7 s at 48 kHz).
const MONITOR_RING_FRAMES: usize = 32768;
/// Frames of effect memory copied per frame of audio while a renderer takes over state: four seconds of delay memory are
/// copied in 1/64 s.
const FORK_PER_FRAME: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Stopped,
    Playing,
    Paused,
    /// Fading out; then go to `then`.
    FadingOut(After),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum After {
    Pause,
    Stop,
    /// Jump to `LiveEngine::pending_seek` and keep playing.
    Seek,
}

/// Hand-off of a rebuilt renderer (after a mixer / clip edit) to the audio thread. The audio thread only ever
/// `try_lock`s (never blocks) and parks the replaced renderer in `outgoing`, so nothing is freed on the audio thread. A
/// new renderer is only taken while `outgoing` has room; otherwise it waits (no `mem::forget` leak, no free here).
///
/// The same slot carries the parameter lane (P2): new plain mixer values for the running renderer (`mix_in`, newest wins),
/// and the spent boxes (`mix_out`) the control thread frees on its next call.
#[derive(Default)]
struct Slot {
    incoming: Option<Renderer<'static>>,
    /// The number of the newest renderer handed in.
    handed_in: u64,
    outgoing: Vec<Renderer<'static>>,
    mix_in: Option<Box<MixValues>>,
    // Boxed on purpose: the audio thread moves a pointer, the control thread frees it.
    #[allow(clippy::vec_box)]
    mix_out: Vec<Box<MixValues>>,
}

#[derive(Clone)]
pub struct RendererSwap {
    slot: Arc<Mutex<Slot>>,
}

impl RendererSwap {
    /// Queues `r` to replace the running renderer at the next audio buffer boundary (the playback position is kept).
    /// Returns the number of this renderer:
    /// [`TransportHandle::settled_generation`](crate::TransportHandle::settled_generation) reaches it once it (or a newer
    /// one) is what is heard and the change to it is over.
    pub fn submit(&self, r: Renderer<'static>) -> u64 {
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        s.handed_in += 1;
        let number = s.handed_in;
        let old_incoming = s.incoming.replace(r);
        let mut drained: Vec<Renderer<'static>> = Vec::new();
        drained.append(&mut s.outgoing); // keeps the reserved capacity
        drop(s);
        drop(old_incoming);
        drop(drained);
        number
    }

    /// P2 parameter lane: queues `v` for the running renderer (see `Renderer::apply_mix`); it is applied at the next audio
    /// buffer boundary, after a renderer still waiting in `submit` has been taken. A newer call replaces values not yet
    /// taken. Values made for another structure are ignored by the renderer.
    pub fn submit_mix(&self, v: MixValues) {
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let old = s.mix_in.replace(Box::new(v));
        let mut spent: Vec<Box<MixValues>> = Vec::new();
        spent.append(&mut s.mix_out); // keeps the reserved capacity
        drop(s);
        drop(old);
        drop(spent);
    }
}

pub struct LiveEngine {
    swap: Arc<Mutex<Slot>>,
    renderer: Option<Renderer<'static>>,
    /// The numbers of the running renderer and of the one that is copying state (see [`RendererSwap::submit`]), and the
    /// frames still to be rendered before the running one counts as settled.
    generation: u64,
    pending_generation: u64,
    in_flight: usize,
    /// Frames the running renderer is still to be run unheard beside the old one (see [`Renderer::mark_warm`]), what it
    /// waits for, and how long the crossfade after it is.
    warm_left: usize,
    warm_name: usize,
    warm_wait: usize,
    /// Frames the current new instances have been run for, and the most they are run for (the fixed time).
    warm_done: usize,
    warm_most: usize,
    /// The warm-up has run its time: it is ended where the next stretch starts, so that what changes then is smoothed there.
    warm_over: bool,
    warm_fade: usize,
    fade_len_now: usize,
    shared: Arc<Shared>,
    /// How many track-peak slots the current renderer filled (the rest are kept cleared).
    metered: usize,
    /// Same for the effect-meter slots.
    metered_fx: usize,
    /// Same for the spectrum slots.
    metered_spectra: usize,
    notes: Arc<NoteRing>,
    /// Messages the project sends to MIDI outputs while it plays.
    midi_out: Arc<MidiOutRing>,
    voices: LiveVoices,
    rate: f64,
    cl: Vec<f32>,
    cr: Vec<f32>,
    /// The renderer an edit just replaced while playing: it keeps sounding for a few milliseconds, fading out as the new one
    /// fades in (a changed fader or effect setting is a step in the gain otherwise, heard as a click). Parked afterwards.
    xfade: Option<Renderer<'static>>,
    /// Frames of the crossfade still to play.
    xfade_left: usize,
    /// Length of a crossfade in frames (5 ms).
    xfade_len: usize,
    /// The way from the old sound to the new one where both cannot be rendered.
    splice: Splice,
    /// Takes the step out of a switch where the plug-ins go on and only their arrangement changes.
    smooth: Smooth,
    /// A renderer that is copying the built-in effects' state from the running one before it takes its place.
    pending: Option<Renderer<'static>>,
    /// The crossfade under way starts and ends gently: the incoming renderer has effects of its own.
    xfade_soft: bool,
    /// Gain of what is heard while the transport stands still: it comes up again after a fade-out.
    idle_gain: f32,
    /// The last sample that was heard from the renderer, and how much of it still sounds under a playback that has just
    /// started: what was heard live until then does not drop away in one step.
    last: (f32, f32),
    hold: (f32, f32),
    hold_gain: f32,
    xl: Vec<f32>,
    xr: Vec<f32>,
    /// Live input (input monitoring): the ring the capture stream fills, and this chunk's frames from it.
    monitor: Arc<MonitorRing>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    /// The current renderer routes live input to at least one strip.
    monitoring: bool,
    phase: Phase,
    gain: f32,
    fade_step: f32,
    pos: i64,
    home: i64,
    end: i64,
    pending_seek: i64,
    loop_start: i64,
    loop_end: i64,
    loop_on: bool,
    /// Recording: no loop wrap and no stop at the project's end (`Command::FreeRun`).
    free_run: bool,
    /// Free-running frame clock (advances every callback frame, whatever the transport does).
    clock: i64,
}

pub struct LiveControl {
    pub swap: RendererSwap,
    pub transport: TransportHandle,
    pub notes: NoteSender,
    /// What the playing project sends to MIDI outputs (the control side pops it; see `MidiOutRing`).
    pub midi_out: Arc<MidiOutRing>,
    /// Where the capture stream puts the live input for monitoring (`MonitorRing::push`).
    pub monitor: Arc<MonitorRing>,
}

impl LiveEngine {
    /// `renderer = None` makes an instrument-only engine (live notes, no project).
    pub fn new(renderer: Option<Renderer<'static>>, sample_rate: u32) -> (LiveEngine, LiveControl) {
        let rate = sample_rate as f64;
        let (home, end) = renderer
            .as_ref()
            .map_or((0, 0), |r| (r.start_frame, r.start_frame + r.total_frames));
        let shared = Shared::new(sample_rate, home);
        let monitor = MonitorRing::new(MONITOR_RING_FRAMES);
        let monitoring = renderer.as_ref().is_some_and(|r| r.has_monitoring());
        let notes = NoteRing::new();
        let midi_out = MidiOutRing::new();
        let slot = Arc::new(Mutex::new(Slot {
            incoming: None,
            handed_in: 0,
            outgoing: Vec::with_capacity(8),
            mix_in: None,
            mix_out: Vec::with_capacity(8),
        }));
        let engine = LiveEngine {
            swap: slot.clone(),
            renderer,
            generation: 0,
            pending_generation: 0,
            in_flight: 0,
            warm_left: 0,
            warm_name: 0,
            warm_wait: 0,
            warm_done: 0,
            warm_most: 0,
            warm_over: false,
            warm_fade: ((0.02 * rate) as usize).max(1),
            fade_len_now: ((0.005 * rate) as usize).max(1),
            shared: shared.clone(),
            metered: 0,
            metered_fx: 0,
            metered_spectra: 0,
            notes: notes.clone(),
            midi_out: midi_out.clone(),
            voices: LiveVoices::new(rate),
            rate,
            cl: vec![0.0; CHUNK_FRAMES],
            cr: vec![0.0; CHUNK_FRAMES],
            xfade: None,
            xfade_left: 0,
            xfade_len: ((0.005 * rate) as usize).max(1),
            smooth: Smooth::new(rate),
            splice: Splice::new(rate),
            pending: None,
            xfade_soft: false,
            idle_gain: 1.0,
            last: (0.0, 0.0),
            hold: (0.0, 0.0),
            hold_gain: 0.0,
            xl: vec![0.0; CHUNK_FRAMES],
            xr: vec![0.0; CHUNK_FRAMES],
            monitor: monitor.clone(),
            in_l: vec![0.0; CHUNK_FRAMES],
            in_r: vec![0.0; CHUNK_FRAMES],
            monitoring,
            phase: Phase::Stopped,
            gain: 0.0,
            fade_step: 1.0 / (0.005 * rate).max(1.0) as f32,
            pos: home,
            home,
            end,
            pending_seek: home,
            loop_start: 0,
            loop_end: 0,
            loop_on: false,
            free_run: false,
            clock: 0,
        };
        (
            engine,
            LiveControl {
                swap: RendererSwap { slot },
                transport: TransportHandle { shared },
                notes: NoteSender { ring: notes },
                midi_out,
                monitor,
            },
        )
    }

    pub fn set_latency_frames(&self, f: u32) {
        self.shared.set_latency(f);
    }

    /// Moves the renderer's pending MIDI output messages to the ring the control side reads.
    fn flush_midi_out(&mut self) {
        if let Some(r) = self.renderer.as_mut() {
            let ring = &self.midi_out;
            r.drain_midi_out(|e| {
                ring.push(e);
            });
        }
    }

    /// Releases what the renderer's MIDI outputs hold and passes the messages on.
    fn release_midi_out(&mut self) {
        if let Some(r) = self.renderer.as_mut() {
            r.release_midi_out();
        }
        self.flush_midi_out();
    }

    /// The warm-up is over (or nothing is heard any more): the new renderer takes what it still needs of the old one and the
    /// crossfade to it starts.
    fn end_warm_up(&mut self) {
        self.warm_over = false;
        if std::mem::take(&mut self.warm_left) == 0 {
            return;
        }
        self.warm_name = 0;
        if let (Some(new), Some(old)) = (self.renderer.as_mut(), self.xfade.as_mut()) {
            if new.finish_warm(old) {
                self.smooth.arm();
            }
        }
        self.shared.set_preparing(0);
    }

    /// Another edit arrived during a warm-up: the old renderer, which is what is heard, takes its place back, as in any
    /// hand-over, and the one that was warming is parked. The newer one is then taken against what is heard.
    fn cancel_warm_up(&mut self, s: &mut Slot) {
        self.warm_left = 0;
        self.warm_over = false;
        let Some(mut heard) = self.xfade.take() else {
            return;
        };
        // (before anything forgets what ran once for both; the built-ins that warmed on their own go on in the newer
        // one, where its chain is the same)
        if let Some(warming) = self.renderer.as_mut() {
            warming.give_back(&mut heard);
            if let Some(next) = s.incoming.as_mut() {
                if !warming.hand_warmed(next) {
                    self.warm_done = 0;
                }
            }
        }
        if let Some(warming) = self.renderer.as_mut() {
            warming.release_midi_out();
            let ring = &self.midi_out;
            warming.drain_midi_out(|e| {
                ring.push(e);
            });
            // (nothing of the strips that were warming comes back: they never took anything)
            heard.mark_shared(warming);
            heard.adopt_live(warming);
            heard.take_hosted(warming);
        }
        self.monitoring = heard.has_monitoring();
        self.end = heard.start_frame + heard.total_frames;
        self.home = heard.start_frame;
        if let Some(warming) = self.renderer.replace(heard) {
            s.outgoing.push(warming);
        }
        self.xfade_left = 0;
    }

    fn reset_effects(&mut self) {
        // (nothing goes on from before: a new order that was warming can be heard from here)
        self.end_warm_up();
        self.park_crossfade();
        // (what was heard does not go on after this)
        self.splice.clear();
        self.smooth.clear();
        if let Some(r) = self.renderer.as_mut() {
            r.reset_effects();
            // what a waiting renderer has copied of their state no longer holds
            if let Some(next) = self.pending.as_mut() {
                next.fork_restart(r);
            }
        }
    }

    fn publish(&self) {
        self.shared.set_position(self.pos);
        self.shared.set_state(match self.phase {
            Phase::Stopped => TransportState::Stopped,
            Phase::Playing | Phase::FadingOut(After::Seek) => TransportState::Playing,
            Phase::Paused => TransportState::Paused,
            // while fading out the user already asked for pause/stop; report the requested state
            Phase::FadingOut(After::Pause) => TransportState::Paused,
            Phase::FadingOut(After::Stop) => TransportState::Stopped,
        });
    }

    fn handle(&mut self, c: Command) {
        match c {
            Command::Play => match self.phase {
                Phase::Stopped | Phase::Paused => {
                    if self.phase == Phase::Stopped
                        && !self.free_run
                        && self.pos >= self.end
                        && self.end > 0
                    {
                        self.pos = self.home;
                        self.reset_effects();
                    }
                    self.phase = Phase::Playing;
                    self.gain = 0.0;
                    // what is heard live goes away under the fade-in, not at once
                    self.hold = self.last;
                    self.hold_gain = 1.0;
                }
                Phase::FadingOut(After::Pause) | Phase::FadingOut(After::Stop) => {
                    self.phase = Phase::Playing
                } // resume from the fade
                _ => {}
            },
            Command::Pause => {
                if matches!(self.phase, Phase::Playing | Phase::FadingOut(After::Seek)) {
                    self.phase = Phase::FadingOut(After::Pause);
                }
            }
            Command::Stop => match self.phase {
                Phase::Playing | Phase::FadingOut(_) => self.phase = Phase::FadingOut(After::Stop),
                Phase::Paused | Phase::Stopped => {
                    self.pos = self.home;
                    self.phase = Phase::Stopped;
                    self.reset_effects();
                }
            },
            Command::Seek(f) => {
                let f = f.max(0);
                match self.phase {
                    Phase::Playing | Phase::FadingOut(_) => {
                        self.pending_seek = f;
                        self.phase = Phase::FadingOut(After::Seek);
                    }
                    Phase::Paused | Phase::Stopped => {
                        self.pos = f;
                        self.reset_effects();
                    }
                }
            }
            Command::LoopStart(f) => {
                self.loop_start = f.max(0);
                self.sync_loop();
            }
            Command::LoopEnd(f) => {
                self.loop_end = f.max(0);
                self.sync_loop();
            }
            Command::LoopEnabled(b) => {
                self.loop_on = b;
                self.sync_loop();
            }
            Command::FreeRun(b) => {
                self.free_run = b;
                self.sync_loop();
            }
        }
    }

    /// Publishes each strip's and each effect's meter values; slots the renderer no longer fills are cleared.
    fn publish_meters(&mut self) {
        let mut slot = 0usize;
        if let Some(r) = self.renderer.as_mut() {
            let shared = &self.shared;
            r.drain_peaks(|id, l, rr| {
                shared.set_track_peak(slot, id, l, rr);
                slot += 1;
            });
        }
        let used = slot.min(METERED_TRACKS);
        if used < self.metered {
            self.shared.clear_track_peaks(used, self.metered);
        }
        self.metered = used;

        let mut fx_slot = 0usize;
        if let Some(r) = self.renderer.as_mut() {
            let shared = &self.shared;
            r.drain_fx_peaks(|track, index, inp, out, gr| {
                shared.set_fx_peak(fx_slot, track, index, inp, out, gr);
                fx_slot += 1;
            });
        }
        let used_fx = fx_slot.min(METERED_EFFECTS);
        if used_fx < self.metered_fx {
            self.shared.clear_fx_peaks(used_fx, self.metered_fx);
        }
        self.metered_fx = used_fx;

        let mut sp = 0usize;
        if let Some(r) = self.renderer.as_ref() {
            let shared = &self.shared;
            r.drain_fx_spectra(|track, index, bands| {
                shared.set_spectrum(sp, track, index, bands);
                sp += 1;
            });
        }
        let used_sp = sp.min(crate::transport::SPECTRA);
        if used_sp < self.metered_spectra {
            self.shared.clear_spectra(used_sp, self.metered_spectra);
        }
        self.metered_spectra = used_sp;
    }

    fn loop_active(&self) -> bool {
        self.loop_on && !self.free_run && self.loop_end > self.loop_start
    }

    /// Tells the renderer the loop (for clips streamed from disk). Atomic stores only; a no-op when nothing changed.
    fn sync_loop(&mut self) {
        let range = self
            .loop_active()
            .then_some((self.loop_start, self.loop_end));
        if let Some(r) = self.renderer.as_mut() {
            r.set_loop(range);
        }
    }
}

impl LiveEngine {
    /// Renders the `n` frames at `pos` (`play = false`: the transport stands still); while a replaced renderer fades out (see `xfade`), both, with the old one
    /// mixed under the new one. Allocation-free: the scratch buffers exist already and both are rendered by the same
    /// allocation-free path.
    fn render_pieces(&mut self, pos: i64, n: usize, play: bool) {
        if self.xfade.is_some() && self.xfade_left == 0 {
            self.park_crossfade();
        }
        self.render_sources(pos, n, play);
        self.splice.process(&mut self.cl[..n], &mut self.cr[..n]);
        self.smooth.process(&mut self.cl[..n], &mut self.cr[..n]);
    }

    fn render_sources(&mut self, pos: i64, n: usize, play: bool) {
        if self.warm_over {
            self.end_warm_up();
        }
        let Some(new) = self.renderer.as_mut() else {
            return;
        };
        let input: [&[f32]; 2] = [&self.in_l[..n], &self.in_r[..n]];
        let live: &[&[f32]] = if self.monitoring { &input } else { &[] };
        let warming = self.warm_left > 0;
        let m = if warming { n } else { n.min(self.xfade_left) };
        let Some(old) = self.xfade.as_mut().filter(|_| m > 0) else {
            new.render_live(pos, n, live, play, &mut self.cl[..n], &mut self.cr[..n]);
            return;
        };
        // the old renderer takes the live input and the held keys too, so that only what the edit changed is faded
        let was: [&[f32]; 2] = [&self.in_l[..m], &self.in_r[..m]];
        let old_live: &[&[f32]] = if old.has_monitoring() { &was } else { &[] };
        let len = self.fade_len_now;
        // while warming, the old renderer alone is heard and plug-ins that both drive are given what it has for them
        let (done, whole) = match warming {
            true => (0, usize::MAX),
            false => (len - self.xfade_left, len),
        };
        new.render_live_fading(
            old,
            pos,
            n,
            (live, old_live),
            (done, whole),
            play,
            (&mut self.cl[..n], &mut self.cr[..n]),
            (&mut self.xl[..m], &mut self.xr[..m]),
        );
        if warming {
            self.cl[..m].copy_from_slice(&self.xl[..m]);
            self.cr[..m].copy_from_slice(&self.xr[..m]);
            // (what was measured decides where there is a measurement, the fixed time where there is none)
            self.warm_done += m;
            let need = new.warm_need(old).unwrap_or(self.warm_wait);
            let mut left = need.min(self.warm_most).saturating_sub(self.warm_done);
            // A new instance that stopped working must not take over: the old chain stays until the control side has put
            // the running instance back (a newer renderer), which it does at once. Without one the wait still ends.
            if new.warm_failed(old) && self.warm_done < self.warm_most.saturating_mul(2) {
                left = left.max(1);
            }
            if left == 0 {
                self.warm_left = 1;
                self.warm_over = true;
                self.shared.set_preparing(1);
            } else {
                self.warm_left = left;
                self.shared.set_preparing(self.warm_left);
            }
            return;
        }
        for k in 0..m {
            // 0 -> 1: how much of the new renderer is heard
            let mut t = (done + k + 1) as f32 / len as f32;
            // Effects of its own start on the new chain's signal at once, which their filters may answer with a small
            // click: it is let in only as it dies away.
            if self.xfade_soft {
                t = t * t * (3.0 - 2.0 * t);
            }
            // new + (old - new) x (1 - t): exactly the new sample wherever the two renderers agree
            self.cl[k] += (self.xl[k] - self.cl[k]) * (1.0 - t);
            self.cr[k] += (self.xr[k] - self.cr[k]) * (1.0 - t);
        }
        self.xfade_left -= m;
        if self.xfade_left == 0 {
            self.park_crossfade();
        }
    }

    /// Hands the crossfaded-out renderer to the control thread (never freed here). If the list is busy or full the renderer
    /// stays put and the next block tries again; it makes no sound meanwhile.
    fn park_crossfade(&mut self) {
        self.end_warm_up();
        if self.xfade.is_none() {
            return;
        }
        self.xfade_left = 0;
        if let Ok(mut s) = self.swap.try_lock() {
            if s.outgoing.len() < s.outgoing.capacity() {
                if let Some(old) = self.xfade.take() {
                    s.outgoing.push(old);
                }
            }
        }
    }
}

/// A live event as an instrument takes it, with its MIDI channel.
fn host_event(e: NoteEvent) -> (u8, HostEventKind) {
    match e {
        NoteEvent::On { pitch, velocity } if velocity > 0 => {
            let velocity = f32::from(velocity) / 127.0;
            (0, HostEventKind::NoteOn { pitch, velocity })
        }
        NoteEvent::On { pitch, .. } | NoteEvent::Off { pitch } => {
            let velocity = 0.0;
            (0, HostEventKind::NoteOff { pitch, velocity })
        }
        NoteEvent::AllOff => (0, HostEventKind::AllNotesOff),
        NoteEvent::Cc { channel, cc, value } => {
            (channel, HostEventKind::ControlChange { cc, value })
        }
        NoteEvent::Bend { channel, value } => (channel, HostEventKind::PitchBend { value }),
        NoteEvent::Pressure { channel, value } => {
            (channel, HostEventKind::ChannelPressure { value })
        }
        NoteEvent::PolyPressure {
            channel,
            pitch,
            value,
        } => (channel, HostEventKind::PolyPressure { pitch, value }),
        NoteEvent::Program { channel, program } => {
            (channel, HostEventKind::ProgramChange { program })
        }
    }
}

impl LiveEngine {
    /// Whether a stopped or paused transport has something to render: a monitored input, a live instrument, or a renderer
    /// or a splice that is still being faded out.
    fn renders_while_idle(&self) -> bool {
        self.monitoring
            || self.xfade.is_some() && self.xfade_left > 0
            || self.splice.active()
            || self.renderer.as_ref().is_some_and(|r| r.plays_live())
    }

    /// Takes a renderer that waits in the hand-off, and the parameter values. `try_lock` never blocks and the old renderer is
    /// parked, not freed. While the old one is heard, the new one is faded in: side by side with the old one (the two share
    /// their effects, or, where the order of built-in effects changed, the new one first copies their state, over as many
    /// blocks as that takes), or, where that cannot be, from the continuation of its sound. A renderer waits while a fade
    /// is under way.
    fn take_renderer(&mut self, s: &mut Slot, frames: usize) {
        let mut swapped = false;
        if self.warm_left > 0
            && s.incoming.is_some()
            && self.phase == Phase::Playing
            && s.outgoing.len() + 2 <= s.outgoing.capacity()
        {
            self.cancel_warm_up(s);
        }
        {
            let fading = matches!(self.phase, Phase::FadingOut(_))
                || self.xfade.is_some() && self.xfade_left > 0
                || self.splice.active();
            let heard = self.phase == Phase::Playing
                || matches!(self.phase, Phase::Stopped | Phase::Paused)
                    && (self.monitoring || self.renderer.as_ref().is_some_and(|r| r.plays_live()));
            // Only take a new renderer when there is room to park the old one: it must never be freed here (a plug-in
            // inside it would be destroyed on the audio thread) and never leaked. When the parking list is full the new
            // renderer simply waits until the control thread has drained the list.
            // (room for two: the renderer being crossfaded out may have to be parked together with the one now replaced)
            let room = s.outgoing.len() + 2 <= s.outgoing.capacity();
            // whether the two can be rendered side by side (asked before the effects change hands). Where they cannot,
            // the splice is prepared over the next blocks, while the old renderer goes on as before.
            let mut together = true;
            let mut wait = false;
            // an edit of how the plug-ins stand: they go on as they are and fade what they are given (no second chain is
            // needed); a step at the switch is smoothed away.
            let mut plugins = false;
            // new instances for a new order are run beside what is heard first
            let mut warm = (0, 0);
            if self.pending.is_none() && s.incoming.is_some() && !fading && heard {
                if let (Some(new), Some(old)) = (s.incoming.as_mut(), self.renderer.as_mut()) {
                    if self.phase == Phase::Playing {
                        warm = new.mark_warm(old);
                        if warm.0 > 0 {
                            new.mark_shared(old);
                            if !new.can_share_with(old) {
                                warm = (0, 0);
                                new.mark_warm_off();
                            }
                        }
                    }
                    if warm.0 > 0 {
                        self.splice.cancel();
                    } else if self.splice.preparing() && !self.splice.step(frames) {
                        wait = true;
                    } else {
                        new.mark_shared(old);
                        plugins = new.hosted_edit(old);
                    }
                    if warm.0 == 0 && !wait && !plugins {
                        together =
                            new.adopts(old) || !new.needs_fork(old) && new.can_share_with(old);
                        if !together && new.fork_from(old) {
                            // it is ours from here on (a newer one waits its turn), or the copying could start over
                            // with every edit and never end
                            self.splice.cancel();
                            self.pending = s.incoming.take();
                            self.pending_generation = s.handed_in;
                        } else if !together && new.is_edit_of(old) {
                            // Two plug-ins changed places in the same edit as other things: there is one of each, so as
                            // above they go on in their new places. What they will sound like is not guessed at.
                            plugins = true;
                        } else if !together && !self.splice.ready() {
                            self.splice.prepare();
                            self.splice.step(frames);
                            wait = true;
                        }
                    }
                }
            }
            let mut soft = false;
            // (what is in the slot now; one that was copying state has its own number)
            let number = match self.pending {
                Some(_) => self.pending_generation,
                None => s.handed_in,
            };
            let next = if let Some(new) = self.pending.as_mut() {
                let copied = match self.renderer.as_ref() {
                    Some(old) if heard => new.fork_step(old, (frames * FORK_PER_FRAME).max(2048)),
                    // nothing is heard: the effects themselves change hands, no copy is needed
                    _ => {
                        new.fork_cancel();
                        true
                    }
                };
                together = true;
                soft = true;
                if copied && !fading && room {
                    self.pending.take()
                } else {
                    None
                }
            } else if plugins && !fading && room {
                together = false;
                s.incoming.take()
            } else if !wait && !(fading && s.incoming.is_some()) && room {
                s.incoming.take()
            } else {
                None
            };
            if let Some(new) = next {
                self.xfade_soft = soft;
                // (with nothing heard there is nothing on its way either)
                self.in_flight = match heard {
                    true => new.frames_in_flight(),
                    false => 0,
                };
                // (the same instances as before go on where they were)
                if warm.0 > 0 && warm.1 != self.warm_name {
                    self.warm_name = warm.1;
                    self.warm_wait = warm.0;
                    self.warm_done = 0;
                }
                self.fade_len_now = if warm.0 > 0 {
                    self.warm_fade
                } else {
                    self.xfade_len
                };
                self.install(s, new, heard, together, plugins);
                if warm.0 > 0 && self.xfade.is_some() {
                    self.warm_wait = warm.0;
                    let longest = self.renderer.as_ref().map_or(0, |r| r.longest_warm());
                    self.warm_most = self.warm_wait.max(longest);
                    // (at least what is on its way through the delay lines, which start empty)
                    let need = self.renderer.as_ref().zip(self.xfade.as_ref());
                    let need = need.and_then(|(n, o)| n.warm_need(o));
                    let need = need.unwrap_or(self.warm_wait);
                    self.warm_left = need
                        .saturating_sub(self.warm_done)
                        .max(self.in_flight)
                        .max(1);
                    self.xfade_left = self.fade_len_now;
                    self.shared.set_preparing(self.warm_left);
                } else {
                    self.warm_name = 0;
                    self.shared.set_preparing(0);
                }
                self.generation = number;
                swapped = true;
            }
            // P2 parameter lane: values for the running renderer; the box is parked for the control thread to free.
            // (they are made for the newest renderer, so they wait with it)
            if s.incoming.is_none() && s.mix_out.len() < s.mix_out.capacity() {
                if let Some(v) = s.mix_in.take() {
                    if let Some(r) = self.pending.as_mut().or(self.renderer.as_mut()) {
                        r.apply_mix(&v);
                    }
                    // while a new order warms, the old renderer is what is heard: a fader moved now is heard now
                    if self.warm_left > 0 {
                        if let Some(old) = self.xfade.as_mut() {
                            old.apply_mix_beside(&v);
                        }
                    }
                    s.mix_out.push(v);
                }
            }
        }
        if swapped {
            self.sync_loop(); // the new renderer learns the transport loop (atomic stores only)
        }
    }

    /// Puts `new` in the place of the running renderer, which is parked or faded out.
    fn install(
        &mut self,
        s: &mut Slot,
        mut new: Renderer<'static>,
        heard: bool,
        together: bool,
        plugins: bool,
    ) {
        self.monitoring = new.has_monitoring();
        self.end = new.start_frame + new.total_frames;
        self.home = new.start_frame;
        // the notes the old renderer holds are released before it goes (its routes may be gone in the new one)
        if let Some(r) = self.renderer.as_mut() {
            r.release_midi_out();
            let ring = &self.midi_out;
            r.drain_midi_out(|e| {
                ring.push(e);
            });
        }
        if let Some(prev) = self.xfade.take() {
            s.outgoing.push(prev); // faded out already, but not yet parked
        }
        // A change of plain mixer values only (fader, pan, mute, solo, send level, effect knobs): the new renderer takes
        // the old one's running effects and delay lines and ramps the gains, so a reverb tail or a compressor does not
        // restart and no plug-in is processed twice. No crossfade is needed then.
        let adopted = match self.renderer.as_mut() {
            Some(old) => new.adopt_from(old),
            None => false,
        };
        if let (false, Some(old)) = (adopted, self.renderer.as_mut()) {
            new.adopt_live(old); // keys that are held go on sounding
        }
        // the plug-ins' fades and tails go on, whatever way the renderers change places
        let left = match self.renderer.as_mut().filter(|_| heard) {
            Some(old) => new.take_hosted(old),
            None => false,
        };
        if let Some(old) = self.renderer.replace(new) {
            if heard && !adopted && together {
                self.xfade = Some(old);
                self.xfade_left = self.fade_len_now;
                if left {
                    self.smooth.arm(); // the one that fades out lost what moved to the new one
                }
            } else {
                match (plugins, heard) {
                    // (where the chain did not change what is heard, smoothing finds nothing to take away)
                    (true, true) => self.smooth.arm(),
                    (false, true) if !adopted => self.splice.start(),
                    _ => {}
                }
                s.outgoing.push(old);
            }
        }
        self.splice.cancel(); // prepared, and not needed after all
    }
}

impl AudioCallback for LiveEngine {
    fn process(&mut self, out: &mut [f32], channels: usize) {
        if channels == 0 {
            return;
        }
        let total = out.len() / channels;
        // a rebuilt renderer (edit) replaces the old one
        let swap = self.swap.clone();
        if let Ok(mut s) = swap.try_lock() {
            self.take_renderer(&mut s, total);
        }
        // control: commands and live notes at the buffer boundary
        while let Some(c) = self.shared.pop() {
            self.handle(c);
        }
        while let Some((track, e)) = self.notes.pop() {
            // a note is played by the instrument of the track it is for; without an address by the keyboard's hosted instrument
            let (channel, kind) = host_event(e);
            let taken = self.renderer.as_mut().is_some_and(|r| match (track, e) {
                (_, NoteEvent::AllOff) => {
                    r.live_all_notes_off();
                    false // the built-in voices end as well
                }
                (0, _) => r.live_midi(channel, kind),
                (t, _) => r.live_to(t, channel, kind),
            });
            // All Sound Off and All Notes Off: an instrument is also told to end its notes, for one that does not map the
            // controller would go on sounding them
            if matches!(e, NoteEvent::Cc { cc: 120 | 123, .. }) {
                if let Some(r) = self.renderer.as_mut() {
                    let off = HostEventKind::AllNotesOff;
                    match track {
                        0 => r.live_midi(channel, off),
                        t => r.live_to(t, channel, off),
                    };
                }
            }
            // what nothing else plays, the built-in voices do. A key or a pedal that went down here also comes up here, whoever has
            // the instrument now
            let up = matches!(
                kind,
                HostEventKind::NoteOff { .. } | HostEventKind::ControlChange { .. }
            );
            if !taken || up {
                self.voices.apply(e, self.clock);
            }
        }
        let (mut peak_l, mut peak_r) = (0.0f32, 0.0f32);
        let mut done = 0usize;
        while done < total {
            let mut n = (total - done).min(CHUNK_FRAMES);
            let project_active = self.renderer.is_some()
                && matches!(self.phase, Phase::Playing | Phase::FadingOut(_));
            if project_active && self.loop_active() && self.pos < self.loop_end {
                n = n.min((self.loop_end - self.pos) as usize).max(1);
            }
            self.cl[..n].fill(0.0);
            self.cr[..n].fill(0.0);
            // (also while a renderer that monitored is still fading out)
            let fading_out = self.xfade.as_ref().is_some_and(|r| r.has_monitoring());
            if self.monitoring || fading_out {
                self.monitor.pop(&mut self.in_l[..n], &mut self.in_r[..n]);
            }
            let idle = !project_active && self.renders_while_idle();
            if !project_active && !idle {
                self.splice.clear(); // silence
                self.smooth.clear();
            }
            if idle {
                // transport stopped or paused: only the live input is heard (through the track's inserts, fader, pan)
                let pos = self.pos;
                self.render_pieces(pos, n, false);
                for k in 0..n {
                    self.idle_gain = (self.idle_gain + self.fade_step).min(1.0);
                    self.cl[k] *= self.idle_gain;
                    self.cr[k] *= self.idle_gain;
                }
            }
            if !project_active {
                self.release_midi_out(); // stopped or paused: no MIDI output keeps a note sounding
                                         // streamed clips are positioned at the playhead meanwhile, so Play (or a resume) starts with data in hand
                let pos = self.pos;
                if let Some(r) = self.renderer.as_mut() {
                    r.park_streams(pos);
                }
            }
            if project_active {
                let pos = self.pos;
                self.render_pieces(pos, n, true);
                self.flush_midi_out();
                // fade gain: up while playing, down while fading out
                let fading = matches!(self.phase, Phase::FadingOut(_));
                for k in 0..n {
                    self.gain = if fading {
                        (self.gain - self.fade_step).max(0.0)
                    } else {
                        (self.gain + self.fade_step).min(1.0)
                    };
                    self.hold_gain = (self.hold_gain - self.fade_step).max(0.0);
                    self.cl[k] = self.cl[k] * self.gain + self.hold.0 * self.hold_gain;
                    self.cr[k] = self.cr[k] * self.gain + self.hold.1 * self.hold_gain;
                }
                self.pos += n as i64;
                if self.loop_active() && self.pos >= self.loop_end {
                    self.pos = self.loop_start;
                }
                if let Phase::FadingOut(after) = self.phase {
                    if self.gain <= 0.0 {
                        match after {
                            After::Pause => {
                                self.phase = Phase::Paused;
                                self.idle_gain = 0.0;
                                self.park_crossfade();
                            }
                            After::Stop => {
                                self.park_crossfade();
                                self.idle_gain = 0.0;
                                self.phase = Phase::Stopped;
                                self.pos = self.home;
                                self.reset_effects();
                            }
                            After::Seek => {
                                self.pos = self.pending_seek;
                                self.reset_effects();
                                self.phase = Phase::Playing;
                            }
                        }
                    }
                } else if !self.loop_active() && !self.free_run && self.pos >= self.end {
                    self.phase = Phase::Stopped; // end of project and its tail
                    self.pos = self.end;
                    self.reset_effects();
                }
            } else if self.renderer.is_none() && self.phase == Phase::Playing {
                // instrument-only engine: the transport still runs so the playhead moves
                self.pos += n as i64;
            }
            self.last = (self.cl[n - 1], self.cr[n - 1]);
            self.voices.render(
                self.rate,
                self.clock,
                n,
                &mut self.cl[..n],
                &mut self.cr[..n],
            );
            self.clock += n as i64;
            for k in 0..n {
                let (mut l, mut r) = (self.cl[k], self.cr[k]);
                if !l.is_finite() {
                    l = 0.0;
                }
                if !r.is_finite() {
                    r = 0.0;
                }
                let (l, r) = (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0));
                peak_l = peak_l.max(l.abs());
                peak_r = peak_r.max(r.abs());
                let o = &mut out[(done + k) * channels..(done + k + 1) * channels];
                match channels {
                    1 => o[0] = 0.5 * (l + r),
                    _ => {
                        o[0] = l;
                        o[1] = r;
                        o[2..].fill(0.0);
                    }
                }
            }
            done += n;
        }
        // any trailing partial frame of an odd-length buffer
        out[total * channels..].fill(0.0);
        // the change to the running renderer is over: nothing is faded any more, and what was on its way has arrived
        self.in_flight = self.in_flight.saturating_sub(total);
        let fading = self.xfade.is_some() && self.xfade_left > 0 || self.splice.active();
        if self.in_flight == 0 && !fading {
            self.shared.set_settled(self.generation);
        }
        self.shared.set_peaks(peak_l, peak_r);
        self.publish_meters();
        self.shared.callbacks.fetch_add(1, Relaxed);
        self.shared.frames_out.fetch_add(total as u64, Relaxed);
        self.publish();
    }
}
