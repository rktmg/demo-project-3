//! Hosted plug-ins through an edit while the engine plays.
//!
//! A plug-in is one running thing: its delay lines and its tail cannot be copied into a second one. So nothing is copied.
//! The same instance goes on, and what an edit changes is only what it is given: its input is faded over
//! [`FADE_SECONDS`] while the signal that goes past it is faded the other way,
//!
//! `out = dry × (1 - g) + plugin(input × g)`
//!
//! which is the old sound at `g = 1` and the unprocessed signal plus what the plug-in still holds at `g = 0`. A plug-in
//! that is **removed**, **replaced** or **bypassed** (a bypassed one is not part of the chain that is built) stays on as
//! a [`Retiring`] slot that does this: it hears nothing new and its tail is heard until it has died away. One that is
//! **added** or switched on again fades in. An instrument that goes is told to let go of every note and pedal it was
//! given and is run on until its release is over. The chain's latency is that of the plug-ins in it: one that goes takes
//! its latency with it at once, and its tail then comes that much after the dry signal it was made from.
//!
//! That needs a plug-in that [keeps a tail](HostedFx::keeps_tail). One that says it has none, and one that arrives (new,
//! or switched on after it has stopped), is faded at its **output** instead, `out = dry × (1 - g) + plugin(input) × g`: at
//! `g = 0` nothing of it is heard, whatever it makes of silence.
//!
//! A plug-in counts as done when its output has stayed under [`QUIET`] for [`SLEEP_SECONDS`], or after
//! [`TAIL_CAP_SECONDS`], the last part of which fades it out (for one that never falls silent: a noise, a drone). Then it
//! is not run any more. Sound that neither dies down nor pauses for [`STEADY_SECONDS`] twice over is not a tail but the
//! plug-in's own (noise, a drone, an offset), and is faded out then.
//!
//! Where a plug-in is busy, out of order or already released, it passes its input through (an effect) or stays silent (an
//! instrument), so the sum above is the plain signal: nothing is stuck and nothing is missing.
//!
//! What this does not cover: a plug-in that changes its own latency keeps what its delay lines were built with until the
//! rebuild; removed tracks take their tails with them; a renderer that was not heard (transport stopped) takes over
//! without fades.

use super::hosting::release_notes;
use super::*;
use crate::probe::{Memory, MemoryCell};
use yamaar_model::Project;

/// How long plug-ins made for a new order are run unheard before they are heard: at least this, so that what echoes, reverbs
/// and detectors hold is of the new order, and longer for one that reports a longer tail.
pub const WARM_SECONDS: f64 = 4.0;
/// The longest the change waits, whatever tail is reported.
pub const MOST_WARM_SECONDS: f64 = 10.0;

/// How long the input of a plug-in takes to fade in or out.
pub(super) const FADE_SECONDS: f64 = 0.010;
/// Output under this counts as nothing left.
const QUIET: f32 = 1e-5;
/// ... for this long (longer than a long delay time, so that an echo still on its way is not missed).
const SLEEP_SECONDS: f64 = yamaar_dsp::params::DELAY_MAX_SECONDS + 0.5;
/// The longest a plug-in is run on for its tail; the last [`CAP_FADE_SECONDS`] of it fade out. There has to be a limit: a
/// plug-in cannot be asked whether its sound will ever end, and one that pulses or creeps down for ever would be run, and
/// its memory kept, until the project is closed.
pub(super) const TAIL_CAP_SECONDS: f64 = 60.0;
const CAP_FADE_SECONDS: f64 = 0.100;
/// The stretch whose level is compared with the next one to tell a tail from a sound of the plug-in's own...
const STEADY_SECONDS: f64 = 1.0;
/// ... which is when the next one is not this much (as a power ratio, 0.3 dB) weaker, twice in a row...
const STEADY_RATIO: f64 = 0.933;
/// ... and no piece of this length is far under the average of its stretch (an echo pauses between repeats).
const PIECE_SECONDS: f64 = 0.010;
/// Plug-ins that ring at once on one track at most, which bounds the work they cost: with one more, the one that has rung
/// longest is faded out over [`CAP_FADE_SECONDS`].
const MOST_RINGING: usize = 16;
/// Room for retiring plug-ins on a track, made when the renderer is built: those that ring, and those being faded out.
/// Only if more than the difference leave within one closing fade is one cut.
pub(super) const RETIRING_SLOTS: usize = MOST_RINGING + 8;

/// Where the fade of one hosted slot stands, and whether its plug-in is still wanted. Made when the renderer is built.
pub(super) struct Fade {
    /// The level (0..=1, before shaping) the fade started at, and the one it goes to.
    from: f32,
    to: f32,
    /// Frames since it started.
    moved: usize,
    /// Level per frame.
    step: f32,
    /// The plug-in's output is faded, not its input.
    outside: bool,
    steady: Steady,
    /// A plug-in that is off (`to == 0`) still runs, for its tail.
    pub awake: bool,
    /// An instrument has yet to be told to let go.
    pub release: bool,
    quiet: usize,
    ran: usize,
    dry: (Vec<f32>, Vec<f32>),
}

/// Listens to a tail for a level that does not fall and has no pauses.
#[derive(Clone, Copy, Default)]
struct Steady {
    piece: (f64, usize),
    /// Energy, frames and the weakest piece's mean power of the stretch being heard.
    stretch: (f64, usize, f64),
    before: f64,
    times: u32,
}

impl Steady {
    /// Takes a block; true once the sound has proved to be steady.
    fn hear(&mut self, l: &[f32], r: &[f32], rate: f64) -> bool {
        let (piece, stretch) = (
            (PIECE_SECONDS * rate) as usize,
            (STEADY_SECONDS * rate) as usize,
        );
        for (x, y) in l.iter().zip(r) {
            let e = f64::from(*x).powi(2) + f64::from(*y).powi(2);
            self.piece.0 += e;
            self.piece.1 += 1;
            if self.piece.1 < piece {
                continue;
            }
            let (sum, n) = std::mem::take(&mut self.piece);
            let weakest = match self.stretch.1 {
                0 => f64::MAX,
                _ => self.stretch.2,
            };
            self.stretch = (
                self.stretch.0 + sum,
                self.stretch.1 + n,
                weakest.min(sum / n as f64),
            );
            if self.stretch.1 >= stretch {
                let (sum, n, weakest) = std::mem::take(&mut self.stretch);
                let mean = sum / n as f64;
                let holds = weakest > 0.1 * mean && mean >= self.before * STEADY_RATIO;
                self.times = if holds && self.before > 0.0 {
                    self.times + 1
                } else {
                    0
                };
                self.before = mean;
            }
        }
        self.times >= 2
    }
}

/// A plug-in that was taken out of the chain and is run on until its tail is over.
pub(super) struct Retiring {
    /// The chain slot it stands before (an instrument is heard after that slot).
    pub at: usize,
    pub slot: FxSlot,
}

fn shaped(level: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * level).cos()
}

impl Fade {
    /// Settled at on or off, as in a renderer that was not preceded by another.
    pub fn new(on: bool, rate: f64) -> Box<Fade> {
        let level = if on { 1.0 } else { 0.0 };
        Box::new(Fade {
            from: level,
            to: level,
            moved: usize::MAX / 2,
            step: (1.0 / (FADE_SECONDS * rate)) as f32,
            outside: false,
            steady: Steady::default(),
            awake: false,
            release: false,
            quiet: 0,
            ran: 0,
            dry: (vec![0.0; CHUNK_FRAMES], vec![0.0; CHUNK_FRAMES]),
        })
    }

    fn level(&self, frames: usize) -> f32 {
        let way = self.to - self.from;
        let gone = (frames as f32 * self.step).min(way.abs());
        self.from + gone.copysign(way)
    }

    /// Turns toward on or off from where it is now. `outside`: by its output. That only holds for a plug-in that is at
    /// rest; one whose fade is under way, or that still rings, goes on the way it is (changing would be a step).
    fn turn(&mut self, on: bool, outside: bool, latency: usize) {
        // (settled on, both ways of fading give the same sound, so the way can change there: one that arrived
        // by its output leaves by its input, and keeps its tail)
        let resting = self.settled_on(latency) || !self.awake && self.to == 0.0;
        if resting {
            self.outside = outside;
        }
        self.steady = Steady::default();
        self.from = self.level(self.moved);
        self.to = if on { 1.0 } else { 0.0 };
        self.moved = 0;
        self.quiet = 0;
        self.ran = 0;
        self.awake = true;
    }

    fn copy_position(&mut self, was: &Fade) {
        (self.from, self.to, self.moved) = (was.from, was.to, was.moved);
        (self.awake, self.release) = (was.awake, was.release);
        (self.quiet, self.ran) = (was.quiet, was.ran);
        (self.outside, self.steady) = (was.outside, was.steady);
    }

    /// Frames until a fade of a plug-in with `latency` is complete on both sides.
    fn span(&self, latency: usize) -> usize {
        (1.0 / self.step).ceil() as usize + latency
    }

    /// Whether the slot needs no help: on and fully faded in.
    pub fn settled_on(&self, latency: usize) -> bool {
        self.to == 1.0 && self.moved >= self.span(latency)
    }

    /// Where in the time it may run its closing fade begins.
    fn closing_from(rate: f64) -> usize {
        ((TAIL_CAP_SECONDS - CAP_FADE_SECONDS) * rate) as usize
    }

    /// Ends every fade and tail at once (a stop, a seek).
    pub fn settle(&mut self) {
        self.from = self.to;
        self.moved = usize::MAX / 2;
        self.awake = false;
        self.release = false;
    }
}

/// Runs an effect or instrument through its fade: see the module. `true` when its tail has ended in this block.
pub(super) fn run_faded(
    fade: &mut Fade,
    h: &mut dyn HostedFx,
    instrument: bool,
    rate: f64,
    block: &HostBlock,
    (l, r): (&mut [f32], &mut [f32]),
) -> bool {
    let m = l.len().min(r.len()).min(CHUNK_FRAMES);
    let latency = h.latency_frames() as usize;
    let start = fade.moved;
    // the level as it is `latency` frames ago, which is where the plug-in's output is
    let heard =
        |fade: &Fade, k: usize| shaped(fade.level(start.saturating_add(k).saturating_sub(latency)));
    if !instrument {
        for k in 0..m {
            let now = shaped(fade.level(start.saturating_add(k)));
            // (the signal past the plug-in is not delayed, so its level waits for the plug-in's output)
            let past = heard(fade, k);
            fade.dry.0[k] = l[k] * (1.0 - past);
            fade.dry.1[k] = r[k] * (1.0 - past);
            if !fade.outside {
                l[k] *= now;
                r[k] *= now;
            }
        }
    }
    h.process_hosted(l, r, block);
    if fade.outside {
        for k in 0..m {
            let level = heard(fade, k);
            l[k] *= level;
            r[k] *= level;
        }
    }
    fade.moved = fade.moved.saturating_add(m);
    let mut ended = false;
    if fade.to == 0.0 && fade.moved >= fade.span(latency) && fade.outside {
        (fade.awake, ended) = (false, true);
    } else if fade.to == 0.0 && fade.moved >= fade.span(latency) {
        let loudest = l[..m]
            .iter()
            .chain(&r[..m])
            .fold(0.0f32, |p, x| p.max(x.abs()));
        fade.quiet = if loudest < QUIET { fade.quiet + m } else { 0 };
        let cap = (TAIL_CAP_SECONDS * rate) as usize;
        let last = (CAP_FADE_SECONDS * rate) as usize;
        // a sound of the plug-in's own: what is left of the time it may run is the closing fade
        if fade.ran + last < cap && fade.steady.hear(&l[..m], &r[..m], rate) {
            fade.ran = cap - last;
        }
        if fade.ran + last >= cap {
            for k in 0..m {
                let left = (cap.saturating_sub(fade.ran + k)) as f32 / last.max(1) as f32;
                l[k] *= left.min(1.0);
                r[k] *= left.min(1.0);
            }
        }
        fade.ran += m;
        ended = fade.quiet as f64 >= SLEEP_SECONDS * rate || fade.ran >= cap;
        fade.awake = !ended;
    }
    if !instrument {
        for (x, d) in l.iter_mut().zip(&fade.dry.0[..m]) {
            *x += *d;
        }
        for (x, d) in r.iter_mut().zip(&fade.dry.1[..m]) {
            *x += *d;
        }
    }
    if ended {
        // what it still holds (a tail that was closed, audio on its way through a worker) is over with: it must not be
        // played when an undo brings the same instance back
        h.clear_when_idle();
        h.retire_done();
    }
    ended
}

impl FxSlot {
    fn instance(&self) -> Option<usize> {
        match &self.proc {
            Proc::Hosted(h) => (h.instance_id() != 0).then(|| h.instance_id()),
            Proc::Builtin(_) => None,
        }
    }
}

impl Retiring {
    /// Runs it on the strip's signal. `scratch` takes an instrument's output, which is added.
    pub fn run(
        &mut self,
        block: (i64, bool, f64, Option<f64>),
        rate: f64,
        (l, r): (&mut [f32], &mut [f32]),
    ) {
        let (position, playing, bpm, beat) = block;
        let slot = &mut self.slot;
        let (Proc::Hosted(h), Some(fade)) = (&mut slot.proc, slot.fade.as_mut()) else {
            return;
        };
        if !fade.awake {
            return;
        }
        slot.events.clear();
        if slot.instrument && fade.release {
            release_notes(&mut slot.events, &mut slot.given);
            fade.release = false;
        }
        let host = HostBlock {
            position,
            playing,
            bpm,
            beat,
            events: &slot.events,
            params: &[],
            key: None,
        };
        if slot.instrument {
            let m = l.len().min(CHUNK_FRAMES);
            // (the fade's own buffers serve: an instrument has no dry signal)
            let mut out = std::mem::take(&mut fade.dry);
            out.0[..m].fill(0.0);
            out.1[..m].fill(0.0);
            let h = h.as_mut();
            let own = (&mut out.0[..m], &mut out.1[..m]);
            run_faded(fade, h, true, rate, &host, own);
            for (x, y) in l.iter_mut().zip(&out.0[..m]) {
                *x += *y;
            }
            for (x, y) in r.iter_mut().zip(&out.1[..m]) {
                *x += *y;
            }
            fade.dry = out;
        } else {
            run_faded(fade, h.as_mut(), false, rate, &host, (l, r));
        }
    }
}

/// Before one more joins: with [`MOST_RINGING`] already ringing, the one that has been longest is told to close.
fn make_room(ringing: &mut [Retiring], rate: f64) {
    let from = Fade::closing_from(rate);
    let open = |u: &&mut Retiring| {
        u.slot
            .fade
            .as_ref()
            .is_some_and(|f| f.awake && f.ran < from)
    };
    if ringing.iter_mut().filter(open).count() >= MOST_RINGING {
        // (they stand in the order they left)
        if let Some(f) = ringing
            .iter_mut()
            .find(open)
            .and_then(|u| u.slot.fade.as_mut())
        {
            f.ran = from;
        }
    }
}

/// Where in `strip` something stands that stood before `before[at]`: behind the nearest effect of those in front of it
/// that `strip` has too.
fn behind(before: &[FxSlot], at: usize, strip: &Strip) -> usize {
    before[..at.min(before.len())]
        .iter()
        .rev()
        .find_map(|b| strip.fx.iter().position(|a| a.effect_id == b.effect_id))
        .map_or(0, |p| p + 1)
}

/// The hosted plug-ins of a strip in their order.
fn hosted(s: &Strip) -> impl Iterator<Item = usize> + '_ {
    s.fx.iter().filter_map(FxSlot::instance)
}

impl<'a> Renderer<'a> {
    /// Whether taking the place of `old` is an edit of how the hosted plug-ins stand: the built-in effects are the same
    /// and the chain of hosted ones is not. Each instance then simply goes on (there is only the one), fades what it is
    /// given and starts where the old renderer left it, so the two are not rendered side by side.
    pub fn hosted_edit(&self, old: &Renderer<'a>) -> bool {
        if self.project_key != old.project_key || self.rate != old.rate {
            return false;
        }
        let lasting = |r: &Renderer<'a>| r.strips.iter().filter(|s| !s.live_only).count();
        if lasting(self) != lasting(old) {
            return false;
        }
        let mut changed = false;
        for n in self.strips.iter().filter(|s| !s.live_only) {
            let Some(o) = old.strips.iter().find(|o| o.id == n.id && !o.live_only) else {
                return false;
            };
            // the built-in effects: the same ones
            let builtin = |s: &&FxSlot| matches!(s.proc, Proc::Builtin(_));
            let count = |s: &Strip| s.fx.iter().filter(builtin).count();
            let all_there = n.fx.iter().filter(builtin).all(|a| {
                o.fx.iter()
                    .filter(builtin)
                    .any(|b| (a.effect_id, a.state_key) == (b.effect_id, b.state_key))
            });
            if count(n) != count(o) || !all_there {
                return false;
            }
            changed |= !hosted(n).eq(hosted(o));
        }
        changed
    }

    /// Finds the strips whose hosted effects were made anew (the same effect of the project, another instance): a new
    /// order whose plug-ins have heard nothing yet. Such a strip is to run beside the one in `old`, unheard, until what its
    /// plug-ins hold is what the new order makes. Returns how many frames that takes (0 = no such strip) and a number that
    /// stays the same while the same new instances are waited for. Allocates nothing.
    pub fn mark_warm(&mut self, old: &Renderer<'a>) -> (usize, usize) {
        let edit = self.is_edit_of(old);
        let (mut tail, mut name) = (0usize, 0usize);
        for n in &mut self.strips {
            n.warm = false;
            let Some(o) = old.strips.iter().find(|o| o.id == n.id).filter(|_| edit) else {
                continue;
            };
            for a in n.fx.iter().filter(|a| !a.instrument) {
                let Some(id) = a.instance() else { continue };
                let replaces = o.fx.iter().any(|b| {
                    b.effect_id == a.effect_id && b.instance().is_some_and(|was| was != id)
                });
                if let (true, Proc::Hosted(h)) = (replaces, &a.proc) {
                    n.warm = true;
                    tail = tail.max(h.tail_frames() as usize);
                    name = name.wrapping_add(id);
                }
            }
        }
        if !self.strips.iter().any(|s| s.warm) {
            return (0, 0);
        }
        let seconds = |s: f64| (s * self.rate) as usize;
        let frames = tail.clamp(seconds(WARM_SECONDS), seconds(MOST_WARM_SECONDS));
        (frames + self.frames_in_flight(), name)
    }

    /// How many frames the new instances of this renderer have to be run for until nothing of their past is left, going
    /// by what was measured (see [`crate::probe`]): the memories of a chain add up, the longest warmed chain counts, and
    /// what is on its way through the delays comes on top. `None` while something is not measured, or cannot be rebuilt
    /// from the input: then the fixed time of [`mark_warm`](Self::mark_warm) applies. Never more than
    /// [`LONGEST_SECONDS`](crate::probe::LONGEST_SECONDS) plus what is on its way. Allocation-free.
    pub fn warm_need(&self, old: &Renderer<'a>) -> Option<usize> {
        let most = (crate::probe::LONGEST_SECONDS * self.rate) as u64;
        let mut longest = 0u64;
        for n in self.strips.iter().filter(|s| s.warm) {
            let o = old.strips.iter().find(|o| o.id == n.id)?;
            let mut sum = 0u64;
            for a in n.fx.iter().filter(|a| !a.instrument && !a.bypassed) {
                // (it runs once for both, with all it has held)
                if a.share != 0 {
                    continue;
                }
                let memory = match &a.proc {
                    Proc::Builtin(_) => a.memory.as_ref().and_then(|c| c.get()),
                    Proc::Hosted(h) => {
                        let replaced = o.fx.iter().any(|b| {
                            b.effect_id == a.effect_id
                                && b.instance().is_some_and(|was| Some(was) != a.instance())
                        });
                        // (one that goes on as it is has its state already)
                        if !replaced {
                            continue;
                        }
                        h.memory()
                    }
                };
                match memory? {
                    Memory::Frames(n) => sum = sum.saturating_add(n),
                    Memory::Longer => sum = most,
                    Memory::Unreproducible => return None,
                }
            }
            longest = longest.max(sum.min(most));
        }
        // (and a tenth of a second for the smoothing of values and meters)
        Some(longest as usize + (self.rate * 0.1) as usize + self.frames_in_flight())
    }

    /// Starts measuring the built-in effects of the chains of `tracks`, whose order changed, on a thread of its own.
    /// Call where the renderer was built, never on the audio thread.
    pub fn probe_memory(&mut self, project: &Project, tracks: &[i64]) {
        let mut jobs = Vec::new();
        let rate = self.rate;
        for s in self.strips.iter_mut().filter(|s| tracks.contains(&s.id)) {
            let Some(t) = project.tracks.iter().find(|t| t.id == s.id) else {
                continue;
            };
            for x in s.fx.iter_mut() {
                let Proc::Builtin(_) = x.proc else { continue };
                let Some(e) = t.effects.iter().find(|e| e.id == x.effect_id) else {
                    continue;
                };
                let tag = e.kind.tag();
                let fresh = || {
                    let mut f = yamaar_dsp::make_effect(tag)?;
                    f.prepare(rate);
                    Some(f)
                };
                let (Some(a), Some(b)) = (fresh(), fresh()) else {
                    continue;
                };
                let cell = std::sync::Arc::new(MemoryCell::default());
                x.memory = Some(std::sync::Arc::clone(&cell));
                jobs.push(crate::probe::Job::new(
                    cell,
                    [a, b],
                    (tag, x.target.clone()),
                    rate,
                    project.settings.bpm,
                ));
            }
        }
        crate::probe::run(jobs);
    }

    /// Whether every measurement [`probe_memory`](Self::probe_memory) started has its answer (for tests).
    pub fn probes_done(&self) -> bool {
        self.strips
            .iter()
            .flat_map(|s| s.fx.iter())
            .all(|x| x.memory.as_ref().is_none_or(|c| c.get().is_some()))
    }

    /// A warm-up is given up: the built-in effects that ran once for both (see
    /// [`mark_shared`](Self::mark_shared)) go back to `heard`, which is heard on. Allocation-free.
    pub fn give_back(&mut self, heard: &mut Renderer<'a>) {
        for n in self.strips.iter_mut().filter(|s| s.warm) {
            let Some(o) = heard.strips.iter_mut().find(|o| o.id == n.id) else {
                continue;
            };
            for a in n.fx.iter_mut().filter(|a| a.share != 0) {
                let Some(b) = o.fx.iter_mut().find(|b| b.share == a.share) else {
                    continue;
                };
                std::mem::swap(&mut a.proc, &mut b.proc);
                if a.params.len() == b.params.len() {
                    b.params.copy_from_slice(&a.params);
                }
            }
        }
    }

    /// The built-in effects that were running beside what is heard go on in `next`, whose chain of the same effects
    /// would otherwise start empty: for an edit that arrives while this renderer warms. Allocation-free.
    /// `false` when a built-in that had warmed could not be handed on: it starts empty, and the time starts over.
    pub fn hand_warmed(&mut self, next: &mut Renderer<'a>) -> bool {
        if self.project_key != next.project_key || self.rate != next.rate {
            return false;
        }
        let mut all = true;
        for o in self.strips.iter_mut().filter(|s| s.warm) {
            let Some(n) = next.strips.iter_mut().find(|n| n.id == o.id) else {
                continue;
            };
            // (only behind the same input: the same effects in the same order)
            let same =
                |a: &FxSlot, b: &FxSlot| a.effect_id == b.effect_id && a.bypassed == b.bypassed;
            if o.fx.len() != n.fx.len() || !o.fx.iter().zip(&n.fx).all(|(a, b)| same(a, b)) {
                all &= !o.fx.iter().any(|a| matches!(a.proc, Proc::Builtin(_)));
                continue;
            }
            for (a, b) in o.fx.iter_mut().zip(&mut n.fx) {
                // (one that ran once for both is back with the one that is heard)
                let own = a.share == 0;
                if own && matches!(a.proc, Proc::Builtin(_)) && matches!(b.proc, Proc::Builtin(_)) {
                    std::mem::swap(&mut a.proc, &mut b.proc);
                    if a.params.len() == b.params.len() {
                        b.params.copy_from_slice(&a.params);
                    }
                    if b.memory.is_none() {
                        b.memory = a.memory.clone();
                    }
                }
            }
        }
        all
    }

    /// Whether a new instance of a warming chain has stopped working: it must not take over from the one that is heard.
    /// Allocation-free.
    pub fn warm_failed(&self, old: &Renderer<'a>) -> bool {
        self.strips.iter().filter(|s| s.warm).any(|n| {
            let was = old.strips.iter().find(|o| o.id == n.id);
            n.fx.iter().any(|a| {
                let Proc::Hosted(h) = &a.proc else {
                    return false;
                };
                h.failed()
                    && was.is_some_and(|o| {
                        o.fx.iter().any(|b| {
                            b.effect_id == a.effect_id
                                && b.instance().is_some_and(|i| Some(i) != a.instance())
                        })
                    })
            })
        })
    }

    /// The longest a new order is run unheard, whatever was measured.
    pub fn longest_warm(&self) -> usize {
        (crate::probe::LONGEST_SECONDS * self.rate) as usize + self.frames_in_flight()
    }

    /// Gives up warming: the strips are treated as any others.
    pub fn mark_warm_off(&mut self) {
        for n in &mut self.strips {
            n.warm = false;
        }
    }

    /// The end of the warm-up, before the crossfade from `old` to this one: what was taken out of the chain of a warmed
    /// strip meanwhile moves here to ring out, as [`take_hosted`](Self::take_hosted) does at once for the other strips.
    /// Allocation-free.
    pub fn finish_warm(&mut self, old: &mut Renderer<'a>) -> bool {
        let mut left = false;
        for k in 0..self.strips.len() {
            if !std::mem::take(&mut self.strips[k].warm) {
                continue;
            }
            let id = self.strips[k].id;
            if let Some(o) = old.strips.iter().position(|s| s.id == id) {
                left |= self.take_ringing(old, k, o, true);
            }
        }
        left
    }

    /// The effects of every strip in their order: (strip, [(effect id, hosted effect)]). Instruments are left out.
    /// Control thread.
    pub fn chains(&self) -> Vec<(i64, Vec<(i64, bool)>)> {
        let chain = |s: &Strip| {
            s.fx.iter()
                .filter(|x| !x.instrument)
                .map(|x| (x.effect_id, matches!(x.proc, Proc::Hosted(_))))
                .collect()
        };
        self.strips.iter().map(|s| (s.id, chain(s))).collect()
    }

    /// Whether this renderer is an edit of what `old` plays (the same project at the same sample rate), not another song.
    pub fn is_edit_of(&self, old: &Renderer<'a>) -> bool {
        self.project_key == old.project_key && self.rate == old.rate
    }

    /// No less than the longest way through the delays of the plug-ins and effects: after this many frames nothing that was
    /// on its way when the renderer took over is left.
    pub fn frames_in_flight(&self) -> usize {
        self.strips
            .iter()
            .flat_map(|s| s.fx.iter())
            .map(|s| s.proc.latency_frames() as usize)
            .sum()
    }

    /// Takes over how the hosted plug-ins of `old` stand: fades that are under way go on, what changed starts a fade, and
    /// plug-ins that are no longer in the chain move here to ring out. For a renderer that takes the place of one that is
    /// heard, after [`adopt_from`](Self::adopt_from) or [`adopt_live`](Self::adopt_live). `old` must not be run for
    /// these afterwards, and is dropped off the audio thread. Allocation-free: nothing is dropped here.
    ///
    /// `true` when something that was sounding in `old` left it: should `old` still be heard (a crossfade from one to the
    /// other), it sounds different from the next frame on.
    pub fn take_hosted(&mut self, old: &mut Renderer<'a>) -> bool {
        let mut left = false;
        if self.project_key != old.project_key || self.rate != old.rate {
            return left;
        }
        for n in &mut self.strips {
            let warm = n.warm || old.strips.iter().any(|o| o.id == n.id && o.warm);
            for a in &mut n.fx {
                let (Some(id), Some(fade)) = (a.instance(), a.fade.as_mut()) else {
                    continue;
                };
                // (made for a new order: it starts as settled, it is not heard before it has warmed)
                if warm && !a.instrument {
                    continue;
                }
                let running = old
                    .strips
                    .iter()
                    .flat_map(|s| s.fx.iter())
                    .find(|b| b.instance() == Some(id));
                if let Some(b) = running {
                    // it stays where it is: a fade under way goes on
                    if let Some(was) = b.fade.as_ref() {
                        fade.copy_position(was);
                    }
                    continue;
                }
                // one that was on its way out comes back (an undo): from where its fade stands
                let leaving = old
                    .strips
                    .iter_mut()
                    .flat_map(|s| s.retiring.iter_mut())
                    .find(|u| u.slot.instance() == Some(id));
                if let Some(u) = leaving {
                    a.given = u.slot.given;
                    if let Some(was) = u.slot.fade.as_mut() {
                        fade.copy_position(was);
                        left |= was.awake;
                        was.awake = false; // it must not be run twice
                    }
                    let Proc::Hosted(h) = &a.proc else { continue };
                    let latency = h.latency_frames() as usize;
                    // (by its input while it rings; one that has come to rest starts from silence, by its output)
                    fade.turn(true, true, latency);
                    fade.release = false;
                } else if !a.instrument {
                    // new in the chain: it fades in
                    fade.from = 0.0;
                    fade.to = 0.0;
                    let Proc::Hosted(h) = &a.proc else { continue };
                    let latency = h.latency_frames() as usize;
                    fade.turn(true, true, latency);
                }
            }
        }
        for k in 0..self.strips.len() {
            let id = self.strips[k].id;
            let Some(o) = old.strips.iter().position(|s| s.id == id) else {
                continue;
            };
            if !self.strips[k].warm && !old.strips[o].warm {
                left |= self.take_ringing(old, k, o, false);
            }
        }
        self.drop_what_is_left(old);
        left
    }

    /// Moves what rings out, or was taken out of the chain, from strip `o` of `old` to strip `k` of this one.
    fn take_ringing(&mut self, old: &mut Renderer<'a>, k: usize, o: usize, warmed: bool) -> bool {
        let mut left = false;
        let old_strip = old.strips[o].id;
        // those already on their way out go on
        let mut j = 0;
        while j < old.strips[o].retiring.len() {
            let goes_on = old.strips[o].retiring[j]
                .slot
                .fade
                .as_ref()
                .is_some_and(|f| f.awake);
            let strip = &mut self.strips[k];
            if goes_on && strip.retiring.len() < strip.retiring.capacity() {
                let mut unit = old.strips[o].retiring.remove(j);
                unit.at = behind(&old.strips[o].fx, unit.at, strip);
                make_room(&mut strip.retiring, self.rate);
                strip.retiring.push(unit);
                left = true;
            } else {
                j += 1;
            }
        }
        // those the edit took out of the chain
        let mut j = 0;
        while j < old.strips[o].fx.len() {
            let gone = {
                let b = &old.strips[o].fx[j];
                b.instance().is_some_and(|id| {
                    !self.strips.iter().any(|s| {
                        s.fx.iter().any(|a| {
                            a.instance() == Some(id)
                                    // (after a warm-up: another instance of the same effect took its place)
                                    || warmed && s.id == old_strip && a.effect_id == b.effect_id
                        })
                    })
                })
            };
            let strip = &self.strips[k];
            if !gone || strip.retiring.len() == strip.retiring.capacity() {
                j += 1;
                continue;
            }
            let at = behind(&old.strips[o].fx, j, strip);
            let mut slot = old.strips[o].fx.remove(j);
            if let (Proc::Hosted(h), Some(f)) = (&slot.proc, slot.fade.as_mut()) {
                let latency = h.latency_frames() as usize;
                f.turn(false, !h.keeps_tail(), latency);
                f.release = slot.instrument;
            }
            slot.key = None;
            slot.hlanes.clear();
            make_room(&mut self.strips[k].retiring, self.rate);
            self.strips[k].retiring.push(Retiring { at, slot });
            left = true;
        }
        left
    }

    /// What of `old` did not come along (its track was removed, or there was no room) is not run again: emptied, so that
    /// an undo does not play what it held.
    fn drop_what_is_left(&self, old: &mut Renderer<'a>) {
        for o in &mut old.strips {
            // (a strip that is still warming, or was: the one that is heard goes on playing these)
            if o.warm || self.strips.iter().any(|s| s.id == o.id && s.warm) {
                continue;
            }
            let ringing = o.retiring.iter_mut().map(|u| &mut u.slot);
            for slot in o.fx.iter_mut().chain(ringing) {
                let Some(id) = slot.instance() else {
                    continue;
                };
                let kept = self.strips.iter().any(|s| {
                    s.fx.iter().any(|a| a.instance() == Some(id))
                        || s.retiring.iter().any(|u| u.slot.instance() == Some(id))
                });
                if let (false, Proc::Hosted(h)) = (kept, &mut slot.proc) {
                    h.clear_when_idle();
                }
            }
        }
    }

    /// Plug-ins that were taken out of the chain and are still ringing here (for tests and meters).
    pub fn retiring_plugins(&self) -> usize {
        self.strips
            .iter()
            .flat_map(|s| s.retiring.iter())
            .filter(|u| u.slot.fade.as_ref().is_some_and(|f| f.awake))
            .count()
    }
}
