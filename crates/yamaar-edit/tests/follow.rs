//! A copy of the manager's project (what a view shows, what the engine plays) is a snapshot that shares the project's memory
//! (ADR-0029): it is made without copying the clips, it equals the project exactly, runtime fields included, and no later edit, undo or
//! redo changes it. (Before ADR-0029 a view kept two full copies and patched them with `derive::follow`.)

use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_model::{Clip, Project, Track, TrackKind};

fn project(clips: i64) -> Project {
    let mut p = Project::new("f", "F");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "B", TrackKind::Audio));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    for id in 1..=clips {
        p.clips
            .push(Clip::new_audio(id, 1 + id % 2, "", id as f64, 1.0));
    }
    p
}

fn ids(p: &Project) -> Vec<i64> {
    p.clips.iter().map(|c| c.id).collect()
}

/// Every snapshot taken so far, each with what it would have been saved as then.
#[derive(Default)]
struct Snapshots(Vec<(Project, String)>);

impl Snapshots {
    /// Takes one of the project now, and holds the earlier ones to what they were.
    fn follow(&mut self, m: &ProjectManager) {
        let now = m.project().clone();
        assert!(now.shares_with(m.project()), "nothing was copied");
        assert_eq!(ids(&now), ids(m.project()));
        let text = format!("{:?}", now.to_value());
        self.0.push((now, text));
        for (snapshot, was) in &self.0 {
            assert!(format!("{:?}", snapshot.to_value()) == *was, "it changed");
        }
    }
}

#[test]
fn snapshots_follow_edits_undo_and_redo() {
    let mut m = ProjectManager::new(project(40));
    let mut copies = Snapshots::default();
    copies.follow(&m);
    let mut changed = m.project().clips[4].clone();
    changed.reversed = true;
    let edits = [
        C::Track(Command::SetMute {
            track: 1,
            value: true,
        }),
        C::SetClips {
            clips: vec![changed],
        },
        C::RemoveClips {
            clips: vec![1, 7, 8, 40],
        },
        C::AddClips {
            clips: vec![Clip::new_audio(90, 2, "", 3.0, 2.0)],
        },
        C::AddTrack {
            index: 1,
            track: Box::new(Track::new(3, "C", TrackKind::Audio)),
        },
    ];
    for edit in edits {
        m.apply(edit).unwrap();
        copies.follow(&m);
    }
    let mut order = ids(m.project());
    order.reverse();
    m.apply(C::SetClipOrder { order }).unwrap();
    copies.follow(&m);
    while m.undo() {
        copies.follow(&m);
    }
    assert_eq!(m.project(), &project(40));
    while m.redo() {
        copies.follow(&m);
    }
}

#[test]
fn a_clip_order_must_list_every_clip_once() {
    let mut m = ProjectManager::new(project(6));
    assert!(m.apply(C::SetClipOrder { order: vec![5, 2] }).is_err());
    assert_eq!(ids(m.project()), [1, 2, 3, 4, 5, 6]);
    m.apply(C::SetClipOrder {
        order: vec![5, 2, 6, 1, 4, 3],
    })
    .unwrap();
    assert_eq!(ids(m.project()), [5, 2, 6, 1, 4, 3]);
    assert!(m.undo());
    assert_eq!(ids(m.project()), [1, 2, 3, 4, 5, 6]);
}

#[test]
fn runtime_fields_follow_too() {
    let mut now = project(3);
    now.lanes_bypassed = true;
    now.beat_lab_resolved.insert(1, 4);
    let m = ProjectManager::new(now.clone());
    let copy = m.project().clone();
    assert!(copy.lanes_bypassed);
    assert_eq!(copy.beat_lab_resolved, now.beat_lab_resolved);
}

#[test]
fn writing_a_snapshot_never_reaches_the_project() {
    let m = ProjectManager::new(project(5));
    let mut copy = m.project().clone();
    copy.clips[2].start = 77.0;
    copy.clips[2]
        .raw
        .set("mine", yamaar_core::Value::Bool(true));
    copy.raw.set("mine", yamaar_core::Value::Bool(true));
    copy.tracks[0]
        .raw
        .set("mine", yamaar_core::Value::Bool(true));
    assert!(!copy.shares_with(m.project()));
    assert_eq!(m.project(), &project(5));
}

#[test]
fn a_large_project_is_followed_through_delete_and_undo() {
    let mut m = ProjectManager::new(project(5000));
    let mut copies = Snapshots::default();
    copies.follow(&m);
    m.apply(C::RemoveClips {
        clips: (1..=5000).step_by(3).collect(),
    })
    .unwrap();
    copies.follow(&m);
    assert!(m.undo());
    copies.follow(&m);
    assert_eq!(m.project(), &project(5000));
}
