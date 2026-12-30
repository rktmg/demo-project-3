//! Live playback: live notes and MIDI, input monitoring, MIDI out, the metronome and `render_live`.

use super::*;

/// How long an instrument that was let go of while the transport stands still is rendered on, for its release to end.
const RING_OUT_SECONDS: f64 = 10.0;

impl<'a> Renderer<'a> {
    /// Chooses the hosted instrument that notes without an address play (by track id). False when that track has none.
    pub fn set_live_target(&mut self, track_id: i64) -> bool {
        let Some(strip) = self.strips.iter().position(|s| s.id == track_id) else {
            return false;
        };
        let hosted = |x: &FxSlot| x.instrument && matches!(x.proc, Proc::Hosted(_));
        let Some(slot) = self.strips[strip].fx.iter().position(hosted) else {
            return false;
        };
        let slot = LiveSlot::new(track_id, strip, Plays::hosted(slot));
        self.live.retain(|s| s.id != track_id);
        self.live.push(slot);
        self.keyboard = Some(self.live.len() - 1);
        true
    }

    /// True when notes without an address have an instrument to play here (the built-in live voices should then stay silent).
    pub fn has_live_instrument(&self) -> bool {
        self.keyboard.is_some()
    }

    /// True when some track or channel plays live notes here, or an instrument has yet to let go of what a player held, so
    /// that a stopped transport must go on rendering.
    pub fn plays_live(&self) -> bool {
        !self.live.is_empty() || self.ring_out > 0
    }

    /// Queues a live keyboard note for the keyboard's instrument (offset 0 of the next block). Allocation-free; false when
    /// there is no target or the queue is full (counted in [`Renderer::live_dropped`]).
    pub fn live_event(&mut self, n: LiveNote) -> bool {
        self.live_midi(0, n.kind())
    }

    /// Queues any live MIDI event (controller, bend, pressure ...) on `channel` (0..=15) for the keyboard's instrument: the chosen
    /// Beat Station channel, or the hosted instrument of the first track that listens to every input. Allocation-free; false when
    /// there is no target or the queue is full.
    pub fn live_midi(&mut self, channel: u8, kind: HostEventKind) -> bool {
        match self.keyboard {
            Some(k) => self.live_at(k, channel, kind),
            None => false,
        }
    }

    /// The same for one MIDI track that listens. False when this renderer has no such track or its queue is full.
    pub fn live_to(&mut self, track_id: i64, channel: u8, kind: HostEventKind) -> bool {
        match self.live.iter().position(|s| s.id == track_id) {
            Some(k) => self.live_at(k, channel, kind),
            None => false,
        }
    }

    fn live_at(&mut self, k: usize, channel: u8, kind: HostEventKind) -> bool {
        let Some(slot) = self.live.get_mut(k) else {
            return false;
        };
        let taken = slot.handle(channel, kind, self.live_now);
        self.live_dropped += u64::from(!taken);
        taken
    }

    /// Lets go of every live note, on every track.
    pub fn live_all_notes_off(&mut self) -> bool {
        for k in 0..self.live.len() {
            self.live_at(k, 0, HostEventKind::AllNotesOff);
        }
        !self.live.is_empty()
    }

    /// The keys held in the renderer this one takes the place of go on sounding where the instrument is the same. For a renderer of
    /// another project state: [`Renderer::adopt_from`] does it by itself. A hosted instrument keeps its notes on its own; see
    /// [`keep_hosted_notes`](Self::keep_hosted_notes). Allocation-free: swaps and stores.
    pub fn adopt_live(&mut self, old: &mut Renderer<'a>) {
        self.live_now = old.live_now;
        self.take_live(old, false);
        self.keep_hosted_notes(old);
        self.carry_state(old);
        self.ring_out = old.ring_out;
        if self.strips.iter().enumerate().any(|(i, s)| {
            s.fx.iter().enumerate().any(|(k, x)| {
                let played = self.live.iter().any(
                    |v| matches!(v.plays, Plays::Hosted { slot, .. } if (v.strip, slot) == (i, k)),
                );
                x.instrument && x.given.by_player() && !played
            })
        }) {
            self.ring_out = (self.rate * RING_OUT_SECONDS) as i64;
        }
    }

    /// Names the built-in effects of `old` that go on in this renderer (the same effect of the same track, still of the same
    /// kind), so that they count as shared, like a plug-in. Changes no sound and allocates nothing.
    ///
    /// A strip that warms beside the other one is run by both on their own, except for the built-in effects in front of
    /// everything that changed: they are given the same signal in both, so they run once, what they hold is exact, and
    /// nothing of them has to warm.
    pub fn mark_shared(&mut self, old: &mut Renderer<'a>) {
        for x in self
            .strips
            .iter_mut()
            .chain(old.strips.iter_mut())
            .flat_map(|s| s.fx.iter_mut())
        {
            x.share = 0;
        }
        if self.project_key != old.project_key || self.rate != old.rate {
            return;
        }
        // (from the top of the address space, where no plug-in instance is)
        let mut name = usize::MAX;
        // (a strip with effects of its own, copied from `old`'s, shares none: see `fork.rs`)
        for n in self.strips.iter_mut().filter(|n| !n.copies && !n.warm) {
            let Some(o) = old.strips.iter_mut().find(|o| o.id == n.id) else {
                continue;
            };
            if o.warm {
                continue;
            }
            for a in n.fx.iter_mut() {
                if !matches!(a.proc, Proc::Builtin(_)) {
                    continue;
                }
                let same = o.fx.iter_mut().find(|b| {
                    b.share == 0
                        && b.effect_id == a.effect_id
                        && b.state_key == a.state_key
                        && matches!(b.proc, Proc::Builtin(_))
                });
                if let Some(b) = same {
                    (a.share, b.share) = (name, name);
                    name -= 1;
                }
            }
        }
        for n in self.strips.iter_mut().filter(|n| n.warm && !n.copies) {
            let Some(o) = old.strips.iter_mut().find(|o| o.id == n.id && !o.warm) else {
                continue;
            };
            for (a, b) in n.fx.iter_mut().zip(o.fx.iter_mut()) {
                if !same_in_front(a, b) {
                    break;
                }
                (a.share, b.share) = (name, name);
                name -= 1;
            }
        }
    }

    /// What is running in `old` and goes on here: built-in effects with their tails (this one takes them; `old` is left
    /// with the fresh ones, and must not run them itself, see [`render_live_fading`](Self::render_live_fading)), and
    /// copies of what is on its way through the delay lines and of the synth voices. No allocation.
    fn carry_state(&mut self, old: &mut Renderer<'a>) {
        self.mark_shared(old);
        if self.project_key != old.project_key || self.rate != old.rate {
            return;
        }
        // (as long as `old` can still be heard: the crossfade, and a block for good measure)
        let keep = (self.rate * 0.005) as usize + yamaar_core::limits::CHUNK_FRAMES;
        self.fork_finish(old);
        for n in self.strips.iter_mut() {
            let Some(o) = old.strips.iter_mut().find(|o| o.id == n.id) else {
                continue;
            };
            let forked = n.copies;
            // A strip that warms beside the other one is run by both on their own: neither's delay lines, effects or
            // tails are handed to the other (whichever of the two this one is).
            let apart = n.warm || o.warm;
            for a in n.fx.iter_mut() {
                let share = a.share;
                if apart && share == 0 {
                    continue;
                }
                if share != 0 {
                    if let Some(b) = o.fx.iter_mut().find(|b| b.share == share) {
                        std::mem::swap(&mut a.proc, &mut b.proc);
                        // (from the values it had, it glides to the new ones)
                        if a.params.len() == b.params.len() {
                            a.params.copy_from_slice(&b.params);
                        }
                    }
                }
                if let Some(b) =
                    o.fx.iter_mut()
                        .find(|b| b.effect_id == a.effect_id)
                        .filter(|_| !apart)
                {
                    // (switched off or on again with nothing of `old` left to be heard: the effect changes places)
                    if !forked && share == 0 && a.family != 0 && a.family == b.family {
                        std::mem::swap(&mut a.proc, &mut b.proc);
                        if a.params.len() == b.params.len() {
                            a.params.copy_from_slice(&b.params);
                        }
                    }
                    if !forked && a.family != 0 && a.family == b.family {
                        if let Some(t) = a.trail.as_mut() {
                            t.inherit(b.trail.as_ref());
                        }
                    }
                    for (new, was) in [
                        (&mut a.dry, &mut b.dry),
                        (&mut a.key_delay, &mut b.key_delay),
                    ] {
                        if let (Some(new), Some(was)) = (new.as_mut(), was.as_mut()) {
                            new.take_over(was, keep);
                        }
                    }
                }
            }
            if let (Some(new), Some(was), false) =
                (n.main_delay.as_mut(), o.main_delay.as_mut(), apart)
            {
                new.take_over(was, keep);
            }
            for a in n.sends.iter_mut().filter(|_| !apart) {
                let was = o.sends.iter_mut().find(|b| b.send_id == a.send_id);
                if let (Some(new), Some(was)) =
                    (a.delay.as_mut(), was.and_then(|b| b.delay.as_mut()))
                {
                    new.take_over(was, keep);
                }
            }
            if let (Some(new), Some(was)) = (n.nebula.as_mut(), o.nebula.as_ref()) {
                new.continue_from(was);
            }
        }
        self.fork_cancel();
    }

    /// A plug-in instrument lives on from one renderer to the next, with the notes it holds: the record of them goes with it,
    /// across tracks. The new renderer must not treat its first block as a jump in the song (which ends the clips' notes and
    /// strikes them again) unless the edit changed what is sounding.
    fn keep_hosted_notes(&mut self, old: &Renderer<'a>) {
        for n in self.strips.iter_mut() {
            let same_track = old.strips.iter().find(|o| o.id == n.id);
            for a in n.fx.iter_mut() {
                let Some(id) = instrument_id(a) else {
                    continue;
                };
                let held = |b: &&FxSlot| instrument_id(b) == Some(id);
                if let Some(b) = old.strips.iter().flat_map(|s| s.fx.iter()).find(held) {
                    a.given = b.given;
                }
                let Some((o, b)) = same_track.and_then(|o| Some((o, o.fx.iter().find(held)?)))
                else {
                    continue;
                };
                // a bypassed instrument was not run: it has not followed the song
                if a.bypassed || b.bypassed {
                    continue;
                }
                // (with the transport standing still nothing restarts: the plug-in goes on)
                if b.expect != i64::MIN
                    && sounds_alike((&o.notes, &o.programs), (&n.notes, &n.programs), b.expect)
                {
                    a.expect = b.expect;
                }
            }
        }
    }

    pub(super) fn take_live(&mut self, old: &mut Renderer<'a>, same_sounds: bool) {
        for n in &mut self.live {
            if let Some(o) = old.live.iter_mut().find(|o| o.id == n.id) {
                n.adopt(o, same_sounds);
            }
        }
    }

    /// Live notes dropped because the queue was full.
    pub fn live_dropped(&self) -> u64 {
        self.live_dropped
    }

    /// Instrument events dropped because one block held more than the fixed buffer.
    pub fn host_events_dropped(&self) -> u64 {
        self.host_dropped
    }

    /// Routes the live input to the strips of armed, monitored tracks (see [`crate::monitor`]); `num_inputs` = the
    /// capture channels that will be passed to `render_live`. Allocation-free at render time; call after building.
    ///
    /// The strips that play live (a monitored input, the keyboard's instrument) drop the delays that line their routes up with
    /// the longer routes of the graph: a player must hear a live signal as soon as its own inserts and the strips it feeds
    /// allow, not later because some send elsewhere has a long plug-in. The clips of such a track therefore play that much
    /// earlier than the rest while it is armed (as in other DAWs that bypass compensation on monitored tracks).
    pub fn enable_monitoring(&mut self, project: &Project, num_inputs: usize) {
        for (id, tap) in crate::monitor::monitor_taps(project, num_inputs) {
            if let Some(s) = self.strips.iter_mut().find(|s| s.id == id) {
                s.monitor = Some(tap);
            }
        }
        let mut live: Vec<usize> = (0..self.strips.len())
            .filter(|&i| self.strips[i].monitor.is_some())
            .collect();
        live.extend(self.live.iter().map(|s| s.strip));
        for i in live {
            let s = &mut self.strips[i];
            s.main_delay = None;
            for sp in s.sends.iter_mut() {
                sp.delay = None;
            }
        }
    }

    /// Frames a live signal entering the strip of `track_id` needs to reach the output on its main route: its own inserts, then
    /// the inserts (and any compensation delay) of every folder and the master it passes. `None` for an unknown track.
    pub fn live_latency_frames(&self, track_id: i64) -> Option<i64> {
        let mut i = self.strips.iter().position(|s| s.id == track_id)?;
        let mut total = 0i64;
        for _ in 0..=self.strips.len() {
            let s = &self.strips[i];
            total +=
                s.fx.iter()
                    .map(|x| x.proc.latency_frames() as i64)
                    .sum::<i64>();
            total += s.main_delay.as_ref().map_or(0, |d| d.delay() as i64);
            match s.parent_strip.or(self.master) {
                Some(d) if d != i => i = d,
                _ => break,
            }
        }
        Some(total)
    }

    /// Sends the notes and controllers of every MIDI track that has a MIDI output to that output while playing (live bridge
    /// only). `routes` turns the device ids into the small numbers the events carry. Allocates here, never while rendering.
    pub fn attach_midi_out(&mut self, project: &Project, routes: &crate::midi_out::OutRoutes) {
        use crate::midi_out::{OutControl, OutTrack};
        use yamaar_model::control_kind as ck;
        let flat = self.clock.flatten(project);
        let project = flat.as_ref().unwrap_or(project);
        let (bpm, fs) = (project.settings.bpm, self.rate);
        self.midi_out.clear();
        for t in project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Midi && !t.midi_output.is_empty())
        {
            let mut notes: Vec<PlaybackNote> = Vec::new();
            let mut controls: Vec<OutControl> = Vec::new();
            for c in project
                .clips
                .iter()
                .filter(|c| c.track_id == t.id && c.kind == ClipKind::Midi)
            {
                let mut held = c.notes.clone();
                apply_sustain(&mut held, &c.controls, c.length);
                for n in &held {
                    if let Some(pn) = make_playback_note(
                        c.start, c.length, n.start, n.length, n.pitch, n.velocity, bpm, fs,
                    ) {
                        notes.push(pn);
                    }
                }
                let ch = (t.midi_channel.clamp(1, 16) - 1) as u8;
                for e in clip_programs(c, bpm, fs) {
                    controls.push(OutControl {
                        frame: e.frame,
                        status: 0xC0 | e.channel.unwrap_or(ch),
                        d1: e.program,
                        d2: 0,
                    });
                }
                for e in &c.controls {
                    if !e.beat.is_finite() || e.beat < 0.0 || e.beat >= c.length {
                        continue; // only inside the clip
                    }
                    let frame =
                        crate::recorder::session::beats_to_frames(c.start + e.beat, bpm, fs);
                    let v7 = |x: i64| x.clamp(0, 127) as u8;
                    let (status, d1, d2) = match e.kind {
                        ck::PITCH_BEND => {
                            let v = (e.value + 8192).clamp(0, 16383) as u16;
                            (0xE0, (v & 0x7F) as u8, (v >> 7) as u8)
                        }
                        ck::CHANNEL_PRESSURE => (0xD0, v7(e.value), 0),
                        ck::POLY_PRESSURE => (0xA0, v7(e.number), v7(e.value)),
                        _ => (0xB0, v7(e.number), v7(e.value)),
                    };
                    controls.push(OutControl {
                        frame,
                        status: status | ch,
                        d1,
                        d2,
                    });
                }
            }
            self.midi_out.push(OutTrack::new(
                t.id,
                routes.intern(&t.midi_output),
                t.midi_channel,
                notes,
                controls,
            ));
        }
        if !self.midi_out.is_empty() {
            self.out_events = Vec::with_capacity(2048);
            self.out_scratch = Vec::with_capacity(1024);
        }
    }

    /// Hands every message of the block(s) rendered since the last call to `f`, in order. No allocation.
    pub fn drain_midi_out(&mut self, mut f: impl FnMut(crate::midi_out::MidiOutEvent)) {
        for e in self.out_events.drain(..) {
            f(e);
        }
    }

    /// Lets go of every note the MIDI outputs are holding (the transport stopped or a renderer is being replaced); the
    /// messages wait for [`drain_midi_out`](Self::drain_midi_out). No allocation.
    pub fn release_midi_out(&mut self) {
        let mut sink = crate::midi_out::Sink {
            events: &mut self.out_events,
            dropped: &mut self.out_dropped,
        };
        for t in self.midi_out.iter_mut() {
            t.release(&mut sink);
            t.release_plugin(&mut sink);
        }
    }

    /// Messages that did not fit and were dropped (a diagnostic; stays 0 in practice).
    pub fn midi_out_dropped(&self) -> u64 {
        self.out_dropped
    }

    /// Switches the metronome click on when the project's metronome is on (live bridge only; an export never has it).
    pub fn enable_metronome(&mut self, project: &Project) {
        self.metronome = project.settings.metronome_on.then(|| {
            (
                self.rate * 60.0 / project.settings.bpm.max(1.0),
                project.settings.sig_num.max(1),
            )
        });
    }

    /// True when at least one strip hears the live input.
    pub fn has_monitoring(&self) -> bool {
        self.strips.iter().any(|s| s.monitor.is_some())
    }

    /// [`render_chunk`](Self::render_chunk) with the live input mixed into the monitored strips. `input[c][..frames]` =
    /// capture channel c. `play = false` renders only the input (the transport is stopped: no clips, notes or drums).
    /// No allocation.
    pub fn render_live(
        &mut self,
        position: i64,
        frames: usize,
        input: &[&[f32]],
        play: bool,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        self.render_block(position, frames, input, play, out_l, out_r);
    }

    /// The playing block while the renderer an edit replaced (`old`) fades out: this one renders into `out`, `old` into
    /// `old_out` (as many frames as that holds: the rest of the fade). The held keys went to this renderer (see
    /// [`adopt_live`](Self::adopt_live)), so `old` takes what this one played for them, and both take the live input.
    ///
    /// A plug-in that both drive is one running thing and must get every stretch of audio once. The two are therefore
    /// played side by side: where both reach the plug-in, its input is faded from what `old` has for it to what this one
    /// has (`fade`: frames of the fade already played, and its length), it is run once, and both go on with its output.
    /// Where the edit made that impossible (two plug-ins changed places, see [`can_share_with`](Self::can_share_with)), `old`
    /// goes past one without it; the live engine does not come here then. `play = false`: the transport stands still.
    /// No allocation.
    #[allow(clippy::too_many_arguments)]
    pub fn render_live_fading(
        &mut self,
        old: &mut Renderer<'a>,
        position: i64,
        frames: usize,
        (input, old_input): (&[&[f32]], &[&[f32]]),
        fade: (usize, usize),
        play: bool,
        (out_l, out_r): (&mut [f32], &mut [f32]),
        (old_l, old_r): (&mut [f32], &mut [f32]),
    ) {
        let m = frames.min(CHUNK_FRAMES).min(out_l.len()).min(out_r.len());
        let om = m.min(old_l.len()).min(old_r.len());
        let beat = self.begin_block(position, m, input, play, None);
        let old_beat = old.begin_block(position, om, old_input, play, Some(self));
        let new_block = (position, m, play, beat);
        let old_block = (position, om, play, old_beat);
        self.restart_walk();
        old.restart_walk();
        loop {
            let a = self.walk(Some(new_block), old);
            let b = old.walk(Some(old_block), self);
            let mut met = false;
            // both have arrived at the same plug-in: run it once
            for i in 0..self.strips.len() {
                let Some((slot, theirs)) = self.meeting(i, old) else {
                    continue;
                };
                self.run_shared((i, slot), old, theirs, new_block, om, fade);
                met = true;
            }
            if a || b || met {
                continue;
            }
            // neither can go on: `old` passes a plug-in by (or both are done)
            let Some(i) = (0..old.strips.len()).find(|&i| old.waiting_at(i).is_some()) else {
                break;
            };
            old.strips[i].walked += 1;
        }
        self.end_block(position, m, play, out_l, out_r);
        old.end_block(position, om, play, &mut old_l[..om], &mut old_r[..om]);
    }

    /// The slot of strip `i` and the one of `old` where both stand before the same plug-in.
    fn meeting(&self, i: usize, old: &Renderer<'_>) -> Option<(usize, (usize, usize))> {
        let slot = self.waiting_at(i)?;
        let id = hosted_id(&self.strips[i].fx[slot])?;
        let (oi, k) = old.find_hosted(id)?;
        (old.waiting_at(oi) == Some(k)).then_some((slot, (oi, k)))
    }

    /// Whether this renderer and `old` can be played side by side with every plug-in they both drive run once, in its place
    /// in both. They cannot where an edit changed the order of two of them: each would need the other to go first. Renders
    /// nothing and allocates nothing.
    pub fn can_share_with(&mut self, old: &mut Renderer<'a>) -> bool {
        if !self
            .strips
            .iter()
            .any(|s| s.fx.iter().any(|x| hosted_id(x).is_some()))
        {
            return true;
        }
        self.restart_walk();
        old.restart_walk();
        loop {
            let a = self.walk(None, old);
            let b = old.walk(None, self);
            let mut met = false;
            for i in 0..self.strips.len() {
                let Some((_, (oi, _))) = self.meeting(i, old) else {
                    continue;
                };
                self.strips[i].walked += 1;
                old.strips[oi].walked += 1;
                met = true;
            }
            if !(a || b || met) {
                break;
            }
        }
        let done = |r: &Renderer<'_>| r.strips.iter().all(|s| s.finished);
        done(self) && done(old)
    }

    fn restart_walk(&mut self) {
        for s in &mut self.strips {
            s.walked = 0;
            s.finished = false;
        }
    }

    /// The effect slot strip `i` stands before, unfinished, with everything that feeds it done.
    fn waiting_at(&self, i: usize) -> Option<usize> {
        let s = &self.strips[i];
        (!s.finished && s.walked < s.fx.len() && self.fed(i)).then_some(s.walked)
    }

    /// Whether strip `i` may go on: every strip before it in the play order that it exchanges audio (or a side-chain key)
    /// with is finished. Going by the play order alone, there is no loop to wait in, and everything lands where it would with
    /// one strip after the other.
    fn fed(&self, i: usize) -> bool {
        let linked = |from: usize, to: usize| {
            let a = &self.strips[from];
            (Some(from) != self.master && a.parent_strip.or(self.master) == Some(to))
                || a.sends.iter().any(|s| s.target == to)
                || self.strips[to].fx.iter().any(|x| x.key == Some(from))
        };
        self.order
            .iter()
            .take_while(|&&j| j != i)
            .all(|&j| self.strips[j].finished || !(linked(j, i) || linked(i, j)))
    }

    /// The live, not bypassed slot of a hosted plug-in by its instance.
    fn find_hosted(&self, id: usize) -> Option<(usize, usize)> {
        self.strips.iter().enumerate().find_map(|(i, s)| {
            let k = s.fx.iter().position(|x| hosted_id(x) == Some(id))?;
            Some((i, k))
        })
    }

    /// Plays every strip as far as it can go without a plug-in that `other` drives too and has not passed yet. True when
    /// something was done.
    fn walk(&mut self, block: Option<Block>, other: &Renderer<'_>) -> bool {
        let mut any = false;
        for oi in 0..self.order.len() {
            let i = self.order[oi];
            if self.strips[i].finished || !self.fed(i) {
                continue;
            }
            loop {
                let k = self.strips[i].walked;
                if k == self.strips[i].fx.len() {
                    if let Some(block) = block {
                        self.finish_strip(i, block);
                    }
                    self.strips[i].finished = true;
                    any = true;
                    break;
                }
                let shared = hosted_id(&self.strips[i].fx[k])
                    .and_then(|id| other.find_hosted(id))
                    .is_some_and(|(j, n)| !other.strips[j].finished && other.strips[j].walked <= n);
                if shared {
                    break;
                }
                if let Some(block) = block {
                    self.run_slot(i, k, block);
                }
                self.strips[i].walked += 1;
                any = true;
            }
        }
        any
    }

    /// Runs the plug-in that stands in slot `at` here and in slot `theirs` of `old`, once.
    fn run_shared(
        &mut self,
        at: (usize, usize),
        old: &mut Renderer<'a>,
        theirs: (usize, usize),
        block: Block,
        om: usize,
        (done, len): (usize, usize),
    ) {
        let m = block.1;
        let share = |k: usize| 1.0 - ((done + k + 1) as f32 / len.max(1) as f32).min(1.0);
        // towards `old`'s signal by its share of the fade
        let mix = |new: &mut [f32], was: &[f32]| {
            for (k, (x, y)) in new.iter_mut().zip(was).enumerate() {
                *x += (y - *x) * share(k);
            }
        };
        let (i, slot) = at;
        let (oi, ok) = theirs;
        {
            let (new, was) = (&mut self.strips[i], &old.strips[oi]);
            mix(&mut new.l[..om], &was.l[..om]);
            mix(&mut new.r[..om], &was.r[..om]);
        }
        // the side-chain key is faded the same way (taken before `run_slot` reads it)
        self.fade_key = false;
        let (key, was_key) = (self.strips[i].fx[slot].key, old.strips[oi].fx[ok].key);
        if key.is_some() || was_key.is_some() {
            let delayed = self.strips[i].fx[slot].key_delay.is_some() && key.is_some();
            if delayed {
                self.delay_key(i, slot, m);
            }
            let was_delayed = old.strips[oi].fx[ok].key_delay.is_some() && was_key.is_some();
            if was_delayed {
                old.delay_key(oi, ok, om);
            }
            let (a, b) = (&mut self.key_fade.0[..m], &mut self.key_fade.1[..m]);
            match key {
                Some(_) if delayed => {
                    let x = &self.strips[i].fx[slot].key_buf;
                    a.copy_from_slice(&x.0[..m]);
                    b.copy_from_slice(&x.1[..m]);
                }
                Some(k) => {
                    a.copy_from_slice(&self.keys[k].0[..m]);
                    b.copy_from_slice(&self.keys[k].1[..m]);
                }
                None => {
                    a.fill(0.0);
                    b.fill(0.0);
                }
            }
            let was = match was_key {
                Some(_) if was_delayed => Some(&old.strips[oi].fx[ok].key_buf),
                Some(k) => Some(&old.keys[k]),
                None => None,
            };
            match was {
                Some(x) => {
                    mix(&mut a[..om], &x.0[..om]);
                    mix(&mut b[..om], &x.1[..om]);
                }
                None => {
                    for (k, (x, y)) in a[..om].iter_mut().zip(&mut b[..om]).enumerate() {
                        *x *= 1.0 - share(k);
                        *y *= 1.0 - share(k);
                    }
                }
            }
            self.fade_key = true;
        }
        self.run_slot(i, slot, block);
        self.fade_key = false;
        let (new, was) = (&self.strips[i], &mut old.strips[oi]);
        was.l[..om].copy_from_slice(&new.l[..om]);
        was.r[..om].copy_from_slice(&new.r[..om]);
        let expect = new.fx[slot].expect;
        was.fx[ok].expect = expect;
        was.walked += 1;
        self.strips[i].walked += 1;
    }

    fn delay_key(&mut self, i: usize, slot: usize, m: usize) {
        let slot = &mut self.strips[i].fx[slot];
        if let (Some(dl), Some(k)) = (slot.key_delay.as_mut(), slot.key) {
            slot.key_buf.0[..m].copy_from_slice(&self.keys[k].0[..m]);
            slot.key_buf.1[..m].copy_from_slice(&self.keys[k].1[..m]);
            dl.process(&mut slot.key_buf.0[..m], &mut slot.key_buf.1[..m]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_block(
        &mut self,
        position: i64,
        frames: usize,
        input: &[&[f32]],
        play: bool,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let m = frames.min(CHUNK_FRAMES).min(out_l.len()).min(out_r.len());
        if !play {
            self.ring_out = (self.ring_out - m as i64).max(0);
        }
        let beat = self.begin_block(position, m, input, play, None);
        let block = (position, m, play, beat);
        // 2. strips in dependency order
        for oi in 0..self.order.len() {
            let i = self.order[oi];
            for slot in 0..self.strips[i].fx.len() {
                self.run_slot(i, slot, block);
            }
            self.finish_strip(i, block);
        }
        self.end_block(position, m, play, out_l, out_r);
    }

    /// What comes before the strips' effects: the clips, notes and live input of the block.
    fn begin_block(
        &mut self,
        position: i64,
        m: usize,
        input: &[&[f32]],
        play: bool,
        successor: Option<&Renderer<'_>>,
    ) -> Option<f64> {
        if !self.midi_out.is_empty() {
            if play {
                let mut sink = crate::midi_out::Sink {
                    events: &mut self.out_events,
                    dropped: &mut self.out_dropped,
                };
                for t in self.midi_out.iter_mut() {
                    t.collect(
                        position,
                        m,
                        self.hard_stop,
                        &mut self.out_scratch,
                        &mut sink,
                    );
                }
            } else {
                // stopped: the clips' notes end; what a plug-in plays from the live keyboard goes on until `release_midi_out`
                let mut sink = crate::midi_out::Sink {
                    events: &mut self.out_events,
                    dropped: &mut self.out_dropped,
                };
                for t in self.midi_out.iter_mut() {
                    t.release(&mut sink);
                }
            }
        }
        let beat = self.clock.changes().then(|| {
            let beat = self.clock.beat(position as f64 / self.rate);
            self.ctx.bpm = self.clock.bpm_at(beat + 1e-9);
            beat
        });
        for s in self.strips.iter_mut() {
            s.l[..m].fill(0.0);
            s.r[..m].fill(0.0);
        }
        // 1. clips
        for si in 0..self.strips.len() {
            if !play {
                break;
            }
            let strip = &mut self.strips[si];
            let lp = self.loop_range;
            for c in &strip.clips {
                let (c0, c1) = (
                    c.start_frame.max(position),
                    (c.start_frame + c.frames).min(position + m as i64),
                );
                if let Some(k) = c.stream {
                    // a clip streamed from disk: one paired block per clip per call (see `disk_stream`)
                    let st = &mut self.streams[k];
                    let total = st.total_frames() as i64;
                    // frames of this block with a valid source index: sp = f - start + offset must lie in [0, total)
                    let origin = c.start_frame - c.source_offset_frames;
                    let (lo, hi) = (c0.max(origin), c1.min(origin + total));
                    if c1 <= c0 || hi <= lo {
                        st.park(stream_idle_target(c, position, total, lp));
                        continue;
                    }
                    let (o, n) = ((lo - position) as usize, (hi - lo) as usize);
                    let (l, r) = (&mut strip.l[o..o + n], &mut strip.r[o..o + n]);
                    if c.fades == (0, 0) {
                        st.mix_block((lo - origin) as usize, l, r);
                    } else {
                        st.mix_with((lo - origin) as usize, l, r, |i| c.gain(lo + i as i64));
                    }
                    continue;
                }
                let src: &AudioBuffer = &self.sources[c.source];
                if c1 <= c0 {
                    continue;
                }
                let total = src.frames() as i64;
                for f in c0..c1 {
                    let sp = f - c.start_frame + c.source_offset_frames;
                    if sp < 0 || sp >= total {
                        continue;
                    }
                    let o = (f - position) as usize;
                    let g = match c.fades {
                        (0, 0) => 1.0,
                        _ => c.gain(f),
                    };
                    strip.l[o] += src.channels[0][sp as usize] * g;
                    strip.r[o] += src.channels[src.channels.len().min(2) - 1][sp as usize] * g;
                }
            }
        }
        // 1a. transport stopped: point every streamed clip at the playhead (or its start) so playing resumes without an underrun
        if !play {
            self.park_streams(position);
        }
        // 1b. MIDI notes (built-in note renderer)
        for si in 0..self.strips.len() {
            if !play {
                break;
            }
            let strip = &mut self.strips[si];
            if strip.hosted_instr {
                continue; // a hosted instrument plays these notes (or the track is silent): no built-in substitute
            }
            if let Some(nb) = strip.nebula.as_mut() {
                nb.render(position, &mut strip.l[..m], &mut strip.r[..m]);
            }
            for n in &strip.notes {
                if n.start_frame >= position + m as i64 {
                    break;
                }
                if n.end_frame <= position {
                    continue;
                }
                render_note(
                    n,
                    self.rate,
                    position,
                    m,
                    self.hard_stop,
                    &mut strip.l[..m],
                    &mut strip.r[..m],
                );
            }
            apply_synth_level(
                &strip.synth_level,
                position,
                &mut strip.l[..m],
                &mut strip.r[..m],
            );
        }
        // 1c. Channel Rack drum hits
        for si in 0..self.strips.len() {
            if !play {
                break;
            }
            let strip = &mut self.strips[si];
            for h in &strip.rack {
                if h.frame >= position + m as i64 {
                    break;
                }
                let Some(voice) = self.drums.get(h.drum) else {
                    continue;
                };
                let (c0, c1) = (
                    h.frame.max(position),
                    (h.frame + voice.len() as i64).min(position + m as i64),
                );
                for f in c0..c1 {
                    let v = voice[(f - h.frame) as usize];
                    let o = (f - position) as usize;
                    strip.l[o] += v * h.gl;
                    strip.r[o] += v * h.gr;
                }
            }
        }
        // 1c2. Rack Channel sample hits (ADR-0016). Same shape as the drum loop above: the voice (`self.samples[h.idx]`)
        // is fully decoded, rate-converted PCM already resident in memory (built off the real-time thread in
        // `offline::build`), so this is allocation-free, lock-free and does no I/O, exactly like a drum hit. `start`/
        // `length` crop which part of the voice plays; `length == 0` means "play to the end of the voice" (ADR-0016
        // §2's "default: whole sample"). A mono voice feeds both outputs through `gl`/`gr`, like a drum; a stereo
        // voice's own left/right channels are each weighted by `gl`/`gr` instead of being summed to mono first, so a
        // centre-panned stereo sample keeps its own image rather than being folded down.
        for si in 0..self.strips.len() {
            if !play {
                break;
            }
            let strip = &mut self.strips[si];
            for h in &strip.samples {
                if h.frame >= position + m as i64 {
                    break;
                }
                let Some(voice) = self.samples.get(h.idx) else {
                    continue;
                };
                let Some(left) = voice.channels.first() else {
                    continue;
                };
                let right = voice.channels.get(1).unwrap_or(left);
                let avail = left.len() as i64;
                let start = h.start.clamp(0, avail);
                let end = if h.length > 0 {
                    (start + h.length).min(avail)
                } else {
                    avail
                };
                if end <= start {
                    continue;
                }
                let voice_len = end - start;
                let (c0, c1) = (
                    h.frame.max(position),
                    (h.frame + voice_len).min(position + m as i64),
                );
                for f in c0..c1 {
                    let vi = (start + (f - h.frame)) as usize;
                    let o = (f - position) as usize;
                    strip.l[o] += left[vi] * h.gl;
                    strip.r[o] += right.get(vi).copied().unwrap_or(0.0) * h.gr;
                }
            }
        }
        // 1d. live input of the monitored strips (before their inserts)
        for strip in self.strips.iter_mut() {
            let Some(tap) = strip.monitor else {
                continue;
            };
            let (Some(l), Some(r)) = (input.get(tap.left), input.get(tap.right_channel())) else {
                continue;
            };
            let n = m.min(l.len()).min(r.len());
            for k in 0..n {
                strip.l[k] += l[k];
                strip.r[k] += r[k];
            }
        }
        // 1e. what live notes play, except hosted instruments (they play in their slot below)
        let at = (position, self.live_now, self.rate);
        for v in self.live.iter_mut() {
            let s = &mut self.strips[v.strip];
            v.render(at, &mut s.l[..m], &mut s.r[..m]);
        }
        for n in successor.map_or(&[][..], |s| &s.live[..]) {
            if let Some(o) = self.live.iter().find(|o| o.id == n.id) {
                let s = &mut self.strips[o.strip];
                live_voice::mix_into(&n.dry, &mut s.l[..m], &mut s.r[..m]);
            }
        }
        self.live_now += m as i64;
        beat
    }

    /// Runs one effect slot of strip `i`.
    /// Runs the plug-ins that ring out at slot `at` of strip `i`: effects before the slot's own, instruments after it.
    fn run_retiring(&mut self, i: usize, at: usize, instruments: bool, block: Block) {
        let (position, m, play, beat) = block;
        let (bpm, rate) = (self.ctx.bpm, self.rate);
        let strip = &mut self.strips[i];
        for unit in strip.retiring.iter_mut() {
            if unit.at == at && unit.slot.instrument == instruments {
                let signal = (&mut strip.l[..m], &mut strip.r[..m]);
                unit.run((position, play, bpm, beat), rate, signal);
            }
        }
    }

    fn run_slot(&mut self, i: usize, slot_i: usize, block: Block) {
        self.run_retiring(i, slot_i, false, block);
        self.run_chain_slot(i, slot_i, block);
        self.run_retiring(i, slot_i, true, block);
    }

    fn run_chain_slot(&mut self, i: usize, slot_i: usize, (position, m, play, beat): Block) {
        // (while two renderers share the plug-in, `run_shared` has taken the key already)
        if !self.fade_key {
            self.delay_key(i, slot_i, m);
        }
        let strip = &mut self.strips[i];
        let (l, r) = (&mut strip.l[..m], &mut strip.r[..m]);
        let slot = &mut strip.fx[slot_i];
        // a delayed key lives in the slot's own buffer (the hosted path reads it from there)
        let own_key = !self.fade_key && slot.key_delay.is_some() && slot.key.is_some();
        let shared_key = match (&slot.key_delay, slot.key) {
            // (two renderers that drive one plug-in: the key faded from the one to the other)
            _ if self.fade_key => Some((&self.key_fade.0[..m], &self.key_fade.1[..m])),
            (None, Some(k)) => Some((&self.keys[k].0[..m], &self.keys[k].1[..m])),
            _ => None,
        };
        slot.peak_in = slot.peak_in.max(peak_of(l, r));
        if matches!(slot.proc, Proc::Hosted(_)) {
            let live = self.live.iter_mut().find_map(|s| match &mut s.plays {
                Plays::Hosted {
                    slot,
                    waiting,
                    held,
                    moved,
                } if (s.strip, *slot) == (i, slot_i) => Some(LiveKeyboard {
                    waiting,
                    held,
                    moved: *moved,
                }),
                _ => None,
            });
            host_slot(
                slot,
                &strip.notes,
                &strip.programs,
                live,
                &mut self.host_dropped,
                position,
                play,
                (self.ctx.bpm, beat, self.rate),
                (shared_key, own_key),
                l,
                r,
            );
            if slot.instrument && !self.midi_out.is_empty() {
                if let Proc::Hosted(h) = &slot.proc {
                    let out = h.midi_out();
                    if !out.is_empty() {
                        if let Some(t) = self.midi_out.iter_mut().find(|t| t.track_id == strip.id) {
                            let mut sink = crate::midi_out::Sink {
                                events: &mut self.out_events,
                                dropped: &mut self.out_dropped,
                            };
                            t.plugin_events(out, &mut sink);
                        }
                    }
                }
            }
            slot.peak_out = slot.peak_out.max(peak_of(l, r));
            return;
        }
        let key = if own_key {
            Some((&slot.key_buf.0[..m], &slot.key_buf.1[..m]))
        } else {
            shared_key
        };
        let Proc::Builtin(fx) = &mut slot.proc else {
            return;
        };
        if let Some(trail) = slot.trail.as_mut() {
            glide_params(&mut slot.params, &slot.target, &slot.glides, m, self.rate);
            trail.process(fx.as_mut(), &slot.params, &self.ctx, self.rate, (l, r));
            slot.peak_out = slot.peak_out.max(peak_of(l, r));
            return;
        }
        if slot.lanes.is_empty() && slot.params == slot.target {
            fx.process(l, r, &slot.params, &self.ctx, key);
        } else {
            // automation lanes and gliding parameters (P2) are updated every FX_PIECE frames
            let mut done = 0;
            while done < m {
                let n = FX_PIECE.min(m - done);
                for (idx, c) in &slot.lanes {
                    let v = c.evaluate(position + done as i64).clamp(0.0, 1.0);
                    slot.params[*idx] = v;
                    if let Some(t) = slot.target.get_mut(*idx) {
                        *t = v; // an automated parameter follows its lane, it does not glide
                    }
                }
                glide_params(&mut slot.params, &slot.target, &slot.glides, n, self.rate);
                let kp = key.map(|(kl, kr)| (&kl[done..done + n], &kr[done..done + n]));
                fx.process(
                    &mut l[done..done + n],
                    &mut r[done..done + n],
                    &slot.params,
                    &self.ctx,
                    kp,
                );
                done += n;
            }
        }
        slot.peak_out = slot.peak_out.max(peak_of(l, r));
        slot.gain_reduction = slot.gain_reduction.max(fx.take_gain_reduction_db());
    }

    /// What comes after the effects: the key tap, sends, fader, meters and the route onwards.
    fn finish_strip(&mut self, i: usize, block: Block) {
        let (position, m, _, _) = block;
        let end = self.strips[i].fx.len();
        self.run_retiring(i, end, false, block);
        self.run_retiring(i, end, true, block);
        if !self.keys[i].0.is_empty() {
            // key source: its signal after its inserts, before its fader
            self.keys[i].0[..m].copy_from_slice(&self.strips[i].l[..m]);
            self.keys[i].1[..m].copy_from_slice(&self.strips[i].r[..m]);
        }
        let is_master = Some(i) == self.master;
        let g = self.strips[i].gains;
        // pre-fader sends
        self.tap_sends(i, m, true, position);
        {
            let strip = &mut self.strips[i];
            if strip.vol_curve.is_some() || strip.pan_curve.is_some() {
                strip_targets(
                    strip.vol_curve.as_ref(),
                    strip.pan_curve.as_ref(),
                    strip.factor,
                    strip.static_volume,
                    strip.static_pan,
                    position,
                    m,
                    &mut self.gl[..m],
                    &mut self.gr[..m],
                );
                if let Some((a, b)) = strip.ramp_from.take() {
                    ramp_into(&mut self.gl[..m], a);
                    ramp_into(&mut self.gr[..m], b);
                }
                for k in 0..m {
                    strip.l[k] *= self.gl[k];
                    strip.r[k] *= self.gr[k];
                }
                strip.last_gain = (self.gl[m.saturating_sub(1)], self.gr[m.saturating_sub(1)]);
            } else {
                if let Some((a, b)) = strip.ramp_from.take() {
                    self.gl[..m].fill(g.left);
                    self.gr[..m].fill(g.right);
                    ramp_into(&mut self.gl[..m], a);
                    ramp_into(&mut self.gr[..m], b);
                    for k in 0..m {
                        strip.l[k] *= self.gl[k];
                        strip.r[k] *= self.gr[k];
                    }
                } else {
                    for k in 0..m {
                        strip.l[k] *= g.left;
                        strip.r[k] *= g.right;
                    }
                }
                strip.last_gain = (g.left, g.right);
            }
        }
        {
            // live meter: post-fader level of this strip (folders include their children)
            let strip = &mut self.strips[i];
            for k in 0..m {
                strip.peak.0 = strip.peak.0.max(strip.l[k].abs());
                strip.peak.1 = strip.peak.1.max(strip.r[k].abs());
            }
        }
        self.tap_sends(i, m, false, position);
        if is_master {
            return;
        }
        // route to parent folder or master
        let dest = self.strips[i].parent_strip.or(self.master);
        match dest {
            Some(d) if d != i => {
                let (a, b) = if i < d {
                    let (x, y) = self.strips.split_at_mut(d);
                    (&mut x[i], &mut y[0])
                } else {
                    let (x, y) = self.strips.split_at_mut(i);
                    (&mut y[0], &mut x[d])
                };
                if let Some(dl) = a.main_delay.as_mut() {
                    dl.process(&mut a.l[..m], &mut a.r[..m]);
                }
                for k in 0..m {
                    b.l[k] += a.l[k];
                    b.r[k] += a.r[k];
                }
            }
            _ => {
                // no master: mix straight to the output
                for k in 0..m {
                    self.out_l[k] += self.strips[i].l[k];
                    self.out_r[k] += self.strips[i].r[k];
                }
            }
        }
    }

    fn end_block(
        &mut self,
        position: i64,
        m: usize,
        play: bool,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        match self.master {
            Some(mi) => {
                out_l[..m].copy_from_slice(&self.strips[mi].l[..m]);
                out_r[..m].copy_from_slice(&self.strips[mi].r[..m]);
            }
            None => {
                out_l[..m].copy_from_slice(&self.out_l[..m]);
                out_r[..m].copy_from_slice(&self.out_r[..m]);
                self.out_l[..m].fill(0.0);
                self.out_r[..m].fill(0.0);
            }
        }
        // the metronome: after the master fader, at its own fixed level; not while only the live input is rendered
        if let (true, Some((_, bar)), true) = (play, self.metronome, self.clock.changes()) {
            crate::metronome::add_clicks(
                &self.clock,
                position,
                bar,
                self.rate,
                (&mut out_l[..m], &mut out_r[..m]),
            );
        } else if let (true, Some((fpb, bar))) = (play, self.metronome) {
            for k in 0..m {
                let v =
                    crate::metronome::metronome_sample(position + k as i64, fpb, bar, self.rate);
                out_l[k] += v;
                out_r[k] += v;
            }
        }
    }
}

/// Whether a plug-in that was given `old` up to the frame `at` holds what `new` would have given it: the same keys sounding
/// and the same program. Allocation-free.
fn sounds_alike(
    old: (&[PlaybackNote], &[ProgPoint]),
    new: (&[PlaybackNote], &[ProgPoint]),
    at: i64,
) -> bool {
    let sounding = |notes: &[PlaybackNote]| {
        let mut keys = [0u16; 128];
        for n in notes.iter().take_while(|n| n.start_frame < at) {
            if n.end_frame > at {
                let key = &mut keys[n.pitch.clamp(0, 127) as usize];
                *key = key.saturating_add(1);
            }
        }
        keys
    };
    let program = |p: &[ProgPoint]| {
        let i = p.partition_point(|p| p.frame < at);
        p[..i].last().map(|p| (p.channel, p.program))
    };
    program(old.1) == program(new.1) && sounding(old.0) == sounding(new.0)
}

/// A block being rendered: its position, length, whether the song plays, and the beat at its start.
type Block = (i64, usize, bool, Option<f64>);

/// The running plug-in behind a slot that runs it (not bypassed), when it has a name that other renderers know it by.
fn hosted_id(x: &FxSlot) -> Option<usize> {
    match &x.proc {
        Proc::Hosted(h) if !x.bypassed => Some(h.instance_id()).filter(|id| *id != 0),
        Proc::Hosted(_) => None,
        // a built-in effect that goes on in the other renderer
        Proc::Builtin(_) => Some(x.share).filter(|id| *id != 0),
    }
}

/// The running plug-in instrument behind a slot, when it has a name that other renderers know it by.
fn instrument_id(x: &FxSlot) -> Option<usize> {
    match &x.proc {
        Proc::Hosted(h) if x.instrument => Some(h.instance_id()).filter(|id| *id != 0),
        _ => None,
    }
}

/// Whether two slots at the same place of a chain, with only such slots before them, run the same built-in effect with
/// the same settings, so that one run serves both.
fn same_in_front(a: &FxSlot, b: &FxSlot) -> bool {
    let (Proc::Builtin(f), Proc::Builtin(_)) = (&a.proc, &b.proc) else {
        return false;
    };
    a.effect_id == b.effect_id
        && a.state_key == b.state_key
        && b.share == 0
        && !a.bypassed
        && !b.bypassed
        && f.latency_frames() == 0
        && a.key.is_none()
        && b.key.is_none()
        && a.lanes.is_empty()
        && b.lanes.is_empty()
        && a.target == b.target
}
