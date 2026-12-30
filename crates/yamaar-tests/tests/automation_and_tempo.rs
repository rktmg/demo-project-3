//! ADR-0025 and ADR-0026 as they sound: automation clips drive what they are pointed at, and a tempo change moves everything after it.
//! Through the offline renderer, which export and live playback share.

use yamaar_core::{Obj, Value};
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::fx::{self, AutoPoint, AutoTarget, Curve};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{autoclip, rack, tempo, Asset, Clip, ClipKind, Note, Project, Track, TrackKind};

const RATE: u32 = 48000;

/// 120 BPM, an audio track, a MIDI track, a pattern track and the Master; `dc` is four seconds of a constant 0.5, `click` one sample.
fn project() -> Project {
    let mut p = Project::new("at", "AT");
    p.settings.bpm = 120.0;
    p.settings.automation_read = true;
    p.tracks = vec![
        Track::new(1, "Audio", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Patterns", TrackKind::Pattern),
        Track::new(9, "Master", TrackKind::Master),
    ];
    for id in ["dc", "click"] {
        p.assets.push(Asset {
            id: id.into(),
            storage: "external".into(),
            path: format!("{id}.wav"),
            relative_path: format!("{id}.wav"),
            sample_rate: f64::from(RATE),
            duration_seconds: 4.0,
            channels: 1,
            raw: Obj::new(),
        });
    }
    p
}

fn render(p: &Project) -> Vec<f32> {
    let mut s = MemorySources::new();
    let n = 4 * RATE as usize;
    let mut click = vec![0.0f32; n];
    click[0] = 1.0;
    for (id, v) in [("dc", vec![0.5f32; n]), ("click", click)] {
        s.insert(
            id,
            AudioBuffer {
                sample_rate: RATE,
                channels: vec![v],
            },
        );
    }
    let set = RenderSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    let r = render_project(p, &s, &set);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r.audio.channels[0].clone()
}

fn clip(p: &mut Project, track: i64, asset: &str, start: f64, length: f64) -> i64 {
    let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    p.clips
        .push(Clip::new_audio(id, track, asset, start, length));
    id
}

fn at(v: &[f32], seconds: f64) -> f32 {
    v[(seconds * f64::from(RATE)) as usize]
}

/// The seconds at which something starts after silence.
fn onsets(v: &[f32]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut quiet = usize::MAX;
    for (i, x) in v.iter().enumerate() {
        if x.abs() > 1e-3 {
            if quiet > 2000 {
                out.push(i as f64 / f64::from(RATE));
            }
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
    }
    out
}

fn same(got: &[f64], want: &[f64]) {
    let near = got.iter().zip(want).all(|(a, b)| (a - b).abs() < 2e-4);
    assert!(
        got.len() == want.len() && near,
        "got {got:?}, want {want:?}"
    );
}

fn line(points: &[(f64, f64)]) -> Vec<AutoPoint> {
    let point = |&(beat, value)| AutoPoint {
        beat,
        value,
        curve: Some(Curve::Linear),
    };
    points.iter().map(point).collect()
}

#[test]
fn an_automation_clip_moves_a_fader_and_the_fader_keeps_the_last_value() {
    let mut p = project();
    clip(&mut p, 1, "dc", 0.0, 8.0);
    let before = render(&p);
    let volume = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    let curve = line(&[(0.0, 0.8), (2.0, 0.0), (4.0, 0.4)]);
    let id = autoclip::add(&mut p, volume, "Fader", (2.0, 4.0), Some(curve), (0, 0)).unwrap();
    let v = render(&p);
    // 0.8 of the lane is a gain of 1 (the unity fader), beat 2 = 1 s
    for (s, gain) in [(0.5, 1.0), (1.5, 0.5), (2.0, 0.0), (2.5, 0.25), (3.5, 0.5)] {
        let want = at(&before, s) * gain;
        assert!((at(&v, s) - want).abs() < 2e-3, "{s}: {} {want}", at(&v, s));
    }
    // half the clip: it ends in the middle of its curve
    p.clips
        .iter_mut()
        .find(|c| c.id == id.get())
        .unwrap()
        .length = 1.0;
    let v = render(&p);
    assert!((at(&v, 3.0) - at(&before, 3.0) * 0.5).abs() < 2e-3);
    // with Automation Read off the clip does nothing, like a lane
    p.settings.automation_read = false;
    assert_eq!(render(&p), before);
}

#[test]
fn an_automation_clip_turns_a_knob_of_an_effect_on_an_insert() {
    let mut p = project();
    let c = clip(&mut p, 1, "dc", 0.0, 8.0);
    yamaar_model::inserts::assign_clip_insert(&mut p, c, 5).unwrap();
    let dry = render(&p);
    // the volume of Insert 5 itself
    let volume = AutoTarget::Volume(ChannelRef::Insert(5));
    autoclip::add(
        &mut p,
        volume,
        "Insert 5",
        (4.0, 2.0),
        Some(line(&[(0.0, 0.0)])),
        (0, 0),
    )
    .unwrap();
    let v = render(&p);
    assert_eq!(at(&v, 1.0), at(&dry, 1.0));
    assert!(
        at(&v, 2.5).abs() < 1e-3 && at(&v, 3.5).abs() < 1e-3,
        "held after the clip"
    );
}

#[test]
fn a_tempo_change_moves_clips_notes_steps_and_lanes() {
    let mut p = project();
    for b in 0..8 {
        clip(&mut p, 1, "click", f64::from(b), 0.5);
    }
    same(
        &onsets(&render(&p)),
        &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5],
    );
    // from beat 2 on half as fast, from beat 6 on twice as fast as at the start
    tempo::set(&mut p, 2.0, 60.0).unwrap();
    tempo::set(&mut p, 6.0, 240.0).unwrap();
    same(
        &onsets(&render(&p)),
        &[0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 5.25],
    );

    // the steps of a pattern clip, one on every beat
    p.clips.clear();
    rack::add_channel(&mut p, "Click", "sample", 0, Some("click")).unwrap();
    let pat = rack::add_pattern(&mut p).unwrap();
    let ch = rack::Rack::read(&p.raw).unwrap().channels[0].id;
    for step in [0, 4, 8, 12] {
        rack::set_step(&mut p, pat, ch, step, Some((127, true))).unwrap();
    }
    let mut c = Clip::new_audio(1, 3, "", 0.0, 8.0);
    c.kind = ClipKind::Pattern;
    c.raw.set("patternId", Value::Num(pat.get() as f64));
    p.clips.push(c);
    same(
        &onsets(&render(&p)),
        &[0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 5.25],
    );
}

#[test]
fn notes_and_automation_follow_the_tempo_and_the_song_ends_later() {
    let mut p = project();
    let mut c = Clip::new_audio(1, 2, "", 1.0, 4.0);
    c.kind = ClipKind::Midi;
    c.notes = [0.0, 2.0]
        .iter()
        .enumerate()
        .map(|(i, s)| Note {
            id: i as i64 + 1,
            pitch: 72,
            velocity: 1.0,
            start: *s,
            length: 0.25,
            raw: Obj::new(),
        })
        .collect();
    p.clips.push(c);
    let one = render(&p).len();
    tempo::set(&mut p, 2.0, 60.0).unwrap();
    let v = render(&p);
    let got = onsets(&v);
    // beat 1 = 0.5 s, beat 3 = 2 s; the song ends at beat 5: 2.5 s before, 4 s now
    assert!((got[0] - 0.5).abs() < 0.01 && got.iter().any(|t| (t - 2.0).abs() < 0.01));
    assert_eq!((one, v.len()), (120_000, 192_000));

    let mut p = project();
    clip(&mut p, 1, "dc", 0.0, 6.0);
    let volume = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    fx::set_automation(&mut p, volume, line(&[(0.0, 0.8), (4.0, 0.0)])).unwrap();
    let full = at(&render(&p), 0.0);
    tempo::set(&mut p, 2.0, 60.0).unwrap();
    let v = render(&p);
    // beat 1 (0.5 s), beat 2 (1 s), beat 3 (2 s)
    for (s, gain) in [(0.5, 0.75), (1.0, 0.5), (2.0, 0.25)] {
        assert!((at(&v, s) - full * gain).abs() < 3e-3, "{s}: {}", at(&v, s));
    }
}

#[test]
fn a_clip_that_follows_the_tempo_stretches_piece_by_piece() {
    let mut p = project();
    // a recording at 120 BPM: a click on every beat for 4 beats (2 s)
    let id = clip(&mut p, 1, "beat", 0.0, 4.0);
    p.assets.push(Asset {
        id: "beat".into(),
        path: "beat.wav".into(),
        ..p.assets[0].clone()
    });
    let mut e = Obj::new();
    let mut seg = Obj::new();
    seg.set("start", Value::Num(0.0));
    seg.set("end", Value::Num(2.0));
    e.set("segments", Value::Arr(vec![Value::Obj(seg)]));
    e.set("tempoSync", Value::Bool(true));
    e.set("sourceBpm", Value::Num(120.0));
    let c = p.clips.iter_mut().find(|c| c.id == id).unwrap();
    c.raw.set("audioEdit", Value::Obj(e));
    tempo::set(&mut p, 2.0, 60.0).unwrap();
    assert!(yamaar_model::tempo::audio_follows_tempo(&p.clips[0]));

    let mut s = MemorySources::new();
    let tone = |i: u32| {
        let t = f64::from(i % (RATE / 2)) / f64::from(RATE);
        ((t * 900.0 * std::f64::consts::TAU).sin() * (-t * 60.0).exp()) as f32
    };
    s.insert(
        "beat",
        AudioBuffer {
            sample_rate: RATE,
            channels: vec![(0..2 * RATE).map(tone).collect()],
        },
    );
    let set = RenderSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    let r = render_project(&p, &s, &set);
    let v = &r.audio.channels[0];
    assert_eq!(v.len(), 3 * RATE as usize, "2 beats at 120 and 2 at 60");
    let loud = |s: f64| {
        let a = (s * f64::from(RATE)) as usize;
        v[a..a + 1500].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    for beat in [0.0, 0.5, 1.0, 2.0] {
        assert!(loud(beat) > 0.2, "{beat}: {}", loud(beat));
    }
    for between in [0.35, 0.85, 1.6, 2.6] {
        assert!(loud(between) < 0.06, "{between}: {}", loud(between));
    }
}

#[test]
fn two_takes_meet_without_a_click_and_without_a_hole() {
    use yamaar_model::recorded::{add_recorded_takes, RecordedTake};
    let mut p = project();
    p.assets.clear();
    let mut s = MemorySources::new();
    // two recordings of the same tone, one a quarter of a period later
    for (n, phase) in [(1, 0.0), (2, 0.25)] {
        let tone = |i: u32| {
            let t = f64::from(i) * 220.0 / f64::from(RATE) + phase;
            0.5 * (t * std::f64::consts::TAU).sin() as f32
        };
        let take = RecordedTake {
            track_id: 1,
            path: format!("/r/{n}.wav"),
            channels: 1,
            sample_rate: f64::from(RATE),
            duration_seconds: 4.0,
            start_beats: 0.0,
            length_beats: 8.0,
            offset_seconds: 0.0,
        };
        add_recorded_takes(&mut p, &[take]);
        s.insert(
            &format!("asset-{n}"),
            AudioBuffer {
                sample_rate: RATE,
                channels: vec![(0..4 * RATE).map(tone).collect()],
            },
        );
    }
    let set = RenderSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    let render = |p: &Project| render_project(p, &s, &set).audio.channels[0].clone();
    let second = render(&p);
    let id = yamaar_model::takes::groups(&p)[0].id;
    yamaar_model::takes::choose(&mut p, id, 1, 2.0, 4.0).unwrap();
    let v = render(&p);
    assert_eq!(v.len(), second.len());
    let peak = second.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let step = |v: &[f32]| v.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(
        step(&v) < step(&second) * 1.5,
        "{} {}",
        step(&v),
        step(&second)
    );
    // the level near a joint (1 s) is the level elsewhere
    for w in v[(0.98 * f64::from(RATE)) as usize..(1.02 * f64::from(RATE)) as usize].chunks(219) {
        let top = w.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(
            w.len() < 219 || top > peak * 0.8 && top < peak * 1.2,
            "{top}"
        );
    }
    assert_eq!(v[10..1000], second[10..1000], "outside nothing changed");
    assert_ne!(v[60_000..61_000], second[60_000..61_000]);
}
