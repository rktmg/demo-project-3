//! The life of a hosted plug-in that is removed, replaced or bypassed while the live engine plays: how long it goes on
//! being run, what it is told about keys and the pedal, that it comes back as it was on an undo, that the callback
//! neither allocates nor frees through any of it, and that many edits in a row leave nothing behind. The plug-ins are
//! fakes and the signals synthetic: no third-party plug-in is involved.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use yamaar_audio_io::live::{LiveControl, LiveEngine};
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, NoteEvent};
use yamaar_engine::hosted::{HostBlock, HostEventKind, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::offline::Renderer;
use yamaar_engine::probe::Memory;
use yamaar_engine::{MemorySources, RenderSettings};
use yamaar_model::{Effect, EffectKind, Project, Track, TrackKind};

const RATE: u32 = 48000;
const BLOCK: usize = 64;
const SECOND: usize = RATE as usize;

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
    static TOUCHED_THE_HEAP: Cell<u32> = const { Cell::new(0) };
}

struct Watching;

fn count() {
    if IN_CALLBACK.with(Cell::get) {
        TOUCHED_THE_HEAP.with(|n| n.set(n.get() + 1));
    }
}

unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count();
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        count();
        System.realloc(p, l, new)
    }
}

#[global_allocator]
static ALLOCATOR: Watching = Watching;

#[derive(Clone, Copy, PartialEq)]
enum Does {
    /// An echo of 50 ms with a feedback of 0.5.
    Echo,
    /// The same without any loss: it never ends by itself.
    Endless,
    /// Adds a tone of its own, whatever it is given.
    Hum,
    Half,
    /// Passes its input on `LATE` frames later, and says so.
    Late,
    /// An instrument: a level for every key that sounds, falling away slowly once it is let go.
    Play,
}

const DELAY: usize = 2400;
const LATE: usize = 2000;

struct State {
    does: Does,
    line: VecDeque<f32>,
    /// Times it was run.
    calls: usize,
    down: Vec<u8>,
    sustained: Vec<u8>,
    pedal: bool,
    /// The channels whose sustain and sostenuto pedals are down, and where each channel's pitch wheel is.
    sustains: u16,
    sostenutos: u16,
    bends: [u16; 16],
    level: f32,
    phase: f32,
    /// What was measured of it, and whether it has stopped working.
    memory: Option<Memory>,
    failed: bool,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<State>>);

impl Fake {
    fn new(does: Does) -> Fake {
        let length = match does {
            Does::Echo | Does::Endless => DELAY,
            Does::Late => LATE,
            _ => 0,
        };
        let mut down = Vec::with_capacity(256);
        down.clear();
        Fake(Arc::new(Mutex::new(State {
            does,
            line: {
                // (room for the one more it holds while a sample passes through)
                let mut line = VecDeque::with_capacity(length + 1);
                line.extend(std::iter::repeat_n(0.0, length));
                line
            },
            calls: 0,
            down,
            sustained: Vec::with_capacity(256),
            pedal: false,
            sustains: 0,
            sostenutos: 0,
            bends: [8192; 16],
            level: 0.0,
            phase: 0.0,
            memory: None,
            failed: false,
        })))
    }

    fn calls(&self) -> usize {
        self.0.lock().unwrap().calls
    }

    fn sounding(&self) -> usize {
        let s = self.0.lock().unwrap();
        s.down.len() + s.sustained.len()
    }

    fn pedal(&self) -> bool {
        self.0.lock().unwrap().pedal
    }

    /// The channels it believes to have a pedal down or the wheel off centre.
    fn moved(&self) -> (u16, u16, u16) {
        let s = self.0.lock().unwrap();
        let bent = s
            .bends
            .iter()
            .enumerate()
            .filter(|(_, b)| **b != 8192)
            .fold(0, |m, (c, _)| m | 1 << c);
        (s.sustains, s.sostenutos, bent)
    }
}

impl HostedFx for Fake {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        let mut s = self.0.lock().unwrap();
        let s = &mut *s;
        s.calls += 1;
        for e in block.events {
            let bit = 1u16 << (e.channel & 15);
            match e.kind {
                HostEventKind::ControlChange { cc: 66, value } => {
                    s.sostenutos = if value >= 64 {
                        s.sostenutos | bit
                    } else {
                        s.sostenutos & !bit
                    };
                }
                HostEventKind::PitchBend { value } => s.bends[usize::from(e.channel & 15)] = value,
                HostEventKind::NoteOn { pitch, .. } => {
                    s.sustained.retain(|p| *p != pitch);
                    s.down.push(pitch);
                }
                HostEventKind::NoteOff { pitch, .. } => {
                    let was = s.down.len();
                    s.down.retain(|p| *p != pitch);
                    if s.pedal && s.down.len() < was {
                        s.sustained.push(pitch);
                    }
                }
                HostEventKind::AllNotesOff => {
                    s.down.clear();
                    s.sustained.clear();
                }
                HostEventKind::ControlChange { cc: 64, value } => {
                    s.pedal = value >= 64;
                    s.sustains = if s.pedal {
                        s.sustains | bit
                    } else {
                        s.sustains & !bit
                    };
                    if !s.pedal {
                        s.sustained.clear();
                    }
                }
                _ => {}
            }
        }
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let x = *a;
            *a = match s.does {
                Does::Echo | Does::Endless => {
                    let feedback = if s.does == Does::Echo { 0.5 } else { 1.0 };
                    let wet = s.line.pop_front().unwrap_or(0.0);
                    s.line.push_back(x + wet * feedback);
                    x + wet * 0.5
                }
                Does::Hum => {
                    s.phase = (s.phase + 0.03) % std::f32::consts::TAU;
                    x + 0.1 * s.phase.sin()
                }
                Does::Half => x * 0.5,
                Does::Late => {
                    s.line.push_back(x);
                    s.line.pop_front().unwrap_or(0.0)
                }
                Does::Play => {
                    let held = (s.down.len() + s.sustained.len()) as f32 * 0.1;
                    s.level = held.max(s.level * 0.9998);
                    s.level
                }
            };
            *b = *a;
        }
    }
    fn latency_frames(&self) -> u32 {
        if self.0.lock().unwrap().does == Does::Late {
            LATE as u32
        } else {
            0
        }
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn keeps_tail(&self) -> bool {
        true
    }
    fn memory(&self) -> Option<Memory> {
        self.0.lock().unwrap().memory
    }
    fn failed(&self) -> bool {
        self.0.lock().unwrap().failed
    }
    fn reset(&mut self) {
        let mut s = self.0.lock().unwrap();
        s.down.clear();
        s.sustained.clear();
        s.pedal = false;
        s.level = 0.0;
        s.line.iter_mut().for_each(|x| *x = 0.0);
    }
    fn is_instrument(&self) -> bool {
        self.0.lock().unwrap().does == Does::Play
    }
    fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
    fn param_id_at(&self, _: usize) -> Option<u32> {
        None
    }
    fn has_param(&self, _: u32) -> bool {
        false
    }
}

/// One instance per effect id, as the live provider has it.
struct Rig(Vec<(i64, Fake)>);

impl Rig {
    fn of(plugins: &[(i64, Does)]) -> Rig {
        Rig(plugins.iter().map(|(i, d)| (*i, Fake::new(*d))).collect())
    }

    fn fake(&self, id: i64) -> Fake {
        self.0.iter().find(|(i, _)| *i == id).unwrap().1.clone()
    }
}

impl PluginProvider for Rig {
    fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        let (_, f) = self
            .0
            .iter()
            .find(|(id, _)| *id == req.effect.id)
            .ok_or("no such plug-in")?;
        Ok(Box::new(f.clone()))
    }
}

/// A singer on a monitored track with `effects`, as (id, bypassed).
fn singer(effects: &[(i64, bool)]) -> Project {
    let mut t = Track::new(1, "Vox", TrackKind::Audio);
    t.armed = true;
    t.monitor_input = true;
    put(&mut t, effects);
    project(t)
}

/// A keyboard player on a MIDI track with `effects`.
fn player(effects: &[(i64, bool)]) -> Project {
    let mut t = Track::new(1, "Keys", TrackKind::Midi);
    t.armed = true;
    t.midi_input = "all".into();
    put(&mut t, effects);
    project(t)
}

fn put(t: &mut Track, effects: &[(i64, bool)]) {
    for (id, bypassed) in effects {
        let mut e = Effect::new(*id, EffectKind::Plugin, Vec::new());
        e.bypassed = *bypassed;
        t.effects.push(e);
    }
}

fn project(t: Track) -> Project {
    let mut p = Project::new("p", "P");
    p.tracks = vec![t, Track::new(9, "Master", TrackKind::Master)];
    p
}

fn build(p: &Project, rig: &Rig) -> Renderer<'static> {
    let settings = RenderSettings {
        sample_rate: RATE,
        tail_seconds: 600.0,
        ..Default::default()
    };
    let mut r = Renderer::new_shared_with(p, &MemorySources::new(), &settings, Some(rig));
    r.enable_monitoring(p, 2);
    r
}

struct Live {
    engine: LiveEngine,
    ctl: LiveControl,
    /// Frames the microphone has delivered.
    at: usize,
}

impl Live {
    fn new(r: Renderer<'static>) -> Live {
        let (engine, ctl) = LiveEngine::new(Some(r), RATE);
        ctl.monitor.set_prefill(BLOCK as u32);
        ctl.transport.play();
        Live { engine, ctl, at: 0 }
    }

    /// The left channel of the next `frames` (rounded down to whole blocks); the microphone delivers `mic`.
    fn run(&mut self, frames: usize, mic: &dyn Fn(usize) -> f32) -> Vec<f32> {
        let mut all = Vec::with_capacity(frames);
        let mut input = [0.0f32; BLOCK * 2];
        let mut out = [0.0f32; BLOCK * 2];
        for _ in 0..frames / BLOCK {
            for (k, f) in input.chunks_mut(2).enumerate() {
                f.fill(mic(self.at + k));
            }
            self.at += BLOCK;
            self.ctl.monitor.push(&input, 2);
            out.fill(0.0);
            IN_CALLBACK.with(|c| c.set(true));
            self.engine.process(&mut out, 2);
            IN_CALLBACK.with(|c| c.set(false));
            all.extend(out.iter().step_by(2));
        }
        all
    }

    fn submit(&self, p: &Project, rig: &Rig) {
        self.ctl.swap.submit(build(p, rig));
    }

    fn key(&self, pitch: u8) {
        let velocity = 100;
        self.ctl.notes.send_to(1, NoteEvent::On { pitch, velocity });
    }

    fn pedal(&self, value: u8) {
        let e = NoteEvent::Cc {
            channel: 0,
            cc: 64,
            value,
        };
        self.ctl.notes.send_to(1, e);
    }
}

fn heap_was_left_alone() {
    let n = TOUCHED_THE_HEAP.with(Cell::get);
    assert_eq!(n, 0, "the callback allocated or freed {n} times");
}

/// A tone for the first 100 ms of the test, then silence. (Its ends are faded: an edge in its echoes would be a step of
/// the signal itself.)
fn burst(k: usize) -> f32 {
    let edge = (SECOND / 100) as f32;
    let shape = (k as f32 / edge).min((SECOND / 10).saturating_sub(k) as f32 / edge);
    0.4 * shape.min(1.0) * (k as f32 * 0.07).sin()
}

fn silence(_: usize) -> f32 {
    0.0
}

fn tone(k: usize) -> f32 {
    0.2 * (k as f32 * 0.05).sin()
}

fn peak(a: &[f32]) -> f32 {
    a.iter().fold(0.0, |m, x| m.max(x.abs()))
}

fn step(a: &[f32]) -> f32 {
    a.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
}

/// The echo rings on after it is taken out, sample for sample as if it had stayed (the singer is silent by then), comes to
/// rest, and is not run any more after that.
#[test]
fn a_removed_or_bypassed_echo_rings_out_and_is_then_left_alone() {
    let whole = |edit: Option<Project>| {
        let rig = Rig::of(&[(1, Does::Echo)]);
        let mut live = Live::new(build(&singer(&[(1, false)]), &rig));
        let mut heard = live.run(SECOND / 5, &burst);
        if let Some(p) = edit {
            live.submit(&p, &rig);
        }
        heard.extend(live.run(SECOND, &burst));
        (heard, rig, live)
    };
    let stays = whole(None).0;
    assert!(peak(&stays[SECOND / 2..]) > 1e-4, "there is a tail to keep");
    for edit in [singer(&[]), singer(&[(1, true)])] {
        let (heard, rig, mut live) = whole(Some(edit));
        assert!(apart(&heard, &stays) < 1e-5, "{}", apart(&heard, &stays));
        // quiet for long enough: let go
        live.run(6 * SECOND, &burst);
        let calls = rig.fake(1).calls();
        let rest = live.run(SECOND, &burst);
        assert_eq!(rig.fake(1).calls(), calls, "still run");
        assert!(peak(&rest) < 1e-5);
        heap_was_left_alone();
    }
}

/// What the singer sings after a bypass goes past the echo and not into it, and into it again once it is back on.
#[test]
fn a_bypassed_echo_is_given_nothing_new() {
    let rig = Rig::of(&[(1, Does::Echo)]);
    let on = singer(&[(1, false)]);
    let mut live = Live::new(build(&on, &rig));
    live.run(SECOND / 10, &silence);
    live.submit(&singer(&[(1, true)]), &rig);
    live.run(SECOND / 10, &silence);
    // 100 ms of singing while it is off: heard as it is, with no echo of it afterwards
    let from = live.at;
    let sung = |k: usize| if k < from + SECOND / 10 { tone(k) } else { 0.0 };
    let dry = live.run(SECOND / 10, &sung);
    assert!(peak(&dry) > 0.19 && peak(&dry) < 0.201, "{}", peak(&dry));
    let after = live.run(SECOND / 5, &sung);
    assert!(peak(&after[DELAY / 2..]) < 1e-5, "{}", peak(&after));
    live.submit(&on, &rig);
    live.run(SECOND / 10, &silence);
    let from = live.at;
    let sung = |k: usize| if k < from + SECOND / 10 { tone(k) } else { 0.0 };
    live.run(SECOND / 10, &sung);
    let after = live.run(SECOND / 5, &sung);
    assert!(peak(&after[DELAY / 2..]) > 0.02, "{}", peak(&after));
    heap_was_left_alone();
}

/// An undo while the removed echo still rings brings back the same instance with what it holds.
#[test]
fn an_undo_brings_the_ringing_instance_back() {
    let run = |edits: bool| {
        let rig = Rig::of(&[(1, Does::Echo)]);
        let on = singer(&[(1, false)]);
        let mut live = Live::new(build(&on, &rig));
        let mut heard = live.run(SECOND / 5, &burst);
        for p in [singer(&[]), on.clone()] {
            if edits {
                live.submit(&p, &rig);
            }
            heard.extend(live.run(SECOND / 10, &burst));
        }
        heard.extend(live.run(SECOND, &burst));
        heard
    };
    let (edited, plain) = (run(true), run(false));
    assert!(apart(&edited, &plain) < 2e-3, "{}", apart(&edited, &plain));
    heap_was_left_alone();
}

/// A tone of the plug-in's own does not end, so it is faded away after a few seconds; so is an echo that loses nothing.
#[test]
fn what_does_not_end_by_itself_is_ended() {
    for (does, within) in [(Does::Hum, 6), (Does::Endless, 62)] {
        let rig = Rig::of(&[(1, does)]);
        let mut live = Live::new(build(&singer(&[(1, false)]), &rig));
        live.run(SECOND / 5, &burst);
        live.submit(&singer(&[]), &rig);
        let going = live.run(SECOND, &burst);
        assert!(peak(&going[SECOND / 2..]) > 0.04);
        let rest = live.run(within * SECOND, &burst);
        assert!(peak(&rest[rest.len() - SECOND / 2..]) < 1e-5);
        assert!(step(&rest) < 0.03, "no click at the end: {}", step(&rest));
        let calls = rig.fake(1).calls();
        live.run(SECOND / 10, &burst);
        assert_eq!(rig.fake(1).calls(), calls, "still run");
        heap_was_left_alone();
    }
}

/// A plug-in with latency that is bypassed or removed takes its latency with it: the chain ends up as one that never had
/// it, and the step that makes is smoothed.
#[test]
fn a_change_of_latency_does_not_click() {
    let own = 0.2 * 0.05 * 1.05;
    let run = |start: Project, edit: Option<Project>| {
        let rig = Rig::of(&[(1, Does::Late)]);
        let mut live = Live::new(build(&start, &rig));
        let mut heard = live.run(SECOND / 5, &tone);
        if let Some(p) = &edit {
            live.submit(p, &rig);
        }
        heard.extend(live.run(SECOND / 5, &tone));
        heard
    };
    let direct = run(singer(&[]), None);
    let switch = SECOND / 5 / BLOCK * BLOCK;
    for to in [singer(&[(1, true)]), singer(&[])] {
        let heard = run(singer(&[(1, false)]), Some(to));
        assert!(
            step(&heard[switch - 64..]) < 1.6 * own,
            "{}",
            step(&heard[switch - 64..])
        );
        let settled = switch + SECOND / 10;
        let off = apart(&heard[settled..], &direct[settled..]);
        assert!(off < 2e-3, "{off}");
        heap_was_left_alone();
    }
}

/// An instrument that is removed or replaced under a held key and a pressed pedal is told to let both go, sounds on while
/// it dies away, and nothing is left hanging on the one that takes its place.
#[test]
fn a_removed_or_replaced_instrument_lets_go_and_dies_away() {
    for to in [player(&[]), player(&[(2, false)]), player(&[(1, true)])] {
        let rig = Rig::of(&[(1, Does::Play), (2, Does::Play)]);
        let mut live = Live::new(build(&player(&[(1, false)]), &rig));
        live.key(60);
        live.pedal(127);
        live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(1).sounding(), 1);
        live.submit(&to, &rig);
        let heard = live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(1).sounding(), 0, "the old one holds a note");
        assert!(!rig.fake(1).pedal(), "the old one has the pedal down");
        assert!(peak(&heard[SECOND / 10..]) > 1e-3, "its release is heard");
        assert!(step(&heard) < 0.01, "{}", step(&heard));
        live.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
        live.pedal(0);
        live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(2).sounding(), 0);
        assert!(!rig.fake(2).pedal());
        heap_was_left_alone();
    }
}

/// Hundreds of edits in a row, many of them before the last one has faded: the callback does not touch the heap, what
/// comes out stays in bounds, no key stays down, and the chain at the end is the only thing still run.
#[test]
fn many_edits_in_a_row_leave_nothing_behind() {
    let rig = Rig::of(&[
        (1, Does::Echo),
        (2, Does::Half),
        (3, Does::Late),
        (4, Does::Hum),
        (5, Does::Echo),
        (6, Does::Half),
    ]);
    let chains: [&[(i64, bool)]; 8] = [
        &[(1, false), (2, false)],
        &[(2, false), (1, false)],
        &[(1, true), (2, false)],
        &[(3, false), (1, false), (4, false)],
        &[(5, false), (2, false)],
        &[],
        &[(4, false), (5, true), (3, true)],
        &[
            (6, false),
            (1, false),
            (5, false),
            (3, false),
            (2, false),
            (4, false),
        ],
    ];
    let mut live = Live::new(build(&singer(chains[0]), &rig));
    let mut seed = 0x9e37_79b9_u32;
    for _ in 0..500 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        live.submit(&singer(chains[seed as usize % chains.len()]), &rig);
        // often sooner than a fade is over
        let heard = live.run(BLOCK * (1 + (seed >> 8) as usize % 12), &tone);
        assert!(heard.iter().all(|x| x.is_finite()) && peak(&heard) < 4.0);
    }
    live.submit(&singer(&[(2, false)]), &rig);
    live.run(30 * SECOND, &tone);
    let calls: Vec<usize> = [1, 3, 4, 5, 6]
        .iter()
        .map(|i| rig.fake(*i).calls())
        .collect();
    let heard = live.run(SECOND, &tone);
    let after: Vec<usize> = [1, 3, 4, 5, 6]
        .iter()
        .map(|i| rig.fake(*i).calls())
        .collect();
    assert_eq!(calls, after, "a plug-in that is gone is still run");
    assert!((peak(&heard) - 0.1).abs() < 1e-3, "{}", peak(&heard));
    heap_was_left_alone();
}

/// A stop ends the tails of what was removed, as it ends the built-in ones.
#[test]
fn a_stop_ends_the_tails_of_what_is_gone() {
    let rig = Rig::of(&[(1, Does::Endless)]);
    let mut live = Live::new(build(&singer(&[(1, false)]), &rig));
    live.run(SECOND / 5, &burst);
    live.submit(&singer(&[]), &rig);
    live.run(SECOND / 5, &burst);
    live.ctl.transport.send(Command::Stop);
    live.run(SECOND / 5, &burst);
    live.ctl.transport.play();
    let heard = live.run(SECOND / 5, &burst);
    assert!(peak(&heard[SECOND / 10..]) < 1e-5, "{}", peak(&heard));
    heap_was_left_alone();
}

impl Live {
    /// Every channel bends its wheel and presses both pedals.
    fn move_everything(&self) {
        for channel in 0..16 {
            let value = 1000 + 800 * u16::from(channel);
            self.ctl
                .notes
                .send_to(1, NoteEvent::Bend { channel, value });
            for cc in [64, 66] {
                let value = 127;
                self.ctl
                    .notes
                    .send_to(1, NoteEvent::Cc { channel, cc, value });
            }
        }
    }
}

const ALL: u16 = 0xffff;
const NOTHING: (u16, u16, u16) = (0, 0, 0);

/// Removing, replacing or bypassing an instrument under bent wheels and pressed pedals on all 16 channels leaves none of
/// them so on the one that goes. The one that takes its place is given them as the player has them, and only those.
#[test]
fn an_instrument_that_goes_has_every_wheel_and_pedal_put_back() {
    for to in [player(&[]), player(&[(2, false)]), player(&[(1, true)])] {
        let rig = Rig::of(&[(1, Does::Play), (2, Does::Play)]);
        let mut live = Live::new(build(&player(&[(1, false)]), &rig));
        live.move_everything();
        live.key(60);
        live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(1).moved(), (ALL, ALL, ALL));
        live.submit(&to, &rig);
        live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(1).moved(), NOTHING);
        assert_eq!(rig.fake(1).sounding(), 0);
        if to.tracks[0].effects.iter().any(|e| e.id == 2) {
            assert_eq!(
                rig.fake(2).moved(),
                (ALL, ALL, ALL),
                "the player still holds"
            );
        }
        heap_was_left_alone();
    }
}

/// Removed and brought back by an undo, while it still rings and after it has come to rest: the instrument has what the
/// player has, not what it had.
#[test]
fn an_undo_after_the_player_let_go_brings_nothing_stuck_back() {
    for pause in [SECOND / 10, 8 * SECOND] {
        let rig = Rig::of(&[(1, Does::Play)]);
        let mut live = Live::new(build(&player(&[(1, false)]), &rig));
        live.move_everything();
        live.key(60);
        live.run(SECOND / 5, &silence);
        live.submit(&player(&[]), &rig);
        live.run(pause, &silence);
        // the player lets go while there is no instrument to hear it
        live.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
        for channel in 0..16 {
            let value = 8192;
            live.ctl
                .notes
                .send_to(1, NoteEvent::Bend { channel, value });
            for cc in [64, 66] {
                live.ctl.notes.send_to(
                    1,
                    NoteEvent::Cc {
                        channel,
                        cc,
                        value: 0,
                    },
                );
            }
        }
        live.run(SECOND / 5, &silence);
        live.submit(&player(&[(1, false)]), &rig);
        live.run(SECOND / 5, &silence);
        assert_eq!(rig.fake(1).moved(), NOTHING, "after {pause} frames");
        assert_eq!(rig.fake(1).sounding(), 0, "after {pause} frames");
        heap_was_left_alone();
    }
}

/// A wheel moved without any key or pedal, then a stop: when the player is gone, the wheel is still put back.
#[test]
fn a_wheel_is_put_back_after_a_stop_too() {
    let rig = Rig::of(&[(1, Does::Play)]);
    let mut live = Live::new(build(&player(&[(1, false)]), &rig));
    let (channel, value) = (3, 12000);
    live.ctl
        .notes
        .send_to(1, NoteEvent::Bend { channel, value });
    live.run(SECOND / 5, &silence);
    assert_eq!(rig.fake(1).moved(), (0, 0, 1 << 3));
    live.ctl.transport.send(Command::Stop);
    live.run(SECOND / 5, &silence);
    // the track is disarmed: nobody holds the wheel any more
    let mut quiet = player(&[(1, false)]);
    quiet.tracks[0].armed = false;
    live.submit(&quiet, &rig);
    live.ctl.transport.play();
    live.run(SECOND / 5, &silence);
    assert_eq!(rig.fake(1).moved(), NOTHING);
    heap_was_left_alone();
}

/// One echo after another on one track, each removed before it has come to rest: all of them ring up to sixteen, then the one that has
/// rung longest is faded out for each new one, without a step; none is cut and none goes on being run afterwards.
#[test]
fn many_tails_at_once_stay_bounded_and_the_oldest_fades_out() {
    const ECHOES: i64 = 24;
    let plugins: Vec<(i64, Does)> = (1..=ECHOES).map(|i| (i, Does::Echo)).collect();
    let rig = Rig::of(&plugins);
    let mut live = Live::new(build(&singer(&[(1, false)]), &rig));
    let mut heard = live.run(SECOND / 5, &burst);
    for i in 2..=ECHOES {
        let next = Box::leak(Box::new([(i, false)]));
        live.submit(&singer(next), &rig);
        // (long enough for the echo that arrived to hear a little of the next burst-free input)
        heard.extend(live.run(SECOND / 5, &burst));
    }
    live.submit(&singer(&[]), &rig);
    heard.extend(live.run(SECOND / 5, &burst));
    let before: Vec<usize> = (1..=ECHOES).map(|i| rig.fake(i).calls()).collect();
    heard.extend(live.run(SECOND / 5, &burst));
    let running: Vec<i64> = (1..=ECHOES)
        .filter(|&i| rig.fake(i).calls() > before[i as usize - 1])
        .collect();
    // (the sixteen newest)
    assert_eq!(running, (ECHOES - 15..=ECHOES).collect::<Vec<_>>());
    assert!(step(&heard) < 0.06, "{}", step(&heard));
    assert!(heard.iter().all(|x| x.is_finite()));
    heap_was_left_alone();
}

/// A renderer of another sample rate takes nothing over: a plug-in set up for one rate is not run at another.
#[test]
fn another_sample_rate_ends_the_tails() {
    let rig = Rig::of(&[(1, Does::Endless)]);
    let p = singer(&[(1, false)]);
    let mut old = build(&p, &rig);
    let settings = RenderSettings {
        sample_rate: RATE * 2,
        tail_seconds: 600.0,
        ..Default::default()
    };
    let mut new =
        Renderer::new_shared_with(&singer(&[]), &MemorySources::new(), &settings, Some(&rig));
    assert!(!new.take_hosted(&mut old));
    assert_eq!(new.retiring_plugins(), 0);
}

/// An echo that was added while playing, or brought back by an undo, keeps its tail when it is removed, like one that was
/// there from the start.
#[test]
fn an_echo_added_while_playing_rings_out_when_it_goes() {
    for undone in [false, true] {
        let rig = Rig::of(&[(1, Does::Echo)]);
        let start: &[(i64, bool)] = if undone { &[(1, false)] } else { &[] };
        let mut live = Live::new(build(&singer(start), &rig));
        live.run(SECOND / 5, &silence);
        if undone {
            live.submit(&singer(&[]), &rig);
            live.run(8 * SECOND, &silence);
        }
        live.submit(&singer(&[(1, false)]), &rig);
        live.run(SECOND / 5, &silence);
        let at = live.at;
        let sung = move |k: usize| burst(k.saturating_sub(at));
        live.run(SECOND / 5, &sung);
        live.submit(&singer(&[]), &rig);
        let after = live.run(SECOND / 5, &silence);
        assert!(
            peak(&after[SECOND / 20..]) > 1e-3,
            "undone {undone}: the tail was cut: {}",
            peak(&after[SECOND / 20..])
        );
        heap_was_left_alone();
    }
}

/// What a plug-in still holds when its tail is ended for it, or goes with a removed track, is not played when an undo
/// brings the same instance back.
#[test]
fn an_undo_does_not_replay_what_was_cut_off() {
    for whole_track in [false, true] {
        let rig = Rig::of(&[(1, Does::Endless)]);
        let start = singer(&[(1, false)]);
        let mut live = Live::new(build(&start, &rig));
        live.run(SECOND / 5, &burst);
        let without = if whole_track {
            let mut p = start.clone();
            p.tracks.remove(0);
            p
        } else {
            singer(&[])
        };
        live.submit(&without, &rig);
        live.run(8 * SECOND, &silence);
        live.submit(&start, &rig);
        let heard = live.run(SECOND / 2, &silence);
        assert!(
            peak(&heard) < 1e-4,
            "whole track {whole_track}: old audio came back: {}",
            peak(&heard)
        );
        heap_was_left_alone();
    }
}

/// A keyboard's All Sound Off (120) and All Notes Off (123), on any of the 16 channels, end the notes of a hosted
/// instrument whether or not the plug-in maps the controller itself.
#[test]
fn all_notes_off_and_all_sound_off_from_the_keyboard_end_what_is_held() {
    for cc in [120u8, 123] {
        for channel in 0..16u8 {
            let rig = Rig::of(&[(1, Does::Play)]);
            let mut live = Live::new(build(&player(&[(1, false)]), &rig));
            live.key(60);
            live.key(64);
            live.run(SECOND / 10, &silence);
            assert_eq!(rig.fake(1).sounding(), 2);
            let value = 0;
            live.ctl
                .notes
                .send_to(1, NoteEvent::Cc { channel, cc, value });
            live.run(SECOND / 10, &silence);
            assert_eq!(rig.fake(1).sounding(), 0, "CC{cc} on channel {channel}");
            heap_was_left_alone();
        }
    }
}

/// Two plug-ins change places in the same edit as a new track: the take-over goes its own way (the strips are not the
/// same ones), and the callback still does not touch the heap.
#[test]
fn a_reorder_beside_another_edit_does_not_touch_the_heap() {
    let rig = Rig::of(&[(1, Does::Echo), (2, Does::Half)]);
    let mut live = Live::new(build(&singer(&[(1, false), (2, false)]), &rig));
    live.run(SECOND / 5, &burst);
    let mut edited = singer(&[(2, false), (1, false)]);
    edited
        .tracks
        .insert(1, Track::new(2, "New", TrackKind::Audio));
    live.submit(&edited, &rig);
    let heard = live.run(SECOND / 2, &burst);
    assert!(peak(&heard) > 1e-3, "the echo's tail goes on");
    heap_was_left_alone();
}

/// A new order with second instances (see `PluginRegistry::renew`): through the warm-up, a change during it, a Stop during
/// it and the change-over, the callback neither allocates nor frees, the new instances are run and the old ones let go.
#[test]
fn second_instances_warm_and_take_over_without_touching_the_heap() {
    let plugins = [(1, Does::Echo), (2, Does::Half)];
    let first = Rig::of(&plugins);
    let mut live = Live::new(build(&singer(&[(1, false), (2, false)]), &first));
    live.run(SECOND / 5, &burst);
    let order = [(2, false), (1, false)];
    let second = Rig::of(&plugins);
    live.submit(&singer(&order), &second);
    live.run(SECOND, &tone);
    assert!(live.ctl.transport.preparing_frames() > 0, "still warming");
    // another change of order during the warm-up: it starts over against what is heard
    let third = Rig::of(&plugins);
    live.submit(&singer(&[(1, false), (2, false)]), &third);
    live.run(SECOND, &tone);
    let fourth = Rig::of(&plugins);
    live.submit(&singer(&order), &fourth);
    live.run(SECOND * 12, &tone);
    assert_eq!(live.ctl.transport.preparing_frames(), 0, "changed over");
    let (a, b) = (first.fake(1).calls(), fourth.fake(1).calls());
    live.run(SECOND / 4, &tone);
    assert_eq!(first.fake(1).calls(), a, "the first ones are let go");
    assert!(fourth.fake(1).calls() > b);
    // a Stop during a warm-up ends it
    let fifth = Rig::of(&plugins);
    live.submit(&singer(&[(1, false), (2, false)]), &fifth);
    live.run(SECOND / 2, &tone);
    live.ctl.transport.stop();
    live.run(SECOND / 2, &silence);
    assert_eq!(live.ctl.transport.preparing_frames(), 0);
    heap_was_left_alone();
}

/// A fader moved while a new order warms is heard at once, in the old order that is still playing, and is still there
/// after the change-over.
#[test]
fn a_fader_moved_during_a_warm_up_is_heard_at_once() {
    let plugins = [(1, Does::Half), (2, Does::Half)];
    let first = Rig::of(&plugins);
    let mut live = Live::new(build(&singer(&[(1, false), (2, false)]), &first));
    let loud = peak(&live.run(SECOND / 2, &tone));
    let second = Rig::of(&plugins);
    let mut moved = singer(&[(2, false), (1, false)]);
    live.submit(&moved, &second);
    live.run(SECOND / 2, &tone);
    assert!(live.ctl.transport.preparing_frames() > 0);
    moved.tracks[0].volume = 0.25;
    live.ctl
        .swap
        .submit_mix(yamaar_engine::MixValues::of(&moved));
    live.run(SECOND / 2, &tone);
    assert!(live.ctl.transport.preparing_frames() > 0, "still warming");
    let during = peak(&live.run(SECOND / 4, &tone));
    assert!(during < loud * 0.3, "not heard yet: {during} of {loud}");
    live.run(SECOND * 5, &tone);
    assert_eq!(live.ctl.transport.preparing_frames(), 0);
    let after = peak(&live.run(SECOND / 4, &tone));
    assert!((after - during).abs() < loud * 0.02, "{after} {during}");
    heap_was_left_alone();
}

/// Keys and the pedal through a new order on an instrument's track: the instrument is never doubled, what is let go during
/// the warm-up stays let go after the change-over, nothing hangs, and the wheel is where the player has it.
#[test]
fn keys_let_go_during_a_warm_up_do_not_hang() {
    let plugins = [(1, Does::Play), (2, Does::Half), (3, Does::Echo)];
    let first = Rig::of(&plugins);
    let order = [(1, false), (2, false), (3, false)];
    let mut live = Live::new(build(&player(&order), &first));
    live.key(60);
    live.pedal(127);
    live.run(SECOND / 2, &silence);
    // (the instrument stays the same instance, as the registry never doubles one; the effects are second ones)
    let mut second = Rig::of(&plugins);
    second.0[0].1 = first.fake(1);
    live.submit(&player(&[(1, false), (3, false), (2, false)]), &second);
    live.run(SECOND, &silence);
    assert!(live.ctl.transport.preparing_frames() > 0);
    live.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    live.pedal(0);
    live.run(SECOND * 5, &silence);
    assert_eq!(live.ctl.transport.preparing_frames(), 0);
    assert_eq!(first.fake(1).sounding(), 0, "a note hangs");
    assert!(!first.fake(1).pedal());
    let quiet = peak(&live.run(SECOND * 3, &silence)[SECOND * 2..]);
    assert!(quiet < 1e-3, "something still sounds: {quiet}");
    heap_was_left_alone();
}

/// Second instances of two plug-ins that were measured to remember `memory`, submitted with the two changing places:
/// the engine, the instances that are heard, the second ones, and how loud the old order is.
fn warming(memory: Option<Memory>) -> (Live, Rig, Rig) {
    let plugins = [(1, Does::Half), (2, Does::Half)];
    let first = Rig::of(&plugins);
    let mut live = Live::new(build(&singer(&[(1, false), (2, false)]), &first));
    live.run(SECOND / 5, &tone);
    let second = Rig::of(&plugins);
    for id in [1, 2] {
        second.fake(id).0.lock().unwrap().memory = memory;
    }
    live.submit(&singer(&[(2, false), (1, false)]), &second);
    (live, first, second)
}

/// Frames until the new order is heard, to the nearest tenth of a second.
fn preparation(live: &mut Live) -> usize {
    let mut frames = 0;
    loop {
        live.run(SECOND / 10, &tone);
        frames += SECOND / 10;
        if live.ctl.transport.preparing_frames() == 0 {
            return frames;
        }
        assert!(frames < SECOND * 40, "never ends");
    }
}

#[test]
fn the_wait_is_as_long_as_what_was_measured() {
    let tenths = |m| preparation(&mut warming(m).0) / (SECOND / 10);
    // nothing to remember: the margin of a tenth of a second and the crossfade
    assert!(tenths(Some(Memory::Frames(0))) <= 2);
    // the memories of a chain add up
    let two = tenths(Some(Memory::Frames(RATE as u64)));
    assert!((21..=22).contains(&two), "{two}");
    let long = tenths(Some(Memory::Frames(3 * RATE as u64)));
    assert!((61..=63).contains(&long), "{long}");
    // longer than is waited for
    let most = tenths(Some(Memory::Longer));
    assert!((101..=103).contains(&most), "{most}");
    // no measurement, or one that cannot be made: the fixed time
    for unknown in [None, Some(Memory::Unreproducible)] {
        let fixed = tenths(unknown);
        assert!((40..=42).contains(&fixed), "{unknown:?}: {fixed}");
    }
    heap_was_left_alone();
}

#[test]
fn a_measurement_that_arrives_late_ends_the_wait_at_once() {
    let (mut live, _first, second) = warming(None);
    live.run(SECOND, &tone);
    assert!(live.ctl.transport.preparing_frames() > 0);
    for id in [1, 2] {
        second.fake(id).0.lock().unwrap().memory = Some(Memory::Frames(100));
    }
    live.run(SECOND / 10, &tone);
    assert_eq!(live.ctl.transport.preparing_frames(), 0);
    heap_was_left_alone();
}

/// A second instance that stops working is not put in the place of the one that is heard.
#[test]
fn a_new_instance_that_stops_working_does_not_take_over() {
    let (mut live, first, second) = warming(Some(Memory::Frames(0)));
    second.fake(1).0.lock().unwrap().failed = true;
    live.run(SECOND * 8, &tone);
    assert!(live.ctl.transport.preparing_frames() > 0, "taken over");
    let heard = first.fake(1).calls();
    live.run(SECOND / 4, &tone);
    assert!(first.fake(1).calls() > heard, "the old chain goes on");
    // the control side puts the running instance back: its renderer takes the place of the one that waits
    let again = Rig(vec![(1, first.fake(1)), (2, second.fake(2))]);
    live.submit(&singer(&[(2, false), (1, false)]), &again);
    assert!(preparation(&mut live) <= SECOND / 2);
    let heard = first.fake(1).calls();
    live.run(SECOND / 4, &tone);
    assert!(first.fake(1).calls() > heard);
    heap_was_left_alone();
}

#[test]
fn a_wait_for_a_failed_instance_still_ends() {
    let (mut live, _first, second) = warming(Some(Memory::Frames(0)));
    second.fake(1).0.lock().unwrap().failed = true;
    let frames = preparation(&mut live);
    assert!(frames <= SECOND * 21, "{}", frames / SECOND);
    heap_was_left_alone();
}

/// The built-in effects beside the plug-ins of a new order are measured where the renderer is built, and their memory
/// is part of the wait; an unrelated edit during the wait does not start them over.
#[test]
fn built_in_effects_are_measured_and_keep_what_they_heard() {
    let with_reverb = |a: i64, b: i64| {
        let mut p = singer(&[(a, false), (b, false)]);
        let reverb = Effect::new(7, EffectKind::from_tag("reverb"), Vec::new());
        p.tracks[0].effects.push(reverb);
        p
    };
    let plugins = [(1, Does::Half), (2, Does::Half)];
    let first = Rig::of(&plugins);
    let mut live = Live::new(build(&with_reverb(1, 2), &first));
    live.run(SECOND / 5, &tone);
    let second = Rig::of(&plugins);
    for id in [1, 2] {
        second.fake(id).0.lock().unwrap().memory = Some(Memory::Frames(0));
    }
    let measured = |p: &Project| {
        let mut r = build(p, &second);
        r.probe_memory(p, &[1]);
        let give_up = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !r.probes_done() {
            assert!(std::time::Instant::now() < give_up, "no measurement");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        r
    };
    let mut new = with_reverb(2, 1);
    live.ctl.swap.submit(measured(&new));
    live.run(SECOND, &tone);
    let left = live.ctl.transport.preparing_frames();
    // (the reverb remembers about two seconds)
    assert!(
        (SECOND / 2..SECOND * 3).contains(&(left as usize)),
        "{left}"
    );
    // the same new instances, something else edited: what has warmed counts
    new.tracks[0].name = "Lead".into();
    live.ctl.swap.submit(measured(&new));
    live.run(SECOND / 10, &tone);
    let after = live.ctl.transport.preparing_frames();
    assert!(after < left, "started over: {after} after {left}");
    assert!(preparation(&mut live) <= SECOND * 2);
    heap_was_left_alone();
}

/// Built-in effects in front of the plug-ins that change places are given the same signal before and after: they run
/// once for both chains, so nothing of them is lost or has to be waited for. With two plug-ins whose order makes no
/// difference to the sound, the whole change is then as if nothing had happened, through other edits during the wait.
#[test]
fn what_is_in_front_of_a_new_order_runs_once_and_is_exact() {
    let chain = |a: i64, b: i64, name: &str| {
        let mut p = singer(&[(a, false), (b, false)]);
        for (at, (id, tag)) in [(7, "reverb"), (8, "delay")].into_iter().enumerate() {
            let kind = EffectKind::from_tag(tag);
            p.tracks[0]
                .effects
                .insert(at, Effect::new(id, kind, Vec::new()));
        }
        p.tracks[0].name = name.into();
        p
    };
    let plugins = [(1, Does::Half), (2, Does::Half)];
    let sound = |k: usize| {
        if k % SECOND < SECOND / 10 {
            tone(k)
        } else {
            0.0
        }
    };
    let run = |reorder: bool| {
        let first = Rig::of(&plugins);
        let mut live = Live::new(build(&chain(1, 2, "Vox"), &first));
        let mut out = live.run(SECOND * 2, &sound);
        let second = Rig::of(&plugins);
        for id in [1, 2] {
            second.fake(id).0.lock().unwrap().memory = Some(Memory::Frames(RATE as u64 / 2));
        }
        if reorder {
            live.submit(&chain(2, 1, "Vox"), &second);
        }
        out.extend(live.run(SECOND / 2, &sound));
        if reorder {
            let left = live.ctl.transport.preparing_frames() as usize;
            // (only the two plug-ins are waited for: the reverb and the delay in front are not)
            assert!((SECOND / 4..SECOND).contains(&left), "{left}");
            // something else is edited while it prepares
            live.submit(&chain(2, 1, "Lead"), &second);
        }
        out.extend(live.run(SECOND * 4, &sound));
        assert_eq!(live.ctl.transport.preparing_frames(), 0);
        if reorder {
            let calls = second.fake(1).calls();
            live.run(SECOND / 4, &sound);
            assert!(second.fake(1).calls() > calls, "the new order plays");
        }
        out
    };
    let (kept, moved) = (run(false), run(true));
    assert!(peak(&kept[SECOND * 3..]) > 0.01, "something to compare");
    let worst = apart(&kept, &moved);
    assert!(worst < 1e-5, "{worst}");
    heap_was_left_alone();
}

/// Many edits one after another at short and long intervals: changes of order with second instances (measured short,
/// long, not at all, and failing), edits beside them, a removal and its undo, pause, stop and seek. The callback never
/// touches the heap, no wait is left standing, and at the end the last chain is the one that runs.
#[test]
fn a_storm_of_edits_during_waits_leaves_nothing_waiting() {
    let plugins = [(1, Does::Half), (2, Does::Echo), (3, Does::Half)];
    let mut rig = Rig::of(&plugins);
    let mut order = vec![(1, false), (2, false), (3, false)];
    let mut live = Live::new(build(&singer(&order), &rig));
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n) as usize
    };
    let mut kept = Vec::new();
    for _ in 0..300 {
        match random(9) {
            0..=2 => {
                // a new order: second instances
                let k = random(order.len() as u64 - 1);
                order.swap(k, k + 1);
                let second = Rig::of(&plugins);
                let memory = [
                    Some(Memory::Frames(0)),
                    Some(Memory::Frames(RATE as u64 / 2)),
                    Some(Memory::Longer),
                    Some(Memory::Unreproducible),
                    None,
                ][random(5)];
                for (_, fake) in &second.0 {
                    let mut s = fake.0.lock().unwrap();
                    s.memory = memory;
                    s.failed = random(20) == 0;
                }
                kept.push(std::mem::replace(&mut rig, second));
                live.submit(&singer(&order), &rig);
            }
            3 => live.submit(&singer(&order), &rig),
            4 => {
                let k = random(order.len() as u64);
                order[k].1 = !order[k].1;
                live.submit(&singer(&order), &rig);
            }
            5 => {
                let mut fewer = order.clone();
                fewer.remove(random(order.len() as u64));
                live.submit(&singer(&fewer), &rig);
                live.run(SECOND / 20, &tone);
                live.submit(&singer(&order), &rig);
            }
            6 => {
                live.ctl.transport.pause();
                live.run(SECOND / 20, &tone);
                live.ctl.transport.play();
            }
            7 => {
                live.ctl.transport.stop();
                live.run(SECOND / 20, &silence);
                live.ctl.transport.play();
            }
            _ => {
                live.ctl.transport.seek(random(SECOND as u64) as i64);
            }
        }
        let out = live.run(SECOND / 20 * (1 + random(12)), &tone);
        assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0));
    }
    for (_, fake) in &rig.0 {
        fake.0.lock().unwrap().failed = false;
    }
    live.submit(&singer(&order), &rig);
    let waited = preparation(&mut live);
    assert!(waited <= SECOND * 11, "{}", waited / SECOND);
    live.run(SECOND, &tone);
    let before: Vec<usize> = rig.0.iter().map(|(_, f)| f.calls()).collect();
    let old: Vec<usize> = kept
        .iter()
        .flat_map(|r| &r.0)
        .map(|(_, f)| f.calls())
        .collect();
    live.run(SECOND / 4, &tone);
    for (id, bypassed) in &order {
        if !bypassed {
            let at = rig.0.iter().position(|(i, _)| i == id).unwrap();
            assert!(
                rig.0[at].1.calls() > before[at],
                "plug-in {id} does not run"
            );
        }
    }
    let now: Vec<usize> = kept
        .iter()
        .flat_map(|r| &r.0)
        .map(|(_, f)| f.calls())
        .collect();
    let still = old.iter().zip(&now).filter(|(a, b)| a != b).count();
    assert_eq!(still, 0, "instances that were replaced are still run");
    heap_was_left_alone();
}
