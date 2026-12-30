//! ADR-0021: a Beat Station synth channel is heard, a sample channel follows the notes' pitch, and swing moves the steps. All
//! through the offline renderer, which the live engine shares.

use yamaar_core::{Obj, Value};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::ids::{InsertNo, PatternId};
use yamaar_model::inserts::{set_insert_settings, InsertSettings};
use yamaar_model::rack::{self, NoteRec, Output};
use yamaar_model::{Asset, Clip, ClipKind, Project, Track, TrackKind};

const RATE: u32 = 48000;

/// 120 BPM, a pattern track with one pattern clip of one bar, one channel of `source`.
fn project(source: &str) -> (Project, rack::Channel, PatternId) {
    let mut p = Project::new("bs", "BS");
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Patterns", TrackKind::Pattern),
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
    rack::add_channel(
        &mut p,
        "Ch",
        source,
        0,
        (source == "sample").then_some("tone"),
    )
    .unwrap();
    let pat = rack::add_pattern(&mut p).unwrap();
    let mut c = Clip::new_audio(5, 1, "", 0.0, 4.0);
    c.kind = ClipKind::Pattern;
    c.raw.set("patternId", Value::Num(pat.get() as f64));
    p.clips.push(c);
    let ch = rack::Rack::read(&p.raw).unwrap().channels[0].clone();
    (p, ch, pat)
}

fn render(p: &Project) -> Vec<f32> {
    let mut s = MemorySources::new();
    // a 440 Hz sine, so a pitch can be measured by counting zero crossings
    let v: Vec<f32> = (0..RATE)
        .map(|i| {
            (0.8 * (f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin()) as f32
        })
        .collect();
    s.insert(
        "tone",
        AudioBuffer {
            sample_rate: RATE,
            channels: vec![v],
        },
    );
    let set = RenderSettings {
        sample_rate: RATE,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let r = render_project(p, &s, &set);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r.audio.channels[0].clone()
}

fn note(pitch: i64, start: f64, length: f64) -> NoteRec {
    NoteRec {
        pitch,
        velocity: 100,
        start,
        length,
    }
}

fn params(c: &rack::Channel) -> rack::ChannelParams {
    rack::ChannelParams {
        volume: c.volume,
        pan: c.pan,
        mute: c.mute,
        solo: c.solo,
    }
}

fn energy(v: &[f32]) -> f64 {
    v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum()
}

/// Frequency by zero crossings of `v` (a clean tone).
fn hz(v: &[f32]) -> f64 {
    let n = v.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    n as f64 * f64::from(RATE) / v.len() as f64
}

/// The first frame louder than silence.
fn onset(v: &[f32]) -> usize {
    v.iter().position(|x| x.abs() > 1e-4).expect("silent")
}

#[test]
fn a_synth_channel_plays_its_notes_through_its_own_fader_and_insert() {
    let (mut p, ch, pat) = project("synth");
    assert_eq!(energy(&render(&p)), 0.0, "no note yet");
    rack::set_notes(&mut p, pat, ch.id, vec![note(60, 1.0, 1.0)]).unwrap();
    let v = render(&p);
    assert!(energy(&v) > 0.1, "the synth is heard: {}", energy(&v));
    let at = onset(&v) as f64 / 24000.0;
    assert!((0.98..1.05).contains(&at), "beat {at}");
    // the channel's fader
    let mut half = params(&ch);
    half.volume = 0.5;
    rack::set_channel(&mut p, ch.id, half).unwrap();
    let r = energy(&render(&p)) / energy(&v);
    assert!((r - 0.25).abs() < 0.02, "half the level: {r}");
    // its Insert: a muted Insert silences it, another channel's does not
    rack::set_channel_output(&mut p, ch.id, Output::Insert(InsertNo::new(4).unwrap())).unwrap();
    assert!(energy(&render(&p)) > 0.1);
    let muted = InsertSettings {
        mute: true,
        ..Default::default()
    };
    set_insert_settings(&mut p, 5, muted).unwrap();
    assert!(energy(&render(&p)) > 0.1);
    set_insert_settings(&mut p, 4, muted).unwrap();
    assert_eq!(energy(&render(&p)), 0.0);
}

#[test]
fn a_synth_channel_plays_its_steps_and_a_muted_channel_is_silent() {
    let (mut p, ch, pat) = project("synth");
    rack::set_step(&mut p, pat, ch.id, 4, Some((110, true))).unwrap();
    let v = render(&p);
    let at = onset(&v) as f64 / 24000.0;
    assert!((0.98..1.05).contains(&at), "step 5 is beat 1: {at}");
    let mut m = params(&ch);
    m.mute = true;
    rack::set_channel(&mut p, ch.id, m).unwrap();
    assert_eq!(energy(&render(&p)), 0.0);
}

#[test]
fn a_sample_follows_the_pitch_of_its_notes_and_a_step_plays_it_as_recorded() {
    let (mut p, ch, pat) = project("sample");
    let mut at_pitch = |pitch: i64| {
        rack::set_notes(&mut p, pat, ch.id, vec![note(pitch, 0.0, 1.0)]).unwrap();
        hz(&render(&p)[1000..9000])
    };
    assert!(
        (at_pitch(60) - 440.0).abs() < 10.0,
        "C5 is the recorded pitch"
    );
    assert!((at_pitch(72) - 880.0).abs() < 15.0, "an octave up");
    assert!((at_pitch(48) - 220.0).abs() < 10.0, "an octave down");
    rack::set_notes(&mut p, pat, ch.id, vec![]).unwrap();
    rack::set_step(&mut p, pat, ch.id, 0, Some((100, true))).unwrap();
    assert!((hz(&render(&p)[1000..9000]) - 440.0).abs() < 10.0);
}

#[test]
fn a_sample_channel_made_before_the_root_was_stored_sounds_as_it_did() {
    let (mut p, ch, pat) = project("sample");
    if let Some(Value::Obj(r)) = p.raw.get_mut("rack") {
        if let Some(Value::Arr(a)) = r.get_mut("channels") {
            if let Some(Value::Obj(o)) = a.first_mut() {
                o.remove("sampleRoot");
            }
        }
    }
    rack::set_notes(&mut p, pat, ch.id, vec![note(72, 0.0, 1.0)]).unwrap();
    assert!((hz(&render(&p)[1000..9000]) - 440.0).abs() < 10.0);
}

#[test]
fn swing_moves_every_second_step_and_nothing_else() {
    for source in ["kick", "synth"] {
        let (mut p, ch, pat) = project(source);
        rack::set_step(&mut p, pat, ch.id, 1, Some((110, true))).unwrap();
        let straight = onset(&render(&p));
        rack::set_pattern_swing(&mut p, pat, 1.0).unwrap();
        let late = onset(&render(&p)) - straight;
        // half a step at 120 BPM is 1/16 s
        assert!((2990..=3010).contains(&late), "{source}: {late} frames");
        rack::set_step(&mut p, pat, ch.id, 0, Some((110, true))).unwrap();
        assert!(
            onset(&render(&p)) < 100,
            "{source}: step 1 stays on the beat"
        );
        assert!(rack::set_pattern_swing(&mut p, pat, 1.5).is_err());
    }
}
