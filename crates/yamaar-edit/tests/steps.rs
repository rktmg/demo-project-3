//! `begin_step` / `end_step` keep only the parts of the project a gesture touches. These tests hold them to the history they
//! replace: a second manager, which never begins a step, records every gesture as a whole-project delta (`record_step`), and
//! after every operation,
//! undo and redo the two must show the same project, the same depth and the same saved state.

use yamaar_edit::manager::derive::derive_checked;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_model::fx::{AutoPoint, AutoTarget};
use yamaar_model::ids::{ClipId, TrackId};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
}

fn project(clips: i64) -> Project {
    let mut p = Project::new("h", "H");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "B", TrackKind::Audio));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    for id in ["a1", "a2"] {
        p.assets.push(Asset {
            id: id.into(),
            storage: "external".into(),
            path: format!("/x/{id}.wav"),
            relative_path: String::new(),
            sample_rate: 48_000.0,
            duration_seconds: 4.0,
            channels: 2,
            raw: Default::default(),
        });
    }
    for id in 1..=clips {
        let asset = ["a1", "a2"][(id % 2) as usize];
        p.clips
            .push(Clip::new_audio(id, 1 + id % 2, asset, id as f64, 1.0));
    }
    p
}

/// One command that is valid (or refused, which must be as harmless) for `p`.
fn command(r: &mut Rng, p: &Project) -> C {
    let clip =
        (!p.clips.is_empty()).then(|| p.clips[r.below(p.clips.len() as u64) as usize].clone());
    let track = p.tracks[0].id;
    let next_clip = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    let next_track = p.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    match (r.below(12), clip) {
        (0, Some(mut c)) => {
            c.start += 1.0;
            c.reversed = !c.reversed;
            C::SetClips { clips: vec![c] }
        }
        (1, Some(c)) => C::RemoveClips { clips: vec![c.id] },
        (2, Some(c)) => C::DeleteClip {
            clip: ClipId::new(c.id),
        },
        (3, _) => C::AddClips {
            clips: vec![Clip::new_audio(next_clip, track, "a1", 2.0, 1.0)],
        },
        (4, _) => {
            let mut order: Vec<i64> = p.clips.iter().map(|c| c.id).collect();
            if order.len() > 1 {
                let i = r.below(order.len() as u64) as usize;
                order.rotate_left(i);
            }
            C::SetClipOrder { order }
        }
        (5, _) => C::Track(Command::SetMute {
            track,
            value: r.below(2) == 0,
        }),
        (6, _) => C::SetAutomation {
            target: AutoTarget::Volume(TrackId::new(track).into()),
            points: (0..r.below(3))
                .map(|i| AutoPoint {
                    beat: i as f64,
                    value: 0.5,
                    curve: None,
                })
                .collect(),
        },
        (7, _) => C::SetTempo {
            bpm: 100.0 + r.below(3) as f64,
        },
        (8, _) => C::SetRawKeys {
            set: if r.below(2) == 0 {
                vec![("zz".into(), yamaar_core::Value::Str("v".into()))]
            } else {
                Vec::new()
            },
            remove: vec!["yy".into()],
        },
        (9, _) => C::AddTrack {
            index: 1,
            track: Box::new(Track::new(next_track, "N", TrackKind::Audio)),
        },
        (10, _) => C::RemoveTracks {
            // refused or leaves clips without a track: both must be handled alike
            tracks: vec![p.tracks[r.below(p.tracks.len() as u64) as usize].id],
        },
        _ => C::SetProjectInfo {
            version: p.version,
            id: p.id.clone(),
            name: format!("n{}", r.below(3)),
            notes: p.notes.clone(),
            modified: p.modified.clone(),
            has_arrangement: p.has_arrangement,
            warnings: p.warnings.clone(),
        },
    }
}

fn same(a: &ProjectManager, b: &ProjectManager, what: &str) {
    assert_eq!(a.project(), b.project(), "{what}");
    assert_eq!(a.project().clips, b.project().clips, "{what}");
    assert_eq!(a.depth(), b.depth(), "{what}: depth");
    assert_eq!(a.can_redo(), b.can_redo(), "{what}: redo");
    assert_eq!(a.is_modified(), b.is_modified(), "{what}: saved state");
    assert_eq!(a.last_command(), b.last_command(), "{what}: step name");
}

/// One gesture on both: `sparse` through `begin_step` / `end_step`, `whole` through a copy and `record_step`.
fn gesture(r: &mut Rng, sparse: &mut ProjectManager, whole: &mut ProjectManager, record: bool) {
    let pre = whole.project().clone();
    sparse.begin_step();
    for _ in 0..1 + r.below(4) {
        let c = command(r, whole.project());
        if r.below(2) == 0 {
            let a = sparse.apply_in_gesture(c.clone()).is_ok();
            let b = whole.apply_in_gesture(c).is_ok();
            assert_eq!(a, b);
        } else {
            // as a view's change arrives: a proposal derived into commands
            let base = whole.project().clone();
            let mut probe = ProjectManager::new(base.clone());
            if probe.apply(c).is_err() {
                continue;
            }
            let Ok(cmds) = derive_checked(&base, probe.project()) else {
                continue;
            };
            let proposal = probe.project().clone();
            let a = sparse.apply_derived(cmds.clone(), &proposal).is_ok();
            let b = whole.apply_derived(cmds, &proposal).is_ok();
            assert_eq!(a, b);
        }
    }
    if record {
        sparse.end_step();
        whole.record_step(pre);
    } else {
        sparse.drop_step();
    }
}

/// A host edit (a take, a freeze, a bounce) on both: `edit_checked` against the same proposal recorded from a whole copy.
fn host_edit(r: &mut Rng, sparse: &mut ProjectManager, whole: &mut ProjectManager) {
    let base = whole.project().clone();
    let mut probe = ProjectManager::new(base.clone());
    for _ in 0..1 + r.below(3) {
        let _ = probe.apply(command(r, probe.project()));
    }
    let proposal = probe.project().clone();
    let done = sparse.edit_checked(|p| p.clone_from(&proposal));
    // what `edit_checked` did before: derive (checked), apply, record from a whole copy
    match derive_checked(&base, &proposal).and_then(|c| whole.apply_derived(c, &proposal)) {
        Ok(cmds) => {
            let changed = !cmds.is_empty() && whole.record_step(base);
            assert_eq!(done.map(|d| d.1).ok(), Some(changed));
        }
        Err(_) => assert!(done.is_err()),
    }
    assert!(!sparse.step_open());
}

/// Random histories; `host_edits` mixes `edit_checked` into them.
fn run(seed: u64, host_edits: bool) {
    let mut r = Rng(seed);
    let mut sparse = ProjectManager::new(project(12));
    let mut whole = ProjectManager::new(project(12));
    for op in 0..300 {
        let what = format!("seed {seed} op {op}");
        match r.below(if host_edits { 17 } else { 14 }) {
            14.. => host_edit(&mut r, &mut sparse, &mut whole),
            0..=4 => gesture(&mut r, &mut sparse, &mut whole, true),
            5 | 6 => assert_eq!(sparse.undo(), whole.undo(), "{what}"),
            7 => assert_eq!(sparse.redo(), whole.redo(), "{what}"),
            8 => {
                let c = command(&mut r, whole.project());
                assert_eq!(
                    sparse.apply(c.clone()).is_ok(),
                    whole.apply(c).is_ok(),
                    "{what}"
                );
            }
            9 => {
                let n = r.below(100);
                // refused (on both) when the first clip was left without its track
                let done = [&mut sparse, &mut whole].map(|m| {
                    // the notes alone, a track alone (as captured plug-in state), tracks with clips
                    m.maintain(|p| {
                        if n % 3 != 1 {
                            p.notes = format!("m{n}");
                        }
                        if !n.is_multiple_of(3) {
                            p.tracks[0].name = format!("t{n}");
                        }
                        if n % 9 == 8 {
                            if let Some(c) = p.clips.first_mut() {
                                c.name = format!("c{n}");
                            }
                        }
                    })
                    .is_ok()
                });
                assert_eq!(done[0], done[1], "{what}");
            }
            10 => {
                sparse.mark_saved();
                whole.mark_saved();
            }
            _ => gesture(&mut r, &mut sparse, &mut whole, false),
        }
        same(&sparse, &whole, &what);
    }
    while sparse.undo() {
        assert!(whole.undo());
        same(&sparse, &whole, "unwinding");
    }
    while sparse.redo() {
        assert!(whole.redo());
        same(&sparse, &whole, "rewinding");
    }
}

#[test]
fn random_histories_match_whole_project_deltas() {
    // 6748 and 13803: unrecorded clip changes followed by long undo / redo runs
    for seed in (1..=150).chain([6748, 13803]) {
        run(seed, false);
    }
}

#[test]
fn random_histories_with_host_edits_match_whole_project_deltas() {
    for seed in 1..=150 {
        run(seed, true);
    }
}

#[test]
fn a_change_dropped_from_a_step_is_undone_as_a_whole_delta_would() {
    let mut m = ProjectManager::new(project(6));
    m.begin_step();
    m.apply_in_gesture(C::SetTempo { bpm: 150.0 }).unwrap();
    assert!(m.end_step());
    m.begin_step();
    m.apply_in_gesture(C::RenameTrack {
        track: TrackId::new(1),
        name: "Kept".into(),
    })
    .unwrap();
    m.drop_step();
    assert_eq!(m.project().tracks[0].name, "Kept");
    assert!(m.undo());
    assert_eq!(m.project(), &project(6), "the delta below takes it back");
}

#[test]
fn twenty_automation_toggles_cost_little_history_and_restore_exactly() {
    let mut p = project(5000);
    for c in &mut p.clips {
        c.raw.set("kept", yamaar_core::Value::Str("x".repeat(64)));
    }
    let start = p.clone();
    let mut m = ProjectManager::with_budget(p, 1 << 20);
    for i in 0..20 {
        m.begin_step();
        m.apply_in_gesture(C::SetAutomation {
            target: AutoTarget::Volume(TrackId::new(1).into()),
            points: if i % 2 == 0 {
                vec![AutoPoint {
                    beat: 0.0,
                    value: 0.5,
                    curve: None,
                }]
            } else {
                Vec::new()
            },
        })
        .unwrap();
        assert!(m.end_step());
    }
    assert_eq!(m.depth(), 20, "twenty steps fit a 1 MiB budget");
    while m.undo() {}
    assert_eq!(m.project(), &start);
}

#[test]
fn the_history_budget_counts_preserved_data() {
    // a whole-project delta holds the project's unmodelled data: a large value of it has to push old steps out
    let mut p = project(4);
    p.raw
        .set("big", yamaar_core::Value::Str("x".repeat(1 << 20)));
    let mut m = ProjectManager::with_budget(p, 3 << 20);
    for i in 0..6 {
        let pre = m.project().clone();
        m.apply_in_gesture(C::SetTempo {
            bpm: 130.0 + f64::from(i),
        })
        .unwrap();
        assert!(m.record_step(pre));
    }
    assert!(
        (1..6).contains(&m.depth()),
        "{} steps of 2 MiB or more in a 3 MiB budget",
        m.depth()
    );
}

/// A typed command in the middle of a gesture (a menu entry chosen while the button is still held) is a step of its own: the gesture
/// neither takes it back twice nor loses it, and the project is not copied for it.
#[test]
fn a_command_inside_an_open_step_is_a_step_of_its_own() {
    for (clips_too, finish) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut m = ProjectManager::new(project(6));
        m.apply(C::DeleteClip {
            clip: ClipId::new(6),
        })
        .unwrap();
        let first = m.project().clone();
        m.begin_step();
        // the gesture so far: view state only, or clips as well
        m.apply_in_gesture(C::SetTempo { bpm: 90.0 }).unwrap();
        if clips_too {
            let mut c = m.project().clips[1].clone();
            c.start = 33.0;
            m.apply_in_gesture(C::SetClips { clips: vec![c] }).unwrap();
        }
        let before = m.project().clone();
        // a refused command leaves the gesture as it is
        let gone = C::DeleteTrack {
            track: TrackId::new(77),
        };
        assert!(m.apply(gone).is_err() && m.step_open());
        m.apply(C::DeleteTrack {
            track: TrackId::new(1),
        })
        .unwrap();
        let after = m.project().clone();
        assert_eq!(m.depth(), 2);
        if finish {
            m.apply_in_gesture(C::SetTempo { bpm: 77.0 }).unwrap();
            let end = m.project().clone();
            assert!(m.end_step());
            assert!(m.undo());
            assert_eq!(*m.project(), after, "only what came after the command");
            assert!(m.redo());
            assert_eq!(*m.project(), end);
            assert!(m.undo());
        } else {
            m.drop_step();
        }
        assert_eq!(*m.project(), after);
        assert!(m.undo());
        assert_eq!(*m.project(), before, "clips {clips_too}, finish {finish}");
        assert!(m.redo());
        assert_eq!(*m.project(), after);
        assert!(m.undo() && m.undo());
        assert_eq!(m.project().clips.len(), first.clips.len() + 1);
        if !clips_too {
            assert_eq!(m.history_form(), (0, 0), "nothing was copied whole");
        }
    }
}
