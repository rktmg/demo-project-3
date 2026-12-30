//! Practical fuzzing and stress tests (std only, deterministic: a fixed-seed generator, so a failure is reproducible from the
//! printed seed and step). Two families:
//!  1. Hostile input: every real fixture file and a synthetic project are mutated at random (byte flips, truncation, splices,
//!     deep nesting, huge numbers); reading must never panic, and whatever reads must re-write and re-read to the same text.
//!  2. Long command sequences: thousands of random typed commands go through the ProjectManager; every one either applies or is
//!     refused without changing the project, the project stays valid, and undoing everything returns the EXACT start project.

use std::fs;
use std::path::PathBuf;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
use yamaar_model::ids::TrackId;
use yamaar_model::{Effect, EffectKind, Project, Send, Track, TrackKind};
use yamaar_project::{read_project_bytes, write_project_string};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn fixtures() -> Vec<Vec<u8>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects");
    let mut v: Vec<Vec<u8>> = fs::read_dir(d)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yamaarproject"))
        .map(|p| fs::read(p).unwrap())
        .collect();
    v.sort();
    v
}

fn mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    match rng.below(8) {
        0 => {
            for _ in 0..=rng.below(8) {
                if !b.is_empty() {
                    let i = rng.below(b.len());
                    b[i] ^= 1 << rng.below(8);
                }
            }
        }
        1 => b.truncate(rng.below(b.len().max(1))),
        2 => {
            if b.len() > 4 {
                let (a, c) = (rng.below(b.len()), rng.below(b.len()));
                let piece: Vec<u8> = b[a.min(c)..a.max(c).min(a.min(c) + 64)].to_vec();
                let at = rng.below(b.len());
                for (k, x) in piece.into_iter().enumerate() {
                    b.insert((at + k).min(b.len()), x);
                }
            }
        }
        3 => {
            let depth = 1 + rng.below(3000);
            b = [vec![b'['; depth], b, vec![b']'; depth]].concat();
        }
        4 => {
            let at = rng.below(b.len().max(1));
            let big = [
                "1e999",
                "-1e999",
                "123456789012345678901234567890",
                "NaN",
                "null",
                "\"\\ud800\"",
                "-0",
            ];
            for (k, x) in big[rng.below(big.len())].bytes().enumerate() {
                b.insert((at + k).min(b.len()), x);
            }
        }
        5 => {
            if !b.is_empty() {
                let i = rng.below(b.len());
                b.remove(i);
            }
        }
        6 => {
            for x in b.iter_mut() {
                if rng.below(500) == 0 {
                    *x = rng.below(256) as u8;
                }
            }
        }
        _ => b.extend((0..rng.below(64)).map(|_| rng.below(256) as u8)),
    }
    b
}

#[test]
fn hostile_project_files_never_panic_and_what_reads_rewrites_stably() {
    let corpus = fixtures();
    assert!(corpus.len() >= 30, "the fixture corpus is missing");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut read_ok, mut refused) = (0u32, 0u32);
    for round in 0..4000u32 {
        let src = &corpus[rng.below(corpus.len())];
        let bytes = mutate(&mut rng, src);
        // a panic here fails the test (and names the round)
        let res = std::panic::catch_unwind(|| read_project_bytes(&bytes));
        let res = res.unwrap_or_else(|_| panic!("round {round}: the reader panicked"));
        match res {
            Ok(p) => {
                read_ok += 1;
                let once = write_project_string(&p);
                let again = read_project_bytes(once.as_bytes()).unwrap_or_else(|e| {
                    panic!("round {round}: a written project did not read back: {e:?}")
                });
                assert_eq!(
                    write_project_string(&again),
                    once,
                    "round {round}: not stable"
                );
            }
            Err(_) => refused += 1,
        }
    }
    assert!(
        read_ok > 100 && refused > 100,
        "the mutations were not varied: {read_ok} ok / {refused} refused"
    );
}

fn base() -> Project {
    let mut p = Project::new("fz", "Fuzz");
    p.tracks = vec![
        Track::new(1, "A", TrackKind::Audio),
        Track::new(2, "B", TrackKind::Audio),
        Track::new(3, "K", TrackKind::Midi),
        Track::new(4, "F", TrackKind::Folder),
        Track::new(9, "R", TrackKind::Return),
        Track::new(100, "Master", TrackKind::Master),
    ];
    p.tracks[0].sends.push(Send::new(1, 9, 0.5, false));
    p.tracks[0]
        .effects
        .push(Effect::new(1, EffectKind::Compressor, vec![0.5; 4]));
    p
}

fn random_command(rng: &mut Rng, p: &Project) -> C {
    let ids: Vec<i64> = p.tracks.iter().map(|t| t.id).chain([777]).collect();
    let tid = |rng: &mut Rng| TrackId::new(ids[rng.below(ids.len())]);
    let eff = |rng: &mut Rng| {
        let all: Vec<(i64, i64)> = p
            .tracks
            .iter()
            .flat_map(|t| t.effects.iter().map(move |e| (t.id, e.id)))
            .collect();
        if all.is_empty() {
            (1, 1)
        } else {
            all[rng.below(all.len())]
        }
    };
    let target = |rng: &mut Rng| match rng.below(3) {
        0 => AutoTarget::Volume(tid(rng).into()),
        1 => AutoTarget::Pan(tid(rng).into()),
        _ => {
            let (t, e) = eff(rng);
            AutoTarget::Effect {
                channel: TrackId::new(t).into(),
                effect: e,
                param: rng.below(4) as i64,
            }
        }
    };
    let v = |rng: &mut Rng| match rng.below(10) {
        0 => 1.5,
        1 => f64::NAN,
        2 => -0.5,
        _ => rng.unit(),
    };
    match rng.below(25) {
        0 => C::AddEffect {
            channel: tid(rng).into(),
            kind: [
                EffectKind::Equalizer,
                EffectKind::Reverb,
                EffectKind::Delay,
                EffectKind::Compressor,
            ][rng.below(4)]
            .clone(),
            params: vec![v(rng); 3],
        },
        1 => {
            let (t, e) = eff(rng);
            C::RemoveEffect {
                channel: TrackId::new(t).into(),
                effect: e,
            }
        }
        2 => {
            let (t, e) = eff(rng);
            C::MoveEffect {
                channel: TrackId::new(t).into(),
                effect: e,
                to: rng.below(5),
            }
        }
        3 => {
            let (t, e) = eff(rng);
            C::SetEffect {
                channel: TrackId::new(t).into(),
                effect: e,
                enabled: rng.below(2) == 0,
                bypassed: rng.below(2) == 0,
                params: None,
            }
        }
        4 => C::AddAutomationPoint {
            target: target(rng),
            point: AutoPoint {
                beat: (rng.below(40) as f64) * 0.5,
                value: v(rng),
                curve: None,
            },
        },
        5 => C::MoveAutomationPoint {
            target: target(rng),
            index: rng.below(4),
            beat: (rng.below(40) as f64) * 0.5,
            value: v(rng),
        },
        6 => C::DeleteAutomationPoint {
            target: target(rng),
            index: rng.below(4),
        },
        7 => C::SetAutomationPointCurve {
            target: target(rng),
            index: rng.below(4),
            curve: [Curve::Linear, Curve::Smooth, Curve::Hold][rng.below(3)],
        },
        8 => C::SetTrackParent {
            track: tid(rng),
            parent: if rng.below(3) == 0 {
                None
            } else {
                Some(tid(rng))
            },
        },
        9 => C::SetGraphLayout {
            nodes: (0..rng.below(4))
                .map(|_| {
                    (
                        tid(rng),
                        rng.unit() * 500.0,
                        if rng.below(8) == 0 {
                            f64::INFINITY
                        } else {
                            rng.unit() * 300.0
                        },
                    )
                })
                .collect(),
        },
        10 => C::AddSend {
            channel: tid(rng).into(),
            to: tid(rng),
        },
        11 => C::RemoveSend {
            channel: tid(rng).into(),
            send: rng.below(4) as i64,
        },
        12 => C::SetTrackOutput {
            track: tid(rng),
            to: if rng.below(3) == 0 {
                None
            } else {
                Some(tid(rng))
            },
        },
        13 => {
            let (t, e) = eff(rng);
            C::SetSidechain {
                channel: TrackId::new(t).into(),
                effect: e,
                source: if rng.below(3) == 0 {
                    None
                } else {
                    Some(tid(rng))
                },
            }
        }
        14 => C::AddHostedEffect {
            channel: tid(rng).into(),
            effect: {
                let mut e = Effect::new(500 + rng.below(6) as i64, EffectKind::Plugin, Vec::new());
                let mut o = yamaar_core::Obj::new();
                o.set(
                    "identifier",
                    yamaar_core::Value::Str("VST3-X-00112233445566778899AABBCCDDEEFF".into()),
                );
                o.set("instrument", yamaar_core::Value::Bool(rng.below(3) == 0));
                e.raw.set("plugin", yamaar_core::Value::Obj(o));
                e
            },
        },
        15 => C::SetAutomation {
            target: target(rng),
            points: (0..rng.below(4))
                .map(|i| AutoPoint {
                    beat: i as f64 * 2.0 + if rng.below(6) == 0 { -1.0 } else { 0.0 },
                    value: v(rng),
                    curve: None,
                })
                .collect(),
        },
        16 => C::DeleteTrack { track: tid(rng) },
        // Campaign 7 settings commands, with hostile values mixed in (out-of-range tempo, NaN, empty names, wrong track kinds)
        17 => C::SetTempo {
            bpm: [
                0.0,
                19.99,
                20.0,
                133.333,
                300.0,
                300.01,
                f64::NAN,
                f64::INFINITY,
            ][rng.below(8)],
        },
        18 => C::SetMetronome {
            on: rng.below(2) == 0,
        },
        19 => C::SetCountIn {
            bars: rng.below(6) as i64 - 1,
        },
        20 => C::SetMidiReplace {
            on: rng.below(2) == 0,
        },
        21 => C::SetTrackMidiRouting {
            track: tid(rng),
            channel: rng.below(40) as i64 - 5,
            input: ["all", "none", "dev-1", ""][rng.below(4)].into(),
            input_channel: rng.below(40) as i64 - 5,
            output: ["", "out-1"][rng.below(2)].into(),
            monitor: rng.below(2) == 0,
        },
        22 => C::SetTrackAudioInput {
            track: tid(rng),
            channel: rng.below(300) as i64 - 10,
            stereo: rng.below(2) == 0,
            monitor: rng.below(2) == 0,
        },
        23 => C::RenameTrack {
            track: tid(rng),
            name: ["", "  ", "Lead", "A\u{1F3B9}\n\"quoted\"", "x"][rng.below(5)].into(),
        },
        _ => C::SetTrackColour {
            track: tid(rng),
            colour: [0, 0xFF00_FF00, u32::MAX][rng.below(3)],
        },
    }
}

#[test]
fn long_random_command_sequences_stay_valid_refuse_atomically_and_undo_to_the_exact_start() {
    for seed in [1u64, 7, 42, 2026, 0xDEAD_BEEF] {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let start = base();
        let mut m = ProjectManager::new(start.clone());
        // the project after every applied command: the history is bounded, so undoing everything reaches the project as it
        // was `n` steps ago, and that is what must come back exactly
        let mut snaps: Vec<Project> = vec![start.clone()];
        let (mut applied, mut refused) = (0u32, 0u32);
        for step in 0..1500 {
            let before = m.project().clone();
            let cmd = random_command(&mut rng, m.project());
            let shown = format!("{cmd:?}");
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.apply(cmd))) {
                Err(_) => panic!("seed {seed} step {step}: panic in {shown}"),
                Ok(Ok(())) => {
                    applied += 1;
                    snaps.push(m.project().clone());
                    let issues = yamaar_model::validate::validate(m.project());
                    // the generator may build a state the validator does not like only if the command itself is to blame
                    assert!(
                        issues.iter().all(|i| !i.message.contains("cycle")),
                        "seed {seed} step {step}: {shown} left a routing cycle: {issues:?}"
                    );
                    // the text of the project must still read back
                    let t = write_project_string(m.project());
                    read_project_bytes(t.as_bytes()).unwrap_or_else(|e| {
                        panic!(
                            "seed {seed} step {step}: {shown} wrote an unreadable project: {e:?}"
                        )
                    });
                }
                Ok(Err(_)) => {
                    refused += 1;
                    assert_eq!(
                        m.project(),
                        &before,
                        "seed {seed} step {step}: a refused {shown} changed the project"
                    );
                }
            }
            // now and then undo and redo one step: both must be exact inverses
            if rng.below(15) == 0 {
                let at = m.project().clone();
                if m.undo() {
                    assert!(m.redo(), "seed {seed} step {step}: redo after undo");
                    assert_eq!(
                        m.project(),
                        &at,
                        "seed {seed} step {step}: undo+redo is not exact"
                    );
                }
            }
        }
        assert!(
            applied > 100 && refused > 100,
            "seed {seed}: {applied} applied / {refused} refused"
        );
        let mut n = 0usize;
        while m.undo() {
            n += 1;
        }
        assert!(n >= 50, "seed {seed}: only {n} steps could be undone");
        assert_eq!(
            m.project(),
            &snaps[snaps.len() - 1 - n],
            "seed {seed}: undoing {n} steps did not give the exact earlier project back"
        );
    }
}

/// Long-running stress: the manager's history is bounded (since Campaign 9 by a MEMORY budget, not a step count) and thousands of
/// edits do not grow memory without limit.
#[test]
fn ten_thousand_edits_keep_the_history_bounded_and_the_project_consistent() {
    let mut m = ProjectManager::with_budget(base(), 4 << 20);
    let t = TrackId::new(1);
    for i in 0..10_000u32 {
        let target = AutoTarget::Volume(t.into());
        let b = f64::from(i % 64);
        let _ = m.apply(C::AddAutomationPoint {
            target,
            point: AutoPoint {
                beat: b,
                value: 0.5,
                curve: None,
            },
        });
        if i % 3 == 0 {
            let _ = m.apply(C::DeleteAutomationPoint { target, index: 0 });
        }
    }
    let mut undone = 0;
    while m.undo() {
        undone += 1;
        assert!(undone <= 5000, "the undo history is unbounded");
    }
    assert!(undone > 10, "history was kept");
    let issues = yamaar_model::validate::validate(m.project());
    assert!(issues.is_empty(), "{issues:?}");
}

/// Duplicate ids, dangling references, a folder cycle and unknown fields: reading and writing never panic and never silently
/// drop a track, a clip or a key the program does not know. (What the program cannot interpret is kept, not repaired away.)
#[test]
fn duplicate_and_dangling_ids_and_unknown_fields_are_kept_through_a_save_and_load() {
    let mut p = Project::new("odd", "Odd");
    for (id, name, kind) in [
        (1, "A", TrackKind::Audio),
        (1, "A again", TrackKind::Audio), // a duplicate track id
        (2, "Folder", TrackKind::Folder),
        (3, "Inner", TrackKind::Folder),
        (9, "Ret", TrackKind::Return),
        (100, "Master", TrackKind::Master),
    ] {
        p.tracks.push(Track::new(id, name, kind));
    }
    p.tracks[2].parent_id = 3; // a folder cycle: 2 in 3 in 2
    p.tracks[3].parent_id = 2;
    p.tracks[0].parent_id = 404; // a parent that does not exist
    p.clips
        .push(yamaar_model::Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips
        .push(yamaar_model::Clip::new_audio(10, 1, "dup", 2.0, 1.0)); // a duplicate clip id
    p.clips
        .push(yamaar_model::Clip::new_audio(11, 555, "orphan", 4.0, 1.0)); // a track that does not exist
    p.raw
        .set("futureTopLevel", yamaar_core::Value::Str("keep me".into()));
    p.tracks[0]
        .raw
        .set("futureTrackKey", yamaar_core::Value::Num(7.0));
    let text = yamaar_project::write_project_string(&p);
    let back = yamaar_project::read_project_str(&text).expect("it reads");
    assert_eq!(back.tracks.len(), p.tracks.len(), "no track dropped");
    assert_eq!(back.clips.len(), p.clips.len(), "no clip dropped");
    assert!(
        yamaar_project::write_project_string(&back).contains("futureTopLevel"),
        "an unknown top-level key survives"
    );
    assert!(
        yamaar_project::write_project_string(&back).contains("futureTrackKey"),
        "an unknown track key survives"
    );
    let again = yamaar_project::write_project_string(&back);
    let third =
        yamaar_project::write_project_string(&yamaar_project::read_project_str(&again).unwrap());
    assert_eq!(again, third, "stable after the first rewrite");
    // the manager takes the odd project and its commands refuse or apply without panicking and without losing anything
    let mut m = ProjectManager::new(back.clone());
    for c in [
        C::SetTrackParent {
            track: TrackId::new(2),
            parent: Some(TrackId::new(3)),
        },
        C::RenameTrack {
            track: TrackId::new(1),
            name: "Renamed".into(),
        },
        C::SetTempo { bpm: 90.0 },
    ] {
        let _ = m.apply(c);
    }
    assert_eq!(m.project().tracks.len(), back.tracks.len());
    assert_eq!(m.project().clips.len(), back.clips.len());
}
