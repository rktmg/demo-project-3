//! The shell's side of the real audio / MIDI devices: opening and closing the stream, applying a change from the
//! Settings page safely (roll back to the working setup when the new one fails), hot-plug recovery, and carrying live
//! notes from the computer keyboard to the instrument. Device facts live in `device_host`; the audio thread is not
//! touched here.

use super::*;
use crate::device_host::{DeviceHost, LiveSpec};
use crate::midi_input_filter::InputFilter;
use std::path::PathBuf;
use yamaar_audio_io::devices::{Choice, Resolved, Setup};
use yamaar_ui::settings::SettingsRequest as R;

impl StudioShell {
    /// How long after a failed attempt to open the audio stream the next one is made (2 s by default; tests shorten it).
    pub fn set_stream_retry(&mut self, d: Duration) {
        self.stream_retry = d;
    }

    /// Gives the shell real devices and starts the stream they resolve to. Replaces nothing that already plays.
    pub fn install_devices(&mut self, host: DeviceHost) {
        self.devices = Some(host);
        let had = self.close_stream();
        self.start_stream(had);
        self.sync_device_views();
    }

    pub fn devices(&self) -> Option<&DeviceHost> {
        self.devices.as_ref()
    }

    pub fn devices_mut(&mut self) -> Option<&mut DeviceHost> {
        self.devices.as_mut()
    }

    pub(super) fn project_dir(&self) -> PathBuf {
        self.project_path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|d| d.to_path_buf())
            .unwrap_or_else(std::env::temp_dir)
    }

    /// Stops whatever plays (project stream or idle stream). True when a project stream was running.
    pub(super) fn close_stream(&mut self) -> bool {
        let had = self.engine.take().is_some();
        if let Some(h) = self.devices.as_mut() {
            h.drop_idle();
            h.clear_running();
        }
        self.app.external_clock = false;
        self.engine_playing = false;
        had
    }

    /// Opens the stream for `r`: the project's when `with_engine` and a project is shown, else the notes-only one.
    fn open_stream(&mut self, with_engine: bool, r: &Resolved) -> Result<(), String> {
        if with_engine {
            if let Some(p) = self.app.manager.as_ref().map(|m| m.project()).cloned() {
                let dir = self.project_dir();
                let h = self.devices.as_ref().ok_or("no device layer")?;
                let e = EngineBridge::open_with(
                    h.audio.backend(),
                    &p,
                    &dir,
                    r.sample_rate,
                    r.buffer,
                    r.device.as_deref(),
                )?;
                if let Some(h) = self.devices.as_mut() {
                    h.target.set_sender(Some(e.notes()));
                    h.record_running(r);
                }
                self.engine = Some(e);
                self.app.external_clock = true;
                return Ok(());
            }
        }
        match self.devices.as_mut() {
            Some(h) => h.start_idle(r),
            None => Err("no device layer".into()),
        }
    }

    /// Says in the status bar what happened to a device (the Audio page says it too).
    fn tell_device(&mut self, text: String) {
        let text = format!("Audio device: {text}");
        self.app.studio.status_message = text.clone();
        self.notice = Some(text);
    }

    /// Ends a running recording because of a device: what was recorded is kept, and `why` is said with the result.
    pub(super) fn end_recording(&mut self, why: String) {
        if let Some(r) = self.recording.as_mut() {
            r.end(why);
        }
    }

    /// A capture stream belongs to the input it was opened on. When that input is not the chosen one any more, was
    /// disconnected, or the system moved the stream to another device, a recording ends and the monitor is closed (and opened
    /// on the chosen input by `drive_monitoring`). So what is shown as the input is always what is heard and recorded.
    pub(super) fn keep_to_the_chosen_input(&mut self) {
        let Some(h) = self.devices.as_ref() else {
            return;
        };
        let audio = &h.audio;
        let now = audio.resolve().input;
        let d = yamaar_audio_io::Direction::Input;
        // why a stream opened on `opened` that says it is on `on` cannot go on
        let ended = |opened: &str, on: &str| -> Option<String> {
            let name = |id: &str| audio.name_of(d, id);
            if !audio.same_device(d, opened, on) {
                return Some(format!(
                    "Recording stopped because the system switched from \"{}\" to another input.",
                    name(opened)
                ));
            }
            match (&now, &audio.wanted.input) {
                (Some(n), _) if audio.same_device(d, opened, n) => None,
                (_, Some(w)) if audio.same_device(d, opened, w) => Some(format!(
                    "Recording stopped because the input \"{}\" was disconnected.",
                    name(opened)
                )),
                (_, Some(w)) => Some(format!(
                    "Recording stopped because the input was changed to \"{}\".",
                    name(w)
                )),
                (_, None) => Some("Recording stopped because No Input was chosen.".into()),
            }
        };
        let recording = self
            .recording
            .as_ref()
            .and_then(|r| ended(r.input(), &r.capture()?.0));
        let monitor = self
            .monitor
            .input()
            .zip(self.monitor.capture())
            .and_then(|(opened, on)| ended(opened, &on.0));
        if let Some(why) = recording {
            self.end_recording(why);
        }
        if monitor.is_some() {
            self.monitor.start_over();
        }
    }

    /// The pages show what the open streams say about themselves.
    fn note_streams(&mut self) -> bool {
        let output = match &self.engine {
            Some(e) => e.device_id(),
            None => self.devices.as_ref().and_then(|h| h.idle_device()),
        };
        let capture = self
            .recording
            .as_ref()
            .and_then(|r| r.capture())
            .or_else(|| self.monitor.capture());
        self.devices
            .as_mut()
            .is_some_and(|h| h.note_streams(output, capture))
    }

    /// Updates the pages when a stream was opened, closed or moved since they were last filled.
    pub(super) fn follow_streams(&mut self) {
        if self.note_streams() {
            self.sync_device_views();
        }
    }

    /// Opens the stream for the current settings (a failure is reported on the Audio page, nothing else changes).
    pub(super) fn start_stream(&mut self, with_engine: bool) {
        let Some(r) = self.devices.as_ref().map(|h| h.audio.resolve()) else {
            return;
        };
        self.stream_wants_engine = with_engine;
        match self.open_stream(with_engine, &r) {
            Ok(()) => {
                self.stream_retry_at = None;
                if let Some(h) = self.devices.as_mut() {
                    h.status.clear();
                }
                // another device than the chosen one plays, or an input is missing: never without a word
                if let Some(n) = r.note {
                    self.tell_device(n);
                }
            }
            Err(e) => {
                self.stream_retry_at = Some(Instant::now() + self.stream_retry);
                if let Some(h) = self.devices.as_mut() {
                    h.status = e;
                }
                self.notice = Some("no audio output; using the silent clock".into());
            }
        }
        if with_engine {
            self.app.set_playhead(0.0, false);
        }
    }

    /// A project was shown: its stream replaces the notes-only one (the device is used by one stream at a time).
    pub(super) fn open_project_stream(&mut self) -> Result<(), String> {
        self.close_stream();
        let r = self
            .devices
            .as_ref()
            .ok_or("no device layer")?
            .audio
            .resolve();
        self.open_stream(true, &r)
    }

    /// The project went away (demo, new from template without audio): back to the notes-only stream.
    pub(super) fn drop_project_stream(&mut self) {
        if self.devices.is_some() {
            let had = self.close_stream();
            self.start_stream(had && self.app.manager.is_some());
        } else {
            self.engine = None;
            self.app.external_clock = false;
        }
    }

    /// A change from the Audio page: validate, close, open the new setup; when that fails put the old one back.
    fn change_audio(&mut self, pick: impl FnOnce(&mut DeviceHost) -> Result<Setup, String>) {
        let Some(h) = self.devices.as_mut() else {
            return;
        };
        let prev: Setup = h.audio.wanted.clone();
        let prev_run: Option<Resolved> = h.running().map(|r| r.setup.clone());
        if let Err(e) = pick(h) {
            h.status = format!("Audio device: {e}");
            return;
        }
        let wanted = h.audio.resolve();
        self.end_recording("Recording stopped because the audio settings were changed.".into());
        let with = self.close_stream();
        match self.open_stream(with, &wanted) {
            Ok(()) => {
                if let Some(h) = self.devices.as_mut() {
                    h.status.clear();
                    if let Err(e) = h.save_audio() {
                        h.status = format!("Audio device: {e}");
                    }
                }
            }
            Err(e) => {
                // back to the setup that worked (nothing was saved for the failed one)
                let Some(h) = self.devices.as_mut() else {
                    return;
                };
                h.restore(prev);
                let back = prev_run.unwrap_or_else(|| h.audio.resolve());
                let again = self.open_stream(with, &back);
                if let Some(h) = self.devices.as_mut() {
                    h.status = match again {
                        Ok(()) => format!("Audio device: {e}"),
                        Err(e2) => format!("Audio device: {e}. The previous setup could not be reopened either: {e2}"),
                    };
                }
            }
        }
        if with {
            self.app.set_playhead(0.0, false);
        }
    }

    pub(super) fn drive_device_request(&mut self, r: R) {
        match r {
            R::SetOutput(i) => self.change_audio(|h| h.choose_output_index(i)),
            R::SetInput(i) => {
                // the capture device does not touch the output stream: choose, then save
                if let Some(h) = self.devices.as_mut() {
                    h.status = match h.choose_input_index(i).and_then(|_| h.save_audio()) {
                        Ok(()) => String::new(),
                        Err(e) => format!("Audio input: {e}"),
                    };
                }
                self.keep_to_the_chosen_input();
            }
            R::SetRecOffset(v) => {
                if let Some(h) = self.devices.as_mut() {
                    h.set_record_offset(v);
                }
            }
            R::SetRate(v) => self.change_audio(|h| h.choose(Choice::Rate(v))),
            R::SetBuffer(v) => self.change_audio(|h| h.choose(Choice::Buffer(v))),
            R::SetMidiInput { index, on } => {
                if let Some(h) = self.devices.as_mut() {
                    if let Err(e) = h.set_midi_input(index, on) {
                        h.status = format!("MIDI: {e}");
                    }
                }
            }
            R::SetMidiChannel(c) => self.change_midi_options(|o| o.channel = c.min(16)),
            R::SetMidiClock(on) => self.change_midi_options(|o| o.send_clock = on),
            R::SetMidiThru(on) => self.change_midi_options(|o| o.thru = on),
            R::RefreshMidi | R::RefreshAudio => {
                if let Some(h) = self.devices.as_mut() {
                    h.refresh_now();
                }
            }
            _ => {}
        }
        self.sync_device_views();
    }

    /// What the MIDI clock follows: whether the transport plays, its tempo, and whether it began at the start of the song
    /// (within the first quarter note: Start, otherwise Continue).
    fn transport_for_clock(&self) -> (bool, f64, bool) {
        let st = &self.app.studio;
        let bpm = st.clock().bpm_at(st.view.playhead_beats);
        (st.header.playing, bpm, st.view.playhead_beats < 0.25)
    }

    fn change_midi_options(&mut self, f: impl FnOnce(&mut crate::midi_options::MidiOptions)) {
        if let Some(h) = self.devices.as_mut() {
            let mut o = h.options;
            f(&mut o);
            if let Err(e) = h.set_midi_options(o) {
                h.status = format!("MIDI: {e}");
            }
        }
    }

    /// The output latency the open stream reports now, and whether it was measured or estimated: the project stream when
    /// one runs, else the notes-only stream. `None` when no stream is open. Read each time, never copied.
    pub fn live_output_latency(&self) -> Option<(u32, yamaar_audio_io::LatencySource)> {
        self.engine
            .as_ref()
            .map(|e| (e.latency_frames(), e.latency_source()))
            .or_else(|| self.devices.as_ref().and_then(|d| d.idle_latency()))
    }

    /// Copies what the real devices say into the Settings pages. True when a page changed.
    pub fn sync_device_views(&mut self) -> bool {
        let live = self.live_output_latency();
        self.note_streams();
        let Some(h) = self.devices.as_ref() else {
            return false;
        };
        let (a, m) = (h.audio_view(live), h.midi_view());
        let outs: Vec<yamaar_ui::studio::MidiPort> = h
            .midi
            .outputs()
            .iter()
            .map(|o| yamaar_ui::studio::MidiPort {
                id: o.id.clone(),
                name: o.name.clone(),
                present: o.present,
            })
            .collect();
        let ins: Vec<yamaar_ui::studio::MidiInPort> = h
            .midi
            .inputs()
            .iter()
            .map(|i| yamaar_ui::studio::MidiInPort {
                id: i.id.clone(),
                name: i.name.clone(),
                present: i.present,
                enabled: i.enabled,
            })
            .collect();
        let st = &self.app.studio.settings;
        let changed = st.audio != a
            || st.midi != m
            || self.app.studio.midi_outputs != outs
            || self.app.studio.midi_inputs != ins;
        self.app.studio.midi_outputs = outs;
        self.app.studio.midi_inputs = ins;
        let st = &mut self.app.studio.settings;
        if changed {
            st.audio = a;
            st.midi = m;
            self.dirty = true;
        }
        changed
    }

    /// One frame of device work now (tests and hosts without a window loop).
    pub fn pump_devices(&mut self) {
        if let Some(h) = self.devices.as_mut() {
            h.make_refresh_due();
        }
        self.drive_devices();
    }

    /// The notes and controllers the playing project sends to MIDI outputs go from the engine to the output thread.
    fn forward_playback_midi(&mut self) {
        let (Some(e), Some(h)) = (self.engine.as_ref(), self.devices.as_mut()) else {
            return;
        };
        let mut pending: Vec<(String, Vec<u8>)> = Vec::new();
        e.drain_midi_out(|id, b| pending.push((id.to_string(), b.to_vec())));
        for (id, b) in pending {
            h.send_playback(&id, &b);
        }
    }

    /// Once per frame: hot-plug, a dead stream, and the live notes of the computer keyboard.
    pub(super) fn drive_devices(&mut self) {
        let Some(h) = self.devices.as_mut() else {
            return;
        };
        h.audio.backend().tend();
        let input_before = h.audio.resolve().input;
        let changed = h.tick(Instant::now());
        let input_lost = if changed && input_before.is_some() {
            let r = h.audio.resolve();
            r.input.is_none().then_some(r.note).flatten()
        } else {
            None
        };
        let err = self
            .engine
            .as_mut()
            .and_then(|e| e.take_error())
            .or_else(|| h.poll_idle());
        let lost = err.is_some();
        let lost_text = err.map(|e| format!("Audio device error: {e}"));
        if let Some(t) = &lost_text {
            h.status = t.clone();
        }
        // a sound service that was started later takes over when nothing plays: playback is not interrupted for it
        let idle = !self.app.studio.header.playing && self.recording.is_none();
        let late_service = idle && h.default_moved_to_service();
        let retry = h.stream_is_stale() || late_service || (changed && h.running().is_none());
        // an open that failed is tried again every few seconds: a listed device that was busy or asleep comes back without the
        // list changing, and the project's engine (not only the notes-only stream) is what comes back
        let timed =
            h.running().is_none() && self.stream_retry_at.is_some_and(|t| Instant::now() >= t);
        if lost || retry || timed {
            self.end_recording("Recording stopped because the audio output was reopened.".into());
            let had = self.close_stream();
            // the device may accept other numbers than before (JACK was started again with another rate); asked while it is free
            if let Some(h) = self.devices.as_mut() {
                h.audio.refresh();
            }
            let with = had || (self.stream_wants_engine && self.app.manager.is_some());
            self.start_stream(with);
            // opening cleared the status; a dead stream must not be silent just because the reopen worked
            if let (Some(t), Some(h)) = (lost_text, self.devices.as_mut()) {
                h.status = if h.running().is_some() {
                    format!("{t}. The audio stream was reopened.")
                } else {
                    format!("{t}. The audio stream could not be reopened.")
                };
            }
        }
        if let Some(n) = input_lost {
            self.tell_device(n);
        }
        let (playing, bpm, at_start) = self.transport_for_clock();
        let live: Vec<(i64, String, i64, String, i64)> = self
            .app
            .live_midi_tracks()
            .iter()
            .map(|t| {
                (
                    t.track,
                    t.input.to_string(),
                    t.input_channel,
                    t.output.to_string(),
                    t.channel,
                )
            })
            .collect();
        let channel = self.app.live_rack_channel();
        let live = match channel {
            // the Beat Station channel hears every input, like a track that listens to all of them
            Some(_) => vec![(0, "all".to_string(), 0, String::new(), 1)],
            None => live,
        };
        if let (Some(e), Some(m)) = (self.engine.as_mut(), self.app.manager.as_ref()) {
            e.set_live_channel(channel, m.project());
        }
        if let Some(h) = self.devices.as_mut() {
            self.app.live_notes_ready = h.target.ready();
            h.drop_missing_outputs();
            let ids: Vec<String> = h.midi.inputs().iter().map(|i| i.id.clone()).collect();
            let specs: Vec<LiveSpec> = live
                .iter()
                .map(|(track, input, ch, output, och)| LiveSpec {
                    track: *track,
                    filter: InputFilter::of_track(input, *ch, ids.iter().map(String::as_str)),
                    route: (!output.is_empty() && h.ensure_output(output))
                        .then(|| (output.clone(), *och)),
                })
                .collect();
            h.target.set_tracks(&specs);
            let routed: Vec<String> = specs
                .iter()
                .filter_map(|s| s.route.as_ref().map(|r| r.0.clone()))
                .collect();
            h.drive_midi_options(&routed, playing, bpm, at_start);
        }
        self.forward_playback_midi();
        self.app.sync_keyboard_target();
        let notes = self.app.take_live_notes();
        let audition = self.app.take_audition_notes();
        if let Some(h) = self.devices.as_ref() {
            for n in notes {
                h.target.note(n.on, n.pitch, n.velocity);
            }
            for n in audition {
                h.target.audition(n.on, n.pitch, n.velocity);
            }
            let moved = h.target.take_knobs();
            if !moved.is_empty() {
                self.app.midi_knobs_moved(&moved);
                self.dirty = true;
            }
            h.target
                .set_knobs(self.app.midi_knobs(), self.app.midi_learning());
        }
        let moved = self.note_streams();
        if changed || lost || retry || moved {
            self.sync_device_views();
        }
    }
}
