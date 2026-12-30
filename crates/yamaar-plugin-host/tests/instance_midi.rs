//! CP09b step 6: notes into a plug-in instrument and out of it. The fixture Synth makes sound only from the notes it is
//! given, so the tests read real samples. Fixture = our own code: this proves the host's event delivery against our reading
//! of the interface, not against any third-party instrument.
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::vst3::instance::Instance;
use yamaar_plugin_host::vst3::process::{Block, Transport};

struct Counting;
// per-thread: tests run in parallel and one test's counted allocations must never reach another test's assertion
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if COUNTING.try_with(|c| c.get()).unwrap_or(false) {
            let _ = ALLOCATIONS.try_with(|a| a.set(a.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static A: Counting = Counting;

const SYNTH: &str = "YamAar Test Synth";
// event counters of the fixture (see `event_value`)
const ON_COUNT: i32 = 0;
const OFF_COUNT: i32 = 1;
const ON_CHANNEL: i32 = 2;
const ON_PITCH: i32 = 3;
const ON_VELOCITY: i32 = 4;
const ON_OFFSET: i32 = 5;
const ON_ID: i32 = 6;
const OFF_CHANNEL: i32 = 7;
const OFF_PITCH: i32 = 8;
const OFF_ID: i32 = 9;
const OFF_OFFSET: i32 = 10;
const RETRIGGERED: i32 = 12;

fn create(f: &Fixture, name: &str) -> Instance {
    let mut i = Instance::create(&f.module, &f.cid(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    i.prepare(&settings()).unwrap();
    i
}

/// One block of `n` frames with the events; returns the left channel.
fn play(i: &mut Instance, n: usize, events: &[MidiEvent]) -> Vec<f32> {
    let (mut l, mut r) = (vec![9.0f32; n], vec![9.0f32; n]);
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    i.process_with_events(
        &mut Block {
            input: &[],
            output: &mut outs,
            transport: Transport::default(),
        },
        events,
    )
    .unwrap();
    assert_eq!(l, r, "the instrument is mono, both channels equal");
    l
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, v| a.max(v.abs()))
}

#[test]
fn without_notes_the_instrument_is_silent() {
    let f = Fixture::new("midi_silent");
    let mut i = create(&f, SYNTH);
    for _ in 0..4 {
        assert!(play(&mut i, 512, &[]).iter().all(|v| *v == 0.0));
    }
    assert_eq!(f.event(ON_COUNT), 0);
}

#[test]
fn a_note_starts_at_its_sample_offset_with_the_right_pitch() {
    let f = Fixture::new("midi_offset");
    let mut i = create(&f, SYNTH);
    let out = play(&mut i, 512, &[MidiEvent::note_on(100, 0, 69, 127)]);
    assert!(
        out[..=100].iter().all(|v| *v == 0.0),
        "nothing before the offset (phase starts at 0)"
    );
    assert!(out[101] != 0.0, "sound from the frame after the start");
    // A4 = 440 Hz at 48 kHz: 109.09 frames per cycle; count rising zero crossings over the next blocks
    let mut all = out[101..].to_vec();
    for _ in 0..9 {
        all.extend(play(&mut i, 512, &[]));
    }
    let crossings = all.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let seconds = all.len() as f64 / 48_000.0;
    let hz = crossings as f64 / seconds;
    assert!((hz - 440.0).abs() < 12.0, "measured {hz} Hz");
    // one octave up doubles it
    let mut j = create(&f, SYNTH);
    let mut up = Vec::new();
    let start = [MidiEvent::note_on(0, 0, 81, 127)];
    for b in 0..10 {
        up.extend(play(&mut j, 512, if b == 0 { &start } else { &[] }));
    }
    let hz2 = up.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64
        / (up.len() as f64 / 48_000.0);
    assert!((hz2 / hz - 2.0).abs() < 0.1, "{hz} -> {hz2}");
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn velocity_scales_the_level_and_channel_pitch_offset_arrive_unchanged() {
    let f = Fixture::new("midi_velocity");
    let mut i = create(&f, SYNTH);
    let loud = peak(&play(&mut i, 512, &[MidiEvent::note_on(7, 5, 60, 127)]));
    assert_eq!(
        [
            f.event(ON_CHANNEL),
            f.event(ON_PITCH),
            f.event(ON_VELOCITY),
            f.event(ON_OFFSET)
        ],
        [5, 60, 127, 7]
    );
    let mut j = create(&f, SYNTH);
    let soft = peak(&play(&mut j, 512, &[MidiEvent::note_on(0, 15, 60, 64)]));
    assert_eq!([f.event(ON_CHANNEL), f.event(ON_VELOCITY)], [15, 64]);
    assert!((loud - 0.25).abs() < 0.01, "full velocity peak {loud}");
    assert!((soft / loud - 64.0 / 127.0).abs() < 0.02, "{soft} / {loud}");
    // out-of-range channel and pitch are limited, not passed on
    let mut k = create(&f, SYNTH);
    play(&mut k, 64, &[MidiEvent::note_on(0, 200, 200, 100)]);
    assert_eq!([f.event(ON_CHANNEL), f.event(ON_PITCH)], [15, 127]);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn note_off_ends_the_sound_with_the_notes_own_id() {
    let f = Fixture::new("midi_off");
    let mut i = create(&f, SYNTH);
    let first = play(
        &mut i,
        512,
        &[
            MidiEvent::note_on(0, 2, 69, 127),
            MidiEvent::note_off(300, 2, 69),
        ],
    );
    assert_eq!(
        [
            f.event(OFF_CHANNEL),
            f.event(OFF_PITCH),
            f.event(OFF_OFFSET)
        ],
        [2, 69, 300]
    );
    assert_eq!(
        f.event(OFF_ID),
        f.event(ON_ID),
        "the note-off names the note-on it ends"
    );
    assert!(f.event(ON_ID) >= 0);
    assert_eq!(i.sounding_notes(), 0);
    assert!(peak(&first[..300]) > 0.2);
    // the release is 64 frames: exactly silent after it
    assert!(first[300 + 70..].iter().all(|v| *v == 0.0), "released");
    assert!(play(&mut i, 512, &[]).iter().all(|v| *v == 0.0));
}

#[test]
fn a_new_note_on_a_sounding_note_ends_the_old_one_first_and_ids_differ() {
    let f = Fixture::new("midi_retrigger");
    let mut i = create(&f, SYNTH);
    play(&mut i, 256, &[MidiEvent::note_on(0, 0, 60, 100)]);
    let first_id = f.event(ON_ID);
    play(&mut i, 256, &[MidiEvent::note_on(10, 0, 60, 100)]);
    assert_eq!((f.event(ON_COUNT), f.event(OFF_COUNT)), (2, 1));
    assert_eq!(f.event(OFF_ID), first_id);
    assert_ne!(f.event(ON_ID), first_id);
    assert_eq!(f.event(RETRIGGERED), 0);
    assert_eq!(i.sounding_notes(), 1);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_note_on_with_velocity_zero_is_a_note_off() {
    let f = Fixture::new("midi_vel0");
    let mut i = create(&f, SYNTH);
    play(&mut i, 128, &[MidiEvent::note_on(0, 0, 60, 90)]);
    play(
        &mut i,
        128,
        &[MidiEvent {
            offset: 0,
            channel: 0,
            kind: MidiKind::NoteOn {
                pitch: 60,
                velocity: 0,
            },
        }],
    );
    assert_eq!((f.event(ON_COUNT), f.event(OFF_COUNT)), (1, 1));
    assert_eq!(i.sounding_notes(), 0);
}

#[test]
fn all_notes_off_ends_every_sounding_note() {
    let f = Fixture::new("midi_alloff");
    let mut i = create(&f, SYNTH);
    play(
        &mut i,
        256,
        &[
            MidiEvent::note_on(0, 0, 60, 100),
            MidiEvent::note_on(0, 1, 64, 100),
            MidiEvent::note_on(0, 9, 67, 100),
        ],
    );
    assert_eq!(i.sounding_notes(), 3);
    let out = play(
        &mut i,
        512,
        &[MidiEvent {
            offset: 10,
            channel: 0,
            kind: MidiKind::AllNotesOff,
        }],
    );
    assert_eq!((f.event(ON_COUNT), f.event(OFF_COUNT)), (3, 3));
    assert_eq!(i.sounding_notes(), 0);
    assert!(out[10 + 70..].iter().all(|v| *v == 0.0));
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn unsorted_and_out_of_block_offsets_are_made_valid_before_the_plugin_sees_them() {
    let f = Fixture::new("midi_offsets");
    let mut i = create(&f, SYNTH);
    // second event is earlier than the first: moved to the first's frame; third is past the block: last frame
    play(
        &mut i,
        100,
        &[
            MidiEvent::note_on(50, 0, 60, 100),
            MidiEvent::note_on(20, 0, 62, 100),
            MidiEvent::note_off(5_000, 0, 62),
        ],
    );
    assert_eq!(
        f.counter(VIOLATIONS),
        0,
        "the fixture checks ascending order and the block range"
    );
    assert_eq!((f.event(ON_COUNT), f.event(OFF_COUNT)), (2, 1));
    assert_eq!((f.event(ON_OFFSET), f.event(OFF_OFFSET)), (50, 99));
}

#[test]
fn an_effect_ignores_notes_and_counts_them() {
    let f = Fixture::new("midi_effect");
    let mut i = create(&f, "YamAar Test Gain");
    let input = vec![0.5f32; 64];
    let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    i.process_with_events(
        &mut Block {
            input: &[&input, &input],
            output: &mut outs,
            transport: Transport::default(),
        },
        &[
            MidiEvent::note_on(0, 0, 60, 100),
            MidiEvent::note_off(10, 0, 60),
        ],
    )
    .unwrap();
    assert!(
        l.iter().all(|v| *v == 0.25),
        "audio is unaffected (gain 0.5 on 0.5)"
    );
    assert_eq!(i.take_event_stats().ignored, 2);
    assert_eq!(i.take_event_stats().ignored, 0, "read once");
    assert_eq!(i.sounding_notes(), 0);
}

#[test]
fn a_block_with_too_many_events_drops_the_rest_and_says_so() {
    let f = Fixture::new("midi_full");
    let mut i = create(&f, SYNTH);
    // 1100 distinct notes (16 channels x 128 pitches): the list holds 1024
    let ev: Vec<MidiEvent> = (0..1100u32)
        .map(|k| MidiEvent::note_on(0, (k / 128) as u8, (k % 128) as u8, 80))
        .collect();
    play(&mut i, 64, &ev);
    assert_eq!(f.event(ON_COUNT), 1024);
    assert_eq!(i.take_event_stats().dropped_in, 76);
    assert_eq!(f.counter(VIOLATIONS), 0);
    // everything can still be ended: AllNotesOff covers the notes the host tracked (including the dropped ones' slots)
    play(
        &mut i,
        64,
        &[MidiEvent {
            offset: 0,
            channel: 0,
            kind: MidiKind::AllNotesOff,
        }],
    );
    assert_eq!(i.sounding_notes(), 0);
}

#[test]
fn notes_the_plugin_produces_come_back_as_midi_events() {
    let f = Fixture::new("midi_out");
    f.echo(true);
    let mut i = create(&f, SYNTH);
    play(
        &mut i,
        256,
        &[
            MidiEvent::note_on(12, 3, 60, 100),
            MidiEvent::note_off(200, 3, 60),
        ],
    );
    assert_eq!(
        i.output_events(),
        [
            MidiEvent::note_on(12, 3, 72, 100),
            MidiEvent::note_off(200, 3, 72)
        ]
    );
    // the list is per block
    play(&mut i, 64, &[]);
    assert!(i.output_events().is_empty());
    // more than the output list holds: counted
    let ev: Vec<MidiEvent> = (0..300u32)
        .map(|k| MidiEvent::note_on(0, 0, (k % 60) as u8, 50))
        .collect();
    // (retriggers add note-offs for repeated pitches; every one is echoed)
    play(&mut i, 64, &ev);
    assert_eq!(i.output_events().len(), 256);
    assert!(i.take_event_stats().dropped_out > 0);
    f.echo(false);
}

#[test]
fn delivering_notes_allocates_nothing() {
    let f = Fixture::new("midi_alloc");
    let mut i = create(&f, SYNTH);
    let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
    let ev = [
        MidiEvent::note_on(0, 0, 60, 100),
        MidiEvent::note_on(10, 1, 64, 100),
        MidiEvent::note_off(100, 0, 60),
        MidiEvent {
            offset: 150,
            channel: 0,
            kind: MidiKind::AllNotesOff,
        },
    ];
    // warm up: the first block starts processing
    {
        let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
        i.process_with_events(
            &mut Block {
                input: &[],
                output: &mut outs,
                transport: Transport::default(),
            },
            &[],
        )
        .unwrap();
    }
    ALLOCATIONS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    for _ in 0..50 {
        let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
        i.process_with_events(
            &mut Block {
                input: &[],
                output: &mut outs,
                transport: Transport::default(),
            },
            &ev,
        )
        .unwrap();
        let _ = i.output_events().len();
        let _ = i.sounding_notes();
    }
    COUNTING.with(|c| c.set(false));
    assert_eq!(ALLOCATIONS.with(|a| a.get()), 0);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

// ---- CP09e: pitch bend, controllers, pressure (through the plug-in's IMidiMapping) ----
const BEND_POINTS: i32 = 13;
const BEND_OFFSET: i32 = 14;
const POLY_COUNT: i32 = 15;
const POLY_PITCH: i32 = 16;
const POLY_VALUE: i32 = 17;
const POLY_OFFSET: i32 = 18;
const MOD_POINTS: i32 = 19;
const PRESSURE_POINTS: i32 = 20;

/// Frequency of the Synth's note after `blocks` blocks, from rising zero crossings.
fn hz_of(i: &mut Instance, first: &[MidiEvent], blocks: usize) -> f64 {
    let mut all = Vec::new();
    for b in 0..blocks {
        all.extend(play(i, 512, if b == 0 { first } else { &[] }));
    }
    let skip = 600; // let a bend that starts at frame 0 settle
    let part = &all[skip..];
    part.windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count() as f64
        / (part.len() as f64 / 48_000.0)
}

#[test]
fn pitch_bend_moves_the_pitch_through_the_plugins_mapping() {
    let f = Fixture::new("midi_bend");
    let mut centre = create(&f, SYNTH);
    let hz0 = hz_of(
        &mut centre,
        &[
            MidiEvent::note_on(0, 0, 69, 127),
            MidiEvent::pitch_bend(0, 0, 8192),
        ],
        12,
    );
    let mut up = create(&f, SYNTH);
    let hz_up = hz_of(
        &mut up,
        &[
            MidiEvent::note_on(0, 0, 69, 127),
            MidiEvent::pitch_bend(0, 0, 16383),
        ],
        12,
    );
    let mut down = create(&f, SYNTH);
    let hz_down = hz_of(
        &mut down,
        &[
            MidiEvent::note_on(0, 0, 69, 127),
            MidiEvent::pitch_bend(0, 0, 0),
        ],
        12,
    );
    assert!((hz0 - 440.0).abs() < 12.0, "centre {hz0}");
    assert!(
        (hz_up / hz0 - 2f64.powf(2.0 / 12.0)).abs() < 0.02,
        "up {hz_up} vs {hz0}"
    );
    assert!(
        (hz_down / hz0 - 2f64.powf(-2.0 / 12.0)).abs() < 0.02,
        "down {hz_down} vs {hz0}"
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_controller_arrives_at_its_sample_offset() {
    let f = Fixture::new("midi_bend_offset");
    let mut i = create(&f, SYNTH);
    play(
        &mut i,
        512,
        &[
            MidiEvent::note_on(0, 0, 60, 100),
            MidiEvent::pitch_bend(200, 0, 12000),
        ],
    );
    assert_eq!(f.event(BEND_POINTS), 1);
    assert_eq!(
        f.event(BEND_OFFSET),
        200,
        "the parameter point sits at the event's frame"
    );
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn mod_wheel_and_channel_pressure_change_the_level_and_unmapped_controllers_are_counted() {
    let f = Fixture::new("midi_cc");
    let start = MidiEvent::note_on(0, 0, 69, 127);
    let base = {
        let mut i = create(&f, SYNTH);
        play(&mut i, 512, &[start]);
        peak(&play(&mut i, 512, &[]))
    };
    let mut m = create(&f, SYNTH);
    play(
        &mut m,
        512,
        &[start, MidiEvent::control_change(0, 0, 1, 127)],
    );
    let modded = peak(&play(&mut m, 512, &[]));
    assert_eq!(f.event(MOD_POINTS), 1);
    assert!(
        (modded / base - 0.5).abs() < 0.03,
        "mod wheel at full halves the level: {modded} / {base}"
    );
    let mut p = create(&f, SYNTH);
    play(
        &mut p,
        512,
        &[start, MidiEvent::channel_pressure(0, 0, 127)],
    );
    let pressed = peak(&play(&mut p, 512, &[]));
    assert_eq!(f.event(PRESSURE_POINTS), 1);
    assert!(
        (pressed / base - 2.0).abs() < 0.05,
        "full channel pressure doubles the level: {pressed} / {base}"
    );
    // the sustain pedal (CC 64) is not mapped by this plug-in: counted, nothing invented
    let mut s = create(&f, SYNTH);
    play(
        &mut s,
        512,
        &[start, MidiEvent::control_change(10, 0, 64, 127)],
    );
    assert_eq!(s.take_event_stats().unmapped, 1);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn polyphonic_pressure_reaches_a_sounding_note_only() {
    let f = Fixture::new("midi_poly");
    let mut i = create(&f, SYNTH);
    play(
        &mut i,
        256,
        &[
            MidiEvent::note_on(0, 2, 64, 100),
            MidiEvent::poly_pressure(30, 2, 64, 90),
        ],
    );
    assert_eq!(
        [
            f.event(POLY_COUNT),
            f.event(POLY_PITCH),
            f.event(POLY_VALUE),
            f.event(POLY_OFFSET)
        ],
        [1, 64, 90, 30]
    );
    assert_eq!(i.take_event_stats().unmapped, 0);
    // a key that is not sounding: dropped and counted
    play(&mut i, 256, &[MidiEvent::poly_pressure(5, 2, 65, 50)]);
    assert_eq!(f.event(POLY_COUNT), 1);
    assert_eq!(i.take_event_stats().unmapped, 1);
    // pressure on a sounding note raises its level
    let mut a = create(&f, SYNTH);
    play(&mut a, 512, &[MidiEvent::note_on(0, 0, 69, 127)]);
    let plain = peak(&play(&mut a, 512, &[]));
    let mut b = create(&f, SYNTH);
    play(
        &mut b,
        512,
        &[
            MidiEvent::note_on(0, 0, 69, 127),
            MidiEvent::poly_pressure(1, 0, 69, 127),
        ],
    );
    let pressed = peak(&play(&mut b, 512, &[]));
    assert!((pressed / plain - 2.0).abs() < 0.05, "{pressed} / {plain}");
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn controllers_sent_to_an_effect_are_ignored_and_counted() {
    let f = Fixture::new("midi_fx_cc");
    let mut i = Instance::create(&f.module, &f.cid("YamAar Test Gain")).unwrap();
    i.prepare(&settings()).unwrap();
    let (mut l, mut r) = (vec![0.1f32; 64], vec![0.1f32; 64]);
    let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
    let ins_l = vec![0.1f32; 64];
    let ins_r = vec![0.1f32; 64];
    let ins = [ins_l.as_slice(), ins_r.as_slice()];
    i.process_with_events(
        &mut Block {
            input: &ins,
            output: &mut outs,
            transport: Transport::default(),
        },
        &[
            MidiEvent::pitch_bend(0, 0, 100),
            MidiEvent::control_change(1, 0, 1, 5),
        ],
    )
    .unwrap();
    assert_eq!(i.take_event_stats().ignored, 2);
}

#[test]
fn controller_events_allocate_nothing_on_the_audio_thread() {
    let f = Fixture::new("midi_cc_alloc");
    let mut i = create(&f, SYNTH);
    let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let ev = [
        MidiEvent::note_on(0, 0, 60, 100),
        MidiEvent::control_change(2, 0, 1, 40),
        MidiEvent::pitch_bend(3, 0, 9000),
        MidiEvent::channel_pressure(4, 0, 30),
        MidiEvent::poly_pressure(5, 0, 60, 60),
        MidiEvent::control_change(6, 0, 64, 127),
    ];
    let mut run = |events: &[MidiEvent]| {
        let mut outs = [l.as_mut_slice(), r.as_mut_slice()];
        i.process_with_events(
            &mut Block {
                input: &[],
                output: &mut outs,
                transport: Transport::default(),
            },
            events,
        )
        .unwrap();
    };
    run(&ev); // first block may set up the processing state
    ALLOCATIONS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    for _ in 0..50 {
        run(&ev[1..]);
    }
    COUNTING.with(|c| c.set(false));
    assert_eq!(ALLOCATIONS.with(|a| a.get()), 0);
}

// ---- CP09l: program change (through the plug-in's own kIsProgramChange parameter) ----
const PROGRAM_POINTS: i32 = 21;
const PROGRAM_OFFSET: i32 = 22;
const P_PROGRAM: u32 = 303;

#[test]
fn a_program_change_becomes_a_parameter_point_at_its_offset() {
    let f = Fixture::new("midi_program");
    let mut i = create(&f, SYNTH);
    play(&mut i, 512, &[MidiEvent::program_change(150, 0, 3)]);
    assert_eq!(f.event(PROGRAM_POINTS), 1);
    assert_eq!(f.event(PROGRAM_OFFSET), 150);
    // 4 steps: program 3 is 0.75; the controller shows the same value
    let v = i.get_normalized(P_PROGRAM).unwrap();
    assert!((v - 0.75).abs() < 1e-9, "{v}");
    // a program past the last step is clamped to the last step
    play(&mut i, 512, &[MidiEvent::program_change(0, 0, 100)]);
    assert!((i.get_normalized(P_PROGRAM).unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(i.take_event_stats().unmapped, 0);
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_program_change_for_a_plugin_without_an_event_input_is_counted_as_ignored() {
    let f = Fixture::new("midi_program_none");
    let mut i = create(&f, "YamAar Test Gain");
    play(&mut i, 256, &[MidiEvent::program_change(0, 0, 2)]);
    let st = i.take_event_stats();
    assert_eq!((st.ignored, st.unmapped), (1, 0));
    assert_eq!(f.counter(VIOLATIONS), 0);
}

#[test]
fn a_program_change_survives_the_shared_memory_words() {
    let e = MidiEvent::program_change(77, 5, 99);
    assert_eq!(MidiEvent::from_words(e.to_words()), Some(e));
    assert_eq!(
        MidiEvent::from_words([0, 8 << 8, 200, 0]),
        None,
        "a program above 127 is not an event"
    );
}
