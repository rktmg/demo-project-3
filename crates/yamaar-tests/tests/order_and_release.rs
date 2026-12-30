//! Edits that change the order plug-ins are played in, and what a plug-in instrument is told about keys and the sustain
//! pedal when the transport stops, jumps or starts and when its track is edited.

use std::sync::{Arc, Mutex};
use yamaar_audio_io::live::{LiveControl, LiveEngine};
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, NoteEvent};
use yamaar_engine::hosted::{HostBlock, HostEventKind, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::offline::Renderer;
use yamaar_engine::{MemorySources, RenderSettings, Trails};
use yamaar_model::{Clip, ClipKind, Effect, EffectKind, Note, Project, Track, TrackKind};

const RATE: u32 = 48000;
const LATE: usize = 2000;

/// What a fake does to each sample. Two of them in a chain give a different result in each order.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    /// `x * 0.5`
    Half,
    /// `x + 0.1`
    Add,
    /// A sampler: 0.1 for every key that sounds (held, or let go while the pedal is down).
    Play,
    /// Passes its input on `LATE` frames later, and says so.
    Late,
}

#[derive(Default)]
struct Seen {
    /// The left input of every call, joined.
    input: Vec<f32>,
    down: Vec<u8>,
    sustained: Vec<u8>,
    pedal: bool,
    /// The sostenuto pedal, and how far the pitch wheel is from its centre.
    sostenuto: bool,
    bend: i32,
    /// It was run at least once (so it may hold something).
    ran: bool,
    /// What `Does::Late` has yet to pass on.
    on_the_way: std::collections::VecDeque<f32>,
    /// Events as `(kind, value)`: `+` note-on, `-` note-off, `p` pedal, `x` all notes off.
    log: Vec<(char, u8)>,
}

#[derive(Clone)]
struct Fake {
    seen: Arc<Mutex<Seen>>,
    does: Does,
}

impl Fake {
    fn new(does: Does) -> Fake {
        Fake {
            seen: Arc::default(),
            does,
        }
    }

    /// The keys that make sound.
    fn sounding(&self) -> usize {
        let s = self.seen.lock().unwrap();
        s.down.len() + s.sustained.len()
    }

    fn pedal(&self) -> bool {
        self.seen.lock().unwrap().pedal
    }
}

impl HostedFx for Fake {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        let mut s = self.seen.lock().unwrap();
        s.ran = true;
        for e in block.events {
            match e.kind {
                HostEventKind::NoteOn { pitch, .. } => {
                    s.log.push(('+', pitch));
                    s.sustained.retain(|p| *p != pitch);
                    s.down.push(pitch);
                }
                HostEventKind::NoteOff { pitch, .. } => {
                    s.log.push(('-', pitch));
                    let was = s.down.len();
                    s.down.retain(|p| *p != pitch);
                    if s.pedal && s.down.len() < was {
                        s.sustained.push(pitch);
                    }
                }
                HostEventKind::AllNotesOff => {
                    s.log.push(('x', 0));
                    s.down.clear();
                    s.sustained.clear();
                }
                HostEventKind::ControlChange { cc: 64, value } => {
                    s.log.push(('p', value));
                    s.pedal = value >= 64;
                    if !s.pedal {
                        s.sustained.clear();
                    }
                }
                HostEventKind::ControlChange { cc: 66, value } => {
                    s.sostenuto = value >= 64;
                }
                HostEventKind::PitchBend { value } => {
                    s.bend = i32::from(value) - 8192;
                }
                _ => {}
            }
        }
        let level = 0.1 * (s.down.len() + s.sustained.len()) as f32;
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            s.input.push(*a);
            *a = match self.does {
                Does::Half => *a * 0.5,
                Does::Add => *a + 0.1,
                Does::Play => level,
                Does::Late => {
                    s.on_the_way.resize(LATE, 0.0);
                    s.on_the_way.push_back(*a);
                    s.on_the_way.pop_front().unwrap_or(0.0)
                }
            };
            *b = *a;
        }
    }
    fn latency_frames(&self) -> u32 {
        if self.does == Does::Late {
            LATE as u32
        } else {
            0
        }
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn reset(&mut self) {
        let mut s = self.seen.lock().unwrap();
        s.down.clear();
        s.sustained.clear();
        s.pedal = false;
    }
    fn is_instrument(&self) -> bool {
        self.does == Does::Play
    }
    fn has_key_input(&self) -> bool {
        false
    }
    fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.seen) as usize
    }
    fn ran_before(&self) -> bool {
        self.seen.lock().unwrap().ran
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

struct Player {
    engine: LiveEngine,
    ctl: LiveControl,
    block: usize,
}

impl Player {
    fn new(renderer: Renderer<'static>, block: usize) -> Player {
        let (engine, ctl) = LiveEngine::new(Some(renderer), RATE);
        // (a cushion of one block, as a device has one: a callback that is rendered in pieces does not run it dry)
        ctl.monitor.set_prefill(block as u32);
        ctl.transport.play();
        Player { engine, ctl, block }
    }

    /// The left channel of the next `blocks` blocks; the microphone delivers a steady `mic` meanwhile.
    fn run(&mut self, blocks: usize, mic: f32) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            self.ctl.monitor.push(&vec![mic; self.block * 2], 2);
            let mut out = vec![0.0f32; self.block * 2];
            self.engine.process(&mut out, 2);
            all.extend(out.iter().step_by(2));
        }
        all
    }

    fn key(&mut self, track: i64, pitch: u8) {
        let velocity = 100;
        self.ctl
            .notes
            .send_to(track, NoteEvent::On { pitch, velocity });
    }

    fn key_up(&mut self, track: i64, pitch: u8) {
        self.ctl.notes.send_to(track, NoteEvent::Off { pitch });
    }

    fn pedal(&mut self, track: i64, value: u8) {
        let e = NoteEvent::Cc {
            channel: 0,
            cc: 64,
            value,
        };
        self.ctl.notes.send_to(track, e);
    }
}

fn build(p: &Project, rig: &Rig) -> Renderer<'static> {
    let settings = RenderSettings {
        sample_rate: RATE,
        tail_seconds: 60.0,
        ..Default::default()
    };
    let mut r = Renderer::new_shared_with(p, &MemorySources::new(), &settings, Some(rig));
    r.enable_monitoring(p, 2);
    r
}

fn plugin(id: i64) -> Effect {
    Effect::new(id, EffectKind::Plugin, Vec::new())
}

fn vox(id: i64, effects: &[i64]) -> Track {
    let mut t = Track::new(id, "Vox", TrackKind::Audio);
    t.armed = true;
    t.monitor_input = true;
    t.effects.extend(effects.iter().map(|e| plugin(*e)));
    t
}

fn keys(id: i64, effects: &[i64]) -> Track {
    let mut t = Track::new(id, "Keys", TrackKind::Midi);
    t.armed = true;
    t.midi_input = "all".into();
    t.effects.extend(effects.iter().map(|e| plugin(*e)));
    t
}

/// A MIDI track that does not listen to the keyboard.
fn song(id: i64, instrument: i64) -> Track {
    let mut t = keys(id, &[instrument]);
    t.armed = false;
    t.midi_input = String::new();
    t
}

fn clip_note(p: &mut Project, track: i64, pitch: i64, length: f64) {
    let mut c = Clip::new_audio(100 + track, track, "", 0.0, 64.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![Note {
        id: 1,
        pitch,
        velocity: 100.0,
        start: 0.0,
        length,
        raw: Default::default(),
    }]
    .into();
    p.clips.push(c);
}

fn project(mut tracks: Vec<Track>) -> Project {
    let mut p = Project::new("p", "P");
    tracks.push(Track::new(9, "Master", TrackKind::Master));
    p.tracks = tracks;
    p
}

/// The largest step between one sample and the next.
fn step(a: &[f32]) -> f32 {
    a.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

// ----- plug-ins that change the order they are played in -----

/// Every frame each plug-in was given must be what one whole order of the chain gives it: the mic into the first one, and
/// the first one's output into the second. A plug-in that was passed by, or run twice, breaks that.
fn assert_ordered(a: &Fake, b: &Fake, mic: f32, frames: usize) {
    let (x, y) = (
        a.seen.lock().unwrap().input.clone(),
        b.seen.lock().unwrap().input.clone(),
    );
    assert_eq!(x.len(), frames, "first plug-in");
    assert_eq!(y.len(), frames, "second plug-in");
    for i in 0..frames {
        let (x, y) = (x[i], y[i]);
        let a_then_b = close(x, mic) && close(y, mic * 0.5);
        let b_then_a = close(y, mic) && close(x, mic + 0.1);
        assert!(a_then_b || b_then_a, "frame {i}: given {x} and {y}");
    }
}

/// Plays through an edit that changes the order of plug-in 1 (halves) and plug-in 2 (adds).
fn reordered(p: &Project, block: usize, edit: &dyn Fn(&mut Project)) {
    let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Add))]);
    let mut q = p.clone();
    edit(&mut q);
    let mut player = Player::new(build(p, &rig), block);
    let mut heard = player.run(4096 / block, 0.4);
    player.ctl.swap.submit(build(&q, &rig));
    heard.extend(player.run(4096 / block, 0.4));
    assert_ordered(&rig.0[0].1, &rig.0[1].1, 0.4, 2 * (4096 / block) * block);
    // no click, and no dip: nothing quieter than the quieter of the two orders is ever heard
    let s = step(&heard[1024..]);
    assert!(s < 0.005, "block {block}: a step of {s}");
    let low = heard[1024..].iter().fold(f32::MAX, |m, x| m.min(*x));
    assert!(low > 0.249, "block {block}: the output fell to {low}");
    // and the new order is what is heard in the end
    let want = build_and_play(&q, block);
    assert!(close(heard[heard.len() - 1], want), "block {block}");
}

fn build_and_play(p: &Project, block: usize) -> f32 {
    let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Add))]);
    let heard = Player::new(build(p, &rig), block).run(4096 / block, 0.4);
    heard[heard.len() - 1]
}

#[test]
fn two_effects_that_change_places_both_play_every_frame_in_one_order() {
    let p = project(vec![vox(1, &[1, 2])]);
    for block in [64, 256, 1024] {
        reordered(&p, block, &|p| p.tracks[0].effects.swap(0, 1));
    }
}

#[test]
fn effects_on_two_tracks_that_change_which_feeds_which_play_every_frame_in_one_order() {
    let mut a = vox(1, &[1]);
    let mut bus = Track::new(5, "Bus", TrackKind::Return);
    bus.effects.push(plugin(2));
    a.out_insert = 5;
    let p = project(vec![a, bus]);
    for block in [64, 256, 1024] {
        // the plug-in of the bus moves onto the track, the one of the track onto the bus
        reordered(&p, block, &|p| {
            let one = p.tracks[0].effects.remove(0);
            let two = p.tracks[1].effects.remove(0);
            p.tracks[0].effects.push(two);
            p.tracks[1].effects.push(one);
        });
    }
}

#[test]
fn the_order_can_be_changed_again_and_again() {
    let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Add))]);
    let mut p = project(vec![vox(1, &[1, 2])]);
    let mut player = Player::new(build(&p, &rig), 128);
    let mut heard = player.run(16, 0.4);
    let mut frames = 16 * 128;
    for round in 0..200 {
        p.tracks[0].effects.swap(0, 1);
        player.ctl.swap.submit(build(&p, &rig));
        // sometimes the next edit comes before this one is heard
        let blocks = 1 + round % 7;
        heard.extend(player.run(blocks, 0.4));
        frames += blocks * 128;
    }
    heard.extend(player.run(16, 0.4));
    frames += 16 * 128;
    assert_ordered(&rig.0[0].1, &rig.0[1].1, 0.4, frames);
    assert!(step(&heard[1024..]) < 0.005, "{}", step(&heard[1024..]));
}

/// An edit that arrives while the one before it is still fading in waits for the fade to end.
#[test]
fn two_edits_close_together_do_not_click() {
    let rig = Rig(Vec::new());
    let p = project(vec![vox(1, &[])]);
    let mut q = p.clone();
    q.tracks[0].monitor_input = false;
    let mut player = Player::new(build(&p, &rig), 64);
    let mut heard = player.run(32, 0.5);
    player.ctl.swap.submit(build(&q, &rig));
    heard.extend(player.run(1, 0.5));
    player.ctl.swap.submit(build(&p, &rig));
    heard.extend(player.run(32, 0.5));
    assert!(step(&heard[1024..]) < 0.005, "{}", step(&heard[1024..]));
}

/// The input is heard through the track while the transport stands still; an edit there is faded as well.
#[test]
fn an_edit_of_a_monitored_track_does_not_click_while_stopped() {
    let rig = Rig(vec![(1, Fake::new(Does::Add))]);
    let p = project(vec![vox(1, &[])]);
    let mut q = p.clone();
    q.tracks[0].effects.push(plugin(1));
    let mut player = Player::new(build(&p, &rig), 256);
    player.ctl.transport.stop();
    let mut heard = player.run(8, 0.4);
    player.ctl.swap.submit(build(&q, &rig));
    heard.extend(player.run(8, 0.4));
    assert!(close(heard[heard.len() - 1], 0.5));
    assert!(step(&heard[1024..]) < 0.005, "{}", step(&heard[1024..]));
}

// ----- keys and the pedal -----

fn sampler() -> (Rig, Fake) {
    let fake = Fake::new(Does::Play);
    (Rig(vec![(1, fake.clone())]), fake)
}

/// A held key sounds on through Stop and Play: no jump of the output on the way.
#[test]
fn stop_and_play_do_not_click_under_a_held_key() {
    for block in [64, 256, 1024] {
        let (rig, f) = sampler();
        let p = project(vec![keys(1, &[1])]);
        let mut player = Player::new(build(&p, &rig), block);
        player.key(1, 60);
        let mut heard = player.run(2048 / block, 0.0);
        player.ctl.transport.stop();
        heard.extend(player.run(2048 / block, 0.0));
        player.ctl.transport.play();
        heard.extend(player.run(2048 / block, 0.0));
        assert_eq!(f.sounding(), 1);
        let s = step(&heard[1024..]);
        assert!(s < 0.005, "block {block}: a step of {s}");
        assert!(close(heard[heard.len() - 1], 0.1));
    }
}

/// The pedal keeps a clip's note after its end. Stop, a jump and a loop end that: the note was the song's, not the
/// player's. The pedal is still down for the player afterwards.
#[test]
fn stop_jump_and_loop_let_go_of_what_the_pedal_holds_of_the_song() {
    #[derive(Debug)]
    enum Way {
        Stop,
        Jump,
        Loop,
    }
    for way in [Way::Stop, Way::Jump, Way::Loop] {
        for length in [8.0, 0.25] {
            let (rig, f) = sampler();
            let mut p = project(vec![keys(1, &[1])]);
            clip_note(&mut p, 1, 40, length);
            let mut player = Player::new(build(&p, &rig), 256);
            player.pedal(1, 127);
            if matches!(way, Way::Loop) {
                player.ctl.transport.send(Command::LoopStart(48_000));
                player.ctl.transport.send(Command::LoopEnd(48_000 + 8192));
                player.ctl.transport.send(Command::LoopEnabled(true));
            }
            // half a second: the short note has ended, the long one has not
            player.run(94, 0.0);
            assert_eq!(f.sounding(), 1, "{way:?} {length}");
            match way {
                Way::Stop => {
                    player.ctl.transport.stop();
                }
                // (after the clip's note)
                Way::Jump => {
                    player.ctl.transport.send(Command::Seek(5 * 48_000));
                }
                // until the loop from beat 2 has gone round, after the short note
                Way::Loop => {
                    player.ctl.transport.send(Command::Seek(48_000));
                    player.run(64, 0.0);
                }
            }
            player.run(16, 0.0);
            // (a long note is struck again where the jump lands inside it)
            let still = usize::from(matches!(way, Way::Loop) && length > 1.0);
            assert_eq!(f.sounding(), still, "{way:?} {length}");
            assert!(f.pedal(), "{way:?} {length}: the player's pedal");
            player.pedal(1, 0);
            player.ctl.transport.stop();
            player.run(16, 0.0);
            assert_eq!(f.sounding(), 0, "{way:?} {length}");
            assert!(!f.pedal(), "{way:?} {length}");
        }
    }
}

/// A plug-in that is loaded again (another bus layout, a new version of it) gets the keys and the pedal as the player has
/// them, and the one it takes the place of is told to let go.
#[test]
fn an_instrument_that_is_loaded_again_gets_the_keys_and_the_pedal() {
    let (rig, old) = sampler();
    let (other, new) = sampler();
    let p = project(vec![keys(1, &[1])]);
    let mut player = Player::new(build(&p, &rig), 256);
    player.pedal(1, 127);
    player.key(1, 60);
    player.run(4, 0.0);
    player.ctl.swap.submit(build(&p, &other));
    player.run(4, 0.0);
    assert_eq!((new.sounding(), new.pedal()), (1, true));
    assert_eq!((old.sounding(), old.pedal()), (0, false));
}

/// The track is disarmed while the transport stands still and nothing else plays live: the instrument is told at once,
/// not at the next Play.
#[test]
fn a_track_disarmed_while_stopped_lets_go_at_once() {
    for stop in [true, false] {
        let (rig, f) = sampler();
        let p = project(vec![keys(1, &[1])]);
        let mut q = p.clone();
        q.tracks[0].armed = false;
        q.tracks[0].midi_input = String::new();
        let mut player = Player::new(build(&p, &rig), 256);
        player.run(4, 0.0);
        if stop {
            player.ctl.transport.stop();
        } else {
            player.ctl.transport.pause();
        }
        player.run(4, 0.0);
        player.pedal(1, 127);
        player.key(1, 60);
        player.run(4, 0.0);
        assert_eq!(f.sounding(), 1);
        player.ctl.swap.submit(build(&q, &rig));
        player.run(4, 0.0);
        assert_eq!(f.sounding(), 0, "stop={stop}");
        assert!(!f.pedal(), "stop={stop}");
    }
}

/// Many stops, jumps, loops, edits and disarmings with keys and the pedal going up and down: in the end, with every key
/// and the pedal up, nothing sounds.
#[test]
fn nothing_sticks_after_many_transitions() {
    let (rig, f) = sampler();
    let mut p = project(vec![keys(1, &[1]), song(2, 2)]);
    clip_note(&mut p, 1, 40, 1.0);
    let mut off = p.clone();
    off.tracks[0].armed = false;
    off.tracks[0].midi_input = String::new();
    let mut bypassed = p.clone();
    bypassed.tracks[0].effects[0].bypassed = true;
    let mut player = Player::new(build(&p, &rig), 128);
    let mut seed = 0x2545_f491_u32;
    let mut roll = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let mut current = &p;
    for _ in 0..3000 {
        match roll(12) {
            0 => player.key(1, 60 + roll(4) as u8),
            1 => player.key_up(1, 60 + roll(4) as u8),
            2 => player.pedal(1, 127),
            3 => player.pedal(1, 0),
            4 => {
                player.ctl.transport.stop();
            }
            5 => {
                player.ctl.transport.play();
            }
            6 => {
                player.ctl.transport.pause();
            }
            7 => {
                let to = i64::from(roll(40_000));
                player.ctl.transport.send(Command::Seek(to));
            }
            8 => {
                current = [&p, &off, &bypassed][roll(3) as usize];
                player.ctl.swap.submit(build(current, &rig));
            }
            _ => {}
        }
        player.run(1 + roll(3) as usize, 0.0);
    }
    player.ctl.swap.submit(build(&p, &rig));
    player.run(8, 0.0);
    for pitch in 60..64 {
        player.key_up(1, pitch);
    }
    player.pedal(1, 0);
    player.ctl.transport.stop();
    player.run(32, 0.0);
    assert_eq!(
        (f.sounding(), f.pedal()),
        (0, false),
        "{:?} {:?}",
        current.tracks[0].armed,
        f.seen
            .lock()
            .unwrap()
            .log
            .iter()
            .rev()
            .take(30)
            .collect::<Vec<_>>()
    );
}

/// An instrument that was just let go of is still rendered while stopped, so that its release is heard to the end. A
/// move of a fader must not end that.
#[test]
fn a_fader_move_does_not_cut_off_what_is_ringing_out() {
    let (rig, f) = sampler();
    let p = project(vec![keys(1, &[1])]);
    let mut q = p.clone();
    q.tracks[0].armed = false;
    q.tracks[0].midi_input = String::new();
    let mut quieter = q.clone();
    quieter.tracks[0].volume = 0.5;
    let mut player = Player::new(build(&p, &rig), 256);
    player.run(4, 0.0);
    player.ctl.transport.stop();
    player.run(4, 0.0);
    player.key(1, 60);
    player.run(4, 0.0);
    player.ctl.swap.submit(build(&q, &rig));
    player.run(8, 0.0);
    player.ctl.swap.submit(build(&quieter, &rig));
    player.run(8, 0.0);
    let before = f.seen.lock().unwrap().input.len();
    player.run(8, 0.0);
    assert_eq!(f.seen.lock().unwrap().input.len() - before, 8 * 256);
}

// ----- what goes on through an edit -----

impl Player {
    /// Like `run`, with a microphone signal given for each frame (`*at` counts them).
    fn sing(&mut self, blocks: usize, at: &mut usize, mic: &dyn Fn(usize) -> f32) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            let x: Vec<f32> = (0..self.block).flat_map(|k| [mic(*at + k); 2]).collect();
            *at += self.block;
            self.ctl.monitor.push(&x, 2);
            let mut out = vec![0.0f32; self.block * 2];
            self.engine.process(&mut out, 2);
            all.extend(out.iter().step_by(2));
        }
        all
    }
}

/// Peak to peak of the quietest stretch of `n` frames.
fn quietest(a: &[f32], n: usize) -> f32 {
    a.windows(n).fold(f32::MAX, |m, w| {
        let lo = w.iter().fold(f32::MAX, |m, x| m.min(*x));
        let hi = w.iter().fold(f32::MIN, |m, x| m.max(*x));
        m.min(hi - lo)
    })
}

/// A tone played through two plug-ins while they change places: it goes on at full strength, without a step.
#[test]
fn a_tone_goes_on_through_a_change_of_order() {
    let tone = |k: usize| {
        let t = k as f32 / RATE as f32 * std::f32::consts::TAU;
        0.3 * (t * 220.0).sin() + 0.15 * (t * 1310.0).sin()
    };
    for block in [64, 256, 1024] {
        let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Add))]);
        let p = project(vec![vox(1, &[1, 2])]);
        let mut q = p.clone();
        q.tracks[0].effects.swap(0, 1);
        let mut player = Player::new(build(&p, &rig), block);
        let mut at = 0;
        let mut heard = player.sing(8192 / block, &mut at, &tone);
        player.ctl.swap.submit(build(&q, &rig));
        heard.extend(player.sing(8192 / block, &mut at, &tone));
        let (before, after) = (&heard[2048..8192], &heard[8192..]);
        let (s, q0) = (step(before), quietest(before, 256));
        assert!(step(&heard[2048..]) < s * 1.05 + 0.001, "block {block}");
        let q1 = quietest(after, 256);
        assert!(q1 > 0.9 * q0, "block {block}: fell from {q0} to {q1}");
    }
}

/// What is heard, `blocks` blocks of a short sound and then of silence, with `edit` made while the reverb rings.
fn reverb_tail(effects: Vec<Effect>, edit: Option<&dyn Fn(&mut Project)>) -> Vec<f32> {
    let rig = Rig(Vec::new());
    let mut t = vox(1, &[]);
    t.effects.extend(effects);
    let p = project(vec![t]);
    let mic = |k: usize| {
        if k < 4096 {
            0.4 * (k as f32 * 0.07).sin()
        } else {
            0.0
        }
    };
    let mut player = Player::new(build(&p, &rig), 256);
    let mut at = 0;
    let mut heard = player.sing(32, &mut at, &mic);
    if let Some(edit) = edit {
        let mut q = p.clone();
        edit(&mut q);
        player.ctl.swap.submit(build(&q, &rig));
    }
    heard.extend(player.sing(64, &mut at, &mic));
    heard
}

fn builtin(id: i64, kind: EffectKind) -> Effect {
    Effect::new(id, kind, Vec::new())
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
}

/// A reverb keeps ringing when an effect is added after it, moved before it or taken away: it is the same reverb.
#[test]
fn a_built_in_effect_keeps_its_tail_through_an_edit() {
    let reverb = || builtin(1, EffectKind::Reverb);
    // (an equaliser as it comes changes nothing)
    let flat = || builtin(2, EffectKind::Equalizer);
    let plain = reverb_tail(vec![reverb(), flat()], None);
    let tail = plain[9000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(tail > 0.01, "no tail to speak of: {tail}");
    let edits: [(&str, &dyn Fn(&mut Project)); 3] = [
        ("moved", &|p| p.tracks[0].effects.swap(0, 1)),
        ("added", &|p| {
            p.tracks[0]
                .effects
                .push(Effect::new(3, EffectKind::Equalizer, Vec::new()))
        }),
        ("removed", &|p| {
            p.tracks[0].effects.remove(1);
        }),
    ];
    for (name, edit) in edits {
        let edited = reverb_tail(vec![reverb(), flat()], Some(edit));
        let d = apart(&plain[9000..], &edited[9000..]);
        assert!(d < tail * 0.02, "{name}: {d} off a tail of {tail}");
    }
}

/// A track that waits for a slower one does not drop out when something else is edited: what was on its way in its
/// delay line goes on.
#[test]
fn a_delayed_track_goes_on_through_an_edit() {
    let rig = Rig(vec![(1, Fake::new(Does::Play)), (2, Fake::new(Does::Late))]);
    // the track's direct route waits for the one over the slow return
    let mut slow = Track::new(2, "Slow", TrackKind::Return);
    slow.effects.push(plugin(2));
    let mut fed = song(1, 1);
    fed.sends.push(yamaar_model::Send::new(1, 2, 1.0, false));
    let mut p = project(vec![fed, slow]);
    clip_note(&mut p, 1, 40, 60.0);
    let mut q = p.clone();
    q.tracks[1].effects.push(builtin(3, EffectKind::Equalizer));
    let mut player = Player::new(build(&p, &rig), 256);
    let mut heard = player.run(32, 0.0);
    player.ctl.swap.submit(build(&q, &rig));
    heard.extend(player.run(32, 0.0));
    // (the direct sound and the one over the return)
    let low = heard[4096..].iter().fold(f32::MAX, |m, x| m.min(*x));
    assert!(low > 0.199, "fell to {low}");
}

/// Many changes of order under a tone, some of them before the one before is done: it never drops out.
#[test]
fn a_tone_survives_change_after_change() {
    let tone = |k: usize| 0.3 * (k as f32 / RATE as f32 * std::f32::consts::TAU * 330.0).sin();
    let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Add))]);
    let mut p = project(vec![vox(1, &[1, 2])]);
    let mut player = Player::new(build(&p, &rig), 128);
    let mut at = 0;
    let mut heard = player.sing(32, &mut at, &tone);
    for round in 0..300 {
        p.tracks[0].effects.swap(0, 1);
        player.ctl.swap.submit(build(&p, &rig));
        heard.extend(player.sing(1 + round % 7, &mut at, &tone));
    }
    let steady = quietest(&heard[2048..4096], 256);
    let low = quietest(&heard[2048..], 256);
    assert!(low > 0.9 * steady, "fell from {steady} to {low}");
    assert!(step(&heard[2048..]) < 0.01, "{}", step(&heard[2048..]));
}

/// A note of the built-in synth sounds on through an edit of its track: it is not struck again.
#[test]
fn a_synth_note_goes_on_through_an_edit() {
    let rig = Rig(Vec::new());
    let mut t = song(1, 0);
    t.effects.clear();
    t.effects.push(builtin(1, EffectKind::Synth));
    let mut p = project(vec![t]);
    clip_note(&mut p, 1, 57, 60.0);
    let mut q = p.clone();
    q.tracks[0].effects.push(builtin(2, EffectKind::Equalizer));
    let play = |edit: bool| {
        let mut player = Player::new(build(&p, &rig), 256);
        let mut heard = player.run(64, 0.0);
        if edit {
            player.ctl.swap.submit(build(&q, &rig));
        }
        heard.extend(player.run(64, 0.0));
        heard
    };
    let (plain, edited) = (play(false), play(true));
    let level = plain[16384..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(level > 0.01, "no synth: {level}");
    let d = apart(&plain[16384..], &edited[16384..]);
    assert!(d < level * 0.02, "{d} off a note of {level}");
}

/// Sostenuto pedal and pitch wheel of the keyboard, as `(down, bend)` in the plug-in.
fn moved(f: &Fake) -> (bool, i32) {
    let s = f.seen.lock().unwrap();
    (s.sostenuto, s.bend)
}

fn move_both(player: &mut Player) {
    let sostenuto = NoteEvent::Cc {
        channel: 0,
        cc: 66,
        value: 127,
    };
    player.ctl.notes.send_to(1, sostenuto);
    let bend = NoteEvent::Bend {
        channel: 0,
        value: 12000,
    };
    player.ctl.notes.send_to(1, bend);
}

/// A track that is disarmed, or a panic, leaves no pedal down and no pitch bent in its plug-in.
#[test]
fn disarming_and_all_off_centre_the_wheel_and_lift_the_sostenuto_pedal() {
    for how in ["disarm while playing", "disarm while stopped", "all off"] {
        let (rig, f) = sampler();
        let p = project(vec![keys(1, &[1])]);
        let mut q = p.clone();
        q.tracks[0].armed = false;
        q.tracks[0].midi_input = String::new();
        let mut player = Player::new(build(&p, &rig), 256);
        if how == "disarm while stopped" {
            player.ctl.transport.stop();
        }
        player.run(4, 0.0);
        move_both(&mut player);
        player.run(4, 0.0);
        assert_eq!(moved(&f), (true, 12000 - 8192), "{how}");
        if how == "all off" {
            player.ctl.notes.send(NoteEvent::AllOff);
        } else {
            player.ctl.swap.submit(build(&q, &rig));
        }
        player.run(8, 0.0);
        assert_eq!(moved(&f), (false, 0), "{how}");
    }
}

/// Stop, a jump and an edit keep them where the player has them.
#[test]
fn the_wheel_and_the_pedal_stay_where_they_are_held() {
    let (rig, f) = sampler();
    let p = project(vec![keys(1, &[1])]);
    let mut q = p.clone();
    q.tracks[0].effects.push(builtin(5, EffectKind::Equalizer));
    let mut player = Player::new(build(&p, &rig), 256);
    player.run(4, 0.0);
    move_both(&mut player);
    player.run(4, 0.0);
    for act in 0..4 {
        if act == 0 {
            player.ctl.transport.stop();
        } else if act == 1 {
            player.ctl.transport.play();
        } else if act == 2 {
            player.ctl.transport.send(Command::Seek(48000));
        } else {
            player.ctl.swap.submit(build(&q, &rig));
        }
        player.run(8, 0.0);
        assert_eq!(moved(&f), (true, 12000 - 8192), "{act}");
    }
}

/// "All off" lifts the sustain pedal of the built-in synth and centres its pitch wheel too: a key played afterwards ends
/// when it is let go, at the pitch it has.
#[test]
fn all_off_leaves_no_pedal_down_in_the_built_in_synth() {
    let rig = Rig(Vec::new());
    let mut t = keys(1, &[]);
    t.effects = vec![builtin(1, EffectKind::Synth)];
    let p = project(vec![t]);
    let play = |panic: bool| {
        let mut player = Player::new(build(&p, &rig), 256);
        player.run(4, 0.0);
        if panic {
            let pedal = NoteEvent::Cc {
                channel: 0,
                cc: 64,
                value: 127,
            };
            player.ctl.notes.send_to(1, pedal);
            move_both(&mut player);
            player.run(4, 0.0);
            player.ctl.notes.send(NoteEvent::AllOff);
            player.run(200, 0.0);
        }
        player.key(1, 57);
        let held = player.run(64, 0.0);
        let off = NoteEvent::Off { pitch: 57 };
        player.ctl.notes.send_to(1, off);
        let after = player.run(600, 0.0);
        (held, after)
    };
    let (plain, clean) = (play(false), play(true));
    let level = |a: &[f32]| a.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(level(&plain.0) > 0.01, "no synth");
    let end = level(&clean.1[clean.1.len() - 4096..]);
    assert!(end < 0.001, "still sounding at {end}");
    let d = apart(&plain.0[4096..], &clean.0[4096..]);
    assert!(d < level(&plain.0) * 0.05, "not at its pitch: {d}");
}

/// Another audio device (or rate setting) means a new engine for the same project, and the same running plug-in: what it
/// was given by the old one is let go by the new one, unless the player still holds it there.
#[test]
fn a_new_engine_lets_go_of_what_the_old_one_left_in_the_plug_in() {
    let (rig, f) = sampler();
    let mut p = project(vec![keys(1, &[1])]);
    clip_note(&mut p, 1, 40, 60.0);
    let mut first = Player::new(build(&p, &rig), 256);
    first.key(1, 64);
    let pedal = NoteEvent::Cc {
        channel: 0,
        cc: 64,
        value: 127,
    };
    first.ctl.notes.send_to(1, pedal);
    move_both(&mut first);
    first.run(8, 0.0);
    assert!(!f.seen.lock().unwrap().down.is_empty());
    drop(first);
    let mut second = Player::new(build(&p, &rig), 256);
    second.ctl.transport.stop();
    second.run(8, 0.0);
    {
        let s = f.seen.lock().unwrap();
        assert_eq!((s.down.len(), s.sustained.len()), (0, 0));
        assert!(!s.pedal && !s.sostenuto && s.bend == 0);
    }
    // and it plays as before
    second.key(1, 65);
    second.run(8, 0.0);
    assert_eq!(f.seen.lock().unwrap().down, vec![65]);
}

/// The same with everything this file is about at once: plug-ins and built-in effects changing places while a splice is
/// still under way, a loop, the wheel and both pedals, "all off", and now and then a new engine (another audio device).
/// The output stays sound, and in the end nothing is held, down or bent.
#[test]
fn nothing_sticks_and_nothing_blows_up_under_stress() {
    let fake = Fake::new(Does::Play);
    let half = Fake::new(Does::Half);
    let rig = Rig(vec![(1, fake.clone()), (2, half)]);
    let mut p = project(vec![keys(1, &[1, 2]), song(2, 2)]);
    clip_note(&mut p, 1, 40, 1.0);
    let sine: Vec<Effect> = vec![
        builtin(10, EffectKind::Reverb),
        builtin(11, EffectKind::Equalizer),
        builtin(12, EffectKind::Compressor),
    ];
    p.tracks[1].effects = sine;
    let mut order = p.clone();
    order.tracks[1].effects.swap(0, 2);
    order.tracks[0].effects.swap(0, 1);
    let mut off = p.clone();
    off.tracks[0].armed = false;
    off.tracks[0].midi_input = String::new();
    for block in [32, 333] {
        let mut player = Player::new(build(&p, &rig), block);
        let mut seed = 0x9e37_79b9_u32;
        let mut roll = move |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        for _ in 0..1500 {
            let cc = |cc, value| NoteEvent::Cc {
                channel: 0,
                cc,
                value,
            };
            match roll(16) {
                0 => player.key(1, 60 + roll(4) as u8),
                1 => player.key_up(1, 60 + roll(4) as u8),
                2 => {
                    player.ctl.notes.send_to(1, cc(64, 127 * roll(2) as u8));
                }
                3 => {
                    player.ctl.notes.send_to(1, cc(66, 127 * roll(2) as u8));
                }
                4 => {
                    let value = roll(16384) as u16;
                    let bend = NoteEvent::Bend { channel: 0, value };
                    player.ctl.notes.send_to(1, bend);
                }
                5 => {
                    player.ctl.transport.stop();
                }
                6 => {
                    player.ctl.transport.play();
                }
                7 => {
                    player.ctl.transport.pause();
                }
                8 => {
                    let to = i64::from(roll(40_000));
                    player.ctl.transport.send(Command::Seek(to));
                }
                9 => {
                    player.ctl.transport.send(Command::LoopStart(1000));
                    player.ctl.transport.send(Command::LoopEnd(9000));
                    let on = roll(2) == 0;
                    player.ctl.transport.send(Command::LoopEnabled(on));
                }
                10..=12 => {
                    let next = [&p, &order, &off][roll(3) as usize];
                    player.ctl.swap.submit(build(next, &rig));
                }
                13 if roll(4) == 0 => {
                    player.ctl.notes.send(NoteEvent::AllOff);
                }
                14 if roll(8) == 0 => {
                    player = Player::new(build(&p, &rig), block);
                }
                _ => {}
            }
            let out = player.run(1 + roll(3) as usize, 0.0);
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 8.0));
        }
        player.ctl.swap.submit(build(&p, &rig));
        player.run(8, 0.0);
        for pitch in 60..64 {
            player.key_up(1, pitch);
        }
        for number in [64, 66] {
            let up = NoteEvent::Cc {
                channel: 0,
                cc: number,
                value: 0,
            };
            player.ctl.notes.send_to(1, up);
        }
        let centre = NoteEvent::Bend {
            channel: 0,
            value: 8192,
        };
        player.ctl.notes.send_to(1, centre);
        player.ctl.transport.stop();
        player.run(64, 0.0);
        assert_eq!((fake.sounding(), fake.pedal()), (0, false), "block {block}");
        assert_eq!(moved(&fake), (false, 0), "block {block}");
    }
}

/// Edits that arrive while the transition of the one before is still being prepared (at 16 and 32 frames that takes
/// several callbacks): the order changed, an effect bypassed, one plug-in replaced by another, one taken away, again and
/// again, with a key held down by the pedal. Nothing drops out or clicks, and nothing is left sounding.
#[test]
fn edit_upon_edit_while_a_transition_is_being_prepared() {
    let keys_fake = Fake::new(Does::Play);
    let rig = Rig(vec![
        (1, Fake::new(Does::Half)),
        (2, Fake::new(Does::Add)),
        (3, Fake::new(Does::Add)),
        (4, keys_fake.clone()),
    ]);
    // the singer on the left output, the instrument on a muted-down track, so that the level checked is the singer's
    let mut held = keys(2, &[4]);
    held.volume = 0.0;
    let p = project(vec![vox(1, &[1, 2]), held]);
    let mut variants = vec![p.clone()];
    let edits: [&dyn Fn(&mut Vec<Effect>); 5] = [
        &|fx| fx.swap(0, 1),
        &|fx| fx[0].bypassed = true,
        &|fx| fx[1] = plugin(3),
        &|fx| {
            fx.remove(0);
        },
        &|fx| {
            fx.swap(0, 1);
            fx[0].bypassed = true;
        },
    ];
    for edit in edits {
        let mut q = p.clone();
        edit(&mut q.tracks[0].effects);
        variants.push(q);
    }
    for block in [16usize, 32, 64] {
        let mut player = Player::new(build(&p, &rig), block);
        player.key(2, 60);
        player.pedal(2, 127);
        player.run(2, 0.4);
        player.key_up(2, 60);
        let mut heard = player.run(2048 / block, 0.4);
        let mut seed = 0x9e37_79b9_u32;
        for _ in 0..600 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let next = &variants[seed as usize % variants.len()];
            player.ctl.swap.submit(build(next, &rig));
            // often sooner than a transition is over
            heard.extend(player.run(1 + (seed >> 8) as usize % 6, 0.4));
        }
        player.ctl.swap.submit(build(&p, &rig));
        heard.extend(player.run(4096 / block, 0.4));
        let settled = &heard[2048..];
        let low = settled.iter().fold(f32::MAX, |m, x| m.min(*x));
        let high = settled.iter().fold(f32::MIN, |m, x| m.max(*x));
        // the variants play 0.2 to 0.5 of the singer's 0.4
        assert!(low > 0.19 && high < 0.51, "block {block}: {low} to {high}");
        assert!(step(settled) < 0.01, "block {block}: {}", step(settled));
        assert!(close(heard[heard.len() - 1], 0.3), "block {block}");
        assert_eq!(keys_fake.sounding(), 1, "block {block}: the pedal holds it");
        player.pedal(2, 0);
        player.run(8, 0.4);
        assert_eq!(keys_fake.sounding(), 0, "block {block}");
    }
}

/// The mic sings for 4096 frames, `edits` are made at frame 8192 (each a change on top of the one before, one block
/// apart), and what comes out is recorded for 120 000 frames (2.5 s: several echoes of a delay).
fn echoes(effects: Vec<Effect>, edits: &[&dyn Fn(&mut Project)], rig: &Rig) -> Vec<f32> {
    let mut t = vox(1, &[]);
    t.effects.extend(effects);
    let mut p = project(vec![t]);
    let mic = |k: usize| {
        if k < 4096 {
            0.4 * (k as f32 * 0.07).sin()
        } else {
            0.0
        }
    };
    let mut player = Player::new(build(&p, rig), 256);
    let mut at = 0;
    let mut heard = player.sing(32, &mut at, &mic);
    for edit in edits {
        edit(&mut p);
        player.ctl.swap.submit(build(&p, rig));
        heard.extend(player.sing(8, &mut at, &mic));
    }
    heard.extend(player.sing(469 - at / 256, &mut at, &mic));
    heard
}

/// What an edit does to a delay that is ringing: it goes on when its neighbour is moved, bypassed, replaced or removed,
/// when its own settings change, and when it is bypassed or switched off itself.
#[test]
fn a_ringing_delay_through_changes_of_order_bypass_replacement_and_settings() {
    let rig = Rig(vec![(1, Fake::new(Does::Half)), (2, Fake::new(Does::Half))]);
    let delay = || {
        let mut d = builtin(10, EffectKind::Delay);
        d.params = yamaar_dsp::params::default_params("delay")
            .unwrap()
            .iter()
            .map(|x| f64::from(*x))
            .collect();
        d
    };
    let flat = || builtin(11, EffectKind::Equalizer);
    let loudest = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    // the echoes after the mic fell silent and the edit is long over
    let late = |x: &[f32]| x[16384..].to_vec();

    let plain = late(&echoes(vec![delay(), flat()], &[], &rig));
    let tail = loudest(&plain);
    assert!(tail > 0.02, "no echo to speak of: {tail}");

    type Edits<'a> = &'a [&'a dyn Fn(&mut Project)];
    let same: [(&str, Edits); 4] = [
        ("moved", &[&|p| p.tracks[0].effects.swap(0, 1)]),
        (
            "neighbour bypassed",
            &[&|p| p.tracks[0].effects[1].bypassed = true],
        ),
        (
            "neighbour removed",
            &[&|p| {
                p.tracks[0].effects.remove(1);
            }],
        ),
        (
            "moved and back again",
            &[&|p| p.tracks[0].effects.swap(0, 1), &|p| {
                p.tracks[0].effects.swap(0, 1)
            }],
        ),
    ];
    for (name, edits) in same {
        let got = late(&echoes(vec![delay(), flat()], edits, &rig));
        let d = apart(&plain, &got);
        assert!(d < tail * 0.02, "{name}: {d} off a tail of {tail}");
    }

    // a plug-in next to it replaced by another one that does the same: the delay goes on as before
    let before = late(&echoes(vec![delay(), plugin(1)], &[], &rig));
    let replaced = late(&echoes(
        vec![delay(), plugin(1)],
        &[&|p| p.tracks[0].effects[1] = plugin(2)],
        &rig,
    ));
    let d = apart(&before, &replaced);
    assert!(d < loudest(&before) * 0.02, "replaced: {d}");

    // its own settings changed, alone and together with the order: the echoes that are stored still come
    let params = delay().params;
    for (name, together) in [("setting", false), ("setting and order", true)] {
        let index = yamaar_dsp::params::DELAY_FEEDBACK;
        let got = late(&echoes(
            vec![delay(), flat()],
            &[&|p| {
                p.tracks[0].effects[0].params[index] = params[index] * 0.8;
                if together {
                    p.tracks[0].effects.swap(0, 1);
                }
            }],
            &rig,
        ));
        assert!(loudest(&got) > tail * 0.5, "{name}: {}", loudest(&got));
    }

    // bypassed (or switched off) while it rings: it hears nothing new, and its echoes go on; switched on again, they are
    // where they would have been
    let off: [(&str, Edits); 4] = [
        ("bypassed", &[&|p| p.tracks[0].effects[0].bypassed = true]),
        (
            "switched off",
            &[&|p| p.tracks[0].effects[0].enabled = false],
        ),
        (
            "bypassed and back",
            &[&|p| p.tracks[0].effects[0].bypassed = true, &|p| {
                p.tracks[0].effects[0].bypassed = false
            }],
        ),
        (
            "bypassed, then moved",
            &[&|p| p.tracks[0].effects[0].bypassed = true, &|p| {
                p.tracks[0].effects.swap(0, 1)
            }],
        ),
    ];
    for (name, edits) in off {
        let got = late(&echoes(vec![delay(), flat()], edits, &rig));
        let d = apart(&plain, &got);
        assert!(d < tail * 0.02, "{name}: {d} off a tail of {tail}");
    }
}

/// A delay that is taken out while it rings: with the record of what was taken out ([`Trails`]) its echoes go on; put
/// back, it is the same delay again. A renderer built anew for a project just opened has nothing to carry.
#[test]
fn a_removed_delay_rings_out_and_comes_back_as_it_was() {
    let rig = Rig(vec![]);
    let mut delay = builtin(10, EffectKind::Delay);
    delay.params = yamaar_dsp::params::default_params("delay")
        .unwrap()
        .iter()
        .map(|x| f64::from(*x))
        .collect();
    let mut t = vox(1, &[]);
    t.effects.push(delay.clone());
    t.effects.push(builtin(11, EffectKind::Equalizer));
    let p = project(vec![t]);
    let mut without = p.clone();
    without.tracks[0].effects.remove(0);
    let mic = |k: usize| {
        if k < 4096 {
            0.4 * (k as f32 * 0.07).sin()
        } else {
            0.0
        }
    };
    let play = |edits: &[&Project]| {
        let mut trails = Trails::default();
        let mut make = |p: &Project| {
            let mut r = build(p, &rig);
            r.add_trails(&trails.follow(p));
            r
        };
        let mut player = Player::new(make(&p), 256);
        let mut at = 0;
        let mut heard = player.sing(32, &mut at, &mic);
        for edit in edits {
            player.ctl.swap.submit(make(edit));
            heard.extend(player.sing(8, &mut at, &mic));
        }
        heard.extend(player.sing(469 - at / 256, &mut at, &mic));
        heard.split_off(16384)
    };
    let plain = play(&[]);
    let tail = plain.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(tail > 0.02, "no echo to speak of: {tail}");
    for (name, edits) in [
        ("removed", vec![&without]),
        ("removed and put back", vec![&without, &p]),
        (
            "removed, then another edit",
            vec![&without, &without, &without],
        ),
    ] {
        let d = apart(&plain, &play(&edits));
        assert!(d < tail * 0.02, "{name}: {d} off a tail of {tail}");
    }
    let mut fresh = Player::new(build(&without, &rig), 256);
    let mut at = 0;
    let heard = fresh.sing(469, &mut at, &mic);
    let left = heard[16384..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(
        left < 1e-6,
        "nothing to ring in a project without it: {left}"
    );
}

/// A plug-in and a built-in delay change places. The delay's state is copied (it cannot be shared in two orders), the
/// plug-in stays one running thing: it is given every frame exactly once.
#[test]
fn a_plugin_and_a_built_in_effect_change_places_without_the_splice() {
    for block in [32, 256] {
        let rig = Rig(vec![(1, Fake::new(Does::Half))]);
        let mut t = vox(1, &[1]);
        t.effects.push(builtin(10, EffectKind::Delay));
        let mut p = project(vec![t]);
        let mut player = Player::new(build(&p, &rig), block);
        let mut heard = player.run((RATE as usize) / block, 0.4);
        for _ in 0..6 {
            p.tracks[0].effects.swap(0, 1);
            player.ctl.swap.submit(build(&p, &rig));
            heard.extend(player.run(4096 / block, 0.4));
        }
        heard.extend(player.run((RATE as usize) / block, 0.4));
        let given = rig.0[0].1.seen.lock().unwrap().input.len();
        assert_eq!(given, heard.len(), "block {block}");
    }
}

/// Keys, pedals and the wheel let go while the built-in effects' state is still being copied for a new order: the
/// renderer that takes over knows, and the plug-in instrument is left holding nothing.
#[test]
fn what_is_let_go_while_state_is_copied_does_not_stick() {
    for after in [0, 1, 2, 4, 8, 40] {
        let (rig, f) = sampler();
        let mut p = project(vec![keys(1, &[1])]);
        p.tracks[0].effects.push(builtin(5, EffectKind::Delay));
        p.tracks[0].effects.push(builtin(6, EffectKind::Equalizer));
        let mut q = p.clone();
        let n = q.tracks[0].effects.len();
        q.tracks[0].effects.swap(n - 2, n - 1);
        let mut player = Player::new(build(&p, &rig), 64);
        player.run(1500, 0.0);
        player.key(1, 60);
        player.pedal(1, 127);
        move_both(&mut player);
        player.run(4, 0.0);
        assert_eq!(f.sounding(), 1);
        player.ctl.swap.submit(build(&q, &rig));
        player.run(after, 0.0);
        player.key_up(1, 60);
        player.pedal(1, 0);
        for e in [
            NoteEvent::Cc {
                channel: 0,
                cc: 66,
                value: 0,
            },
            NoteEvent::Bend {
                channel: 0,
                value: 8192,
            },
        ] {
            player.ctl.notes.send_to(1, e);
        }
        player.run(80, 0.0);
        assert_eq!(
            (f.sounding(), f.pedal(), moved(&f)),
            (0, false, (false, 0)),
            "let go {after} blocks after the edit"
        );
    }
}
