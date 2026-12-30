//! A typed command keeps only what it writes (ADR-0029), never a copy of the project. Held here to the plainest history there is: a list of
//! whole projects. After every command, undo and redo the manager's project must be the one in that list, and no step may be
//! held as a whole-project delta.

use yamaar_edit::manager::derive::replay;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
use yamaar_model::ids::{ChannelId, ClipId, InsertNo, PatternId, TrackId};
use yamaar_model::inserts::InsertSettings;
use yamaar_model::rack::{ChannelParams, NoteRec, Output, SampleParams};
use yamaar_model::recorded::{add_recorded_takes, RecordedTake};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{takes, Asset, Clip, ClipKind, EffectKind, Note, Project, Track, TrackKind};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
    fn of(&mut self, ids: &[i64]) -> i64 {
        ids.get(self.below(ids.len())).copied().unwrap_or(-5)
    }
}

fn insert(n: i64) -> InsertNo {
    InsertNo::new(n).unwrap()
}

/// Every kind of content: takes, a frozen track, notes, patterns, automation, lanes, Inserts, clips without a track.
fn project() -> Project {
    let mut p = Project::new("s", "Sparse");
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Beats", TrackKind::Pattern),
        Track::new(4, "Cold", TrackKind::Audio),
        Track::new(5, "Room", TrackKind::Return),
        Track::new(6, "Group", TrackKind::Folder),
        Track::new(100, "Master", TrackKind::Master),
    ];
    for n in 1..=3 {
        let take = RecordedTake {
            track_id: 1,
            path: format!("/r/Take {n}.wav"),
            channels: 1,
            sample_rate: 48000.0,
            duration_seconds: 60.0,
            start_beats: n as f64,
            length_beats: 4.0,
            offset_seconds: 1.0,
        };
        add_recorded_takes(&mut p, &[take]);
    }
    for id in ["cold", "render"] {
        p.assets.push(Asset {
            id: id.into(),
            path: format!("/{id}.wav"),
            sample_rate: 48000.0,
            duration_seconds: 9.0,
            channels: 2,
            ..Default::default()
        });
    }
    let own = Clip::new_audio(40, 4, "cold", 0.0, 4.0);
    p.clips.push(Clip::new_audio(41, 4, "render", 0.0, 6.0));
    p.track_mut(4).unwrap().set_freeze(41, &[own]);
    for i in 0..4 {
        let mut c = Clip::new_audio(50 + i, 2, "", i as f64 * 4.0, 4.0);
        c.kind = ClipKind::Midi;
        c.beat_lab_lane = if i % 2 == 0 { 0 } else { 3 + i };
        c.notes = vec![Note {
            id: 1,
            pitch: 60 + i,
            velocity: 0.8,
            start: 0.0,
            length: 1.0,
            raw: Default::default(),
        }]
        .into();
        p.clips.push(c);
    }
    let run = |p: &mut Project, c: C| replay(p, &[c]).unwrap();
    run(&mut p, C::AddPattern);
    run(&mut p, C::AddPattern);
    run(
        &mut p,
        C::AddChannel {
            name: "Kick".into(),
            source: "kick".into(),
            colour: 0xffaa_0000,
            sample: None,
        },
    );
    for i in 0..3 {
        let mut c = Clip::new_audio(60 + i, 3, "", i as f64 * 4.0, 4.0);
        c.kind = ClipKind::Pattern;
        c.raw
            .set("patternId", yamaar_core::Value::Num((1 + i % 2) as f64));
        c.insert_index = i;
        p.clips.push(c);
    }
    run(
        &mut p,
        C::AddAutomationClip {
            target: AutoTarget::Volume(ChannelRef::TrackStrip(1)),
            name: "Fade".into(),
            start: 0.0,
            length: 4.0,
            points: None,
            track: None,
            lane: 0,
        },
    );
    p
}

const KINDS: usize = 54;

/// One command of kind `k` for `p`; it may be one the manager refuses, which must be as harmless.
fn command(k: usize, r: &mut Rng, p: &Project) -> C {
    let clips: Vec<i64> = p.clips.iter().map(|c| c.id).collect();
    let tracks: Vec<i64> = p.tracks.iter().map(|t| t.id).collect();
    let of_kind = |k: ClipKind| -> Vec<i64> {
        let is = |c: &&Clip| c.kind == k;
        p.clips.iter().filter(is).map(|c| c.id).collect()
    };
    let loose: Vec<i64> = yamaar_model::unassigned::list(p)
        .iter()
        .map(|u| u.clip)
        .collect();
    let groups: Vec<i64> = takes::groups(p).iter().map(|g| g.id).collect();
    let clip = r.of(&clips);
    let track = r.of(&tracks);
    let strip = ChannelRef::TrackStrip(track);
    let (at, other) = (r.below(12) as f64, r.below(8) as i64);
    let pattern = PatternId::new(1 + r.below(3) as i64);
    let channel = ChannelId::new(1 + r.below(2) as i64);
    let target = if other == 0 {
        AutoTarget::Pan(ChannelRef::Insert(3))
    } else {
        AutoTarget::Volume(strip)
    };
    let point = AutoPoint {
        beat: at,
        value: 0.25,
        curve: Some(Curve::Smooth),
    };
    let marker = 1 + r.below(3) as i64;
    let group = r.of(&groups);
    let take = 1 + r.below(3) as i64;
    let effect = p
        .track(track)
        .and_then(|t| t.effects.first())
        .map_or(1, |e| e.id);
    match k {
        0 => C::DeleteTrack {
            track: TrackId::new(track),
        },
        1 => C::DeleteTrackAndClips {
            track: TrackId::new(track),
        },
        2 => C::AssignClips {
            clips: loose.into_iter().take(1 + r.below(3)).collect(),
            track: TrackId::new(track),
            by: at - 6.0,
        },
        3 => C::AssignClipsToNewTrack {
            clips: loose.into_iter().take(1 + r.below(2)).collect(),
            name: (other > 4).then(|| "New".into()),
        },
        4 => C::LinkedCopy {
            clip: ClipId::new(r.of(&of_kind(ClipKind::Pattern))),
        },
        5 => C::MakeUnique {
            clip: ClipId::new(r.of(&of_kind(ClipKind::Pattern))),
        },
        6 => C::ChooseTake {
            group,
            take,
            from: at,
            to: at + 2.0,
        },
        7 => C::DeleteTake { group, take },
        8 => C::RenameTake {
            group,
            take,
            name: "Best".into(),
        },
        9 => C::FlattenTakes { group },
        10 => C::AddAutomationClip {
            target,
            name: "Ride".into(),
            start: at,
            length: 4.0,
            points: None,
            track: None,
            lane: other,
        },
        11 => C::SetAutomationClip {
            clip: ClipId::new(r.of(&of_kind(ClipKind::Automation))),
            points: vec![point],
        },
        12 => C::RetargetAutomationClip {
            clip: ClipId::new(r.of(&of_kind(ClipKind::Automation))),
            target,
            name: "Other".into(),
        },
        13 => C::DeleteInsert {
            insert: insert(1 + other),
        },
        14 => C::Batch(vec![
            C::DeleteInsert {
                insert: insert(1 + other),
            },
            C::DeleteTrack {
                track: TrackId::new(track),
            },
            C::DeleteClip {
                clip: ClipId::new(clip),
            },
        ]),
        15 => C::AssignClipInsert {
            clip: ClipId::new(clip),
            insert: insert(1 + other),
        },
        16 => C::ClearClipInsert {
            clip: ClipId::new(clip),
        },
        17 => C::SetInsertSettings {
            insert: insert(1 + other),
            settings: InsertSettings {
                volume: 0.5,
                pan: 0.25,
                mute: other > 3,
                solo: false,
            },
        },
        18 => C::AddSend {
            channel: strip,
            to: TrackId::new(5),
        },
        19 => {
            let sent = p.tracks.iter().find(|t| !t.sends.is_empty());
            let (from, send) = sent.map_or((track, take), |t| (t.id, t.sends[0].id));
            C::RemoveSend {
                channel: ChannelRef::TrackStrip(from),
                send,
            }
        }
        20 => C::SetTrackOutput {
            track: TrackId::new(track),
            to: (other > 3).then(|| TrackId::new(5)),
        },
        21 => C::AddEffect {
            channel: strip,
            kind: EffectKind::Delay,
            params: Vec::new(),
        },
        22 => C::RemoveEffect {
            channel: strip,
            effect,
        },
        23 => C::MoveEffect {
            channel: strip,
            effect,
            to: other as usize,
        },
        24 => C::SetEffect {
            channel: strip,
            effect,
            enabled: true,
            bypassed: other > 3,
            params: None,
        },
        25 => C::AddEffect {
            channel: strip,
            kind: EffectKind::Compressor,
            params: Vec::new(),
        },
        26 => C::SetSidechain {
            channel: strip,
            effect,
            source: Some(TrackId::new(r.of(&tracks))),
        },
        27 => C::SetTrackParent {
            track: TrackId::new(track),
            parent: (other > 2).then(|| TrackId::new(6)),
        },
        28 => C::SetGraphLayout {
            nodes: vec![(TrackId::new(track), at, 1.0)],
        },
        29 => C::RenameTrack {
            track: TrackId::new(track),
            name: format!("T{other}"),
        },
        30 => C::AddAutomationPoint { target, point },
        31 => C::MoveAutomationPoint {
            target: yamaar_model::autoclip::automated(p)
                .first()
                .copied()
                .unwrap_or(target),
            index: 0,
            beat: 0.5 * at,
            value: 0.75,
        },
        32 => C::DeleteAutomationPoint { target, index: 0 },
        33 => C::SetAutomationPointCurve {
            target,
            index: 0,
            curve: Curve::Hold,
        },
        34 => C::SetControl {
            target,
            value: 0.1 * at.min(9.0),
        },
        35 => C::SetTempoChange {
            beat: at,
            bpm: 90.0 + at,
        },
        36 => C::MoveTempoChange {
            from: at,
            to: at + 3.0,
        },
        37 => C::DeleteTempoChange { beat: at },
        38 => C::AddMarker {
            beat: at,
            name: "Verse".into(),
        },
        39 => C::MoveMarker {
            id: marker,
            beat: at,
        },
        40 => C::RenameMarker {
            id: marker,
            name: "Chorus".into(),
        },
        41 => C::DeleteMarker { id: marker },
        42 => C::AddPattern,
        43 => C::DeletePattern { pattern },
        44 => C::RenamePattern {
            pattern,
            name: "Fill".into(),
        },
        45 => C::SetPatternSwing {
            pattern,
            swing: 0.1 * other as f64,
        },
        46 => C::SetNotes {
            pattern,
            channel,
            notes: vec![NoteRec {
                pitch: 60 + other,
                velocity: 100,
                start: 0.0,
                length: 1.0,
            }],
        },
        47 => C::AddChannel {
            name: "Hat".into(),
            source: "hat".into(),
            colour: 0xff00_aa00,
            sample: None,
        },
        48 => C::DeleteChannel { channel },
        49 => C::SetChannelOutput {
            channel,
            output: Output::Insert(insert(1 + other)),
        },
        50 => C::SetChannel {
            channel,
            params: ChannelParams {
                volume: 0.5,
                pan: 0.0,
                mute: other > 3,
                solo: false,
            },
        },
        51 => C::SetSampleParams {
            channel,
            params: SampleParams {
                start: 0,
                length: other,
                gain: 1.0,
                root: None,
            },
        },
        52 => C::SetMidiKnob {
            target,
            knob: (other > 2).then_some(yamaar_model::midimap::Knob {
                channel: 1,
                cc: 20 + other as u8,
            }),
        },
        _ => C::SetPatternSteps {
            pattern,
            steps: 16 + 16 * (other as usize % 3),
        },
    }
}

#[test]
fn every_command_can_be_taken_back_without_a_copy_of_the_project() {
    let mut accepted = [0usize; KINDS];
    for seed in 0..60u64 {
        let mut r = Rng(seed * 7919 + 1);
        let mut m = ProjectManager::with_limit(project(), usize::MAX);
        let mut states = vec![m.project().clone()];
        let mut at = 0usize;
        for step in 0..120 {
            match r.below(6) {
                0 => {
                    assert_eq!(m.undo(), at > 0);
                    at = at.saturating_sub(1);
                }
                1 => {
                    let more = at + 1 < states.len();
                    assert_eq!(m.redo(), more);
                    at += usize::from(more);
                }
                _ => {
                    let k = r.below(KINDS);
                    let c = command(k, &mut r, m.project());
                    let mut plain = states[at].clone();
                    let expected = replay(&mut plain, std::slice::from_ref(&c));
                    let got = m.apply(c.clone());
                    assert_eq!(got, expected, "seed {seed} step {step}: {c:?}");
                    if got.is_ok() {
                        accepted[k] += 1;
                        states.truncate(at + 1);
                        states.push(plain);
                        at += 1;
                    }
                }
            }
            assert_eq!(*m.project(), states[at], "seed {seed} step {step}");
            assert_eq!(m.history_form(), (0, 0), "seed {seed} step {step}");
        }
        while m.undo() {
            at -= 1;
            assert_eq!(*m.project(), states[at], "seed {seed}: the way back");
        }
        assert_eq!(at, 0);
        while m.redo() {
            at += 1;
            assert_eq!(*m.project(), states[at], "seed {seed}: the way forth");
        }
        assert_eq!(at + 1, states.len());
    }
    let never: Vec<usize> = (0..KINDS).filter(|k| accepted[*k] == 0).collect();
    assert!(
        never.is_empty(),
        "no command of these kinds was accepted: {never:?}"
    );
}

/// The cost of a command must not grow with the notes of clips it does not touch: undo steps are small.
#[test]
fn a_step_on_a_large_song_holds_only_what_it_changed() {
    let mut p = project();
    for i in 0..3000 {
        let mut c = p.clips.iter().find(|c| c.id == 51).unwrap().clone();
        c.id = 1000 + i;
        c.start = i as f64;
        c.notes = vec![c.notes[0].clone(); 20].into();
        p.clips.push(c);
    }
    let mut m = ProjectManager::new(p);
    let id = m.project().clips[40].id;
    m.apply(C::DeleteClip {
        clip: ClipId::new(id),
    })
    .unwrap();
    m.apply(C::AddMarker {
        beat: 1.0,
        name: "A".into(),
    })
    .unwrap();
    let held = m.history_bytes();
    let whole = m.project().approx_bytes();
    assert!(held * 3 < whole, "{held} of {whole} bytes");
}
