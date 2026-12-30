//! CP09q: MIDI produced by a plug-in that runs in the worker process comes back to the application, in order and at its
//! frame, bounded and validated. The fixture Synth (our own code, NOT a third-party plug-in) writes every note it is given,
//! and the CC / pitch bend / pressure / program change it is given, to its event output (`YAMAAR_TEST_ECHO`, inherited by
//! the worker). This file runs in its own process so that no other test sees the variable.
mod common;
use common::*;
use std::time::Duration;
use yamaar_plugin_engine::{PluginProcessor, RemoteProcessor, RemoteSettings};
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::vst3::process::Transport;

const BLOCK: usize = 256;

fn remote(name: &str) -> RemoteProcessor {
    std::env::set_var("YAMAAR_TEST_ECHO", "1");
    let b = bundle(&test_dir(&format!("{name}-b")), "Fixture");
    let mut s = RemoteSettings::new(worker(), b, *b"YamAarTestSynth1", FS, 1024);
    s.command_timeout = Duration::from_secs(10);
    RemoteProcessor::create(s, "Synth", true).unwrap()
}

/// Runs `blocks` blocks; `input(b)` gives the events of block `b`. Returns every output event with its absolute frame.
fn run(
    p: &mut RemoteProcessor,
    blocks: usize,
    input: impl Fn(usize) -> Vec<MidiEvent>,
) -> Vec<(usize, MidiEvent)> {
    let mut out = Vec::new();
    for b in 0..blocks {
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        let ev = input(b);
        p.process(&mut l, &mut r, Transport::default(), &ev, &[])
            .unwrap();
        for e in p.output_events() {
            assert!((e.offset as usize) < BLOCK, "an offset inside the block");
            out.push((b * BLOCK + e.offset as usize, *e));
        }
        std::thread::sleep(Duration::from_millis(6));
    }
    out
}

#[test]
fn notes_cc_bend_pressure_and_program_come_back_in_order_and_at_their_frame() {
    let mut p = remote("midiout");
    let delay = 1024usize; // RemoteSettings::delay = max_block: the output is that late, and so is its MIDI
    let ev = |o, k| MidiEvent {
        offset: o,
        channel: 0,
        kind: k,
    };
    let out = run(&mut p, 24, |b| {
        if b == 0 {
            vec![
                ev(
                    10,
                    MidiKind::NoteOn {
                        pitch: 60,
                        velocity: 100,
                    },
                ),
                ev(20, MidiKind::ControlChange { cc: 1, value: 64 }),
                ev(30, MidiKind::PitchBend { value: 12000 }),
                ev(40, MidiKind::ChannelPressure { value: 90 }),
                ev(50, MidiKind::ProgramChange { program: 2 }),
            ]
        } else if b == 1 {
            vec![
                ev(5, MidiKind::PitchBend { value: 0 }),
                ev(6, MidiKind::PitchBend { value: 16383 }),
                ev(
                    200,
                    MidiKind::NoteOff {
                        pitch: 60,
                        velocity: 0,
                    },
                ),
            ]
        } else {
            vec![]
        }
    });
    let at = |frame: usize, kind: MidiKind| {
        out.iter()
            .any(|(f, e)| *f == frame + delay && e.channel == 0 && e.kind == kind)
    };
    // the note: the Synth writes it back an octave up
    assert!(
        at(
            10,
            MidiKind::NoteOn {
                pitch: 72,
                velocity: 100
            }
        ),
        "{out:?}"
    );
    assert!(
        at(20, MidiKind::ControlChange { cc: 1, value: 64 }),
        "{out:?}"
    );
    assert!(at(30, MidiKind::PitchBend { value: 12000 }), "{out:?}");
    assert!(at(40, MidiKind::ChannelPressure { value: 90 }), "{out:?}");
    assert!(at(50, MidiKind::ProgramChange { program: 2 }), "{out:?}");
    // 14 bit boundaries: bottom and top of the wheel survive the 7+7 bit split
    assert!(at(BLOCK + 5, MidiKind::PitchBend { value: 0 }), "{out:?}");
    assert!(
        at(BLOCK + 6, MidiKind::PitchBend { value: 16383 }),
        "{out:?}"
    );
    assert!(
        at(
            BLOCK + 200,
            MidiKind::NoteOff {
                pitch: 72,
                velocity: 0
            }
        ),
        "{out:?}"
    );
    // order: frames never go backwards
    assert!(out.windows(2).all(|w| w[0].0 <= w[1].0), "{out:?}");
    // nothing was invented: exactly these eight events and no others
    assert_eq!(out.len(), 8, "{out:?}");
    // negative control: a run with no input produces no output
    let quiet = run(&mut p, 8, |_| vec![]);
    assert!(quiet.is_empty(), "{quiet:?}");
}

#[test]
fn a_killed_worker_gives_no_midi_and_a_restarted_one_gives_midi_again() {
    let mut p = remote("midikill");
    let pid = p.worker_pid();
    kill(pid, "-KILL");
    // a note is in flight when the worker dies: its MIDI must not come out later against another process's audio
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let _ = p.process(
        &mut l,
        &mut r,
        Transport::default(),
        &[MidiEvent::note_on(1, 0, 60, 100)],
        &[],
    );
    let t0 = std::time::Instant::now();
    while p.poll_health().is_none() {
        assert!(
            t0.elapsed() < Duration::from_secs(3),
            "the loss is reported"
        );
        let _ = p.process(&mut l, &mut r, Transport::default(), &[], &[]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(p
        .process(&mut l, &mut r, Transport::default(), &[], &[])
        .is_err());
    assert!(p.output_events().is_empty(), "a lost worker sends no MIDI");
    p.restart().unwrap();
    let out = run(&mut p, 12, |b| {
        if b == 0 {
            vec![MidiEvent::note_on(3, 0, 64, 90)]
        } else {
            vec![]
        }
    });
    assert!(
        out.iter().any(|(f, e)| *f == 3 + 1024
            && e.kind
                == (MidiKind::NoteOn {
                    pitch: 76,
                    velocity: 90
                })),
        "{out:?}"
    );
    // nothing from before the restart (the in-flight note 60 -> 72) was replayed
    assert!(
        !out.iter()
            .any(|(_, e)| matches!(e.kind, MidiKind::NoteOn { pitch: 72, .. })),
        "{out:?}"
    );
}
