//! ADR-0024: the live keyboard plays the chosen Beat Station channel, through the strip the channel plays into, with the transport
//! stopped or running. Everything goes through `Renderer::render_live`, the function the audio callback calls.

use yamaar_core::Obj;
use yamaar_engine::hosted::LiveNote;
use yamaar_engine::offline::Renderer;
use yamaar_engine::{MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::ids::{ChannelId, InsertNo};
use yamaar_model::inserts::{set_insert_settings, InsertSettings};
use yamaar_model::rack::{self, ChannelParams, NoteRec, Output};
use yamaar_model::{Asset, Clip, ClipKind, Project, Track, TrackKind};

const RATE: u32 = 48000;

fn project(source: &str) -> (Project, i64) {
    let mut p = Project::new("live", "Live");
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Keys", TrackKind::Midi),
        Track::new(9, "Master", TrackKind::Master),
    ];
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
    let sample = (source == "sample").then_some("tone");
    rack::add_channel(&mut p, "Ch", source, 0, sample).unwrap();
    rack::add_pattern(&mut p).unwrap();
    let id = rack::Rack::read(&p.raw).unwrap().channels[0].id;
    (p, id.get())
}

fn sources() -> MemorySources {
    let mut s = MemorySources::new();
    let wave =
        |i: u32| 0.8 * (f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin();
    s.insert(
        "tone",
        AudioBuffer {
            sample_rate: RATE,
            channels: vec![(0..RATE).map(|i| wave(i) as f32).collect()],
        },
    );
    s
}

struct Live<'a> {
    r: Renderer<'a>,
    at: i64,
}

impl Live<'_> {
    /// The next `blocks` blocks of 256 frames.
    fn run(&mut self, blocks: usize, play: bool) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..blocks {
            let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
            self.r.render_live(self.at, 256, &[], play, &mut l, &mut r);
            self.at += 256 * i64::from(play);
            out.extend(l.iter().zip(&r).map(|(a, b)| (a + b) / 2.0));
        }
        out
    }

    fn key(&mut self, pitch: u8, on: bool) -> bool {
        self.r.live_event(LiveNote {
            pitch,
            velocity: 1.0,
            on,
        })
    }
}

fn live<'a>(p: &Project, s: &'a MemorySources, channel: Option<i64>) -> Live<'a> {
    let settings = RenderSettings {
        sample_rate: RATE,
        live_channel: channel,
        ..Default::default()
    };
    Live {
        r: Renderer::new(p, s, &settings),
        at: 0,
    }
}

fn energy(v: &[f32]) -> f64 {
    (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn hz(v: &[f32]) -> f64 {
    let n = v.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    n as f64 * f64::from(RATE) / v.len() as f64
}

#[test]
fn keys_play_a_synth_channel_while_stopped_and_end_with_the_key() {
    let (p, id) = project("synth");
    let s = sources();
    let mut l = live(&p, &s, Some(id));
    assert!(l.r.has_live_instrument());
    assert_eq!(energy(&l.run(20, false)), 0.0);
    assert!(l.key(69, true));
    let held = l.run(100, false);
    assert!(energy(&held) > 1e-3, "{}", energy(&held));
    l.key(69, false);
    l.run(800, false);
    assert!(energy(&l.run(20, false)) < 1e-4);
    // nothing is chosen: nothing takes the notes
    let mut none = live(&p, &s, None);
    assert!(!none.r.has_live_instrument() && !none.key(69, true));
}

#[test]
fn keys_play_a_sample_at_the_pitch_of_the_key_and_a_drum_as_it_is() {
    let s = sources();
    let (p, id) = project("sample");
    let root = rack::Rack::read(&p.raw).unwrap().channels[0]
        .sample_root
        .unwrap();
    for (up, want) in [(0, 440.0), (12, 880.0), (-12, 220.0)] {
        let mut l = live(&p, &s, Some(id));
        l.key((root + up) as u8, true);
        let got = hz(&l.run(60, false));
        assert!((got - want).abs() < want * 0.03, "{up}: {got}");
        // a one shot goes on after the key is up, and ends when everything is told to stop
        l.key((root + up) as u8, false);
        assert!(energy(&l.run(10, false)) > 0.01);
        l.r.live_all_notes_off();
        l.run(3, false);
        assert_eq!(energy(&l.run(3, false)), 0.0);
    }
    let (p, id) = project("kick");
    let mut l = live(&p, &s, Some(id));
    l.key(40, true);
    assert!(energy(&l.run(40, false)) > 0.01);
}

#[test]
fn a_key_sounds_as_loud_as_the_same_note_in_the_pattern_and_goes_through_the_insert() {
    let s = sources();
    let (mut p, id) = project("sample");
    let c = rack::Rack::read(&p.raw).unwrap().channels[0].clone();
    let params = ChannelParams {
        volume: 0.6,
        pan: -0.4,
        mute: false,
        solo: false,
    };
    rack::set_channel(&mut p, c.id, params).unwrap();
    rack::set_channel_output(&mut p, c.id, Output::Insert(InsertNo::new(7).unwrap())).unwrap();
    let quiet = InsertSettings {
        volume: 0.5,
        ..Default::default()
    };
    set_insert_settings(&mut p, 7, quiet).unwrap();
    let mut l = live(&p, &s, Some(id));
    l.key(c.sample_root.unwrap() as u8, true);
    let live_level = energy(&l.run(60, false));

    let pat = rack::Rack::read(&p.raw).unwrap().patterns[0].id;
    let n = NoteRec {
        pitch: c.sample_root.unwrap(),
        start: 0.0,
        length: 1.0,
        velocity: 127,
    };
    rack::set_notes(&mut p, pat, c.id, vec![n]).unwrap();
    p.tracks
        .insert(1, Track::new(2, "Patterns", TrackKind::Pattern));
    let mut clip = Clip::new_audio(5, 2, "", 0.0, 4.0);
    clip.kind = ClipKind::Pattern;
    clip.raw
        .set("patternId", yamaar_core::Value::Num(pat.get() as f64));
    p.clips.push(clip);
    let mut l = live(&p, &s, None);
    let song = energy(&l.run(60, true));
    assert!(
        song > 0.01 && (live_level / song - 1.0).abs() < 0.05,
        "{live_level} {song}"
    );
}

#[test]
fn a_muted_channel_takes_no_notes_and_the_chosen_one_is_played_instead_of_an_armed_track() {
    let s = sources();
    let (mut p, id) = project("synth");
    let mut flags = ChannelParams {
        volume: 0.8,
        pan: 0.0,
        mute: true,
        solo: false,
    };
    rack::set_channel(&mut p, ChannelId::new(id), flags).unwrap();
    assert!(!live(&p, &s, Some(id)).r.has_live_instrument());
    flags.mute = false;
    rack::set_channel(&mut p, ChannelId::new(id), flags).unwrap();
    p.tracks[0].armed = true;
    p.tracks[0].midi_input = "all".into();
    let mut l = live(&p, &s, Some(id));
    assert!(l.r.has_live_instrument() && l.key(60, true));
    assert!(energy(&l.run(20, false)) > 1e-3);
}

#[test]
fn choosing_another_channel_keeps_what_sounds_and_a_held_key_outlives_an_edit() {
    let s = sources();
    let (p, id) = project("synth");
    let mut old = live(&p, &s, Some(id));
    old.key(60, true);
    old.run(50, false);
    // an edit elsewhere: the key that is held goes on
    let mut new = live(&p, &s, Some(id));
    assert!(new.r.adopt_from(&mut old.r));
    assert!(energy(&new.run(20, false)) > 1e-3);
    // another channel (here: none): the renderer is still taken over, with one strip less
    let mut none = live(&p, &s, None);
    assert!(none.r.adopt_from(&mut new.r));
}
