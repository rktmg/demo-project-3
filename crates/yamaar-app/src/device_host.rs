//! The real audio and MIDI devices of the application: what the Settings pages show and change.
//!
//! Responsibilities (each in one place):
//! * `DeviceHost` owns the audio device list (`Manager`), the MIDI devices (`MidiDevices`), the saved choices, and an
//!   idle notes-only stream used while no project plays, so the computer keyboard and MIDI keyboards can sound.
//! * `NoteTarget` is the single door for live notes: computer keyboard and MIDI devices both come through it. A note-on
//!   needs a live MIDI track (armed, or playing its input without arming) and a running stream; a note-off always passes (no stuck notes).
//! * Opening a project's stream is done by the shell with the setup this host resolves; the host never touches the
//!   audio thread. Real-time rules stay in `yamaar-audio-io`: the note ring is lock-free on the consumer side.
//!
//! Notes play through the built-in instrument (not per-track instruments) - see KNOWN_LIMITATIONS.

use crate::midi_input_filter::InputFilter;
use crate::midi_options::{ClockThread, MidiOptions};
use crate::midi_out::{Held, MidiOut};
use crate::midi_recording::MidiTap;
use crate::recording_input::{RecorderFeed, TransportProbe};
use crate::settings_io as io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yamaar_audio_io::devices::{Choice, Manager, Resolved, Row, Setup};
use yamaar_audio_io::{
    AudioBackend, AudioError, AudioResult, DeviceInfo, DeviceKind, Direction, InputStream,
    LiveSession, MonitorRing, NoteEvent, NoteSender, StreamConfig,
};
use yamaar_engine::recorder::Recorder;
use yamaar_midi_io::{Message, MidiBackend, MidiDevices};
use yamaar_model::midimap::{can_learn, Knob};
use yamaar_ui::settings::{AudioView, MidiInputRow, MidiView};

/// What a stream on the system's own default (ALSA's `default`) calls its device.
const SYSTEM_DEFAULT: &str = "default";
const REFRESH_EVERY: Duration = Duration::from_millis(1500);

/// What one live MIDI track needs from the target: which input it listens to and where its notes go besides the instrument.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSpec {
    /// The project track whose instrument plays; 0 = the keyboard's instrument (a Beat Station channel).
    pub track: i64,
    pub filter: InputFilter,
    /// The track's MIDI output (port id) and channel (1..16); `None` = no output.
    pub route: Option<(String, i64)>,
}

/// One live MIDI track as the target keeps it.
struct LiveTrack {
    id: i64,
    filter: InputFilter,
    route: Option<Route>,
}

/// The MIDI output the live notes are also sent to.
struct Route {
    output: String,
    /// 0..15.
    channel: u8,
    held: Held,
}

/// Where live notes go. Shared with the MIDI reader threads (control threads, never the audio thread).
#[derive(Default)]
pub struct NoteTarget {
    sender: Mutex<Option<NoteSender>>,
    armed: AtomicBool,
    /// Set while a MIDI recording runs: device messages are also handed to it.
    tap: Mutex<Option<Arc<MidiTap>>>,
    /// Every MIDI track that hears the input (armed, or playing it without arming), each with its own input filter, its own
    /// instrument and its own MIDI output (`EngineCore`: every strip with `liveInput` reads the device queue; ADR-0031).
    tracks: Mutex<Vec<LiveTrack>>,
    out: Mutex<Option<Arc<MidiOut>>>,
    /// The MIDI page's options (input channel, thru).
    options: Mutex<MidiOptions>,
    /// Output ports thru forwards to, and the notes each channel has started there (so none hangs when thru stops).
    thru: Mutex<ThruState>,
    /// The controllers that move something in the window (MIDI learn), and what they sent since the last frame.
    knobs: Mutex<KnobTap>,
}

#[derive(Default)]
struct KnobTap {
    learned: Vec<Knob>,
    /// MIDI learn waits: every controller message goes to the window.
    learning: bool,
    moved: Vec<(Knob, u8)>,
}

#[derive(Default)]
struct ThruState {
    targets: Vec<String>,
    held: Vec<Held>,
    /// Channels (one bit each) whose sustain or sostenuto pedal thru has put down, and whose pitch wheel it has left off
    /// centre.
    pedal: u16,
    sostenuto: u16,
    bent: u16,
}

impl NoteTarget {
    /// Sets the channel and thru options. Switching thru off lets go of what it was holding.
    pub fn set_options(&self, o: MidiOptions) {
        let was = std::mem::replace(
            &mut *self.options.lock().unwrap_or_else(|e| e.into_inner()),
            o,
        );
        if was.channel != o.channel || (was.thru && !o.thru) {
            self.thru_release();
        }
        if was.channel != o.channel {
            self.all_off();
        }
    }

    /// The outputs thru forwards to. Notes still held on a port that is no longer a target are released first.
    pub fn set_thru_targets(&self, targets: Vec<String>) {
        let changed = self.thru.lock().unwrap_or_else(|e| e.into_inner()).targets != targets;
        if changed {
            self.thru_release();
            self.thru.lock().unwrap_or_else(|e| e.into_inner()).targets = targets;
        }
    }

    /// Ends what thru has started and not ended on the outputs: notes, the pedals and the pitch wheel.
    fn thru_release(&self) {
        let out = self.out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut t = self.thru.lock().unwrap_or_else(|e| e.into_inner());
        let ThruState {
            targets,
            held,
            pedal,
            sostenuto,
            bent,
        } = &mut *t;
        let all = |bytes: [u8; 3]| {
            if let Some(out) = &out {
                for id in targets.iter() {
                    out.send(id, &bytes);
                }
            }
        };
        for (ch, h) in held.iter_mut().enumerate() {
            for p in h.take() {
                all([0x80 | ch as u8, p, 0]);
            }
        }
        for ch in 0..16u8 {
            if *pedal & 1 << ch != 0 {
                all([0xB0 | ch, 64, 0]);
            }
            if *sostenuto & 1 << ch != 0 {
                all([0xB0 | ch, 66, 0]);
            }
            if *bent & 1 << ch != 0 {
                all([0xE0 | ch, 0, 64]);
            }
        }
        (*pedal, *sostenuto, *bent) = (0, 0, 0);
    }

    /// Forwards one channel message to the thru outputs.
    fn forward_thru(&self, m: Message) {
        let out = self.out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(out) = out else { return };
        let mut t = self.thru.lock().unwrap_or_else(|e| e.into_inner());
        if t.targets.is_empty() {
            return;
        }
        if t.held.is_empty() {
            t.held.resize_with(16, Held::default);
        }
        let ch = (m.status & 0x0f) as usize;
        if m.is_note_on() {
            t.held[ch].note_on(m.d1);
        } else if m.is_note_off() {
            t.held[ch].note_off(m.d1);
        }
        let bit = 1u16 << ch;
        match (m.status & 0xf0, m.d1) {
            (0xB0, 64) if m.d2 >= 64 => t.pedal |= bit,
            (0xB0, 64) => t.pedal &= !bit,
            (0xB0, 66) if m.d2 >= 64 => t.sostenuto |= bit,
            (0xB0, 66) => t.sostenuto &= !bit,
            (0xE0, _) if (m.d1, m.d2) != (0, 64) => t.bent |= bit,
            (0xE0, _) => t.bent &= !bit,
            _ => {}
        }
        let bytes = [m.status, m.d1, m.d2];
        let n = if matches!(m.status & 0xf0, 0xC0 | 0xD0) {
            2
        } else {
            3
        };
        for id in &t.targets {
            out.send(id, &bytes[..n]);
        }
    }

    pub fn set_sender(&self, s: Option<NoteSender>) {
        *self.sender.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }
    /// The thread that sends to the output devices.
    pub fn set_out(&self, out: Arc<MidiOut>) {
        *self.out.lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
    }

    /// The live MIDI tracks, in track order. A route that changes first lets go of the notes still held on the old one; when
    /// the set of input filters changes, what sounds is let go too (a note-off from an input that no longer passes would never
    /// arrive). An empty list = no track hears the input (note-ons are refused).
    pub fn set_tracks(&self, want: &[LiveSpec]) {
        let out = self.out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let filters_changed = {
            let mut cur = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
            let old_filters: Vec<_> = cur.iter().map(|t| (t.id, t.filter)).collect();
            let new_filters: Vec<_> = want.iter().map(|w| (w.track, w.filter)).collect();
            let mut old: Vec<LiveTrack> = std::mem::take(&mut *cur);
            let mut next = Vec::with_capacity(want.len());
            for (i, w) in want.iter().enumerate() {
                let route_want = w
                    .route
                    .as_ref()
                    .filter(|(id, _)| !id.is_empty())
                    .map(|(id, ch)| (id.clone(), (*ch).clamp(1, 16).saturating_sub(1) as u8));
                let kept = old.get_mut(i).and_then(|t| t.route.take());
                let route = match (kept, route_want) {
                    (Some(r), Some((id, ch))) if r.output == id && r.channel == ch => Some(r),
                    (old_route, new_route) => {
                        Self::release(old_route, out.as_ref());
                        new_route.map(|(output, channel)| Route {
                            output,
                            channel,
                            held: Held::default(),
                        })
                    }
                };
                next.push(LiveTrack {
                    id: w.track,
                    filter: w.filter,
                    route,
                });
            }
            // tracks that are gone let go of what they held
            for t in old.into_iter().skip(want.len()) {
                Self::release(t.route, out.as_ref());
            }
            *cur = next;
            old_filters != new_filters
        };
        self.armed.store(!want.is_empty(), Release);
        if filters_changed {
            self.all_off();
        }
    }

    fn release(route: Option<Route>, out: Option<&Arc<MidiOut>>) {
        if let (Some(mut r), Some(out)) = (route, out) {
            for p in r.held.take() {
                out.send(&r.output, &[0x80 | r.channel, p, 0]);
            }
        }
    }

    /// Sends the note to the output of every track that takes it (see `listeners`) and remembers it as held.
    fn forward(&self, on: bool, pitch: u8, velocity: u8, to: &[(i64, bool)]) {
        let out = self.out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(out) = out else { return };
        let mut cur = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
        for (t, (id, takes)) in cur.iter_mut().zip(to) {
            let Some(r) = t.route.as_mut().filter(|_| *takes && t.id == *id) else {
                continue;
            };
            if on {
                r.held.note_on(pitch);
                out.send(&r.output, &[0x90 | r.channel, pitch, velocity.max(1)]);
            } else {
                r.held.note_off(pitch);
                out.send(&r.output, &[0x80 | r.channel, pitch, 0]);
            }
        }
    }
    /// Lets go of every note still held on any output.
    fn release_output(&self) {
        let out = self.out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut cur = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(out) = out {
            for t in cur.iter_mut() {
                if let Some(r) = t.route.as_mut() {
                    for p in r.held.take() {
                        out.send(&r.output, &[0x80 | r.channel, p, 0]);
                    }
                }
            }
        }
    }
    /// A stream exists that can play notes.
    pub fn ready(&self) -> bool {
        self.sender
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
    pub fn armed(&self) -> bool {
        self.armed.load(Acquire)
    }
    /// A note from the computer keyboard: it plays the first track that listens to every input
    /// (`computerKeyboardTarget`). True when the note was handed to the instrument. A note-on without a live track or a
    /// stream is refused.
    pub fn note(&self, on: bool, pitch: u8, velocity: u8) -> bool {
        let mut first = true;
        self.play(on, pitch, velocity, &mut |f| {
            let take = first && f.source == crate::midi_input_filter::Source::All;
            first &= !take;
            take
        })
    }
    /// A note of the MIDI Editor's audition (`engine->auditionNote`): it sounds on the built-in live note renderer whenever
    /// an audio stream runs - no armed track is needed, and nothing goes to an external MIDI output. A note-off is
    /// always passed on. True when the note was handed to the renderer.
    pub fn audition(&self, on: bool, pitch: u8, velocity: u8) -> bool {
        let g = self.sender.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_ref() else { return false };
        if on {
            s.send(NoteEvent::On { pitch, velocity })
        } else {
            s.send(NoteEvent::Off { pitch })
        }
    }
    fn play(
        &self,
        on: bool,
        pitch: u8,
        velocity: u8,
        wants: &mut dyn FnMut(&InputFilter) -> bool,
    ) -> bool {
        if on && !self.armed() {
            return false;
        }
        let g = self.sender.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = g.as_ref() else { return false };
        // asked once: the computer keyboard takes the first track that fits
        let to = self.listeners(wants);
        self.forward(on, pitch, velocity, &to);
        let e = match on {
            true => NoteEvent::On { pitch, velocity },
            false => NoteEvent::Off { pitch },
        };
        Self::send_each(s, &to, e)
    }

    /// Every live track, and whether `wants` takes it.
    fn listeners(&self, wants: &mut dyn FnMut(&InputFilter) -> bool) -> Vec<(i64, bool)> {
        let cur = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
        cur.iter().map(|t| (t.id, wants(&t.filter))).collect()
    }

    /// Plays an event on each track that takes it. With no live track at all (a note-off then) it goes to whatever plays without one.
    fn send_each(s: &NoteSender, to: &[(i64, bool)], e: NoteEvent) -> bool {
        if to.is_empty() {
            return s.send(e);
        }
        let mut sent = false;
        for (id, _) in to.iter().filter(|t| t.1) {
            sent |= s.send_to(*id, e);
        }
        sent
    }
    /// Silence everything (device switch, project change).
    pub fn all_off(&self) {
        self.release_output();
        if let Some(s) = self
            .sender
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            s.send(NoteEvent::AllOff);
        }
    }
    /// The controllers that belong to the window: their messages do not reach the instruments.
    pub fn set_knobs(&self, learned: Vec<Knob>, learning: bool) {
        let mut k = self.knobs.lock().unwrap_or_else(|e| e.into_inner());
        (k.learned, k.learning) = (learned, learning);
    }

    /// What those controllers sent since the last call: the newest value of each, in the order they moved.
    pub fn take_knobs(&self) -> Vec<(Knob, u8)> {
        std::mem::take(&mut self.knobs.lock().unwrap_or_else(|e| e.into_inner()).moved)
    }

    /// Keeps a controller message for the window; true when it was one of its knobs.
    fn knob(&self, m: Message) -> bool {
        if m.status & 0xf0 != 0xB0 {
            return false;
        }
        let knob = Knob {
            channel: m.channel() + 1,
            cc: m.d1 & 0x7f,
        };
        let mut k = self.knobs.lock().unwrap_or_else(|e| e.into_inner());
        let mine = k.learning && can_learn(knob.cc) || k.learned.contains(&knob);
        if mine {
            k.moved.retain(|(x, _)| *x != knob);
            k.moved.push((knob, m.d2 & 0x7f));
        }
        mine
    }

    /// Starts (`Some`) or ends (`None`) handing device messages to a MIDI recording.
    pub fn set_tap(&self, t: Option<Arc<MidiTap>>) {
        *self.tap.lock().unwrap_or_else(|e| e.into_inner()) = t;
    }
    /// A message from `device`: it reaches the instrument when some live track listens to it, and the output of each track
    /// that does. With no live track at all a recording tap still hears everything (as before).
    fn midi(&self, device: Option<usize>, m: Message) {
        if self.knob(m) {
            return;
        }
        let opts = *self.options.lock().unwrap_or_else(|e| e.into_inner());
        if !opts.passes_channel(m.status) {
            return;
        }
        if opts.thru {
            self.forward_thru(m);
        }
        let to = self.listeners(&mut |f| f.passes(device, m.status));
        if !to.is_empty() && to.iter().all(|t| !t.1) {
            return;
        }
        let tap = self.tap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(t) = tap {
            // a track records what it listens to
            let hears = |id: i64| to.iter().all(|t| t.0 != id || t.1);
            t.hear(m.status, m.d1, m.d2, &hears);
        }
        let status = m.status;
        let mut wants = |f: &InputFilter| f.passes(device, status);
        if m.is_note_on() {
            self.play(true, m.d1, m.d2, &mut wants);
        } else if m.is_note_off() {
            self.play(false, m.d1, 0, &mut wants);
        } else if let Some(e) = controller_event(m).map(for_instrument) {
            let g = self.sender.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(s) = g.as_ref() {
                Self::send_each(s, &to, e);
            }
        }
    }
}

/// The controller / pressure message of a channel voice message, if it is one (CC, pitch bend, channel and key pressure).
pub fn controller_event(m: Message) -> Option<NoteEvent> {
    let channel = m.channel();
    match m.status & 0xf0 {
        0xB0 => Some(NoteEvent::Cc {
            channel,
            cc: m.d1 & 0x7f,
            value: m.d2 & 0x7f,
        }),
        0xE0 => Some(NoteEvent::Bend {
            channel,
            value: ((m.d1 & 0x7f) as u16) | (((m.d2 & 0x7f) as u16) << 7),
        }),
        0xD0 => Some(NoteEvent::Pressure {
            channel,
            value: m.d1 & 0x7f,
        }),
        0xA0 => Some(NoteEvent::PolyPressure {
            channel,
            pitch: m.d1 & 0x7f,
            value: m.d2 & 0x7f,
        }),
        0xC0 => Some(NoteEvent::Program {
            channel,
            program: m.d1 & 0x7f,
        }),
        _ => None,
    }
}

/// The event as the track's instrument takes it: on the channel the notes are played on (the clips' and the live ones carry
/// none), whatever channel the keyboard transmits on. A plug-in keeps each channel to itself, so a pedal on another one would
/// hold nothing. The MIDI outputs (thru) and a recording get the message as it came.
pub fn for_instrument(e: NoteEvent) -> NoteEvent {
    let mut e = e;
    match &mut e {
        NoteEvent::Cc { channel, .. }
        | NoteEvent::Bend { channel, .. }
        | NoteEvent::Pressure { channel, .. }
        | NoteEvent::PolyPressure { channel, .. }
        | NoteEvent::Program { channel, .. } => *channel = 0,
        NoteEvent::On { .. } | NoteEvent::Off { .. } | NoteEvent::AllOff => {}
    }
    e
}

/// What is running now.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub setup: Resolved,
    pub device_name: String,
}

pub struct DeviceHost {
    pub audio: Manager,
    pub midi: MidiDevices,
    pub target: Arc<NoteTarget>,
    /// The thread that sends to MIDI output devices.
    pub out: Arc<MidiOut>,
    /// Output ports opened for the tracks' routes (ids).
    out_open: Vec<String>,
    /// The MIDI page's options as saved.
    pub options: MidiOptions,
    /// Sends MIDI clock and start / stop to the outputs.
    pub clock: ClockThread,
    idle: Option<LiveSession>,
    running: Option<Running>,
    /// Last failure to open a stream, in words (shown on the Audio page).
    pub status: String,
    dir: Option<PathBuf>,
    last_refresh: Instant,
    /// Samples recorded takes are moved earlier (+) or later (-), on top of the device latency (`AudioEngine::recordOffset`).
    record_offset: i32,
    /// The capture channel names of the chosen input, asked once per chosen input (opening a device to ask is slow, and
    /// a device that is being recorded from may refuse to be asked).
    input_names: Mutex<Option<(String, Vec<String>)>>,
    /// What the capture stream of the chosen input has shown so far: (channels opened, input latency in frames as the
    /// device last reported it). `(0, 0)` until a recording or monitored take has opened the input — like the original,
    /// whose "Open inputs" counts the inputs `AudioEngine::openInputs` has opened.
    capture_seen: Mutex<(usize, u32)>,
    /// The device the open output stream says it is on (`None` = it does not say, or none is open).
    output_on: Option<String>,
    /// The open capture stream: the device it is on and the interface it goes through.
    capture_on: Option<(String, &'static str)>,
}

/// Stands in where the platform has no audio back-end: lists nothing and says why. Never lists devices.
struct NoAudio(String);

impl AudioBackend for NoAudio {
    fn name(&self) -> &'static str {
        "none"
    }
    fn list_devices(&self) -> AudioResult<Vec<DeviceInfo>> {
        Err(AudioError::BackendUnavailable(self.0.clone()))
    }
    fn open_output(
        &self,
        _: Option<&str>,
        _: StreamConfig,
        _: Box<dyn yamaar_audio_io::AudioCallback>,
    ) -> AudioResult<Box<dyn yamaar_audio_io::OutputStream>> {
        Err(AudioError::BackendUnavailable(self.0.clone()))
    }
}

impl DeviceHost {
    /// The operating system's back-ends; choices are read from (and later written to) `dir`.
    pub fn real(dir: Option<PathBuf>) -> DeviceHost {
        let audio = yamaar_audio_io::default_backend()
            .unwrap_or_else(|e| Box::new(NoAudio(e.to_string())) as Box<dyn AudioBackend>);
        Self::with_backends(audio, yamaar_midi_io::default_backend(), dir)
    }

    pub fn with_backends(
        audio: Box<dyn AudioBackend>,
        midi: Box<dyn MidiBackend>,
        dir: Option<PathBuf>,
    ) -> DeviceHost {
        let setup = dir.as_deref().map(io::load_audio_setup).unwrap_or_default();
        let record_offset = dir.as_deref().map_or(0, io::load_record_offset);
        let disabled = dir
            .as_deref()
            .map(io::load_midi_disabled)
            .unwrap_or_default();
        let target = Arc::new(NoteTarget::default());
        let out = Arc::new(MidiOut::new());
        target.set_out(out.clone());
        let options = dir
            .as_deref()
            .map(io::load_midi_options)
            .unwrap_or_default();
        target.set_options(options);
        let clock = ClockThread::spawn(out.clone());
        clock
            .shared
            .enabled
            .store(options.send_clock, std::sync::atomic::Ordering::Release);
        let t2 = target.clone();
        let mut midi = MidiDevices::new(midi, disabled, Arc::new(move |d, m| t2.midi(d, m)));
        midi.refresh();
        DeviceHost {
            audio: Manager::new(audio, setup),
            midi,
            target,
            out,
            out_open: Vec::new(),
            options,
            clock,
            idle: None,
            running: None,
            status: String::new(),
            dir,
            last_refresh: Instant::now(),
            record_offset,
            input_names: Mutex::new(None),
            capture_seen: Mutex::new((0, 0)),
            output_on: None,
            capture_on: None,
        }
    }

    /// Opens the output port `id` for sending when it is listed and not open yet. Returns false when it cannot be used.
    pub fn ensure_output(&mut self, id: &str) -> bool {
        if self.out_open.iter().any(|o| o == id) {
            return true;
        }
        if !self.midi.outputs().iter().any(|o| o.id == id && o.present) {
            return false;
        }
        match self.midi.open_output(id) {
            Ok(p) => {
                self.out.open(id, p);
                self.out_open.push(id.to_string());
                true
            }
            Err(e) => {
                self.status = format!("MIDI output {id}: {e}");
                false
            }
        }
    }

    /// A message the playing project sends to the output `id` (opened on first use). A port that cannot be opened drops it.
    pub fn send_playback(&mut self, id: &str, bytes: &[u8]) {
        if self.ensure_output(id) {
            self.out.send(id, bytes);
        }
    }

    /// Forgets the ports whose device has gone, so that they are opened again when it returns.
    pub fn drop_missing_outputs(&mut self) {
        let gone: Vec<String> = self
            .out_open
            .iter()
            .filter(|id| {
                !self
                    .midi
                    .outputs()
                    .iter()
                    .any(|o| &o.id == *id && o.present)
            })
            .cloned()
            .collect();
        for id in gone {
            self.out.close(&id);
            self.out_open.retain(|o| *o != id);
        }
    }

    pub fn record_offset(&self) -> i32 {
        self.record_offset
    }

    /// Sets and saves the recording offset (limited to +-100000 samples).
    pub fn set_record_offset(&mut self, samples: i32) {
        self.record_offset = samples.clamp(-100_000, 100_000);
        if let Err(e) = self.save_audio() {
            self.status = e;
        }
    }

    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    // ---- streams ----

    /// A stream config for a resolved setup (stereo output).
    pub fn config_of(r: &Resolved) -> StreamConfig {
        StreamConfig {
            sample_rate: r.sample_rate,
            channels: 2,
            period_frames: r.buffer,
        }
    }

    /// Notes-only stream (no project). Replaces nothing: call `drop_idle` first.
    pub fn start_idle(&mut self, r: &Resolved) -> Result<(), String> {
        let mut s = LiveSession::open(
            self.audio.backend(),
            r.device.as_deref(),
            Self::config_of(r),
            None,
        )
        .map_err(|e| e.to_string())?;
        s.start().map_err(|e| e.to_string())?;
        self.target.set_sender(Some(s.control.notes.clone()));
        self.idle = Some(s);
        self.record_running(r);
        Ok(())
    }

    pub fn drop_idle(&mut self) {
        self.target.all_off();
        self.target.set_sender(None);
        self.idle = None;
        self.running = None;
        self.output_on = None;
    }

    pub fn has_idle(&self) -> bool {
        self.idle.is_some()
    }

    /// The shell opened a stream with `r`. Its latency is not copied here: Studio Status reads the live stream.
    pub fn record_running(&mut self, r: &Resolved) {
        let device_name = self.device_name(r.device.as_deref());
        self.output_on = None;
        self.running = Some(Running {
            setup: r.clone(),
            device_name,
        });
    }

    /// The output latency of the notes-only stream, with where the figure comes from (`None` when no such stream runs).
    pub fn idle_latency(&self) -> Option<(u32, yamaar_audio_io::LatencySource)> {
        self.idle
            .as_ref()
            .map(|s| (s.latency_frames(), s.latency_source()))
    }

    pub fn clear_running(&mut self) {
        self.running = None;
        self.output_on = None;
    }

    /// A fatal stream error of the idle stream, if any.
    pub fn poll_idle(&mut self) -> Option<String> {
        self.idle
            .as_mut()
            .and_then(|s| s.update())
            .map(|e| e.to_string())
    }

    /// What the open streams say about their devices, each frame. True when it changed (the pages have to follow).
    pub fn note_streams(
        &mut self,
        output: Option<String>,
        capture: Option<(String, &'static str)>,
    ) -> bool {
        let changed = self.output_on != output || self.capture_on != capture;
        self.output_on = output;
        self.capture_on = capture;
        changed
    }

    /// The device the notes-only stream says it is on.
    pub fn idle_device(&self) -> Option<String> {
        self.idle.as_ref().and_then(|s| s.device_id())
    }

    /// `Default Output` runs on ALSA's own default although a sound service with a real default device is there now (it was
    /// started after the program): the stream belongs on that device.
    pub fn default_moved_to_service(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| r.setup.device.is_none())
            && self.output_on.as_deref() == Some(SYSTEM_DEFAULT)
            && self.audio.default_entry(Direction::Output).is_some()
    }

    /// The name of the device that really plays; `None` when nothing runs.
    pub fn active_output(&self) -> Option<String> {
        let r = self.running.as_ref()?;
        Some(match (&self.output_on, &r.setup.device) {
            (Some(on), _) if on == SYSTEM_DEFAULT => "the system default device".into(),
            (Some(on), Some(chosen)) if on == chosen => r.device_name.clone(),
            (Some(on), _) => self.audio.name_of(Direction::Output, on),
            (None, Some(_)) => r.device_name.clone(),
            (None, None) => self.device_name(None),
        })
    }

    fn device_name(&self, id: Option<&str>) -> String {
        let list = self.audio.outputs();
        match id {
            Some(i) => list.iter().find(|e| e.id == i).map(|e| e.name.clone()),
            None => self
                .audio
                .default_entry(Direction::Output)
                .map(|e| e.name.clone()),
        }
        .unwrap_or_else(|| "the system default device".into())
    }

    // ---- hot-plug ----

    /// Every 1.5 s: list the devices again. True when something the pages show changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if now.duration_since(self.last_refresh) < REFRESH_EVERY {
            return false;
        }
        self.last_refresh = now;
        let a = self.audio.poll();
        let m = self.midi.refresh();
        a || m
    }

    /// The next `tick` lists the devices again, whatever the clock says.
    pub fn make_refresh_due(&mut self) {
        self.last_refresh = Instant::now()
            .checked_sub(REFRESH_EVERY * 2)
            .unwrap_or_else(Instant::now);
    }

    pub fn refresh_now(&mut self) -> bool {
        let a = self.audio.refresh();
        let m = self.midi.refresh();
        a || m
    }

    /// The running stream's device is not the one the settings now resolve to (it was unplugged, or came back).
    pub fn stream_is_stale(&self) -> bool {
        match &self.running {
            Some(r) => self.audio.resolve().device != r.setup.device,
            None => false,
        }
    }

    // ---- choices ----

    /// A change from the Audio page. Nothing is changed when it does not validate. The caller applies the stream and
    /// calls `save_audio` once that worked, or `restore` when it did not.
    pub fn choose(&mut self, c: Choice) -> Result<Setup, String> {
        self.forget_input_names();
        self.audio.choose(c)
    }

    /// The Audio Output Device box: `None` = `Default Output`, else the line among the devices as shown.
    pub fn choose_output_index(&mut self, i: Option<usize>) -> Result<Setup, String> {
        let id = self.shown_id(Direction::Output, i, "no such audio device")?;
        self.choose(Choice::Device(id))
    }

    /// The Audio Input Device box: `None` = `No Input`, else the line among the devices as shown.
    pub fn choose_input_index(&mut self, i: Option<usize>) -> Result<Setup, String> {
        let id = self.shown_id(Direction::Input, i, "no such audio input")?;
        self.choose(Choice::Input(id))
    }

    fn shown_id(
        &self,
        d: Direction,
        i: Option<usize>,
        none: &str,
    ) -> Result<Option<String>, String> {
        let Some(i) = i else {
            return Ok(None);
        };
        let row = self.audio.rows(d).into_iter().nth(i).ok_or(none)?;
        match row.id {
            Some(id) => Ok(Some(id)),
            None => Err(format!("\"{}\" is not available", row.label)),
        }
    }

    /// Tells the Audio page what an open capture stream reports. A latency of 0 means "not known yet" and keeps the last one.
    pub fn note_capture(&self, channels: usize, latency_frames: u32) {
        let mut seen = self.capture_seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.0 = channels;
        if latency_frames > 0 {
            seen.1 = latency_frames;
        }
    }

    fn capture_seen(&self) -> (usize, u32) {
        *self.capture_seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn forget_input_names(&self) {
        *self.capture_seen.lock().unwrap_or_else(|e| e.into_inner()) = (0, 0);
        if let Ok(mut c) = self.input_names.lock() {
            *c = None;
        }
    }

    /// Names of the capture channels of the chosen device (what the track input menus list); empty = none chosen or
    /// not connected or the device could not be asked. An empty text means the back-end knows no name for the channel.
    pub fn input_channel_names(&self) -> Vec<String> {
        let Some(id) = self.audio.resolve().input else {
            return Vec::new();
        };
        let Ok(mut cache) = self.input_names.lock() else {
            return Vec::new();
        };
        if let Some((cached, names)) = cache.as_ref() {
            if *cached == id {
                return names.clone();
            }
        }
        let names = self
            .audio
            .backend()
            .input_channel_names(Some(&id))
            .unwrap_or_default();
        *cache = Some((id, names.clone()));
        names
    }

    /// Channels of the chosen capture device; 0 = none chosen or not connected.
    pub fn input_channel_count(&self) -> usize {
        self.input_channel_names().len()
    }

    /// The stream config for capturing from the chosen input: every channel the device offers (the original opens all).
    pub fn capture_config(&self, r: &Resolved) -> StreamConfig {
        StreamConfig {
            channels: self.input_channel_count().clamp(1, 32) as u16,
            ..Self::config_of(r)
        }
    }

    /// Opens the chosen input (stereo, the resolved rate and buffer) and feeds it to `recorder`. The stream is
    /// returned stopped; the caller starts it and drops it to close the device.
    pub fn open_capture(
        &self,
        recorder: Arc<Recorder>,
        transport: TransportProbe,
    ) -> Result<Box<dyn InputStream>, String> {
        self.open_capture_with(recorder, transport, None)
    }

    /// Input monitoring without a recording: the chosen input feeds only `ring` (the playback stream plays it).
    pub fn open_monitor(&self, ring: Arc<MonitorRing>) -> Result<Box<dyn InputStream>, String> {
        self.open_capture_with(
            Arc::new(Recorder::new()),
            Box::new(|_| (0, false)),
            Some(ring),
        )
    }

    /// [`open_capture`](Self::open_capture) that also hands every chunk to `monitor` (a recording that is monitored).
    pub fn open_capture_with(
        &self,
        recorder: Arc<Recorder>,
        transport: TransportProbe,
        monitor: Option<Arc<MonitorRing>>,
    ) -> Result<Box<dyn InputStream>, String> {
        let r = self.audio.resolve();
        let Some(input) = r.input.clone() else {
            return Err("No audio input is chosen (Settings > Audio).".into());
        };
        let cfg = self.capture_config(&r);
        let mut feed = RecorderFeed::new(
            recorder,
            transport,
            cfg.channels as usize,
            cfg.period_frames as usize,
        );
        if let Some(ring) = monitor {
            ring.clear();
            ring.set_prefill(cfg.period_frames);
            feed = feed.with_monitor(ring);
        }
        self.audio
            .backend()
            .open_input(Some(&input), cfg, Box::new(feed))
            .map_err(|e| e.to_string())
    }

    pub fn restore(&mut self, s: Setup) {
        self.audio.wanted = s;
        self.audio.refresh();
    }

    pub fn save_audio(&mut self) -> Result<(), String> {
        match &self.dir {
            Some(d) => io::save_audio_setup(d, &self.audio.wanted, self.record_offset)
                .map_err(|e| format!("could not save: {e}")),
            None => Ok(()),
        }
    }

    /// Applies and saves the MIDI page's options (channel, clock, thru). A save error is returned; the options still apply.
    pub fn set_midi_options(&mut self, o: MidiOptions) -> Result<(), String> {
        use std::sync::atomic::Ordering::Release;
        self.options = o;
        self.target.set_options(o);
        self.clock.shared.enabled.store(o.send_clock, Release);
        if !o.thru && !o.send_clock {
            self.target.set_thru_targets(Vec::new());
            *self
                .clock
                .shared
                .targets
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Vec::new();
        }
        match &self.dir {
            Some(d) => io::save_midi_options(d, &o).map_err(|e| format!("could not save: {e}")),
            None => Ok(()),
        }
    }

    /// Once per frame: which outputs thru and clock use now (opened on demand, so a device that comes back is picked up and
    /// one that went away is dropped), and the transport the clock follows.
    pub fn drive_midi_options(
        &mut self,
        routed: &[String],
        playing: bool,
        bpm: f64,
        at_start: bool,
    ) {
        use std::sync::atomic::Ordering::Release;
        // at_start first: the clock thread reads it at the moment it sees `playing` turn on
        self.clock.shared.at_start.store(at_start, Release);
        self.clock.shared.playing.store(playing, Release);
        self.clock.shared.set_bpm(bpm);
        if !self.options.thru && !self.options.send_clock {
            return;
        }
        let outs: Vec<(String, String, bool)> = self
            .midi
            .outputs()
            .iter()
            .map(|o| (o.id.clone(), o.name.clone(), o.present))
            .collect();
        let ins: Vec<String> = self
            .midi
            .inputs()
            .iter()
            .filter(|i| i.enabled && i.present)
            .map(|i| i.name.clone())
            .collect();
        let mut targets = crate::midi_options::thru_targets(&outs, &ins, routed);
        targets.retain(|id| self.ensure_output(id));
        if self.options.thru {
            self.target.set_thru_targets(targets.clone());
        }
        *self
            .clock
            .shared
            .targets
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = if self.options.send_clock {
            targets
        } else {
            Vec::new()
        };
    }

    pub fn set_midi_input(&mut self, index: usize, on: bool) -> Result<(), String> {
        let ids = self.midi.set_enabled(index, on)?.to_vec();
        match &self.dir {
            Some(d) => io::save_midi_disabled(d, &ids).map_err(|e| format!("could not save: {e}")),
            None => Ok(()),
        }
    }

    // ---- what the pages show ----

    /// `live_output` is the output stream's latency now and where it comes from (the shell reads it from the open stream).
    pub fn audio_view(
        &self,
        live_output: Option<(u32, yamaar_audio_io::LatencySource)>,
    ) -> AudioView {
        // (texts, usable now, line of the chosen one)
        let lines = |d: Direction| {
            let rows = self.audio.rows(d);
            let chosen = self.audio.wanted.id(d).cloned();
            let at = rows.iter().position(|r| r.id.is_some() && r.id == chosen);
            let text = |r: &Row| match (&r.id, r.available) {
                (_, true) => r.label.clone(),
                (Some(_), false) => format!("{}  (not connected)", r.label),
                (None, false) => format!("{}  (not available)", r.label),
            };
            let ok: Vec<bool> = rows.iter().map(|r| r.available).collect();
            (rows.iter().map(text).collect::<Vec<_>>(), ok, at, rows)
        };
        let (outputs, outputs_ok, output, _) = lines(Direction::Output);
        let (inputs_found, inputs_ok, input, input_rows) = lines(Direction::Input);
        let default_in = self
            .audio
            .default_entry(Direction::Input)
            .map(|e| e.id.clone());
        let input_default = input_rows
            .iter()
            .position(|r| r.available && r.id == default_in)
            .or_else(|| input_rows.iter().position(|r| r.available));
        let caps = self.audio.capabilities().clone().unwrap_or_default();
        let (rate, buffer) = match &self.running {
            Some(r) => (r.setup.sample_rate, r.setup.buffer),
            None => (self.audio.wanted.sample_rate, self.audio.wanted.buffer),
        };
        let info = match &self.running {
            Some(r) => {
                let ms = |f: u32| f as f64 * 1000.0 / r.setup.sample_rate.max(1) as f64;
                let mut s = format!(
                    "Running on \"{}\" at {} Hz with a buffer of {} samples ({:.1} ms).",
                    self.active_output().unwrap_or_default(),
                    r.setup.sample_rate,
                    r.setup.buffer,
                    ms(r.setup.buffer),
                );
                let (open_inputs, input_latency) = self.capture_seen();
                let output_frames = live_output.map_or(0, |(frames, _)| frames);
                s.push_str(&latency_text(
                    r.setup.sample_rate,
                    output_frames,
                    input_latency,
                    self.record_offset,
                    open_inputs,
                ));
                let playing = match self.output_on.as_ref().or(r.setup.device.as_ref()) {
                    Some(id) => self.audio.outputs().iter().find(|e| &e.id == id),
                    None => self.audio.default_entry(Direction::Output),
                };
                if let (Some(on), Some(chosen)) = (&self.output_on, &r.setup.device) {
                    if on != chosen {
                        s.push_str(&format!(
                            "\nThis is not the chosen device: the system put the sound there instead of \"{}\".",
                            r.device_name
                        ));
                    }
                }
                match playing.map(|e| e.kind) {
                    Some(DeviceKind::Virtual) => {
                        s.push_str("\nThis output is a virtual device, not hardware.")
                    }
                    Some(DeviceKind::Pseudo) => {
                        s.push_str("\nThis output is not a device: nothing can be heard on it.")
                    }
                    _ => {}
                }
                if let Some(n) = &r.setup.note {
                    s.push_str(&format!("\nNote: {n}"));
                }
                if !self.status.is_empty() {
                    s.push_str(&format!("\n{}", self.status));
                }
                s
            }
            None => {
                let mut why: Vec<String> = Vec::new();
                if let Some(e) = &self.audio.list_error {
                    why.push(e.clone());
                } else if self.audio.outputs().iter().all(|e| !e.present) {
                    why.push("no audio output device was found".into());
                } else if !self.status.is_empty() {
                    why.push(self.status.clone());
                }
                if why.is_empty() {
                    why.push("no stream has been opened".into());
                }
                // what else is wrong with the saved choice
                why.extend(self.audio.resolve().note);
                let why = why.join("\n");
                format!("No audio device is running: {why}")
            }
        };
        AudioView {
            available: true,
            driver: self.audio.backend_name().into(),
            outputs,
            outputs_ok,
            output,
            rates: caps.sample_rates,
            rate,
            buffers: caps.buffer_sizes,
            buffer,
            info,
            inputs_found,
            inputs_ok,
            input,
            input_default,
            input_open: self
                .capture_on
                .as_ref()
                .map(|(id, driver)| (self.audio.name_of(Direction::Input, id), driver.to_string())),
            input_error: self.audio.input_error.clone(),
            rec_offset: self.record_offset,
        }
    }

    pub fn midi_view(&self) -> MidiView {
        MidiView {
            available: true,
            inputs: self
                .midi
                .inputs()
                .iter()
                .map(|d| MidiInputRow {
                    label: match (&d.error, d.present) {
                        (_, false) => format!("{}  (not connected)", d.name),
                        (Some(_), true) => format!("{}  (cannot be opened)", d.name),
                        _ => d.name.clone(),
                    },
                    enabled: d.enabled,
                    selectable: d.present,
                })
                .collect(),
            outputs: self
                .midi
                .outputs()
                .iter()
                .filter(|o| o.present)
                .map(|o| o.name.clone())
                .collect(),
            problems: self
                .midi
                .inputs()
                .iter()
                .filter(|d| d.present)
                .filter_map(|d| d.error.as_ref().map(|e| format!("{}: {e}", d.name)))
                .collect(),
            error: self.midi.list_error().map(str::to_string),
            playing: self.target.ready(),
            channel: self.options.channel,
            send_clock: self.options.send_clock,
            thru: self.options.thru,
        }
    }
}

/// The two latency lines of the Audio page, in the original's words (`SettingsPanel::updateInfo`): the device latencies, the
/// distance recorded takes are moved (recording offset + input latency + output latency) and the number of open inputs.
pub fn latency_text(
    rate: u32,
    output_frames: u32,
    input_frames: u32,
    record_offset: i32,
    open_inputs: usize,
) -> String {
    let rate = rate.max(1) as f64;
    let ms = |frames: i64| format!("{:.1} ms", frames as f64 * 1000.0 / rate);
    let moved = record_offset as i64 + input_frames as i64 + output_frames as i64;
    format!(
        "\nOutput latency {}, input latency {} (Studio Status shows whether the output figure is measured or estimated; the input figure's source is not shown).\nRecorded takes are moved by {moved} samples ({}).  Open inputs: {open_inputs}",
        ms(output_frames as i64),
        ms(input_frames as i64),
        ms(moved)
    )
}

#[cfg(test)]
mod latency_text_tests {
    use super::latency_text;

    #[test]
    fn uses_the_originals_wording_and_adds_up_the_move() {
        assert_eq!(
            latency_text(48_000, 480, 240, 48, 2),
            "\nOutput latency 10.0 ms, input latency 5.0 ms (Studio Status shows whether the output figure is measured or estimated; the input figure's source is not shown).\nRecorded takes are moved by 768 samples (16.0 ms).  Open inputs: 2"
        );
    }

    #[test]
    fn a_negative_offset_can_shrink_the_move() {
        assert!(latency_text(44_100, 0, 0, -441, 0).contains("moved by -441 samples (-10.0 ms)"));
    }
}

#[cfg(test)]
mod instrument_channel_tests {
    use super::{LiveSpec, NoteTarget};
    use crate::midi_input_filter::InputFilter;
    use std::sync::{Arc, Mutex};
    use yamaar_audio_io::live::LiveEngine;
    use yamaar_audio_io::AudioCallback;
    use yamaar_engine::hosted::{HostBlock, HostedFx, HostedRequest, PluginProvider};
    use yamaar_engine::offline::Renderer;
    use yamaar_engine::{MemorySources, RenderSettings};
    use yamaar_midi_io::Message;
    use yamaar_model::{Effect, EffectKind, Project, Track, TrackKind};

    /// An instrument that writes down the channel of every event it is given.
    #[derive(Clone, Default)]
    struct Channels(Arc<Mutex<Vec<u8>>>);

    impl HostedFx for Channels {
        fn process_hosted(&mut self, _: &mut [f32], _: &mut [f32], block: &HostBlock) {
            let mut seen = self.0.lock().unwrap();
            seen.extend(block.events.iter().map(|e| e.channel));
        }
        fn latency_frames(&self) -> u32 {
            0
        }
        fn tail_frames(&self) -> u32 {
            0
        }
        fn reset(&mut self) {}
        fn is_instrument(&self) -> bool {
            true
        }
        fn param_id_at(&self, _: usize) -> Option<u32> {
            None
        }
        fn has_param(&self, _: u32) -> bool {
            false
        }
    }

    impl PluginProvider for Channels {
        fn create(&self, _: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
            Ok(Box::new(self.clone()))
        }
    }

    /// A keyboard may transmit on any channel. The notes reach the instrument on the first one, so the pedal and the other
    /// controllers have to arrive on that one too: a plug-in keeps each channel to itself.
    #[test]
    fn a_keyboard_on_another_channel_reaches_the_instrument_on_one_channel() {
        let mut p = Project::new("p", "P");
        let mut t = Track::new(1, "Keys", TrackKind::Midi);
        t.armed = true;
        t.midi_input = "all".into();
        t.effects
            .push(Effect::new(1, EffectKind::Plugin, Vec::new()));
        p.tracks = vec![t, Track::new(9, "Master", TrackKind::Master)];
        let seen = Channels::default();
        let r = Renderer::new_shared_with(
            &p,
            &MemorySources::new(),
            &RenderSettings::default(),
            Some(&seen),
        );
        let (mut engine, ctl) = LiveEngine::new(Some(r), 48000);
        let target = NoteTarget::default();
        target.set_sender(Some(ctl.notes.clone()));
        target.set_tracks(&[LiveSpec {
            track: 1,
            filter: InputFilter::default(),
            route: None,
        }]);
        // on channel 6: pedal, note, bend, channel pressure
        for (status, d1, d2) in [
            (0xB5, 64, 127),
            (0x95, 60, 100),
            (0xE5, 0, 90),
            (0xD5, 40, 0),
            (0x85, 60, 0),
        ] {
            target.midi(None, Message::new(status, d1, d2));
        }
        engine.process(&mut [0.0f32; 512], 2);
        let seen = seen.0.lock().unwrap();
        assert!(seen.len() >= 5, "{seen:?}");
        assert!(seen.iter().all(|c| *c == 0), "{seen:?}");
    }
}

#[cfg(test)]
mod thru_release_tests {
    use super::NoteTarget;
    use crate::midi_options::MidiOptions;
    use crate::midi_out::MidiOut;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::Arc;
    use std::time::Duration;
    use yamaar_midi_io::Message;

    struct Sink(Sender<Vec<u8>>);

    impl yamaar_midi_io::OutputHandle for Sink {
        fn send(&mut self, b: &[u8]) -> bool {
            self.0.send(b.to_vec()).is_ok()
        }
        fn lost(&self) -> bool {
            false
        }
    }

    /// The device thru plays must not be left with a pedal down or a bent pitch when thru ends.
    #[test]
    fn switching_thru_off_lets_go_of_the_pedal_and_the_pitch_wheel() {
        let (tx, rx) = channel();
        let out = Arc::new(MidiOut::new());
        out.open("p", Box::new(Sink(tx)));
        let target = NoteTarget::default();
        target.set_out(out);
        target.set_options(MidiOptions {
            thru: true,
            ..MidiOptions::default()
        });
        target.set_thru_targets(vec!["p".into()]);
        let played = [
            (0xB1, 64, 127),
            (0xB1, 66, 127),
            (0x91, 60, 100),
            (0xE1, 0, 100),
        ];
        for (status, d1, d2) in played {
            target.midi(None, Message::new(status, d1, d2));
        }
        target.set_thru_targets(Vec::new());
        let mut got = Vec::new();
        while let Ok(b) = rx.recv_timeout(Duration::from_millis(300)) {
            got.push(b);
        }
        for off in [[0x81, 60, 0], [0xB1, 64, 0], [0xB1, 66, 0], [0xE1, 0, 64]] {
            assert!(got.contains(&off.to_vec()), "{off:?} in {got:?}");
        }
    }

    /// The same on every one of the 16 channels at once: thru off ends every note, pedal and bend it started.
    #[test]
    fn switching_thru_off_lets_go_on_all_sixteen_channels() {
        let (tx, rx) = channel();
        let out = Arc::new(MidiOut::new());
        out.open("p", Box::new(Sink(tx)));
        let target = NoteTarget::default();
        target.set_out(out);
        target.set_options(MidiOptions {
            thru: true,
            ..MidiOptions::default()
        });
        target.set_thru_targets(vec!["p".into()]);
        for ch in 0..16u8 {
            for (status, d1, d2) in [
                (0x90, 60, 100),
                (0xB0, 64, 127),
                (0xB0, 66, 127),
                (0xE0, 1, 70),
            ] {
                target.midi(None, Message::new(status | ch, d1, d2));
            }
            // (the output thread takes one channel's messages before the next are queued)
            for _ in 0..4 {
                rx.recv_timeout(Duration::from_secs(2)).expect("forwarded");
            }
        }
        target.set_thru_targets(Vec::new());
        let mut got = Vec::new();
        while let Ok(b) = rx.recv_timeout(Duration::from_millis(500)) {
            got.push(b);
        }
        for ch in 0..16u8 {
            for off in [
                [0x80 | ch, 60, 0],
                [0xB0 | ch, 64, 0],
                [0xB0 | ch, 66, 0],
                [0xE0 | ch, 0, 64],
            ] {
                assert!(got.contains(&off.to_vec()), "{off:?} in {got:?}");
            }
        }
    }
}

#[cfg(test)]
mod controller_tests {
    use super::controller_event;
    use yamaar_audio_io::NoteEvent;
    use yamaar_midi_io::Message;

    #[test]
    fn channel_voice_messages_become_controller_events() {
        let m = |s, a, b| controller_event(Message::new(s, a, b));
        assert_eq!(
            m(0xB2, 64, 127),
            Some(NoteEvent::Cc {
                channel: 2,
                cc: 64,
                value: 127
            })
        );
        assert_eq!(
            m(0xE0, 0x7f, 0x7f),
            Some(NoteEvent::Bend {
                channel: 0,
                value: 16383
            })
        );
        assert_eq!(
            m(0xE5, 0, 0x40),
            Some(NoteEvent::Bend {
                channel: 5,
                value: 8192
            }),
            "centre = 0x2000"
        );
        assert_eq!(
            m(0xDF, 33, 0),
            Some(NoteEvent::Pressure {
                channel: 15,
                value: 33
            })
        );
        assert_eq!(
            m(0xA1, 60, 90),
            Some(NoteEvent::PolyPressure {
                channel: 1,
                pitch: 60,
                value: 90
            })
        );
        assert_eq!(m(0x90, 60, 100), None, "notes are not controllers");
        assert_eq!(
            m(0xC3, 5, 0),
            Some(NoteEvent::Program {
                channel: 3,
                program: 5
            }),
            "program change is forwarded"
        );
    }
}
