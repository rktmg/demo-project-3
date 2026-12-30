//! Plug-ins across the moments where the engine changes what it plays: the 5 ms crossfade from the renderer before an edit
//! to the one after it, a loop, a jump. A plug-in is one running thing: it must get every stretch of audio exactly once, and
//! a key that the player holds must not be let go and struck again.

use std::sync::{Arc, Mutex};
use yamaar_audio_io::live::{LiveControl, LiveEngine};
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, NoteEvent};
use yamaar_engine::hosted::{HostBlock, HostEventKind, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::offline::Renderer;
use yamaar_engine::{MemorySources, RenderSettings};
use yamaar_model::{Clip, ClipKind, Effect, EffectKind, Note, Project, Track, TrackKind};

const RATE: u32 = 48000;

/// What the fake plug-ins were given.
#[derive(Default)]
struct Seen {
    /// Frames of each call.
    calls: Vec<usize>,
    /// The left input of every call, joined.
    input: Vec<f32>,
    /// The left side-chain key of every call that had one, joined.
    key: Vec<f32>,
    /// `true` = note-on, `false` = note-off; `None` = all notes off.
    notes: Vec<Option<(bool, u8)>>,
    down: Vec<u8>,
    /// The values of the sustain pedal, as they arrived.
    pedal: Vec<u8>,
    resets: usize,
    /// The effect's delay line.
    line: std::collections::VecDeque<f32>,
}

/// An effect (a delay line of 100 frames) or an instrument (louder with every key that is down). One instance for every
/// renderer, as the live provider has it.
#[derive(Clone)]
struct Fake {
    seen: Arc<Mutex<Seen>>,
    instrument: bool,
}

impl Fake {
    fn new(instrument: bool) -> Fake {
        let seen = Seen {
            line: vec![0.0; 100].into(),
            ..Seen::default()
        };
        Fake {
            seen: Arc::new(Mutex::new(seen)),
            instrument,
        }
    }
}

impl HostedFx for Fake {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        let mut s = self.seen.lock().unwrap();
        s.calls.push(l.len());
        if let Some((key, _)) = block.key {
            s.key.extend_from_slice(&key[..l.len()]);
        }
        for e in block.events {
            match e.kind {
                HostEventKind::NoteOn { pitch, .. } => {
                    s.notes.push(Some((true, pitch)));
                    s.down.push(pitch);
                }
                HostEventKind::NoteOff { pitch, .. } => {
                    s.notes.push(Some((false, pitch)));
                    s.down.retain(|p| *p != pitch);
                }
                HostEventKind::AllNotesOff => {
                    s.notes.push(None);
                    s.down.clear();
                }
                HostEventKind::ControlChange { cc: 64, value } => s.pedal.push(value),
                _ => {}
            }
        }
        if self.instrument {
            let level = 0.1 * s.down.len() as f32;
            l.fill(level);
            r.fill(level);
        } else {
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                s.input.push(*a);
                s.line.push_back(*a);
                *a = s.line.pop_front().unwrap_or(0.0);
                *b = *a;
            }
        }
    }
    fn latency_frames(&self) -> u32 {
        0
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn reset(&mut self) {
        let mut s = self.seen.lock().unwrap();
        s.resets += 1;
        s.down.clear();
    }
    fn is_instrument(&self) -> bool {
        self.instrument
    }
    fn has_key_input(&self) -> bool {
        !self.instrument
    }
    fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.seen) as usize
    }
    fn param_id_at(&self, _: usize) -> Option<u32> {
        None
    }
    fn has_param(&self, _: u32) -> bool {
        false
    }
}

/// One instance per effect id.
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
        ctl.monitor.set_prefill(0);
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

fn project(mut tracks: Vec<Track>) -> Project {
    let mut p = Project::new("p", "P");
    tracks.push(Track::new(9, "Master", TrackKind::Master));
    p.tracks = tracks;
    p
}

/// Every plug-in was given every frame once: call lengths add up to what the engine played.
fn assert_once(rig: &Rig, frames: usize) {
    for (id, f) in &rig.0 {
        let got: usize = f.seen.lock().unwrap().calls.iter().sum();
        assert_eq!(got, frames, "plug-in {id}");
    }
}

/// Plays through `edit` with blocks of `block` frames. Returns what was heard after the edit.
fn through(p: &Project, rig: &Rig, block: usize, edit: Option<&dyn Fn(&mut Project)>) -> Vec<f32> {
    let mut q = p.clone();
    let mut player = Player::new(build(p, rig), block);
    player.run(2048 / block, 0.5);
    if let Some(edit) = edit {
        edit(&mut q);
        player.ctl.swap.submit(build(&q, rig));
    }
    let heard = player.run(1024 / block, 0.5);
    assert_once(rig, 3072);
    heard
}

fn new_track(p: &mut Project) {
    p.tracks.insert(0, Track::new(20, "New", TrackKind::Audio));
}

fn rig(ids: &[i64]) -> Rig {
    Rig(ids.iter().map(|i| (*i, Fake::new(false))).collect())
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
}

#[test]
fn an_effect_plugin_is_run_once_while_an_edit_fades_in() {
    for block in [64, 256, 1024] {
        let p = project(vec![vox(1, &[1])]);
        let plain = through(&p, &rig(&[1]), block, None);
        let edited = through(&p, &rig(&[1]), block, Some(&new_track));
        let d = worst(&plain, &edited);
        assert!(d < 1e-6, "block {block}: off by {d}");
    }
}

#[test]
fn a_chain_of_effect_plugins_on_tracks_a_folder_and_a_send_is_run_once() {
    let mut a = vox(1, &[1, 2]);
    let mut bus = Track::new(5, "Bus", TrackKind::Return);
    bus.effects.push(plugin(3));
    a.sends.push(yamaar_model::Send::new(1, 5, 0.5, false));
    let mut master = Track::new(9, "Master", TrackKind::Master);
    master.effects.push(plugin(4));
    let mut p = Project::new("p", "P");
    p.tracks = vec![a, vox(2, &[5]), bus, master];
    let ids = [1, 2, 3, 4, 5];
    let plain = through(&p, &rig(&ids), 256, None);
    let edited = through(&p, &rig(&ids), 256, Some(&new_track));
    assert!(worst(&plain, &edited) < 1e-6);
    // and with the tracks changing places, which changes the order the strips are played in
    let swap = |p: &mut Project| p.tracks.swap(0, 1);
    let edited = through(&p, &rig(&ids), 256, Some(&swap));
    assert!(worst(&plain, &edited) < 1e-6);
}

/// Two plug-ins that change places in a chain cannot both take over from the old order; each is still run once.
#[test]
fn two_effect_plugins_changing_places_are_still_run_once() {
    let p = project(vec![vox(1, &[1, 2])]);
    let swap = |p: &mut Project| p.tracks[0].effects.swap(0, 1);
    through(&p, &rig(&[1, 2]), 256, Some(&swap));
}

/// The old and the new audio are faded at the plug-in's input: an edit does not hand it a step.
#[test]
fn an_effect_plugin_gets_a_faded_input() {
    let mut p = project(vec![vox(1, &[1])]);
    let mut q = p.clone();
    q.tracks[0].monitor_input = false;
    let rig = rig(&[1]);
    let mut player = Player::new(build(&p, &rig), 256);
    player.run(8, 0.5);
    player.ctl.swap.submit(build(&q, &rig));
    player.run(4, 0.5);
    p.tracks.clear();
    let input = rig.0[0].1.seen.lock().unwrap().input.clone();
    assert_eq!(input.len(), 12 * 256);
    let step = input[256..]
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.01, "a step of {step} into the plug-in");
    assert_eq!(input[input.len() - 1], 0.0);
}

/// The side-chain key is audio too: an edit that takes it away fades it out, in one run of the plug-in.
#[test]
fn a_side_chain_key_is_faded_when_an_edit_takes_it_away() {
    let mut listening = plugin(1);
    let mut side = yamaar_core::Obj::new();
    side.set("track", yamaar_core::Value::Num(2.0));
    listening
        .raw
        .set("sidechain", yamaar_core::Value::Obj(side));
    let mut p = project(vec![vox(1, &[]), vox(2, &[])]);
    p.tracks[0].effects.push(listening);
    let mut q = p.clone();
    q.tracks[0].effects[0].raw.remove("sidechain");
    let rig = rig(&[1]);
    let mut player = Player::new(build(&p, &rig), 256);
    player.run(8, 0.5);
    player.ctl.swap.submit(build(&q, &rig));
    player.run(4, 0.5);
    assert_once(&rig, 12 * 256);
    let key = rig.0[0].1.seen.lock().unwrap().key.clone();
    assert!(key.len() > 8 * 256, "a key only for {} frames", key.len());
    let step = key[256..]
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.01, "a step of {step} in the key");
    assert!(key[2 * 256..8 * 256].iter().all(|x| *x > 0.1));
    assert!(key[key.len() - 1].abs() < 0.01, "{}", key[key.len() - 1]);
}

/// A song with one long clip note (pitch 40) on an armed track with a plug-in instrument, the key 60 held.
fn organ() -> (Project, Rig) {
    let mut p = project(vec![keys(1, &[1])]);
    let mut c = Clip::new_audio(10, 1, "", 0.0, 64.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![Note {
        id: 1,
        pitch: 40,
        velocity: 100.0,
        start: 0.0,
        length: 64.0,
        raw: Default::default(),
    }]
    .into();
    p.clips.push(c);
    (p, Rig(vec![(1, Fake::new(true))]))
}

fn holding(p: &Project, rig: &Rig) -> Player {
    let mut player = Player::new(build(p, rig), 256);
    player.run(4, 0.0);
    let velocity = 100;
    player.ctl.notes.send_to(
        1,
        NoteEvent::On {
            pitch: 60,
            velocity,
        },
    );
    player.run(4, 0.0);
    player
}

/// The key 60 was struck once and never let go; the clip's note sounds; the plug-in was not reset.
fn assert_held_through(rig: &Rig) {
    let s = rig.0[0].1.seen.lock().unwrap();
    let of_key: Vec<_> = s
        .notes
        .iter()
        .filter(|n| n.is_none_or(|(_, p)| p == 60))
        .collect();
    // (the first block of the song lets go of everything, before the key is pressed)
    assert_eq!(of_key, [&None, &Some((true, 60))], "all: {:?}", s.notes);
    assert_eq!(s.resets, 0);
    let mut down = s.down.clone();
    down.sort_unstable();
    assert_eq!(down, [40, 60]);
}

fn looping(player: &Player) {
    player.ctl.transport.send(Command::LoopStart(0));
    player.ctl.transport.send(Command::LoopEnd(20 * 256));
    player.ctl.transport.send(Command::LoopEnabled(true));
}

#[test]
fn a_held_key_is_not_struck_again_by_a_loop() {
    let (p, rig) = organ();
    let mut player = holding(&p, &rig);
    looping(&player);
    let heard = player.run(60, 0.0);
    assert!(heard.iter().all(|x| (x - 0.2).abs() < 1e-6));
    assert_held_through(&rig);
    // the clip's note was let go and struck again each time round
    let s = rig.0[0].1.seen.lock().unwrap();
    let again = s.notes.iter().filter(|n| **n == Some((true, 40))).count();
    assert_eq!(again, 4, "the start and three times round: {:?}", s.notes);
}

#[test]
fn a_held_key_is_not_struck_again_by_a_jump() {
    let (p, rig) = organ();
    let mut player = holding(&p, &rig);
    for to in [48000, 0, 96000] {
        player.ctl.transport.send(Command::Seek(to));
        player.run(8, 0.0);
        assert_held_through(&rig);
    }
}

#[test]
fn a_held_key_sounds_on_through_stop_and_play() {
    let (p, rig) = organ();
    let mut player = holding(&p, &rig);
    player.ctl.transport.stop();
    let stopped = player.run(8, 0.0);
    assert!(
        (stopped[stopped.len() - 1] - 0.1).abs() < 1e-6,
        "the key only"
    );
    player.ctl.transport.play();
    player.run(8, 0.0);
    assert_held_through(&rig);
}

#[test]
fn a_held_key_is_not_struck_again_by_an_edit_that_changes_the_clips_notes() {
    let (mut p, rig) = organ();
    let mut player = holding(&p, &rig);
    p.clips[0].notes[0].pitch = 41;
    player.ctl.swap.submit(build(&p, &rig));
    player.run(8, 0.0);
    let s = rig.0[0].1.seen.lock().unwrap();
    let ons = s.notes.iter().filter(|n| **n == Some((true, 60))).count();
    assert_eq!(ons, 1, "{:?}", s.notes);
    assert!(!s.notes.contains(&Some((false, 60))));
    let mut down = s.down.clone();
    down.sort_unstable();
    assert_eq!(down, [41, 60]);
}

/// A sustain pedal that is down holds what was played with it, round a loop too.
#[test]
fn a_pedalled_note_is_not_cut_by_a_loop() {
    let (mut p, rig) = organ();
    p.clips.clear();
    let mut player = holding(&p, &rig);
    let pedal = NoteEvent::Cc {
        channel: 0,
        cc: 64,
        value: 127,
    };
    player.ctl.notes.send_to(1, pedal);
    player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    player.run(2, 0.0);
    let before = rig.0[0].1.seen.lock().unwrap().notes.len();
    looping(&player);
    player.run(60, 0.0);
    let s = rig.0[0].1.seen.lock().unwrap();
    assert!(!s.notes[before..].contains(&None), "{:?}", s.notes);
}

/// The pedal is the player's too: once the track no longer listens, nobody is there to lift it, so the engine does.
#[test]
fn a_pedal_that_is_down_is_lifted_when_the_track_is_disarmed() {
    let (mut p, rig) = organ();
    p.clips.clear();
    let mut player = holding(&p, &rig);
    let pedal = NoteEvent::Cc {
        channel: 0,
        cc: 64,
        value: 127,
    };
    player.ctl.notes.send_to(1, pedal);
    player.run(2, 0.0);
    assert_eq!(rig.0[0].1.seen.lock().unwrap().pedal, [127]);
    p.tracks[0].armed = false;
    player.ctl.swap.submit(build(&p, &rig));
    player.run(8, 0.0);
    let s = rig.0[0].1.seen.lock().unwrap();
    assert_eq!(s.pedal, [127, 0], "lifted once");
    assert!(s.down.is_empty(), "{:?}", s.notes);
}

/// A tap shorter than one audio block: the release must not be handed over before the press.
#[test]
fn a_key_pressed_and_released_within_one_block_does_not_hang() {
    let (mut p, rig) = organ();
    p.clips.clear();
    let mut player = Player::new(build(&p, &rig), 1024);
    player.run(4, 0.0);
    let velocity = 100;
    let on = NoteEvent::On {
        pitch: 60,
        velocity,
    };
    player.ctl.notes.send_to(1, on);
    player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    let heard = player.run(4, 0.0);
    assert_eq!(heard[heard.len() - 1], 0.0);
    // pressed, released and pressed again in one block: down
    player.ctl.notes.send_to(1, on);
    player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    player.ctl.notes.send_to(1, on);
    let heard = player.run(4, 0.0);
    assert!((heard[heard.len() - 1] - 0.1).abs() < 1e-6);
}
