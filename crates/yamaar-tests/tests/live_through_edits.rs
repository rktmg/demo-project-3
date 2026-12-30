//! What the player holds must not be heard to change when an edit rebuilds the renderer while the song plays: the audio
//! callback crossfades from the old renderer to the new one over 5 ms. Checked sample by sample against the same playing
//! without the edit.

use std::sync::{Arc, Mutex};
use yamaar_audio_io::live::{LiveControl, LiveEngine};
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, NoteEvent};
use yamaar_core::Obj;
use yamaar_engine::hosted::{HostBlock, HostEventKind, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::offline::Renderer;
use yamaar_engine::{MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::{
    rack, Asset, Clip, ClipKind, Effect, EffectKind, Note, Project, Track, TrackKind,
};

const RATE: u32 = 48000;
const BLOCK: usize = 256;

fn master() -> Track {
    Track::new(9, "Master", TrackKind::Master)
}

fn keys(id: i64) -> Track {
    let mut t = Track::new(id, "Keys", TrackKind::Midi);
    t.armed = true;
    t.midi_input = "all".into();
    t
}

/// A structural edit: nothing that sounds is changed by it.
fn with_a_new_track(p: &Project) -> Project {
    let mut q = p.clone();
    q.tracks.insert(0, Track::new(20, "New", TrackKind::Audio));
    q
}

struct Player {
    engine: LiveEngine,
    ctl: LiveControl,
}

impl Player {
    fn new(renderer: Renderer<'static>) -> Player {
        let (engine, ctl) = LiveEngine::new(Some(renderer), RATE);
        ctl.monitor.set_prefill(0);
        ctl.transport.play();
        Player { engine, ctl }
    }

    /// The left channel of the next `blocks` blocks; the microphone delivers a steady `mic` meanwhile.
    fn run(&mut self, blocks: usize, mic: f32) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            self.ctl.monitor.push(&[mic; BLOCK * 2], 2);
            let mut out = vec![0.0f32; BLOCK * 2];
            self.engine.process(&mut out, 2);
            all.extend(out.iter().step_by(2));
        }
        all
    }
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |m, (x, y)| m.max((x - y).abs()))
}

/// Plays `start` for a while, once as it is and once with `edit` in between, and returns how far apart the two sound after it.
fn difference(
    p: &Project,
    build: &dyn Fn(&Project) -> Renderer<'static>,
    start: &dyn Fn(&mut Player),
    edit: &dyn Fn(&Project) -> Project,
    mic: f32,
) -> f32 {
    let mut heard = Vec::new();
    for edited in [false, true] {
        let mut player = Player::new(build(p));
        player.run(4, mic);
        start(&mut player);
        let before = player.run(40, mic);
        assert!(before.iter().any(|x| x.abs() > 0.01), "nothing sounds");
        if edited {
            player.ctl.swap.submit(build(&edit(p)));
        }
        heard.push(player.run(8, mic));
    }
    worst(&heard[0], &heard[1])
}

fn settings(live_channel: Option<i64>) -> RenderSettings {
    RenderSettings {
        sample_rate: RATE,
        tail_seconds: 60.0,
        live_channel,
        ..Default::default()
    }
}

fn plain(p: &Project) -> Renderer<'static> {
    let mut r = Renderer::new_shared(p, &MemorySources::new(), &settings(None));
    r.enable_monitoring(p, 2);
    r
}

fn press(pitch: u8) -> NoteEvent {
    let velocity = 100;
    NoteEvent::On { pitch, velocity }
}

#[test]
fn a_held_key_of_the_built_in_sound_does_not_dip() {
    let mut p = Project::new("p", "P");
    p.tracks = vec![keys(1), master()];
    let start = |x: &mut Player| {
        x.ctl.notes.send_to(1, press(60));
    };
    let d = difference(&p, &plain, &start, &with_a_new_track, 0.0);
    assert!(d < 1e-6, "off by {d}");
}

#[test]
fn a_held_key_of_a_synth_card_does_not_dip() {
    let mut p = Project::new("p", "P");
    let mut lead = keys(1);
    lead.effects
        .push(Effect::new(1, EffectKind::Synth, Vec::new()));
    p.tracks = vec![lead, master()];
    let start = |x: &mut Player| {
        x.ctl.notes.send_to(1, press(52));
    };
    let d = difference(&p, &plain, &start, &with_a_new_track, 0.0);
    assert!(d < 1e-6, "off by {d}");
}

#[test]
fn a_monitored_input_does_not_dip() {
    let mut p = Project::new("p", "P");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    vox.monitor_input = true;
    p.tracks = vec![vox, master()];
    let d = difference(&p, &plain, &|_| {}, &with_a_new_track, 0.5);
    assert!(d < 1e-6, "off by {d}");
}

/// Switching monitoring off is a change one is meant to hear, but not as a step.
#[test]
fn a_monitor_switched_off_fades_out() {
    let mut p = Project::new("p", "P");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.armed = true;
    vox.monitor_input = true;
    p.tracks = vec![vox, master()];
    let mut player = Player::new(plain(&p));
    let level = player.run(40, 0.5)[40 * BLOCK - 1];
    p.tracks[0].monitor_input = false;
    player.ctl.swap.submit(plain(&p));
    let after = player.run(4, 0.5);
    let step = after
        .windows(2)
        .fold((after[0] - level).abs(), |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.01, "a step of {step}");
    assert_eq!(after[after.len() - 1], 0.0);
}

#[test]
fn a_ringing_sample_of_a_channel_goes_on() {
    let mut p = Project::new("p", "P");
    p.tracks = vec![Track::new(1, "Keys", TrackKind::Midi), master()];
    p.assets.push(Asset {
        id: "tone".into(),
        storage: "external".into(),
        path: "tone.wav".into(),
        relative_path: "tone.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: 1.0,
        channels: 1,
        raw: Obj::new(),
    });
    rack::add_channel(&mut p, "Ch", "sample", 0, Some("tone")).unwrap();
    rack::add_pattern(&mut p).unwrap();
    let id = rack::Rack::read(&p.raw).unwrap().channels[0].id.get();
    let build = move |p: &Project| {
        let wave = (0..RATE).map(|i| (i as f32 * 0.05).sin() * 0.8).collect();
        let mut s = MemorySources::new();
        s.insert(
            "tone",
            AudioBuffer {
                sample_rate: RATE,
                channels: vec![wave],
            },
        );
        Renderer::new_shared(p, &s, &settings(Some(id)))
    };
    let start = |x: &mut Player| {
        x.ctl.notes.send(press(60));
    };
    let d = difference(&p, &build, &start, &with_a_new_track, 0.0);
    assert!(d < 1e-6, "off by {d}");
}

/// A plug-in instrument that sounds louder with every key that is down. Clones are one instance.
#[derive(Clone, Default)]
struct Organ(Arc<Mutex<Vec<u8>>>);

impl HostedFx for Organ {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        let mut down = self.0.lock().unwrap();
        for e in block.events {
            match e.kind {
                HostEventKind::NoteOn { pitch, .. } => down.push(pitch),
                HostEventKind::NoteOff { pitch, .. } => down.retain(|p| *p != pitch),
                HostEventKind::AllNotesOff => down.clear(),
                _ => {}
            }
        }
        let level = 0.1 * down.len() as f32;
        l.fill(level);
        r.fill(level);
    }
    fn latency_frames(&self) -> u32 {
        0
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn reset(&mut self) {
        self.0.lock().unwrap().clear();
    }
    fn is_instrument(&self) -> bool {
        true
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

/// As the live provider does: one instance for all renderers.
impl PluginProvider for Organ {
    fn create(&self, _: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        Ok(Box::new(self.clone()))
    }
}

/// A new, silent instance for every renderer (a plug-in that was loaded again).
struct Fresh;

impl PluginProvider for Fresh {
    fn create(&self, _: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        Ok(Box::new(Organ::default()))
    }
}

/// An armed track with a plug-in instrument and a clip whose one note sounds all the time.
fn organ_with_a_note() -> Project {
    let mut p = Project::new("p", "P");
    let mut t = keys(1);
    t.effects
        .push(Effect::new(1, EffectKind::Plugin, Vec::new()));
    p.tracks = vec![t, master()];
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
    p
}

fn organ_renderer(p: &Project, provider: &dyn PluginProvider) -> Renderer<'static> {
    Renderer::new_shared_with(p, &MemorySources::new(), &settings(None), Some(provider))
}

/// The keys that are down in the plug-in (as its level says) after the song played with a key held and `edit` was made.
fn keys_down_after(
    provider: &dyn PluginProvider,
    edit: &dyn Fn(&mut Project),
    release: bool,
) -> f32 {
    let mut p = organ_with_a_note();
    let mut player = Player::new(organ_renderer(&p, provider));
    player.ctl.notes.send_to(1, press(60));
    let before = player.run(20, 0.0);
    assert!(
        (before[before.len() - 1] - 0.2).abs() < 1e-6,
        "clip and key"
    );
    edit(&mut p);
    player.ctl.swap.submit(organ_renderer(&p, provider));
    if release {
        player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    }
    let after = player.run(8, 0.0);
    after[after.len() - 1]
}

#[test]
fn an_edit_that_takes_a_sounding_note_away_ends_it_and_keeps_the_key() {
    let remove = |p: &mut Project| p.clips.clear();
    let level = keys_down_after(&Organ::default(), &remove, false);
    assert!((level - 0.1).abs() < 1e-6, "only the held key: {level}");
    let released = keys_down_after(&Organ::default(), &remove, true);
    assert_eq!(released, 0.0, "a key let go in that moment does not hang");
}

#[test]
fn a_plugin_that_was_loaded_again_gets_the_note_and_the_key() {
    let nothing = |_: &mut Project| {};
    let level = keys_down_after(&Fresh, &nothing, false);
    assert!((level - 0.2).abs() < 1e-6, "clip and key again: {level}");
    let released = keys_down_after(&Fresh, &nothing, true);
    assert!((released - 0.1).abs() < 1e-6, "clip only: {released}");
}

#[test]
fn a_held_key_of_a_plugin_instrument_stays_down() {
    let mut p = Project::new("p", "P");
    let mut t = keys(1);
    t.effects
        .push(Effect::new(1, EffectKind::Plugin, Vec::new()));
    p.tracks = vec![t, master()];
    let organ = Organ::default();
    let build = move |p: &Project| {
        Renderer::new_shared_with(p, &MemorySources::new(), &settings(None), Some(&organ))
    };
    let start = |x: &mut Player| {
        x.ctl.notes.send_to(1, press(60));
    };
    let d = difference(&p, &build, &start, &with_a_new_track, 0.0);
    assert!(d < 1e-6, "off by {d}");
}

/// The keys down in the plug-in after a held key lost its track's keyboard (and was then let go on the keyboard).
fn keys_left_after_the_track_stops_listening(playing: bool) -> usize {
    let mut p = organ_with_a_note();
    p.clips.clear();
    let organ = Organ::default();
    let mut player = Player::new(organ_renderer(&p, &organ));
    if !playing {
        player.ctl.transport.stop();
    }
    player.run(20, 0.0);
    player.ctl.notes.send_to(1, press(60));
    player.run(20, 0.0);
    assert_eq!(organ.0.lock().unwrap().len(), 1, "the key is down");
    p.tracks[0].armed = false;
    player.ctl.swap.submit(organ_renderer(&p, &organ));
    player.run(8, 0.0);
    player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    player.run(8, 0.0);
    let left = organ.0.lock().unwrap().len();
    left
}

#[test]
fn a_key_held_while_its_track_is_disarmed_does_not_hang() {
    assert_eq!(keys_left_after_the_track_stops_listening(true), 0);
}

#[test]
fn a_key_held_while_its_track_is_disarmed_does_not_hang_with_the_song_stopped() {
    // stopped and disarmed, the plug-in is not run until Play, which lets go of everything first
    let mut p = organ_with_a_note();
    p.clips.clear();
    let organ = Organ::default();
    let mut player = Player::new(organ_renderer(&p, &organ));
    player.ctl.transport.stop();
    player.run(20, 0.0);
    player.ctl.notes.send_to(1, press(60));
    player.run(20, 0.0);
    assert_eq!(organ.0.lock().unwrap().len(), 1, "the key is down");
    p.tracks[0].armed = false;
    player.ctl.swap.submit(organ_renderer(&p, &organ));
    player.run(8, 0.0);
    player.ctl.transport.play();
    player.run(8, 0.0);
    assert_eq!(organ.0.lock().unwrap().len(), 0);
}

/// Round a loop and after a jump a key that is still down goes on sounding in the plug-in, as do the clips' notes.
#[test]
fn a_held_key_of_a_plugin_instrument_goes_on_round_the_loop() {
    let mut p = organ_with_a_note();
    p.clips.clear();
    let organ = Organ::default();
    let mut player = Player::new(organ_renderer(&p, &organ));
    player.ctl.transport.send(Command::LoopStart(0));
    player
        .ctl
        .transport
        .send(Command::LoopEnd(10 * BLOCK as i64));
    player.ctl.transport.send(Command::LoopEnabled(true));
    player.run(4, 0.0);
    player.ctl.notes.send_to(1, press(60));
    let heard = player.run(40, 0.0);
    let held = &heard[BLOCK..];
    assert!(
        held.iter().all(|x| (x - 0.1).abs() < 1e-6),
        "silent after the loop went round"
    );
    player.ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    let after = player.run(20, 0.0);
    assert_eq!(after[after.len() - 1], 0.0);
}

/// Counts the frames it was run for.
#[derive(Clone, Default)]
struct Counter(Arc<Mutex<usize>>);

impl HostedFx for Counter {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], _: &HostBlock) {
        *self.0.lock().unwrap() += l.len();
        l.fill(0.25);
        r.fill(0.25);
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

impl PluginProvider for Counter {
    fn create(&self, _: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        Ok(Box::new(self.clone()))
    }
}

/// During the crossfade both renderers need the instrument's sound; the plug-in must get the time once.
#[test]
fn a_plugin_instrument_is_run_once_for_each_block_while_an_edit_fades_in() {
    let p = organ_with_a_note();
    let counter = Counter::default();
    let mut player = Player::new(organ_renderer(&p, &counter));
    player.run(40, 0.0);
    let before = *counter.0.lock().unwrap();
    player
        .ctl
        .swap
        .submit(organ_renderer(&with_a_new_track(&p), &counter));
    let heard = player.run(8, 0.0);
    assert_eq!(*counter.0.lock().unwrap() - before, 8 * BLOCK);
    assert!(heard.iter().all(|x| (x - 0.25).abs() < 1e-6), "no dip");
}
