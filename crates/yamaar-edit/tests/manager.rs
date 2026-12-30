//! ProjectManager (ADR-0007): transactional commands, undo/redo, snapshots, cycle prevention, and differential parity with
//! the model functions the GUI glue calls.

use std::sync::Arc;
use yamaar_edit::manager::{Change, CommandError, ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_model::ids::{ClipId, InsertNo, TrackId};
use yamaar_model::inserts::{assign_clip_insert, set_insert_settings, InsertSettings};
use yamaar_model::{Clip, Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("t", "T");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "B", TrackKind::Audio));
    p.tracks.push(Track::new(9, "Ret", TrackKind::Return));
    p.tracks.push(Track::new(10, "Ret2", TrackKind::Return));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips.push(Clip::new_audio(11, -1, "b", 2.0, 1.0));
    p
}
fn ins(n: i64) -> InsertNo {
    InsertNo::new(n).unwrap()
}
fn half() -> InsertSettings {
    InsertSettings {
        volume: 0.5,
        pan: 0.25,
        mute: false,
        solo: false,
    }
}

fn with_patterns(mut p: Project) -> Project {
    use yamaar_core::{Obj, Value};
    let mut pat = Obj::new();
    pat.set("id", Value::Num(1.0));
    pat.set("name", Value::Str("Drums".into()));
    pat.set("steps", Value::Num(16.0));
    let mut rack = Obj::new();
    rack.set("patterns", Value::Arr(vec![Value::Obj(pat)]));
    p.raw.set("rack", Value::Obj(rack));
    let mut c = Clip::new_audio(30, 1, "", 0.0, 4.0);
    c.kind = yamaar_model::ClipKind::Pattern;
    c.raw.set("patternId", Value::Num(1.0));
    p.clips.push(c);
    p
}

#[test]
fn linked_copy_and_make_unique_undo_redo_and_match_the_model() {
    let mut m = ProjectManager::new(with_patterns(project()));
    let before = m.project().clone();
    m.apply(C::LinkedCopy {
        clip: ClipId::new(30),
    })
    .unwrap();
    m.apply(C::MakeUnique {
        clip: ClipId::new(30),
    })
    .unwrap();
    let after = m.project().clone();
    let mut direct = before.clone();
    yamaar_model::patterns::linked_copy(&mut direct, 30).unwrap();
    yamaar_model::patterns::make_unique(&mut direct, 30).unwrap();
    assert_eq!(after, direct);
    assert!(
        m.apply(C::MakeUnique {
            clip: ClipId::new(10)
        })
        .is_err(),
        "an audio clip is refused"
    );
    assert_eq!(m.project(), &after, "and nothing changed");
    assert!(m.undo() && m.undo());
    assert_eq!(m.project(), &before);
    assert!(m.redo() && m.redo());
    assert_eq!(m.project(), &after);
}

/// Every command, applied then undone then redone, reproduces the project exactly.
#[test]
fn every_command_undoes_and_redoes_exactly() {
    let cmds = vec![
        C::Track(Command::SetVolume {
            track: 1,
            value: 0.3,
        }),
        C::SetInsertSettings {
            insert: ins(4),
            settings: half(),
        },
        C::AssignClipInsert {
            clip: ClipId::new(11),
            insert: ins(6),
        },
        C::AssignClipInsert {
            clip: ClipId::new(10),
            insert: ins(3),
        },
        C::DeleteClip {
            clip: ClipId::new(10),
        },
        C::AddSend {
            channel: TrackId::new(1).into(),
            to: TrackId::new(9),
        },
        C::SetTrackOutput {
            track: TrackId::new(2),
            to: Some(TrackId::new(10)),
        },
    ];
    for c in cmds {
        let mut m = ProjectManager::new(project());
        let before = m.project().clone();
        m.apply(c.clone()).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        let after = m.project().clone();
        assert_ne!(after, before, "{c:?} changed something");
        assert!(m.undo());
        assert_eq!(m.project(), &before, "undo of {c:?}");
        assert!(m.redo());
        assert_eq!(m.project(), &after, "redo of {c:?}");
    }
}

#[test]
fn delete_insert_keeps_content_and_undoes() {
    let mut m = ProjectManager::new(project());
    m.apply(C::AssignClipInsert {
        clip: ClipId::new(11),
        insert: ins(5),
    })
    .unwrap();
    let routed = m.project().clone();
    m.apply(C::DeleteInsert { insert: ins(5) }).unwrap();
    assert_eq!(m.project().clips.len(), routed.clips.len());
    assert!(m.project().clips.iter().all(|c| c.insert_index == 0));
    assert!(m.undo());
    assert_eq!(m.project(), &routed);
}

/// A refused command changes nothing: not the project, not the history, not the revision.
#[test]
fn a_refused_command_is_atomic() {
    let mut m = ProjectManager::new(project());
    m.apply(C::Track(Command::SetMute {
        track: 1,
        value: true,
    }))
    .unwrap();
    let (p, rev, depth) = (m.project().clone(), m.revision(), m.depth());
    let bad = [
        C::DeleteClip {
            clip: ClipId::new(99),
        },
        C::DeleteInsert { insert: ins(77) },
        C::AssignClipInsert {
            clip: ClipId::new(99),
            insert: ins(2),
        },
        C::AddSend {
            channel: TrackId::new(1).into(),
            to: TrackId::new(2),
        }, // not a Return
        C::AddSend {
            channel: TrackId::new(99).into(),
            to: TrackId::new(9),
        },
        C::RemoveSend {
            channel: TrackId::new(1).into(),
            send: 42,
        },
        C::Track(Command::SetVolume {
            track: 1,
            value: f64::NAN,
        }),
    ];
    for c in bad {
        assert!(m.apply(c.clone()).is_err(), "{c:?} must be refused");
        assert_eq!(m.project(), &p, "{c:?} left the project alone");
        assert_eq!((m.revision(), m.depth()), (rev, depth));
    }
}

#[test]
fn routing_cycles_are_refused_before_the_commit() {
    let mut p = project();
    // Return 9 sends to Return 10
    p.tracks[2]
        .sends
        .push(yamaar_model::Send::new(1, 10, 1.0, false));
    let mut m = ProjectManager::new(p);
    let before = m.project().clone();
    assert_eq!(
        m.apply(C::AddSend {
            channel: TrackId::new(10).into(),
            to: TrackId::new(9)
        }),
        Err(CommandError::Cycle { from: 10, to: 9 })
    );
    assert_eq!(
        m.apply(C::AddSend {
            channel: TrackId::new(9).into(),
            to: TrackId::new(9)
        }),
        Err(CommandError::Cycle { from: 9, to: 9 })
    );
    assert_eq!(m.project(), &before);
    // the non-looping direction is fine and undoable
    m.apply(C::AddSend {
        channel: TrackId::new(1).into(),
        to: TrackId::new(9),
    })
    .unwrap();
    assert!(m.undo());
    assert_eq!(m.project(), &before);
    let msg = CommandError::Cycle { from: 10, to: 9 }.to_string();
    assert!(msg.contains("loop") && msg.contains("Nothing changed"));
}

#[test]
fn a_new_command_clears_redo_and_history_is_bounded() {
    let mut m = ProjectManager::with_limit(project(), 3);
    for v in [0.1, 0.2, 0.3, 0.4, 0.5] {
        m.apply(C::Track(Command::SetVolume { track: 1, value: v }))
            .unwrap();
    }
    assert_eq!(m.depth(), 3);
    assert!(m.undo());
    assert!(m.can_redo());
    m.apply(C::Track(Command::SetPan {
        track: 1,
        value: 0.2,
    }))
    .unwrap();
    assert!(!m.can_redo());
}

#[test]
fn snapshots_are_immutable_shared_and_consistent() {
    let mut m = ProjectManager::new(project());
    let s0 = m.snapshot();
    assert!(Arc::ptr_eq(&s0, &m.snapshot()), "same revision, same Arc");
    m.apply(C::Track(Command::SetVolume {
        track: 1,
        value: 0.1,
    }))
    .unwrap();
    let s1 = m.snapshot();
    assert!(!Arc::ptr_eq(&s0, &s1));
    assert_eq!(
        s0.project().track(1).unwrap().volume,
        1.0,
        "an old snapshot never changes"
    );
    assert_eq!(s1.project().track(1).unwrap().volume, 0.1);
    assert_eq!(s1.project(), m.project());
    assert!(s1.revision > s0.revision);
    m.undo();
    assert_eq!(m.snapshot().project(), s0.project());
    let ev = m.take_events();
    assert!(matches!(ev.first(), Some(Change::Committed(_))));
    assert!(matches!(ev.last(), Some(Change::Undone(_))));
    assert!(m.take_events().is_empty());
}

/// Differential: the manager and the model functions the GUI glue calls produce the same project.
#[test]
fn manager_matches_the_model_functions() {
    let mut direct = project();
    set_insert_settings(&mut direct, 4, half()).unwrap();
    assign_clip_insert(&mut direct, 11, 6).unwrap();
    assign_clip_insert(&mut direct, 10, 3).unwrap();
    yamaar_model::delete::delete_clip(&mut direct, 10).unwrap();
    let mut m = ProjectManager::new(project());
    m.apply(C::SetInsertSettings {
        insert: ins(4),
        settings: half(),
    })
    .unwrap();
    m.apply(C::AssignClipInsert {
        clip: ClipId::new(11),
        insert: ins(6),
    })
    .unwrap();
    m.apply(C::AssignClipInsert {
        clip: ClipId::new(10),
        insert: ins(3),
    })
    .unwrap();
    m.apply(C::DeleteClip {
        clip: ClipId::new(10),
    })
    .unwrap();
    assert_eq!(m.project(), &direct);
    // and the whole history unwinds to the start
    while m.undo() {}
    assert_eq!(m.project(), &project());
}

#[test]
fn set_clips_is_atomic_validated_and_exactly_undoable() {
    let mut m = ProjectManager::new(project());
    let before = m.project().clone();
    let mut moved = before.clips[0].clone();
    moved.start = 4.0;
    moved.length = 2.5;
    let mut other = before.clips[1].clone();
    other.start = 8.0;
    m.apply(C::SetClips {
        clips: vec![moved.clone(), other.clone()],
    })
    .unwrap();
    assert_eq!(m.project().clips[0].start, 4.0);
    assert_eq!(m.project().clips[1].start, 8.0);
    assert!(m.undo());
    assert_eq!(*m.project(), before, "undo gives back the exact project");
    assert!(m.redo());
    assert_eq!(m.project().clips[0].length, 2.5);
    assert!(m.undo());

    // all or nothing: the second clip is refused, so the first is not moved either
    let mut bad = before.clips[1].clone();
    bad.length = 0.0;
    let mut first = before.clips[0].clone();
    first.start = 3.0;
    assert!(m
        .apply(C::SetClips {
            clips: vec![first, bad]
        })
        .is_err());
    assert_eq!(*m.project(), before);
    // an unknown clip, a changed kind and a missing track are refused
    let mut ghost = before.clips[0].clone();
    ghost.id = 999;
    assert!(matches!(
        m.apply(C::SetClips { clips: vec![ghost] }),
        Err(CommandError::NoSuchClip(999))
    ));
    let mut lost = before.clips[0].clone();
    lost.track_id = 77;
    assert!(matches!(
        m.apply(C::SetClips { clips: vec![lost] }),
        Err(CommandError::NoSuchTrack(77))
    ));
    let mut kind = before.clips[0].clone();
    kind.kind = yamaar_model::ClipKind::Midi;
    assert!(m.apply(C::SetClips { clips: vec![kind] }).is_err());
    assert_eq!(*m.project(), before);
}

#[test]
fn a_gesture_that_only_changed_clips_is_recorded_as_set_clips() {
    let mut m = ProjectManager::new(project());
    let pre = m.project().clone();
    m.project_mut().clips[0].start = 5.0;
    assert!(m.record_step(pre.clone()));
    let Some(C::SetClips { clips }) = m.last_command() else {
        panic!("a typed SetClips, not a host Edit");
    };
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].start, 5.0);
    // the recorded command, applied to the pre-image, gives the same project
    let after = m.project().clone();
    let mut replay = ProjectManager::new(pre);
    replay
        .apply(C::SetClips {
            clips: clips.clone(),
        })
        .unwrap();
    assert_eq!(*replay.project(), after);
    // a gesture that also changed something else stays a host Edit
    let pre2 = m.project().clone();
    m.project_mut().clips[0].start = 6.0;
    m.project_mut().tracks[0].volume = 0.3;
    assert!(m.record_step(pre2));
    assert!(matches!(m.last_command(), Some(C::Edit)));
}

#[test]
fn delete_track_keeps_clips_as_unassigned_cleans_references_and_undoes_exactly() {
    use yamaar_core::{Obj, Value};
    let mut p = project();
    // a send into Return 9, a Beat Lab route to it, a folder child, a compressor keyed on track 2
    p.tracks[0].sends.push(yamaar_model::track::Send {
        id: 1,
        return_id: 9,
        level: 0.5,
        pre_fader: false,
        enabled: true,
        muted: false,
        raw: Obj::new(),
    });
    p.tracks[1].out_insert = 9;
    p.tracks[0].parent_id = 2;
    let mut fx = yamaar_model::Effect::new(
        1,
        yamaar_model::EffectKind::Other("compressor".into()),
        vec![],
    );
    let mut sc = Obj::new();
    sc.set("enabled", Value::Bool(true));
    sc.set("track", Value::Num(2.0));
    fx.raw.set("sidechain", Value::Obj(sc));
    p.tracks[0].effects.push(fx);
    p.clips.push(Clip::new_audio(12, 2, "on-b", 4.0, 1.0));
    let before = p.clone();
    let mut m = ProjectManager::new(p);

    m.apply(C::DeleteTrack {
        track: TrackId::new(2),
    })
    .unwrap();
    let after = m.project();
    assert!(after.track(2).is_none());
    assert_eq!(after.clips.len(), before.clips.len(), "no clip is deleted");
    assert_eq!(
        after.clips.iter().find(|c| c.id == 12).unwrap().track_id,
        -1
    );
    assert_eq!(
        after.track(1).unwrap().parent_id,
        -1,
        "the folder child is top level"
    );
    assert_eq!(after.track(1).unwrap().effects[0].sidechain_source(), None);

    assert!(m.undo());
    assert_eq!(*m.project(), before, "undo returns the exact project");
    assert!(m.redo());
    assert!(m.project().track(2).is_none());
    assert!(m.undo());

    // deleting Return 9 removes the sends into it and the route to it
    m.apply(C::DeleteTrack {
        track: TrackId::new(9),
    })
    .unwrap();
    assert!(m.project().track(1).unwrap().sends.is_empty());
    assert_eq!(m.project().track(2).unwrap().out_insert, -1);
    assert!(m.undo());
    assert_eq!(*m.project(), before);

    // the Master and an unknown track are refused and nothing changes
    assert!(m
        .apply(C::DeleteTrack {
            track: TrackId::new(100)
        })
        .is_err());
    assert!(m
        .apply(C::DeleteTrack {
            track: TrackId::new(555)
        })
        .is_err());
    assert_eq!(*m.project(), before);
}

#[test]
fn a_gesture_that_added_one_track_is_recorded_as_add_track_and_replays() {
    let mut m = ProjectManager::new(project());
    let pre = m.project().clone();
    let at = m.project().tracks.len() - 1; // before the Master, as the Studio does
    m.project_mut()
        .tracks
        .insert(at, Track::new(50, "New", TrackKind::Midi));
    assert!(m.record_step(pre.clone()));
    let Some(C::AddTrack { index, track }) = m.last_command() else {
        panic!("a typed AddTrack");
    };
    assert_eq!((*index, track.id), (at, 50));
    let (index, track) = (*index, track.clone());
    let after = m.project().clone();
    let mut replay = ProjectManager::new(pre.clone());
    replay.apply(C::AddTrack { index, track }).unwrap();
    assert_eq!(*replay.project(), after);
    assert!(replay.undo());
    assert_eq!(*replay.project(), pre, "undo removes it again");
    // refused: an id in use, a second Master, a folder that is not there
    for bad in [
        Track::new(1, "dup", TrackKind::Audio),
        Track::new(60, "M2", TrackKind::Master),
        {
            let mut t = Track::new(61, "child", TrackKind::Audio);
            t.parent_id = 999;
            t
        },
    ] {
        assert!(replay
            .apply(C::AddTrack {
                index: 0,
                track: Box::new(bad)
            })
            .is_err());
        assert_eq!(*replay.project(), pre);
    }
}

#[test]
fn delete_track_and_clips_is_the_explicit_second_command_and_undoes_exactly() {
    let mut p = project();
    p.clips
        .push(Clip::new_audio(12, 1, "second on A", 3.0, 1.0));
    let before = p.clone();
    let mut m = ProjectManager::new(p);
    m.apply(C::DeleteTrackAndClips {
        track: TrackId::new(1),
    })
    .unwrap();
    assert!(m.project().track(1).is_none());
    assert!(m
        .project()
        .clips
        .iter()
        .all(|c| c.track_id != 1 && c.id != 10 && c.id != 12));
    assert!(
        m.project().clips.iter().any(|c| c.id == 11),
        "an Unassigned clip is untouched"
    );
    assert!(m.undo());
    assert_eq!(*m.project(), before);
    assert!(m
        .apply(C::DeleteTrackAndClips {
            track: TrackId::new(100)
        })
        .is_err());
    assert_eq!(*m.project(), before);
}

fn rack_project() -> Project {
    use yamaar_core::{Obj, Value};
    let mut p = project();
    let mut rack = Obj::new();
    let mut ch = Obj::new();
    ch.set("id", Value::Num(1.0));
    ch.set("name", Value::Str("Kick".into()));
    ch.set("source", Value::Str("kick".into()));
    ch.set("volume", Value::Num(1.0));
    ch.set("pan", Value::Num(0.0));
    ch.set("routeTrackId", Value::Num(-1.0));
    rack.set("channels", Value::Arr(vec![Value::Obj(ch)]));
    rack.set("patterns", Value::Arr(vec![]));
    p.raw.set("rack", Value::Obj(rack));
    p
}

#[test]
fn rack_commands_are_atomic_validated_and_undo_exactly() {
    use yamaar_model::ids::{ChannelId, PatternId};
    use yamaar_model::rack::{ChannelParams, Output};
    let before = rack_project();
    let mut m = ProjectManager::new(before.clone());
    let (ch, pat) = (ChannelId::new(1), PatternId::new(1));
    let steps: Vec<C> = vec![
        C::AddPattern,
        C::RenamePattern {
            pattern: pat,
            name: "Groove".into(),
        },
        C::SetPatternSteps {
            pattern: pat,
            steps: 32,
        },
        C::SetStep {
            pattern: pat,
            channel: ch,
            step: 20,
            state: Some((90, true)),
        },
        C::SetNotes {
            pattern: pat,
            channel: ch,
            notes: vec![yamaar_model::rack::NoteRec {
                pitch: 60,
                velocity: 100,
                start: 1.0,
                length: 0.5,
            }],
        },
        C::AddChannel {
            name: "Snare".into(),
            source: "snare".into(),
            colour: 0xffff8a3d,
            sample: None,
        },
        C::SetChannel {
            channel: ch,
            params: ChannelParams {
                volume: 0.8,
                pan: 0.25,
                mute: true,
                solo: false,
            },
        },
        C::SetChannelOutput {
            channel: ch,
            output: Output::Insert(ins(4)),
        },
    ];
    let mut snaps = vec![before.clone()];
    for c in steps {
        m.apply(c).unwrap();
        snaps.push(m.project().clone());
    }
    for want in snaps.iter().rev().skip(1) {
        assert!(m.undo());
        assert_eq!(m.project(), want, "undo returns the exact project");
    }
    for want in snaps.iter().skip(1) {
        assert!(m.redo());
        assert_eq!(m.project(), want, "redo returns the exact edit");
    }
    // refusals change nothing
    let now = m.project().clone();
    for bad in [
        C::SetStep {
            pattern: pat,
            channel: ch,
            step: 99,
            state: Some((90, true)),
        },
        C::SetStep {
            pattern: pat,
            channel: ChannelId::new(77),
            step: 1,
            state: None,
        },
        C::SetPatternSteps {
            pattern: pat,
            steps: 16,
        }, // step 20 and a note are beyond
        C::DeleteChannel { channel: ch }, // it has steps
        C::SetChannelOutput {
            channel: ch,
            output: Output::Track(TrackId::new(555)),
        },
        C::DeletePattern {
            pattern: PatternId::new(9),
        },
    ] {
        assert!(m.apply(bad).is_err());
        assert_eq!(*m.project(), now);
    }
}

/// ADR-0016: `AddSampleChannel` lists a new asset and makes its channel as ONE validated step.
#[test]
fn add_sample_channel_lists_the_asset_and_makes_the_channel_as_one_undoable_step() {
    use yamaar_model::Asset;
    let asset = |id: &str, path: &str| Asset {
        id: id.into(),
        path: path.into(),
        sample_rate: 44_100.0,
        duration_seconds: 0.5,
        channels: 1,
        ..Default::default()
    };
    let before = rack_project();
    let mut m = ProjectManager::new(before.clone());
    m.apply(C::AddSampleChannel {
        name: "Kick".into(),
        colour: 0xff112233,
        asset: asset("asset-1", "/s/kick.wav"),
    })
    .unwrap();
    assert_eq!(m.project().assets.len(), 1, "the asset was listed");
    assert_eq!(
        m.project().version,
        yamaar_model::project::SAMPLE_CHANNEL_VERSION
    );
    let ch = yamaar_model::rack::Rack::read(&m.project().raw)
        .unwrap()
        .channels
        .into_iter()
        .find(|c| c.source == "sample")
        .expect("a sample channel");
    assert_eq!(ch.sample, "asset-1");
    assert!(yamaar_model::assets::referenced_assets(m.project()).contains("asset-1"));

    // the same id for a DIFFERENT file is refused and nothing changes (no history entry)
    let after = m.project().clone();
    assert!(m
        .apply(C::AddSampleChannel {
            name: "Snare".into(),
            colour: 0xff112233,
            asset: asset("asset-1", "/s/other.wav"),
        })
        .is_err());
    assert_eq!(m.project(), &after, "a refused command changes nothing");

    // ONE undo takes the channel and the asset away and gives the project back exactly
    assert!(m.undo());
    assert_eq!(m.project(), &before, "undo restored the project exactly");
    assert!(m.redo());
    assert_eq!(m.project(), &after, "redo brings both back");
}

/// ADR-0016: a sample channel (`AddChannel { source: "sample", .. }`) and `SetSampleParams`.
#[test]
fn sample_channel_commands_validate_bump_the_version_and_undo_exactly() {
    use yamaar_model::rack::SampleParams;
    use yamaar_model::Asset;
    let mut before = rack_project();
    before.assets.push(Asset {
        id: "kit/kick.wav".into(),
        path: "/samples/kit/kick.wav".into(),
        sample_rate: 48_000.0,
        duration_seconds: 1.0,
        channels: 2,
        ..Default::default()
    });
    assert_ne!(
        before.version,
        yamaar_model::project::SAMPLE_CHANNEL_VERSION,
        "the version is not already 23 before any sample channel exists"
    );

    // refused: no sample, and an unknown key, change nothing and add no history entry
    let mut m = ProjectManager::new(before.clone());
    for bad in [
        C::AddChannel {
            name: "Tom".into(),
            source: "sample".into(),
            colour: 0xff112233,
            sample: None,
        },
        C::AddChannel {
            name: "Tom".into(),
            source: "sample".into(),
            colour: 0xff112233,
            sample: Some("no/such/asset.wav".into()),
        },
    ] {
        assert!(m.apply(bad).is_err());
        assert_eq!(m.project(), &before, "a refused AddChannel changes nothing");
    }

    // accepted: a sample channel is added, version moves to 23, and the asset is now referenced
    m.apply(C::AddChannel {
        name: "Tom".into(),
        source: "sample".into(),
        colour: 0xff112233,
        sample: Some("kit/kick.wav".into()),
    })
    .unwrap();
    assert_eq!(
        m.project().version,
        yamaar_model::project::SAMPLE_CHANNEL_VERSION
    );
    let added = yamaar_model::rack::Rack::read(&m.project().raw)
        .unwrap()
        .channels
        .iter()
        .find(|c| c.source == "sample")
        .unwrap()
        .id;
    assert!(
        yamaar_model::assets::referenced_assets(m.project()).contains("kit/kick.wav"),
        "the sample channel's asset is kept even though no clip plays it"
    );

    // SetSampleParams is one gesture and undoes/redoes exactly
    let after_add = m.project().clone();
    m.apply(C::SetSampleParams {
        channel: added,
        params: SampleParams {
            start: 480,
            length: 24_000,
            gain: 0.5,
            root: Some(69),
        },
    })
    .unwrap();
    let ch = |p: &Project| {
        yamaar_model::rack::Rack::read(&p.raw)
            .unwrap()
            .channels
            .into_iter()
            .find(|c| c.id == added)
            .unwrap()
    };
    let got = ch(m.project());
    assert_eq!(
        (
            got.sample_start,
            got.sample_length,
            got.sample_gain,
            got.sample_root
        ),
        (480, 24_000, 0.5, Some(69))
    );
    assert!(m.undo());
    assert_eq!(m.project(), &after_add, "undo of SetSampleParams is exact");
    assert!(m.redo());
    let got = ch(m.project());
    assert_eq!(
        (
            got.sample_start,
            got.sample_length,
            got.sample_gain,
            got.sample_root
        ),
        (480, 24_000, 0.5, Some(69))
    );
    assert!(m.undo() && m.undo());
    assert_eq!(
        m.project(),
        &before,
        "undoing the add returns the exact pre-image, version included"
    );
}

#[test]
fn a_gesture_that_only_changed_the_rack_is_recorded_as_set_rack_and_replays() {
    use yamaar_model::rack::Rack;
    let mut m = ProjectManager::new(rack_project());
    let pre = m.project().clone();
    let mut r = Rack::read(&m.project().raw).unwrap();
    r.channels[0].mute = true;
    r.channels[0].volume = 0.4;
    r.write(&mut m.project_mut().raw);
    assert!(m.record_step(pre.clone()));
    let Some(C::SetRack { rack }) = m.last_command() else {
        panic!("a typed SetRack");
    };
    let after = m.project().clone();
    let mut replay = ProjectManager::new(pre.clone());
    replay.apply(C::SetRack { rack: rack.clone() }).unwrap();
    assert_eq!(*replay.project(), after);
    assert!(replay.undo());
    assert_eq!(*replay.project(), pre);
    // a rack that references a channel that does not exist is refused
    let mut bad = (**rack).clone();
    bad.patterns.push(yamaar_model::rack::Pattern::from_obj(&{
        let mut o = yamaar_core::Obj::new();
        o.set("id", yamaar_core::Value::Num(1.0));
        o.set("steps", yamaar_core::Value::Num(16.0));
        o.set(
            "rows",
            yamaar_core::Value::Arr(vec![{
                let mut r = yamaar_core::Obj::new();
                r.set("channelId", yamaar_core::Value::Num(99.0));
                r.set(
                    "steps",
                    yamaar_core::Value::Arr(vec![yamaar_core::Value::Arr(vec![
                        yamaar_core::Value::Num(1.0),
                        yamaar_core::Value::Num(100.0),
                        yamaar_core::Value::Bool(true),
                    ])]),
                );
                yamaar_core::Value::Obj(r)
            }]),
        );
        o
    }));
    let snap = replay.project().clone();
    assert!(replay
        .apply(C::SetRack {
            rack: Box::new(bad)
        })
        .is_err());
    assert_eq!(*replay.project(), snap);
}

#[test]
fn effect_automation_and_sidechain_commands_undo_exactly_and_loops_are_refused_as_cycles() {
    use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
    use yamaar_model::EffectKind;
    let before = project();
    let mut m = ProjectManager::new(before.clone());
    let (a, b) = (TrackId::new(1), TrackId::new(2));
    m.apply(C::AddEffect {
        channel: a.into(),
        kind: EffectKind::Compressor,
        params: vec![0.5],
    })
    .unwrap();
    m.apply(C::AddEffect {
        channel: b.into(),
        kind: EffectKind::Compressor,
        params: vec![0.5],
    })
    .unwrap();
    let (ea, eb) = (
        m.project().track(1).unwrap().effects[0].id,
        m.project().track(2).unwrap().effects[0].id,
    );
    m.apply(C::SetEffect {
        channel: a.into(),
        effect: ea,
        enabled: true,
        bypassed: true,
        params: Some(vec![0.2]),
    })
    .unwrap();
    m.apply(C::SetSidechain {
        channel: a.into(),
        effect: ea,
        source: Some(b),
    })
    .unwrap();
    m.apply(C::SetAutomation {
        target: AutoTarget::Volume(a.into()),
        points: vec![AutoPoint {
            beat: 0.0,
            value: 0.5,
            curve: Some(Curve::Linear),
        }],
    })
    .unwrap();
    // B keyed on A would make A -> B -> A
    let snap = m.project().clone();
    assert!(matches!(
        m.apply(C::SetSidechain {
            channel: b.into(),
            effect: eb,
            source: Some(a)
        }),
        Err(CommandError::Cycle { .. })
    ));
    assert!(m
        .apply(C::SetEffect {
            channel: a.into(),
            effect: ea,
            enabled: true,
            bypassed: false,
            params: Some(vec![9.0])
        })
        .is_err());
    assert_eq!(*m.project(), snap, "refusals change nothing");
    for _ in 0..5 {
        assert!(m.undo());
    }
    assert_eq!(*m.project(), before, "five undos return the exact project");
    for _ in 0..5 {
        assert!(m.redo());
    }
    assert_eq!(*m.project(), snap);
}

fn hosted(id: i64, instrument: bool) -> yamaar_model::Effect {
    let mut e = yamaar_model::Effect::new(id, yamaar_model::EffectKind::Plugin, Vec::new());
    let mut o = yamaar_core::Obj::new();
    o.set(
        "identifier",
        yamaar_core::Value::Str("VST3-X-00112233445566778899AABBCCDDEEFF".into()),
    );
    o.set("instrument", yamaar_core::Value::Bool(instrument));
    e.raw.set("plugin", yamaar_core::Value::Obj(o));
    e
}

#[test]
fn hosted_effects_are_added_validated_ordered_and_undo_exactly() {
    let mut p = project();
    p.tracks.push(Track::new(40, "Keys", TrackKind::Midi));
    let mut m = ProjectManager::new(p.clone());
    let keys = TrackId::new(40);
    let before = m.project().clone();
    m.apply(C::AddHostedEffect {
        channel: keys.into(),
        effect: hosted(900, false),
    })
    .unwrap();
    m.apply(C::AddHostedEffect {
        channel: keys.into(),
        effect: hosted(901, true),
    })
    .unwrap();
    let ids: Vec<i64> = m
        .project()
        .track(40)
        .unwrap()
        .effects
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(
        ids,
        [901, 900],
        "the instrument goes in front of the effects"
    );
    // refusals leave the project untouched
    let snap = m.project().clone();
    for bad in [
        C::AddHostedEffect {
            channel: keys.into(),
            effect: hosted(902, true),
        }, // second instrument
        C::AddHostedEffect {
            channel: keys.into(),
            effect: hosted(900, false),
        }, // id in use
        C::AddHostedEffect {
            channel: TrackId::new(9999).into(),
            effect: hosted(903, false),
        },
        C::AddHostedEffect {
            channel: keys.into(),
            effect: yamaar_model::Effect::new(904, yamaar_model::EffectKind::Equalizer, vec![]),
        },
    ] {
        assert!(m.apply(bad).is_err());
        assert_eq!(m.project(), &snap);
    }
    // the instrument cannot be moved off the front
    assert!(m
        .apply(C::MoveEffect {
            channel: keys.into(),
            effect: 901,
            to: 1
        })
        .is_err());
    assert_eq!(m.project(), &snap);
    // an instrument only on a MIDI track
    let audio = TrackId::new(
        p.tracks
            .iter()
            .find(|t| t.kind == TrackKind::Audio)
            .unwrap()
            .id,
    );
    assert!(m
        .apply(C::AddHostedEffect {
            channel: audio.into(),
            effect: hosted(905, true)
        })
        .is_err());
    assert!(m.undo());
    assert!(m.undo());
    assert_eq!(m.project(), &before);
}

#[test]
fn automation_points_are_added_moved_curved_and_deleted_one_at_a_time_with_exact_undo() {
    use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
    let mut m = ProjectManager::new(project());
    let tid = m
        .project()
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Audio)
        .map(|t| TrackId::new(t.id))
        .unwrap();
    let target = AutoTarget::Volume(tid.into());
    let pt = |beat: f64, value: f64| AutoPoint {
        beat,
        value,
        curve: None,
    };
    let start = m.project().clone();
    for (b, v) in [(0.0, 0.2), (4.0, 0.8), (8.0, 0.5)] {
        m.apply(C::AddAutomationPoint {
            target,
            point: pt(b, v),
        })
        .unwrap();
    }
    m.apply(C::SetAutomationPointCurve {
        target,
        index: 1,
        curve: Curve::Smooth,
    })
    .unwrap();
    let curved = m.project().clone();
    let pts = |m: &ProjectManager| yamaar_model::fx::lane_full(m.project(), target).unwrap();
    assert_eq!(pts(&m)[1].curve, Some(Curve::Smooth));
    // a moved point keeps its curve shape and the other points are untouched
    m.apply(C::MoveAutomationPoint {
        target,
        index: 1,
        beat: 5.0,
        value: 0.9,
    })
    .unwrap();
    let moved = pts(&m);
    assert_eq!(
        (moved[1].beat, moved[1].value, moved[1].curve),
        (5.0, 0.9, Some(Curve::Smooth))
    );
    assert_eq!((moved[0].beat, moved[2].beat), (0.0, 8.0));
    // refusals change nothing: a second point at a beat, a move across a neighbour, a bad value, no such point
    let snap = m.project().clone();
    for bad in [
        C::AddAutomationPoint {
            target,
            point: pt(5.0, 0.1),
        },
        C::MoveAutomationPoint {
            target,
            index: 1,
            beat: 9.0,
            value: 0.5,
        },
        C::MoveAutomationPoint {
            target,
            index: 1,
            beat: 5.0,
            value: 1.5,
        },
        C::DeleteAutomationPoint { target, index: 7 },
        C::SetAutomationPointCurve {
            target,
            index: 7,
            curve: Curve::Hold,
        },
        C::AddAutomationPoint {
            target: AutoTarget::Volume(TrackId::new(9999).into()),
            point: pt(1.0, 0.5),
        },
    ] {
        assert!(m.apply(bad).is_err());
        assert_eq!(m.project(), &snap);
    }
    m.apply(C::DeleteAutomationPoint { target, index: 0 })
        .unwrap();
    assert_eq!(pts(&m).len(), 2);
    assert!(m.undo()); // delete
    assert_eq!(m.project(), &snap);
    assert!(m.undo()); // move
    assert_eq!(m.project(), &curved);
    for _ in 0..4 {
        assert!(m.undo());
    }
    assert_eq!(
        m.project(),
        &start,
        "every point edit was one exact undo step"
    );
}

#[test]
fn transport_and_track_setting_commands_validate_and_undo_exactly() {
    let mut p = project();
    p.tracks.push(Track::new(40, "Keys", TrackKind::Midi));
    let mut m = ProjectManager::new(p);
    let start = m.project().clone();
    let keys = TrackId::new(40);
    let a = TrackId::new(1);
    let master = TrackId::new(100);
    // refusals leave the project untouched and add no step
    for bad in [
        C::SetTempo { bpm: 19.9 },
        C::SetTempo { bpm: 300.1 },
        C::SetTempo { bpm: f64::NAN },
        C::SetCountIn { bars: 3 },
        C::SetCountIn { bars: -1 },
        C::RenameTrack {
            track: a,
            name: "  ".into(),
        },
        C::RenameTrack {
            track: master,
            name: "X".into(),
        },
        C::SetTrackColour {
            track: master,
            colour: 1,
        },
        // MIDI routing on an audio track, audio input on a MIDI track
        C::SetTrackMidiRouting {
            track: a,
            channel: 1,
            input: "all".into(),
            input_channel: 0,
            output: String::new(),
            monitor: false,
        },
        C::SetTrackAudioInput {
            track: keys,
            channel: 1,
            stereo: false,
            monitor: false,
        },
        C::RenameTrack {
            track: TrackId::new(77),
            name: "Z".into(),
        },
    ] {
        assert!(m.apply(bad.clone()).is_err(), "{bad:?}");
    }
    assert_eq!(m.project(), &start);
    assert!(!m.can_undo());
    let good = [
        C::SetTempo { bpm: 133.456 },
        C::SetMetronome { on: true },
        C::SetCountIn { bars: 2 },
        C::SetMidiReplace { on: true },
        C::SetTrackMidiRouting {
            track: keys,
            channel: 5,
            input: "dev-1".into(),
            input_channel: 3,
            output: "out-2".into(),
            monitor: true,
        },
        C::SetTrackAudioInput {
            track: a,
            channel: 2,
            stereo: true,
            monitor: true,
        },
        C::RenameTrack {
            track: a,
            name: "Lead".into(),
        },
        C::SetTrackColour {
            track: a,
            colour: 0xFF11_2233,
        },
    ];
    let mut states = vec![m.project().clone()];
    for c in good {
        m.apply(c).unwrap();
        states.push(m.project().clone());
    }
    let p = m.project();
    assert_eq!(p.settings.bpm, 133.46);
    assert!(p.settings.metronome_on && p.settings.midi_replace);
    assert_eq!(p.settings.count_in_bars, 2);
    let k = p.track(40).unwrap();
    assert_eq!(
        (
            k.midi_channel,
            k.midi_input.as_str(),
            k.midi_input_channel,
            k.midi_output.as_str(),
            k.monitor_input
        ),
        (5, "dev-1", 3, "out-2", true)
    );
    let t = p.track(1).unwrap();
    assert_eq!(
        (t.input_channel, t.input_stereo, t.monitor_input),
        (2, true, true)
    );
    assert_eq!((t.name.as_str(), t.colour), ("Lead", 0xFF11_2233));
    // every command was exactly one step: undo walks back through each earlier state, redo forward again
    for want in states.iter().rev().skip(1) {
        assert!(m.undo());
        assert_eq!(m.project(), want);
    }
    assert_eq!(m.project(), &start);
    for want in states.iter().skip(1) {
        assert!(m.redo());
        assert_eq!(m.project(), want);
    }
}

#[test]
fn clearing_lane_mute_solo_touches_only_those_flags_and_is_one_undo_step() {
    let mut p = Project::new("x", "X");
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    for lane in 1..=2 {
        let mut c = Clip::new_audio(lane, -1, "", 0.0, 2.0);
        c.beat_lab_lane = lane;
        p.clips.push(c);
    }
    let mut m = ProjectManager::new(p);
    assert!(m.apply(C::ClearLaneMuteSolo).is_err(), "nothing to clear");
    let mut p = m.project().clone();
    for (lane, mute, solo) in [(1, true, false), (2, false, true)] {
        yamaar_model::lanes::edit_header(&mut p, lane, |h| {
            h.name = Some(format!("L{lane}"));
            h.mute = mute;
            h.solo = solo;
        });
    }
    let mut m = ProjectManager::new(p);
    let before = m.project().clone();
    m.apply(C::ClearLaneMuteSolo).unwrap();
    let mut expected = before.clone();
    for h in &mut expected.beat_lab_lanes {
        h.mute = false;
        h.solo = false;
    }
    assert_eq!(*m.project(), expected);
    assert!(m.undo());
    assert_eq!(*m.project(), before);
    assert!(m.redo());
    assert_eq!(*m.project(), expected);
}
