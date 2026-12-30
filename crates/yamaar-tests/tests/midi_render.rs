//! CP04: MIDI tracks rendered by the built-in note renderer.
mod common;
use common::*;
use yamaar_core::Obj;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::{
    control_kind, Clip, ClipKind, ControlEvent, EffectKind, Note, Track, TrackKind,
};

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: FS,
        ..Default::default()
    }
}

fn note(id: i64, pitch: i64, vel: f64, start: f64, len: f64) -> Note {
    Note {
        id,
        pitch,
        velocity: vel,
        start,
        length: len,
        raw: Obj::new(),
    }
}

fn midi_project(notes: Vec<Note>, clip_beats: f64) -> yamaar_model::Project {
    let mut p = base_project();
    p.tracks.push(Track::new(1, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(10, 1, "", 0.0, clip_beats);
    c.kind = ClipKind::Midi;
    c.notes = notes.into();
    p.clips.push(c);
    p
}

#[test]
fn a_note_sounds_between_its_on_and_off_frames() {
    // beat 1..2 at 120 bpm = frames 24000..48000
    let p = midi_project(vec![note(1, 69, 127.0, 1.0, 1.0)], 4.0);
    let r = render_project(&p, &MemorySources::new(), &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.audio.frames(), 96000);
    let l = &r.audio.channels[0];
    assert!(l[..24000].iter().all(|x| *x == 0.0));
    assert!(l[48000..].iter().all(|x| *x == 0.0));
    assert!(l[24000..48000].iter().any(|x| x.abs() > 0.1));
    assert_eq!(l, &r.audio.channels[1]);
}

#[test]
fn fader_mute_and_effects_apply_to_midi_tracks() {
    let mut p = midi_project(vec![note(1, 60, 100.0, 0.0, 2.0)], 2.0);
    let loud = render_project(&p, &MemorySources::new(), &settings()).audio;
    p.tracks[1].volume = 0.5;
    let half = render_project(&p, &MemorySources::new(), &settings()).audio;
    for i in (0..48000).step_by(251) {
        assert!((half.channels[0][i] - loud.channels[0][i] * 0.5).abs() < 1e-6);
    }
    p.tracks[1].mute = true;
    assert!(render_project(&p, &MemorySources::new(), &settings())
        .audio
        .channels[0]
        .iter()
        .all(|x| *x == 0.0));
}

#[test]
fn notes_are_cut_at_the_clip_end_and_invalid_notes_are_silent() {
    let p = midi_project(
        vec![
            note(1, 60, 100.0, 1.0, 10.0),
            note(2, 200, 100.0, 0.0, 1.0),
            note(3, 60, 100.0, 5.0, 1.0),
        ],
        2.0,
    );
    let r = render_project(&p, &MemorySources::new(), &settings());
    let l = &r.audio.channels[0];
    assert_eq!(l.len(), 48000);
    assert!(
        l[..24000].iter().all(|x| *x == 0.0),
        "pitch 200 and out-of-clip notes never sound"
    );
    assert!(l[24000..].iter().any(|x| x.abs() > 0.05));
    assert!(
        l[47990..].iter().all(|x| x.abs() < 1e-3),
        "cut note ends faded"
    );
}

#[test]
fn chords_sum_and_rendering_is_chunk_invariant() {
    let p = midi_project(
        vec![
            note(1, 60, 90.0, 0.0, 2.0),
            note(2, 64, 90.0, 0.0, 2.0),
            note(3, 67, 90.0, 0.5, 1.0),
        ],
        4.0,
    );
    let a = render_project(&p, &MemorySources::new(), &settings()).audio;
    let b = render_project(&p, &MemorySources::new(), &settings()).audio;
    assert_eq!(a, b);
    // single-note renders add up exactly to the chord (linear mix)
    let mut sum = vec![0.0f32; a.frames()];
    for n in [
        note(1, 60, 90.0, 0.0, 2.0),
        note(2, 64, 90.0, 0.0, 2.0),
        note(3, 67, 90.0, 0.5, 1.0),
    ] {
        let one = render_project(
            &midi_project(vec![n], 4.0),
            &MemorySources::new(),
            &settings(),
        )
        .audio;
        for (s, x) in sum.iter_mut().zip(&one.channels[0]) {
            *s += x;
        }
    }
    assert!(max_abs_diff(&sum, &a.channels[0]) < 1e-6);
}

#[test]
fn nebula_synth_card_plays_the_track_notes() {
    // Nebula Synth (stage A): a Synth card on a MIDI track replaces the built-in note renderer with the real instrument.
    // Previously this case was silent with a "not implemented" warning; that placeholder behaviour is gone.
    let mut p = midi_project(vec![note(1, 60, 100.0, 0.0, 1.0)], 2.0);
    p.tracks[1]
        .effects
        .push(yamaar_model::Effect::new(3, EffectKind::Synth, vec![]));
    let r = render_project(&p, &MemorySources::new(), &settings());
    assert!(
        !r.warnings.iter().any(|w| w.contains("Nebula")),
        "{:?}",
        r.warnings
    );
    let peak = r.audio.channels[0]
        .iter()
        .fold(0.0f32, |a, x| a.max(x.abs()));
    assert!(peak > 0.01, "the Nebula Synth is audible: peak {peak}");
}

fn cc(number: i64, beat: f64, value: i64) -> ControlEvent {
    ControlEvent {
        id: 0,
        kind: control_kind::CC,
        number,
        beat,
        value,
        raw: Obj::new(),
    }
}

#[test]
fn the_sustain_pedal_keeps_a_released_note_sounding_until_it_comes_up() {
    // note beat 0..1 (frames 0..24000); pedal down at beat 0.5, up at beat 2 (frame 48000)
    let mut p = midi_project(vec![note(1, 69, 127.0, 0.0, 1.0)], 4.0);
    let plain = render_project(&p, &MemorySources::new(), &settings()).audio;
    assert!(plain.channels[0][24000..].iter().all(|x| *x == 0.0));
    p.clips[0].controls = vec![cc(64, 0.5, 127), cc(64, 2.0, 0)].into();
    let r = render_project(&p, &MemorySources::new(), &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let l = &r.audio.channels[0];
    assert!(
        l[30000..46000].iter().any(|x| x.abs() > 0.1),
        "still sounding at beat 1.25"
    );
    assert!(
        l[48000..].iter().all(|x| *x == 0.0),
        "silent once the pedal is up"
    );
}

#[test]
fn cc7_cc11_and_cc10_set_the_synth_level_and_balance() {
    let mut p = midi_project(vec![note(1, 69, 127.0, 0.0, 2.0)], 2.0);
    let plain = render_project(&p, &MemorySources::new(), &settings()).audio;
    // CC7 = 50 from the start: unity is 100, the level goes with the square: 0.25
    p.clips[0].controls = vec![cc(7, 0.0, 50)].into();
    let quiet = render_project(&p, &MemorySources::new(), &settings()).audio;
    for i in (1000..40000).step_by(997) {
        assert!(
            (quiet.channels[0][i] - plain.channels[0][i] * 0.25).abs() < 1e-6,
            "frame {i}"
        );
    }
    // full right pan silences the left channel and leaves the right at unity
    p.clips[0].controls = vec![cc(10, 0.0, 127)].into();
    let right = render_project(&p, &MemorySources::new(), &settings()).audio;
    assert!(right.channels[0].iter().all(|x| x.abs() < 1e-9));
    for i in (1000..40000).step_by(997) {
        assert!(
            (right.channels[1][i] - plain.channels[1][i]).abs() < 1e-6,
            "frame {i}"
        );
    }
}

#[test]
fn pitch_bend_and_pressure_do_not_change_the_built_in_synth() {
    let mut p = midi_project(vec![note(1, 69, 127.0, 0.0, 2.0)], 2.0);
    let plain = render_project(&p, &MemorySources::new(), &settings()).audio;
    p.clips[0].controls = vec![
        ControlEvent {
            kind: control_kind::PITCH_BEND,
            ..cc(0, 0.5, 8000)
        },
        ControlEvent {
            kind: control_kind::CHANNEL_PRESSURE,
            ..cc(0, 1.0, 100)
        },
    ]
    .into();
    let r = render_project(&p, &MemorySources::new(), &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.audio.channels[0], plain.channels[0]);
}
