//! ADR-0031: every MIDI track that listens has a live instrument of its own, inside its strip. Checked against the renderer the audio
//! callback uses (`Renderer::render_live`) and through the callback itself (`LiveEngine`).

use yamaar_audio_io::live::LiveEngine;
use yamaar_audio_io::{AudioCallback, NoteEvent};
use yamaar_engine::offline::Renderer;
use yamaar_engine::{HostEventKind, MemorySources, RenderSettings};
use yamaar_model::{Clip, ClipKind, Effect, EffectKind, Note, Project, Track, TrackKind};

const RATE: u32 = 48000;

/// Three armed MIDI tracks: the built-in sound, a Synth card, and one that listens to a single device.
fn project() -> Project {
    let mut p = Project::new("tracks", "Tracks");
    p.settings.bpm = 120.0;
    let midi = |id: i64, name: &str| {
        let mut t = Track::new(id, name, TrackKind::Midi);
        t.armed = true;
        t.midi_input = "all".into();
        t
    };
    let mut lead = midi(2, "Lead");
    lead.effects
        .push(Effect::new(1, EffectKind::Synth, Vec::new()));
    let mut pads = midi(3, "Pads");
    pads.midi_input = "some-device".into();
    p.tracks = vec![
        midi(1, "Keys"),
        lead,
        pads,
        Track::new(4, "Not armed", TrackKind::Midi),
        Track::new(9, "Master", TrackKind::Master),
    ];
    p
}

fn renderer<'a>(p: &Project, s: &'a MemorySources) -> Renderer<'a> {
    let settings = RenderSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    Renderer::new(p, s, &settings)
}

/// The next `blocks` blocks of 256 frames, left and right, with the transport stopped.
fn run(r: &mut Renderer, blocks: usize) -> (Vec<f32>, Vec<f32>) {
    let mut out = (Vec::new(), Vec::new());
    for _ in 0..blocks {
        let (mut a, mut b) = ([0.0f32; 256], [0.0f32; 256]);
        r.render_live(0, 256, &[], false, &mut a, &mut b);
        out.0.extend(a);
        out.1.extend(b);
    }
    out
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn on(pitch: u8) -> HostEventKind {
    let velocity = 0.8;
    HostEventKind::NoteOn { pitch, velocity }
}

fn off(pitch: u8) -> HostEventKind {
    let velocity = 0.0;
    HostEventKind::NoteOff { pitch, velocity }
}

#[test]
fn each_track_plays_its_own_notes_with_its_own_sound_and_nobody_elses() {
    let (p, s) = (project(), MemorySources::new());
    let of = |track: i64| {
        let mut r = renderer(&p, &s);
        assert!(r.plays_live());
        assert!(r.live_to(track, 0, on(60)), "track {track}");
        run(&mut r, 60).0
    };
    let (keys, lead, pads) = (of(1), of(2), of(3));
    for (name, v) in [("keys", &keys), ("lead", &lead), ("pads", &pads)] {
        assert!(rms(v) > 1e-3, "{name} is silent");
    }
    assert_eq!(keys, pads, "the built-in sound on both");
    assert_ne!(keys, lead, "the Synth card has another sound");
    // together they are the sum of the parts
    let mut r = renderer(&p, &s);
    for t in [1, 2, 3] {
        assert!(r.live_to(t, 0, on(60)));
    }
    let all = run(&mut r, 60).0;
    for (i, x) in all.iter().enumerate() {
        assert!(
            (x - (keys[i] + lead[i] + pads[i])).abs() < 1e-5,
            "frame {i}"
        );
    }
    // a track that does not listen takes nothing
    assert!(!r.live_to(4, 0, on(64)) && !r.live_to(77, 0, on(64)));
}

#[test]
fn a_live_note_goes_through_the_strip_of_its_track() {
    let s = MemorySources::new();
    let play = |edit: &dyn Fn(&mut Track)| {
        let mut p = project();
        edit(&mut p.tracks[0]);
        let mut r = renderer(&p, &s);
        r.live_to(1, 0, on(57));
        run(&mut r, 60)
    };
    let (l, r) = play(&|_| {});
    assert!((rms(&l) - rms(&r)).abs() < 1e-9);
    let (half, _) = play(&|t| t.volume = 0.5);
    assert!((rms(&half) / rms(&l) - 0.5).abs() < 1e-3, "the fader");
    assert_eq!(rms(&play(&|t| t.mute = true).0), 0.0, "Mute");
    let (left, right) = play(&|t| t.pan = -1.0);
    assert!(rms(&left) > 1e-3 && rms(&right) < 1e-6, "pan");
    let wet = play(&|t| {
        let mut d = Effect::new(5, EffectKind::Other("crusher".into()), Vec::new());
        d.params = yamaar_dsp_defaults("crusher");
        t.effects.push(d);
    });
    assert_ne!(wet.0, l, "its effects");
}

fn yamaar_dsp_defaults(tag: &str) -> Vec<f64> {
    let d = yamaar_dsp::params::default_params(tag).unwrap_or_default();
    d.into_iter().map(f64::from).collect()
}

/// What is played live must sound like the same note in a clip.
#[test]
fn a_live_note_sounds_as_it_does_in_a_clip() {
    let s = MemorySources::new();
    for track in [1, 2] {
        let mut p = project();
        let mut c = Clip::new_audio(10, track, "", 0.0, 4.0);
        c.kind = ClipKind::Midi;
        c.notes = vec![Note {
            id: 1,
            pitch: 60,
            velocity: 102.0, // 0.8 of 127, rounded
            start: 0.0,
            length: 2.0,
            raw: Default::default(),
        }]
        .into();
        p.clips.push(c);
        let mut r = renderer(&p, &s);
        let mut played = Vec::new();
        for k in 0..60 {
            let (mut a, mut b) = ([0.0f32; 256], [0.0f32; 256]);
            r.render_live(k * 256, 256, &[], true, &mut a, &mut b);
            played.extend(a);
        }
        let mut r = renderer(&p, &s);
        let (pitch, velocity) = (60, 102.0 / 127.0);
        r.live_to(track, 0, HostEventKind::NoteOn { pitch, velocity });
        let live = run(&mut r, 60).0;
        assert!(rms(&live) > 1e-3);
        assert!(
            (rms(&live) / rms(&played) - 1.0).abs() < 0.02,
            "track {track}: {} live, {} in the clip",
            rms(&live),
            rms(&played)
        );
    }
}

#[test]
fn a_switched_off_synth_and_an_export_are_silent() {
    let s = MemorySources::new();
    let mut p = project();
    p.tracks[1].effects[0].enabled = false;
    let mut r = renderer(&p, &s);
    assert!(
        r.live_to(2, 0, on(60)),
        "taken, so that nothing else plays it"
    );
    assert_eq!(rms(&run(&mut r, 40).0), 0.0);
    // armed tracks add nothing to a render
    let mut out = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    renderer(&project(), &s).render_chunk(0, 1024, &mut out.0, &mut out.1);
    assert!(out.0.iter().chain(&out.1).all(|x| x.to_bits() == 0));
}

#[test]
fn the_pedal_holds_a_live_note() {
    let (p, s) = (project(), MemorySources::new());
    for track in [1, 2] {
        let mut r = renderer(&p, &s);
        let pedal = |value| HostEventKind::ControlChange { cc: 64, value };
        r.live_to(track, 0, on(60));
        r.live_to(track, 0, pedal(127));
        run(&mut r, 20);
        r.live_to(track, 0, off(60));
        run(&mut r, 60);
        assert!(rms(&run(&mut r, 20).0) > 1e-3, "track {track}: held");
        r.live_to(track, 0, pedal(0));
        run(&mut r, 900);
        assert!(rms(&run(&mut r, 20).0) < 1e-4, "track {track}: let go");
    }
}

fn block(e: &mut LiveEngine, n: usize) -> Vec<f32> {
    let mut all = Vec::new();
    for _ in 0..n {
        let mut out = vec![0.0f32; 512];
        e.process(&mut out, 2);
        all.extend(out.iter().step_by(2));
    }
    all
}

/// Through the audio callback: an address reaches its track, a held key survives the renderer that an edit builds, and a key that was
/// pressed before its track had an instrument does not hang.
#[test]
fn held_keys_survive_an_edit_and_never_hang() {
    let (mut e, ctl) = LiveEngine::new(None, RATE);
    let build = |p: &Project| {
        let settings = RenderSettings {
            sample_rate: RATE,
            ..Default::default()
        };
        Renderer::new_shared(p, &MemorySources::new(), &settings)
    };
    // no renderer yet: the built-in voices play it
    ctl.notes.send_to(1, note(60));
    assert!(rms(&block(&mut e, 40)) > 1e-3);
    let mut p = project();
    ctl.swap.submit(build(&p));
    block(&mut e, 4);
    ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    block(&mut e, 20);
    assert_eq!(rms(&block(&mut e, 10)), 0.0, "no hanging note");
    // a key on each track, then an edit that rebuilds the renderer
    ctl.notes.send_to(1, note(60));
    ctl.notes.send_to(2, note(64));
    let before = rms(&block(&mut e, 60)[40 * 256..]);
    p.tracks.insert(3, Track::new(20, "New", TrackKind::Audio));
    ctl.swap.submit(build(&p));
    let after = block(&mut e, 60);
    assert!(after.chunks(256).all(|c| rms(c) > 0.2 * before), "no gap");
    ctl.notes.send_to(1, NoteEvent::Off { pitch: 60 });
    ctl.notes.send_to(2, NoteEvent::Off { pitch: 64 });
    block(&mut e, 900);
    assert!(rms(&block(&mut e, 10)) < 1e-4);
}

fn note(pitch: u8) -> NoteEvent {
    let velocity = 100;
    NoteEvent::On { pitch, velocity }
}
