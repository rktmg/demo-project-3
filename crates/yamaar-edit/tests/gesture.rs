//! Campaign 8 / ADR-0012: the view PROPOSES a project, the manager derives typed, validated commands from the difference and
//! applies them to its own project. Every gesture of the Studio / Beat Lab ends up as one of these commands.

use yamaar_core::Obj;
use yamaar_edit::manager::{derive::derive, CommandError, ProjectCommand as C, ProjectManager};
use yamaar_model::{Asset, Clip, ClipKind, Note, Project, Track, TrackKind};

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        storage: "project".into(),
        path: format!("{id}.wav"),
        relative_path: format!("{id}.wav"),
        sample_rate: 48000.0,
        duration_seconds: 2.0,
        channels: 2,
        raw: Obj::new(),
    }
}

fn note(id: i64, pitch: i64, start: f64) -> Note {
    Note {
        id,
        pitch,
        velocity: 90.0,
        start,
        length: 0.5,
        raw: Obj::new(),
    }
}

fn base() -> Project {
    let mut p = Project::new("g", "G");
    p.assets.push(asset("a1"));
    p.tracks.push(Track::new(1, "Audio 1", TrackKind::Audio));
    p.tracks.push(Track::new(2, "Keys", TrackKind::Midi));
    p.tracks.push(Track::new(3, "Bass", TrackKind::Audio));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p.clips.push(Clip::new_audio(10, 1, "a1", 0.0, 4.0));
    let mut m = Clip::new_audio(11, 2, "", 4.0, 4.0);
    m.kind = ClipKind::Midi;
    m.notes = vec![note(1, 60, 0.0), note(2, 64, 1.0)].into();
    p.clips.push(m);
    p
}

/// What the view does: edits a copy of the project it showed; the manager records ONE step for the gesture.
fn gesture(m: &mut ProjectManager, f: impl FnOnce(&mut Project)) -> Result<Vec<C>, CommandError> {
    let base = m.project().clone();
    let mut proposal = base.clone();
    f(&mut proposal);
    let pre = m.project().clone();
    let cmds = m.propose(&base, &proposal)?;
    assert!(m.record_step(pre) || cmds.is_empty());
    Ok(cmds)
}

fn exact_undo_redo(m: &mut ProjectManager, before: &Project, after: &Project) {
    assert!(m.undo());
    assert_eq!(m.project(), before, "undo restores the exact project");
    assert!(m.redo());
    assert_eq!(m.project(), after, "redo restores the exact result");
}

#[test]
fn moving_and_resizing_a_clip_is_one_set_clips_and_one_exact_undo_step() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    let cmds = gesture(&mut m, |p| {
        p.clips[0].start = 8.0;
        p.clips[0].length = 2.0;
    })
    .unwrap();
    assert!(matches!(cmds.as_slice(), [C::SetClips { .. }]), "{cmds:?}");
    assert_eq!(m.depth(), 1);
    let after = m.project().clone();
    assert_eq!(after.clips[0].start, 8.0);
    exact_undo_redo(&mut m, &before, &after);
}

#[test]
fn piano_roll_note_gestures_are_set_clip_midi() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    // create, move, resize, change velocity, delete: five gestures, five steps
    let steps: Vec<Box<dyn FnOnce(&mut Project)>> = vec![
        Box::new(|p| p.clips[1].notes.push(note(3, 67, 2.0))),
        Box::new(|p| p.clips[1].notes[0].start = 0.25),
        Box::new(|p| p.clips[1].notes[1].length = 1.5),
        Box::new(|p| p.clips[1].notes[0].velocity = 30.0),
        Box::new(|p| {
            p.clips[1].notes.remove(1);
        }),
    ];
    for f in steps {
        let c = gesture(&mut m, f).unwrap();
        assert!(
            matches!(c.as_slice(), [C::SetClipMidi { clip: 11, .. }]),
            "{c:?}"
        );
    }
    assert_eq!(m.depth(), 5);
    let after = m.project().clone();
    for _ in 0..5 {
        assert!(m.undo());
    }
    assert_eq!(m.project(), &before);
    for _ in 0..5 {
        assert!(m.redo());
    }
    assert_eq!(m.project(), &after);
}

#[test]
fn notes_outside_the_midi_range_are_refused_and_change_nothing() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    for bad in [
        note(9, 200, 0.0),
        note(9, -1, 0.0),
        Note {
            velocity: 128.0,
            ..note(9, 60, 0.0)
        },
        Note {
            velocity: f64::NAN,
            ..note(9, 60, 0.0)
        },
        Note {
            start: -1.0,
            ..note(9, 60, 0.0)
        },
        Note {
            length: 0.0,
            ..note(9, 60, 0.0)
        },
        Note {
            length: f64::INFINITY,
            ..note(9, 60, 0.0)
        },
    ] {
        let r = gesture(&mut m, |p| p.clips[1].notes.push(bad));
        assert!(matches!(r, Err(CommandError::Refused(_))), "{r:?}");
        assert_eq!(m.project(), &before);
        assert_eq!(m.depth(), 0);
    }
}

#[test]
fn clip_commands_are_validated() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    // a clip that is not new, a clip without length, NaN, a track that does not exist
    let dup = Clip::new_audio(10, 1, "a1", 1.0, 1.0);
    assert!(m.apply(C::AddClips { clips: vec![dup] }).is_err());
    for c in [
        Clip::new_audio(20, 1, "a1", 0.0, 0.0),
        Clip::new_audio(20, 1, "a1", f64::NAN, 1.0),
        Clip::new_audio(20, 1, "a1", -1.0, 1.0),
        Clip::new_audio(20, 77, "a1", 0.0, 1.0),
    ] {
        assert!(m.apply(C::AddClips { clips: vec![c] }).is_err());
    }
    assert!(matches!(
        m.apply(C::RemoveClips {
            clips: vec![10, 999]
        }),
        Err(CommandError::NoSuchClip(999))
    ));
    assert_eq!(m.project(), &before, "all or nothing");
    // an Unassigned clip (ADR-0004) is legal
    m.apply(C::AddClips {
        clips: vec![Clip::new_audio(21, -1, "a1", 0.0, 1.0)],
    })
    .unwrap();
}

#[test]
fn a_clip_may_not_lose_its_asset_and_the_last_clip_may_take_it_along() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    // removing the asset while a clip plays it: refused
    let r = gesture(&mut m, |p| p.assets.clear());
    assert!(matches!(r, Err(CommandError::Refused(_))), "{r:?}");
    assert_eq!(m.project(), &before);
    // removing the clip and its asset together: one step; undo brings back clip AND asset exactly
    gesture(&mut m, |p| {
        p.clips.remove(0);
        p.assets.clear();
    })
    .unwrap();
    assert!(m.project().assets.is_empty() && m.project().clips.len() == 1);
    assert!(m.undo());
    assert_eq!(m.project(), &before, "the asset is not lost");
}

#[test]
fn a_new_clip_with_a_new_asset_is_one_step() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    let c = gesture(&mut m, |p| {
        p.assets.push(asset("a2"));
        p.clips.push(Clip::new_audio(30, 3, "a2", 0.0, 2.0));
    })
    .unwrap();
    assert!(c.iter().any(|x| matches!(x, C::AddClips { .. })));
    assert!(c.iter().any(|x| matches!(x, C::SetAssets { .. })));
    assert_eq!(m.depth(), 1);
    let after = m.project().clone();
    exact_undo_redo(&mut m, &before, &after);
}

#[test]
fn duplicate_and_reorder_a_track_keep_clips_and_are_one_step_each() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    // Duplicate track "Audio 1" with its clip
    let c = gesture(&mut m, |p| {
        let mut t = p.tracks[0].clone();
        t.id = 4;
        t.name = "Audio 1 copy".into();
        p.tracks.insert(1, t);
        let mut cl = p.clips[0].clone();
        cl.id = 12;
        cl.track_id = 4;
        p.clips.push(cl);
    })
    .unwrap();
    assert!(c.iter().any(|x| matches!(x, C::AddTrack { .. })), "{c:?}");
    assert_eq!(m.project().tracks.len(), 5);
    assert_eq!(m.project().tracks[1].id, 4, "placed where the view put it");
    let dup = m.project().clone();
    // Move the copy down: the order is one command
    let c = gesture(&mut m, |p| p.tracks.swap(1, 2)).unwrap();
    assert!(matches!(c.as_slice(), [C::SetTrackOrder { .. }]), "{c:?}");
    assert_eq!(m.project().tracks[1].id, 2);
    assert_eq!(m.project().tracks.last().unwrap().kind, TrackKind::Master);
    assert!(m.undo());
    assert_eq!(m.project(), &dup);
    assert!(m.undo());
    assert_eq!(m.project(), &before);
}

#[test]
fn track_presentation_properties_are_set_tracks() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    let c = gesture(&mut m, |p| {
        p.tracks[0].height = 140.0;
        p.tracks[0].minimized = true;
        p.tracks[1].icon = "piano".into();
    })
    .unwrap();
    assert!(
        matches!(c.as_slice(), [C::SetTracks { tracks }] if tracks.len() == 2),
        "{c:?}"
    );
    assert!(m.undo());
    assert_eq!(m.project(), &before);
}

#[test]
fn track_commands_refuse_what_would_damage_the_project() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    let mut kind_change = before.tracks[0].clone();
    kind_change.kind = TrackKind::Midi;
    assert!(m
        .apply(C::SetTracks {
            tracks: vec![kind_change]
        })
        .is_err());
    assert!(
        m.apply(C::RemoveTracks { tracks: vec![100] }).is_err(),
        "the Master stays"
    );
    assert!(m.apply(C::RemoveTracks { tracks: vec![999] }).is_err());
    assert!(
        m.apply(C::SetTrackOrder { order: vec![1, 2] }).is_err(),
        "must list every track"
    );
    assert!(m
        .apply(C::SetTrackOrder {
            order: vec![1, 2, 3, 3]
        })
        .is_err());
    let mut second_master = Track::new(5, "M2", TrackKind::Master);
    second_master.id = 5;
    assert!(m
        .apply(C::AddTrack {
            index: 0,
            track: Box::new(second_master)
        })
        .is_err());
    assert!(m
        .apply(C::SetAssets {
            assets: vec![asset("x"), asset("x")]
        })
        .is_err());
    assert_eq!(m.project(), &before);
    assert_eq!(m.depth(), 0);
}

#[test]
fn removing_a_track_with_its_clips_and_undoing_it_restores_everything() {
    let mut m = ProjectManager::new(base());
    let before = m.project().clone();
    gesture(&mut m, |p| {
        p.tracks.retain(|t| t.id != 2);
        p.clips.retain(|c| c.track_id != 2);
    })
    .unwrap();
    assert!(m.project().track(2).is_none());
    assert!(m.undo());
    assert_eq!(m.project(), &before);
}

#[test]
fn settings_changes_are_validated() {
    let mut m = ProjectManager::new(base());
    let r = gesture(&mut m, |p| p.settings.bpm = 900.0);
    assert!(matches!(r, Err(CommandError::Refused(_))), "{r:?}");
    assert_eq!(m.project().settings.bpm, 120.0);
    gesture(&mut m, |p| {
        p.settings.loop_on = true;
        p.settings.loop_end = 32.0;
    })
    .unwrap();
    assert!(m.project().settings.loop_on);
}

#[test]
fn a_view_that_is_behind_cannot_write_its_old_values_back() {
    let mut m = ProjectManager::new(base());
    // the view shows `stale`; meanwhile a typed command changed track 3's fader
    let stale = m.project().clone();
    m.apply(C::Track(yamaar_edit::Command::SetVolume {
        track: 3,
        value: 0.25,
    }))
    .unwrap();
    let mut proposal = stale.clone();
    proposal.clips[0].start = 2.0; // the view's only change
    let pre = m.project().clone();
    m.propose(&stale, &proposal).unwrap();
    m.record_step(pre);
    assert_eq!(
        m.project().track(3).unwrap().volume,
        0.25,
        "the newer fader value stays"
    );
    assert_eq!(m.project().clips[0].start, 2.0);
}

#[test]
fn a_proposal_that_cannot_be_applied_leaves_everything_untouched() {
    let mut m = ProjectManager::new(base());
    let stale = m.project().clone();
    m.apply(C::DeleteClip {
        clip: yamaar_model::ids::ClipId::new(10),
    })
    .unwrap();
    let after = m.project().clone();
    let revision = m.revision();
    let mut proposal = stale.clone();
    proposal.clips[0].start = 3.0; // the clip the view moves is already gone
    let r = m.propose(&stale, &proposal);
    assert!(r.is_err());
    assert_eq!(m.project(), &after);
    assert_eq!(m.revision(), revision);
}

#[test]
fn unknown_fields_and_raw_keys_survive_a_gesture() {
    let mut p = base();
    p.raw.set("futureKey", yamaar_core::Value::Num(7.0));
    p.tracks[0]
        .raw
        .set("futureTrackKey", yamaar_core::Value::Bool(true));
    let mut m = ProjectManager::new(p);
    gesture(&mut m, |p| {
        p.tracks[0].height = 99.0;
        p.raw.set("another", yamaar_core::Value::Str("x".into()));
    })
    .unwrap();
    assert!(m.project().raw.get("futureKey").is_some());
    assert!(m.project().raw.get("another").is_some());
    assert!(m.project().tracks[0].raw.get("futureTrackKey").is_some());
}

/// Deterministic pseudo-random mutations of every kind: the derivation must either reproduce the proposal exactly or refuse it;
/// it may never drop a change, and the history must undo it exactly.
#[test]
fn random_proposals_are_reproduced_exactly_or_refused_and_always_undo() {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let mut ok = 0;
    let mut refused = 0;
    for round in 0..600 {
        let m = ProjectManager::new(base());
        let before = m.project().clone();
        let mut proposal = before.clone();
        for _ in 0..(1 + next() % 4) {
            match next() % 14 {
                0 => {
                    let n = proposal.clips.len();
                    let i = (next() % n as u64) as usize;
                    proposal.clips[i].start = (next() % 40) as f64 - 2.0;
                }
                1 => {
                    let n = proposal.clips.len();
                    let i = (next() % n as u64) as usize;
                    proposal.clips[i].length = (next() % 9) as f64 - 1.0;
                }
                2 => proposal.clips.push(Clip::new_audio(
                    100 + round,
                    [1, 3, -1, 55][(next() % 4) as usize],
                    "a1",
                    (next() % 30) as f64,
                    1.0,
                )),
                3 => {
                    if proposal.clips.len() > 1 {
                        let i = (next() % proposal.clips.len() as u64) as usize;
                        proposal.clips.remove(i);
                    }
                }
                4 => {
                    let (p, s2, l) = ((next() % 160) as i64 - 10, (next() % 8) as f64, 50 + round);
                    if let Some(c) = proposal.clips.iter_mut().find(|c| c.kind == ClipKind::Midi) {
                        c.notes.push(note(l, p, s2));
                    }
                }
                5 => {
                    let n = proposal.tracks.len() - 1;
                    let (a, b) = ((next() % n as u64) as usize, (next() % n as u64) as usize);
                    proposal.tracks.swap(a, b);
                }
                6 => {
                    let n = proposal.tracks.len() as u64;
                    proposal.tracks[(next() % n) as usize].height = (next() % 200) as f64;
                }
                7 => {
                    let mut t = Track::new(200 + round, "New", TrackKind::Audio);
                    t.height = 70.0;
                    let at = (next() % 4) as usize;
                    proposal.tracks.insert(at, t);
                }
                8 if proposal.tracks.len() <= 2 => {}
                8 => {
                    let i = (next() % (proposal.tracks.len() as u64 - 1)) as usize;
                    let id = proposal.tracks[i].id;
                    proposal.tracks.remove(i);
                    if next() % 2 == 0 {
                        proposal.clips.retain(|c| c.track_id != id);
                    }
                }
                9 => proposal.settings.bpm = [60.0, 500.0, 90.5, f64::NAN][(next() % 4) as usize],
                10 => proposal.assets.push(asset(&format!("n{round}"))),
                11 => proposal.clips.reverse(),
                12 => proposal.name = format!("renamed {round}"),
                _ => proposal.raw.set("k", yamaar_core::Value::Num(round as f64)),
            }
        }
        match derive(&before, &proposal) {
            Ok(cmds) => {
                let mut stepper = ProjectManager::new(before.clone());
                let pre = stepper.project().clone();
                let r = stepper.propose(&before, &proposal);
                match r {
                    Ok(applied) => {
                        assert_eq!(applied, cmds);
                        assert_eq!(
                            stepper.project(),
                            &proposal,
                            "round {round}: nothing dropped"
                        );
                        stepper.record_step(pre);
                        if proposal != before {
                            assert!(stepper.undo());
                            assert_eq!(stepper.project(), &before, "round {round}: exact undo");
                        }
                        ok += 1;
                    }
                    Err(_) => {
                        assert_eq!(
                            stepper.project(),
                            &before,
                            "round {round}: refused = untouched"
                        );
                        refused += 1;
                    }
                }
            }
            Err(_) => refused += 1,
        }
    }
    assert!(ok > 100 && refused > 50, "ok {ok}, refused {refused}");
}

/// The track that goes is still in the list when the new one is added: the new one must nevertheless end up where the view
/// put it (an optimised build does not check the commands against the proposal, and put it elsewhere).
#[test]
fn a_track_added_and_another_removed_in_one_change_keep_the_order() {
    let new = || Track::new(20, "New", TrackKind::Audio);
    for gone in 0..3 {
        for at in 0..=3 {
            let mut m = ProjectManager::new(base());
            let before = m.project().clone();
            gesture(&mut m, |p| {
                let id = p.tracks.remove(gone).id;
                p.clips.retain(|c| c.track_id != id);
                p.tracks.insert(at, new());
            })
            .unwrap_or_else(|e| panic!("gone {gone}, at {at}: {e:?}"));
            let mut want: Vec<i64> = before.tracks.iter().map(|t| t.id).collect();
            want.remove(gone);
            want.insert(at, 20);
            let got: Vec<i64> = m.project().tracks.iter().map(|t| t.id).collect();
            assert_eq!(got, want, "gone {gone}, at {at}");
            let after = m.project().clone();
            exact_undo_redo(&mut m, &before, &after);
        }
    }
}
