//! `EngineBridge`: builds the audio engine from the project in the background and drives the live session.

use super::*;

impl EngineBridge {
    /// The sample rate the engine runs at.
    pub fn rate(&self) -> u32 {
        self.rate
    }
}

/// See [`Renderer::chains`].
pub(super) type Chains = Vec<(i64, Vec<(i64, bool)>)>;

/// The hosted effects of the chains where a change of order between `was` and `now` puts a hosted effect elsewhere among
/// the effects both have.
fn reordered_plugins(was: &Chains, now: &Chains) -> Vec<(i64, i64)> {
    let mut keys = Vec::new();
    for (strip, chain) in now {
        let Some((_, old)) = was.iter().find(|(s, _)| s == strip) else {
            continue;
        };
        let both: Vec<(i64, bool)> = chain.iter().filter(|x| old.contains(x)).copied().collect();
        let before: Vec<(i64, bool)> = old.iter().filter(|x| chain.contains(x)).copied().collect();
        // (two built-in effects changing places around a plug-in that stays put leaves it where it is)
        let moved = both.iter().enumerate().any(|(i, x)| {
            let j = before.iter().position(|y| y == x).unwrap_or(i);
            x.1 && (i != j || before[..j].iter().any(|y| !both[..i].contains(y)))
        });
        if moved {
            keys.extend(chain.iter().filter(|x| x.1).map(|x| (*strip, x.0)));
        }
    }
    keys
}

pub struct EngineBridge {
    pub(super) session: LiveSession,
    pub(super) srcs: StreamingSources,
    pub(super) rate: u32,
    /// The tempos of the song.
    pub(super) clock: Clock,
    /// Capture channels the live input is monitored from (0 = no capture is open, nothing is monitored).
    pub(super) monitor_inputs: usize,
    /// Output device ids of the tracks that send their notes to a MIDI output (shared by every renderer this bridge builds).
    pub(super) routes: yamaar_engine::midi_out::OutRoutes,
    /// Fatal stream error seen by `poll`, until `take_error`.
    pub(super) error: Option<String>,
    /// The shared hosted-plug-in registry (None while no project in this process has used a hosted plug-in).
    pub(super) plugins: Option<std::sync::Arc<yamaar_plugin_engine::PluginRegistry>>,
    /// A plug-in changed its latency: the shell should call `update_project` so delay compensation is recomputed.
    pub(super) plugin_rebuild: bool,
    /// What the plug-in registry reported since the last [`EngineBridge::take_plugin_notes`]: `(is an error, text)`.
    pub(super) plugin_notes: Vec<(bool, String)>,
    /// PAT mode: the pattern that plays instead of the song (None = SONG mode, the project plays).
    pub(super) pattern: Option<i64>,
    /// Pattern length in beats the transport loop currently covers while `pattern` is set.
    pub(super) pattern_beats: f64,
    /// The song's loop (on, start beats, end beats) as last requested; restored when PAT mode is left.
    pub(super) song_loop: (bool, f64, f64),
    /// The song position (beats) when PAT mode was entered; the song continues from there afterwards.
    pub(super) song_beats: f64,
    /// Frame to seek to once the transport has stopped after leaving PAT mode.
    pub(super) restore_seek: Option<i64>,
    /// Builder thread for renderers (spawned on the first `request_update`).
    pub(super) builder: Option<Builder>,
    /// Number of the newest requested build; older results are dropped.
    pub(super) build_seq: u64,
    /// The number of the build the builder thread still owes (0 = none: nothing was asked for, or it was overtaken).
    pub(super) asked_seq: u64,
    /// A built renderer waiting for its streams to fill before it is handed to the audio thread.
    pub(super) ready: Option<(Renderer<'static>, std::time::Instant)>,
    /// `lane_fingerprint` of the renderer last handed to the audio thread (P2 parameter lane: values of a project with the
    /// same one go to that renderer directly).
    pub(super) submitted_lane: Option<u64>,
    /// The number of the renderer last handed to the audio side.
    pub(super) submitted_renderer: u64,
    /// The effect chains of that renderer, and whether a later one changed their order since it was last asked.
    pub(super) submitted_chains: Chains,
    pub(super) reordered: bool,
    /// The hosted effects of the chains of the last change of order.
    moved: Vec<(i64, i64)>,
    /// The delays and reverbs taken out of the project whose tails the next renderers still carry.
    pub(super) trails: yamaar_engine::Trails,
    /// The Beat Station channel the live keyboard plays (ADR-0024).
    pub(super) live_channel: Option<i64>,
}

pub(super) struct BuildJob {
    pub(super) seq: u64,
    pub(super) project: Project,
    pub(super) srcs: StreamingSources,
    pub(super) rs: RenderSettings,
    pub(super) monitor_inputs: usize,
    pub(super) routes: yamaar_engine::midi_out::OutRoutes,
    pub(super) ghosts: Vec<yamaar_engine::Ghost>,
}

/// The thread that builds renderers. Dropping it closes the job channel and the thread ends.
pub(super) struct Builder {
    pub(super) jobs: std::sync::mpsc::Sender<BuildJob>,
    pub(super) done: std::sync::mpsc::Receiver<(u64, Renderer<'static>)>,
    pub(super) sent: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Builder {
    pub(super) fn spawn() -> Builder {
        let (jobs, rx) = std::sync::mpsc::channel::<BuildJob>();
        let (tx, done) = std::sync::mpsc::channel();
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let sent2 = sent.clone();
        let _ = std::thread::Builder::new()
            .name("yamaar-renderer-builder".into())
            .spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    // only the newest request is built
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    let p = &job.project;
                    let mut r = Renderer::new_shared(p, &job.srcs, &job.rs);
                    r.add_trails(&job.ghosts);
                    r.enable_monitoring(p, job.monitor_inputs);
                    r.enable_metronome(p);
                    r.attach_midi_out(p, &job.routes);
                    if tx.send((job.seq, r)).is_err() {
                        break;
                    }
                    // stored after the send, so "built" always means the result can be received
                    sent2.store(job.seq, std::sync::atomic::Ordering::SeqCst);
                }
            });
        Builder { jobs, done, sent }
    }
    pub(super) fn sent_seq(&self) -> u64 {
        self.sent.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl EngineBridge {
    /// `device`: back-end device id (None = the system default; `YAMAAR_AUDIO_DEVICE` overrides it).
    pub fn open(
        p: &Project,
        project_dir: &Path,
        rate: u32,
        device: Option<&str>,
    ) -> Result<EngineBridge, String> {
        let env = std::env::var("YAMAAR_AUDIO_DEVICE").ok();
        let device = env.as_deref().or(device);
        let backend = default_backend().map_err(|e| e.to_string())?;
        Self::open_with(backend.as_ref(), p, project_dir, rate, 512, device)
    }

    /// Like `open` on a given back-end, with an explicit buffer size (frames per period) and no environment override: the device layer
    /// (`DeviceHost`) has already decided the device, rate and buffer.
    pub fn open_with(
        backend: &dyn yamaar_audio_io::AudioBackend,
        p: &Project,
        project_dir: &Path,
        rate: u32,
        period_frames: u32,
        device: Option<&str>,
    ) -> Result<EngineBridge, String> {
        let (srcs, _rep) = crate::assets::load_assets_live(p, project_dir, None);
        let plugins = crate::plugins::for_project(p);
        let rs = RenderSettings {
            sample_rate: rate,
            tail_seconds: 2.0,
            ..Default::default()
        };
        let mut renderer = match &plugins {
            Some(reg) => reg.live_renderer(p, &srcs, &rs),
            None => Renderer::new_shared(p, &srcs, &rs),
        };
        renderer.enable_metronome(p);
        let routes = yamaar_engine::midi_out::OutRoutes::new();
        renderer.attach_midi_out(p, &routes);
        let submitted_lane = Some(renderer.lane_fingerprint());
        let submitted_chains = renderer.chains();
        let mut trails = yamaar_engine::Trails::default();
        trails.follow(p);
        let cfg = StreamConfig {
            sample_rate: rate,
            channels: 2,
            period_frames,
        };
        let mut session =
            LiveSession::open(backend, device, cfg, Some(renderer)).map_err(|e| e.to_string())?;
        session.start().map_err(|e| e.to_string())?;
        Ok(EngineBridge {
            session,
            srcs,
            rate,
            clock: Clock::of(p),
            monitor_inputs: 0,
            routes,
            error: None,
            plugins,
            plugin_rebuild: false,
            plugin_notes: Vec::new(),
            pattern: None,
            pattern_beats: 4.0,
            song_loop: (false, 0.0, 0.0),
            song_beats: 0.0,
            restore_seek: None,
            builder: None,
            build_seq: 0,
            asked_seq: 0,
            ready: None,
            submitted_lane,
            submitted_renderer: 0,
            submitted_chains,
            reordered: false,
            moved: Vec::new(),
            trails,
            live_channel: None,
        })
    }

    /// The project's tempo or its tempo changes were edited: the playhead stays on the same beat (its frame moves) and so does the
    /// loop range; the renderer built next from the project uses the new tempos.
    pub fn set_clock(&mut self, clock: Clock) {
        if clock == self.clock {
            return;
        }
        let t = self.session.control.transport.clone();
        let beats = self.beats(t.rendered_position());
        self.clock = clock;
        t.send(Command::Seek(self.frames(beats)));
        if self.pattern.is_none() {
            let (_, s, e) = self.song_loop;
            t.send(Command::LoopStart(self.frames(s)));
            t.send(Command::LoopEnd(self.frames(e)));
        }
    }

    /// The project the renderer is built from: in PAT mode the audition project, with the loop length kept in step, and every
    /// audio file added since the last build opened.
    pub(super) fn project_to_build(&mut self, p: &Project) -> Project {
        // PAT mode: the renderer plays the selected pattern only (see `yamaar_engine::rack::audition_project`)
        let p = match self.pattern {
            Some(id) => {
                let audition = yamaar_engine::rack::audition_project(p, id);
                let beats = yamaar_engine::rack::pattern_beats(p, id);
                if (beats - self.pattern_beats).abs() > 1e-9 {
                    self.pattern_beats = beats;
                    let end = self.frames(beats);
                    self.session.control.transport.send(Command::LoopEnd(end));
                }
                audition
            }
            None => p.clone(),
        };
        // audio files added since the last build (dropped from the Browser) are decoded now
        let sample_assets = yamaar_model::assets::sample_channel_assets(&p);
        for a in &p.assets {
            if !self.srcs.contains(&a.id)
                && (p.clips.iter().any(|c| c.asset_id == a.id) || sample_assets.contains(&a.id))
            {
                match crate::assets::open_live(std::path::Path::new(&a.path)) {
                    Ok(crate::assets::LiveAsset::Memory(buf)) => self.srcs.insert(&a.id, buf),
                    Ok(crate::assets::LiveAsset::Stream(asset)) => {
                        self.srcs.insert_stream(&a.id, asset)
                    }
                    Err(_) => {}
                }
            }
        }
        if self.plugins.is_none() {
            self.plugins = crate::plugins::for_project(&p);
        }
        p
    }

    pub(super) fn render_settings(&self) -> RenderSettings {
        RenderSettings {
            sample_rate: self.rate,
            tail_seconds: 2.0,
            live_channel: self.live_channel,
            ..Default::default()
        }
    }

    /// Chooses the Beat Station channel the live keyboard plays while no MIDI track listens. Playback goes on.
    pub fn set_live_channel(&mut self, channel: Option<i64>, p: &Project) {
        if self.live_channel != channel {
            self.live_channel = channel;
            self.submitted_lane = None; // the project is the same, the renderer is not
            self.request_update(p);
        }
    }

    /// Hands a built renderer to the audio thread: streams are told the loop and parked at the playhead.
    pub(super) fn hand_over(&mut self, r: &mut Renderer) {
        r.set_loop(self.loop_range());
        r.park_streams(self.session.control.transport.rendered_position());
    }

    /// Rebuilds the renderer from the edited project and hands it to the audio thread (playback continues). Builds on the
    /// calling thread and waits (250 ms at most) for streamed clips; the GUI uses [`EngineBridge::request_update`] instead.
    pub fn update_project(&mut self, p: &Project) {
        self.cancel_pending_build();
        let p = self.project_to_build(p);
        let rs = self.render_settings();
        let mut r = match &self.plugins {
            Some(reg) => reg.live_renderer(&p, &self.srcs, &rs),
            None => Renderer::new_shared(&p, &self.srcs, &rs),
        };
        // Effects changed places while the song plays: the hosted ones of those chains are built once more, with second
        // instances that are warmed beside the running ones.
        let moved = reordered_plugins(&self.submitted_chains, &r.chains());
        self.reordered |= !moved.is_empty();
        if !moved.is_empty() {
            self.moved.clone_from(&moved);
            if let Some(reg) = &self.plugins {
                reg.take_fell_back(); // (an earlier change's)
            }
        }
        if let Some(reg) = &self.plugins {
            if !moved.is_empty()
                && self.session.control.transport.state() == TransportState::Playing
                && reg.renew(&moved) < moved.len()
            {
                r = reg.live_renderer(&p, &self.srcs, &rs);
            }
        }
        self.submitted_chains = r.chains();
        // how long the built-in effects beside them remember is measured, so the warm-up is as long as it has to be
        if !moved.is_empty() && self.session.control.transport.state() == TransportState::Playing {
            let mut tracks: Vec<i64> = moved.iter().map(|k| k.0).collect();
            tracks.dedup();
            r.probe_memory(&p, &tracks);
        }
        r.add_trails(&self.trails.follow(&p));
        r.enable_monitoring(&p, self.monitor_inputs);
        r.enable_metronome(&p);
        r.attach_midi_out(&p, &self.routes);
        // Clips streamed from disk: tell the new renderer the loop and position its streams at the playhead, and wait (a
        // moment at most) until they are buffered, so the hand-over does not make the audio thread wait for the disk. A
        // project without streamed clips has nothing to wait for.
        self.hand_over(&mut r);
        let give_up = std::time::Instant::now() + std::time::Duration::from_millis(250);
        while !r.streams_ready(4096) && std::time::Instant::now() < give_up {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.submitted_lane = Some(r.lane_fingerprint());
        self.submitted_renderer = self.session.control.swap.submit(r);
    }

    /// Like [`EngineBridge::update_project`] but the renderer is built on the builder thread and the call returns at once;
    /// [`EngineBridge::poll`] hands the result over when it is ready (and its streams are buffered). A request that arrives
    /// while one is being built replaces it (only the newest project is built). A project with hosted plug-ins is built on
    /// the calling thread as before (plug-in instances are created on the control thread).
    ///
    /// P2 parameter lane: when nothing is being built and the edit changed only fader, pan, send level or built-in
    /// effect parameters of the running renderer's project, the values go straight to the audio thread
    /// ([`yamaar_engine::MixValues`]); no renderer is built.
    pub fn request_update(&mut self, p: &Project) {
        // Outside PAT mode the renderer is built from the project as it is, so a change of mixer values only is sent without
        // copying the project at all. (A project the running renderer matches has no new audio file or plug-in to open.)
        let lane = self.submitted_lane.is_some() && !self.build_pending();
        if lane && self.pattern.is_none() && self.send_mix(p) {
            return;
        }
        let project = self.project_to_build(p);
        if lane && self.pattern.is_some() && self.send_mix(&project) {
            return;
        }
        if self.plugins.is_some() {
            self.update_project(p);
            return;
        }
        self.build_seq += 1;
        self.ready = None;
        let ghosts = self.trails.follow(&project);
        let job = BuildJob {
            seq: self.build_seq,
            project,
            srcs: self.srcs.clone(),
            rs: self.render_settings(),
            monitor_inputs: self.monitor_inputs,
            routes: self.routes.clone(),
            ghosts,
        };
        self.asked_seq = self.build_seq;
        let builder = self.builder.get_or_insert_with(Builder::spawn);
        let _ = builder.jobs.send(job);
    }

    /// Sends the mixer values of `p` straight to the running renderer when they are all that differs from it.
    fn send_mix(&mut self, p: &Project) -> bool {
        let v = yamaar_engine::MixValues::of(p);
        let same = Some(v.fingerprint()) == self.submitted_lane;
        if same {
            self.session.control.swap.submit_mix(v);
        }
        same
    }

    /// True once after a project with effects in a new order was handed over.
    pub fn take_reordered(&mut self) -> bool {
        std::mem::take(&mut self.reordered)
    }

    /// What is to be said of the last change of order beyond that it plays: `None` when nothing is.
    pub fn reorder_caveat(&mut self) -> Option<&'static str> {
        let reg = self.plugins.as_ref()?;
        if reg.take_fell_back() {
            return Some("A plug-in could not be prepared, so the change may have been heard.");
        }
        let free =
            |k: &(i64, i64)| reg.measured(*k) == Some(yamaar_engine::probe::Memory::Unreproducible);
        self.moved
            .iter()
            .any(free)
            .then_some("Movement of a plug-in's own (LFO, random) may differ.")
    }

    /// Seconds until a new plug-in order that is being prepared is heard (0 = none).
    pub fn preparing_seconds(&self) -> f64 {
        self.session.control.transport.preparing_frames() as f64 / f64::from(self.rate.max(1))
    }

    /// Whether the project as last handed to [`request_update`](Self::request_update) or
    /// [`update_project`](Self::update_project) is what plays now, the change-over to it finished.
    pub fn change_is_in_place(&mut self) -> bool {
        !self.build_pending()
            && self.session.control.transport.settled_generation() >= self.submitted_renderer
    }

    /// A requested build is still on its way (being built or waiting for its streams).
    pub fn build_pending(&mut self) -> bool {
        self.pump_build();
        self.ready.is_some()
            || self
                .builder
                .as_ref()
                .is_some_and(|b| b.sent_seq() < self.asked_seq)
    }

    pub(super) fn cancel_pending_build(&mut self) {
        self.build_seq += 1;
        self.asked_seq = 0;
        self.ready = None;
    }

    /// Takes a finished build, and submits it once its streams are buffered (or after 250 ms).
    pub(super) fn pump_build(&mut self) {
        let done: Vec<(u64, Renderer<'static>)> = match &self.builder {
            Some(b) => std::iter::from_fn(|| b.done.try_recv().ok()).collect(),
            None => Vec::new(),
        };
        for (seq, mut r) in done {
            if seq == self.build_seq {
                self.hand_over(&mut r);
                self.ready = Some((r, std::time::Instant::now()));
            }
        }
        if let Some((r, since)) = self.ready.as_mut() {
            if r.streams_ready(4096) || since.elapsed() >= std::time::Duration::from_millis(250) {
                if let Some((r, _)) = self.ready.take() {
                    self.submitted_lane = Some(r.lane_fingerprint());
                    self.submitted_renderer = self.session.control.swap.submit(r);
                }
            }
        }
    }

    /// The transport loop in frames, as the engine will run it (`None` = off): the pattern in PAT mode, else the song loop.
    pub(super) fn loop_range(&self) -> Option<(i64, i64)> {
        match self.pattern {
            Some(_) => Some((0, self.frames(self.pattern_beats))),
            None => {
                let (on, s, e) = self.song_loop;
                on.then(|| (self.frames(s), self.frames(e)))
            }
        }
    }

    /// Tells the engine how many capture channels feed the live input (0 = none) and rebuilds the renderer so the
    /// armed, monitored tracks start (or stop) hearing it.
    pub fn set_monitor_inputs(&mut self, channels: usize, p: &Project) {
        self.monitor_inputs = channels;
        self.update_project(p);
    }

    /// Capture channels currently monitored (0 = none).
    pub fn monitor_inputs(&self) -> usize {
        self.monitor_inputs
    }

    /// Where the capture stream puts the input to be monitored.
    pub fn monitor_ring(&self) -> std::sync::Arc<yamaar_audio_io::MonitorRing> {
        self.session.control.monitor.clone()
    }

    /// What the transport counts in: the song, or in PAT mode the pattern, which plays at the first tempo.
    fn playing_clock(&self) -> Clock {
        match self.pattern {
            Some(_) => Clock::constant(self.clock.base()),
            None => self.clock.clone(),
        }
    }

    pub(super) fn frames(&self, beats: f64) -> i64 {
        self.playing_clock().frames(beats, f64::from(self.rate))
    }

    /// The inverse of [`Self::frames`].
    fn beats(&self, frames: i64) -> f64 {
        self.playing_clock()
            .beat(frames as f64 / f64::from(self.rate))
    }

    /// Switches between SONG (`None`: the project plays) and PAT (`Some(id)`: the pattern `id` plays in a loop and the song
    /// stays where it was). Whatever played stops first, so only one thing plays; the song's loop and position are restored
    /// when PAT is left. `p` is the current project.
    pub fn set_pattern_mode(&mut self, id: Option<i64>, p: &Project) {
        let t = self.session.control.transport.clone();
        t.stop();
        if self.pattern.is_none() {
            self.song_beats = self.beats(t.audible_position());
        }
        self.pattern = id;
        self.update_project(p);
        match id {
            Some(pid) => {
                self.pattern_beats = yamaar_engine::rack::pattern_beats(p, pid);
                t.send(Command::LoopStart(0));
                t.send(Command::LoopEnd(self.frames(self.pattern_beats)));
                t.send(Command::LoopEnabled(true));
                // the stop above returns the transport to the start: the pattern plays from its beginning
            }
            None => {
                let (on, s, e) = self.song_loop;
                t.send(Command::LoopStart(self.frames(s)));
                t.send(Command::LoopEnd(self.frames(e)));
                t.send(Command::LoopEnabled(on));
                // A Seek right after a Stop would cancel the Stop's fade-out and keep playing, so the song position is
                // restored by `poll` once the transport has really stopped.
                let f = self.frames(self.song_beats);
                self.restore_seek = (f > 0).then_some(f);
            }
        }
    }

    /// The pattern PAT mode plays (None = SONG mode).
    pub fn pattern_mode(&self) -> Option<i64> {
        self.pattern
    }

    pub fn send(&mut self, r: TransportRequest) {
        let t = self.session.control.transport.clone();
        if matches!(r, TransportRequest::Play | TransportRequest::Seek(_)) {
            self.restore_seek = None; // the user took over before the song position was restored
        }
        if self.pattern.is_some() {
            // PAT mode: the transport belongs to the pattern loop; the song's loop and position wait
            match r {
                TransportRequest::Loop { on, start, end } => {
                    self.song_loop = (on, start, end);
                    return;
                }
                TransportRequest::Seek(_) => return,
                _ => {}
            }
        } else if let TransportRequest::Loop { on, start, end } = r {
            self.song_loop = (on, start, end);
        }
        match r {
            TransportRequest::Play => {
                t.play();
            }
            TransportRequest::Pause => {
                t.pause();
            }
            TransportRequest::Stop => {
                t.stop();
            }
            TransportRequest::PatternMode(_) => {} // the shell calls `set_pattern_mode` (it has the project)
            TransportRequest::Record => {} // the shell starts the recording (see `recording.rs`)
            TransportRequest::ShowRecordings => {} // the shell opens the folder
            TransportRequest::Seek(b) => {
                t.seek(self.frames(b));
            }
            TransportRequest::Loop { on, start, end } => {
                t.send(Command::LoopStart(self.frames(start)));
                t.send(Command::LoopEnd(self.frames(end)));
                t.send(Command::LoopEnabled(on));
            }
        }
    }

    /// The loop the window shows is the loop that plays, also in a project that was saved with its loop on and after the stream was
    /// opened again on another device. Sends nothing while they agree.
    pub fn keep_loop(&mut self, on: bool, start: f64, end: f64) {
        if self.song_loop != (on, start, end) {
            self.send(TransportRequest::Loop { on, start, end });
        }
    }

    /// While recording the transport runs straight on: no loop wrap and no stop at the end of the project (the
    /// original does the same while the recorder is capturing).
    pub fn set_free_run(&self, on: bool) {
        self.session.control.transport.send(Command::FreeRun(on));
    }

    /// The transport the recording reads its position from.
    pub fn transport(&self) -> yamaar_audio_io::TransportHandle {
        self.session.control.transport.clone()
    }

    /// Hands every message the playing project has queued for MIDI outputs to `f` as (output device id, bytes). Control side.
    pub fn drain_midi_out(&self, mut f: impl FnMut(&str, &[u8])) {
        while let Some(e) = self.session.control.midi_out.pop() {
            if let Some(id) = self.routes.name(e.route) {
                f(&id, &e.bytes[..e.len.clamp(1, 3) as usize]);
            }
        }
    }

    /// Messages the audio side had to drop because nobody collected them in time (a diagnostic).
    pub fn midi_out_dropped(&self) -> u64 {
        self.session.control.midi_out.dropped()
    }

    /// Where live notes go while this project's stream runs.
    pub fn notes(&self) -> yamaar_audio_io::NoteSender {
        self.session.control.notes.clone()
    }

    /// Output latency the device reports, in frames.
    pub fn latency_frames(&self) -> u32 {
        self.session.latency_frames()
    }

    /// Whether that latency was measured on the device or estimated by the backend.
    pub fn latency_source(&self) -> yamaar_audio_io::LatencySource {
        self.session.latency_source()
    }

    /// The device the stream really plays on now, when the backend can tell.
    pub fn device_id(&self) -> Option<String> {
        self.session.device_id()
    }

    /// A fatal stream error (device unplugged, driver failure) seen since the last call.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    /// Peak of the real output (left, right) since the previous call.
    pub fn take_peaks(&self) -> (f32, f32) {
        self.session.control.transport.take_peaks()
    }

    /// Post-fader peak of every track (id, left, right) since the previous call; replaces the contents of `out`.
    pub fn take_track_peaks(&self, out: &mut Vec<(i64, f32, f32)>) {
        self.session.control.transport.take_track_peaks(out)
    }

    /// Effect meters (track id, insert index, input peak, output peak, gain reduction dB) since the previous call.
    pub fn take_fx_peaks(&self, out: &mut Vec<(i64, usize, f32, f32, f32)>) {
        self.session.control.transport.take_fx_peaks(out)
    }

    /// Effect spectra (track id, insert index, bands 0..1) of the effects that have one; replaces the contents of `out`.
    pub fn take_spectra(&self, out: &mut Vec<(i64, usize, Vec<f32>)>) {
        self.session.control.transport.take_spectra(out)
    }

    /// What the plug-ins reported since the last call: `(is an error, text)`. The shell shows these; they also go to stderr.
    pub fn take_plugin_notes(&mut self) -> Vec<(bool, String)> {
        std::mem::take(&mut self.plugin_notes)
    }

    /// True once after a hosted plug-in changed its latency; the caller then calls [`update_project`](Self::update_project).
    pub fn take_plugin_rebuild(&mut self) -> bool {
        std::mem::take(&mut self.plugin_rebuild)
    }

    /// Writes every live plug-in's settings into the project (call before saving it). Returns the problems found.
    pub fn capture_plugin_state(&self, p: &mut Project) -> Vec<String> {
        match &self.plugins {
            Some(reg) => reg.capture_state(p),
            None => Vec::new(),
        }
    }

    /// (audible position in beats, is playing). Also surfaces stream errors on stderr.
    pub fn poll(&mut self) -> (f64, bool) {
        self.pump_build();
        if let Some(e) = self.session.update() {
            eprintln!("audio stream error: {e}");
            self.error = Some(e.to_string());
        }
        if let Some(reg) = &self.plugins {
            // control-thread housekeeping of the hosted plug-ins: their own edits, latency changes, faults
            if reg.service().rebuild_needed {
                self.plugin_rebuild = true;
            }
            for m in reg.take_messages() {
                eprintln!("plug-in: {}", m.text);
                self.plugin_notes
                    .push((m.level == yamaar_plugin_engine::Level::Error, m.text));
            }
        }
        let t = &self.session.control.transport;
        if let Some(f) = self.restore_seek {
            // position 0 and stopped: the stop's fade-out is over, so a Seek no longer restarts playback
            if t.state() == TransportState::Stopped && t.rendered_position() == 0 {
                t.seek(f);
                self.restore_seek = None;
            }
        }
        (
            self.beats(t.audible_position()),
            t.state() == TransportState::Playing,
        )
    }
}
