//! `apply_continuation`: the later frames of a gesture whose step is already recorded. They stay part of that step when
//! it can take them back; everything else behaves as `apply_derived` does. A second manager, which applies the same
//! frames with `apply_derived` alone, is the reference for what undo and redo must show.

use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_model::{Clip, Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("c", "C");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    for id in 1..=4 {
        p.clips.push(Clip::new_audio(id, 1, "", id as f64, 1.0));
    }
    p
}

fn moved(m: &ProjectManager, id: i64, by: f64) -> C {
    let mut c = m
        .project()
        .clips
        .iter()
        .find(|c| c.id == id)
        .unwrap()
        .clone();
    c.start += by;
    C::SetClips { clips: vec![c] }
}

fn state(m: &ProjectManager) -> Project {
    m.project().clone()
}

fn frame(m: &mut ProjectManager, c: C) {
    let view = m.project().clone();
    m.apply_derived(vec![c], &view).unwrap();
}

fn next(m: &mut ProjectManager, c: C) {
    let view = m.project().clone();
    m.apply_continuation(vec![c], &view).unwrap();
}

/// A manager with an earlier step (clip 4 moved) and a gesture's first frame recorded (clip 1 moved).
fn started() -> ProjectManager {
    let mut m = ProjectManager::new(project());
    for id in [4, 1] {
        m.begin_step();
        let c = moved(&m, id, 0.5);
        frame(&mut m, c);
        assert!(m.end_step());
    }
    assert_eq!(m.history_form(), (0, 0));
    m
}

/// Undoes everything and redoes everything, comparing with the states it must pass through.
fn walk(m: &mut ProjectManager, states: &[Project]) {
    for want in states.iter().rev().skip(1) {
        assert!(m.undo());
        assert!(m.project() == want, "undo");
    }
    assert!(!m.undo());
    for want in &states[1..] {
        assert!(m.redo());
        assert!(m.project() == want, "redo");
    }
}

/// The states of `started`, with the gesture's step ending as `m` is now.
fn states(m: &ProjectManager) -> Vec<Project> {
    let mut earlier = started();
    assert!(earlier.undo());
    let one = state(&earlier);
    assert!(earlier.undo());
    vec![state(&earlier), one, state(m)]
}

#[test]
fn later_frames_of_the_clips_the_step_holds_stay_in_that_step() {
    let mut m = started();
    for _ in 0..5 {
        let c = moved(&m, 1, 0.25);
        next(&mut m, c);
        assert_eq!((m.history_form(), m.depth()), ((0, 0), 2));
    }
    let all = states(&m);
    walk(&mut m, &all);
    assert_eq!(m.history_form(), (0, 0));
    assert!(
        m.take_pending().is_empty(),
        "nothing waits for the next step"
    );
}

#[test]
fn a_clip_the_step_added_can_keep_changing() {
    let mut m = ProjectManager::new(project());
    let before = state(&m);
    m.begin_step();
    frame(
        &mut m,
        C::AddClips {
            clips: vec![Clip::new_audio(9, 1, "", 8.0, 1.0)],
        },
    );
    assert!(m.end_step());
    for _ in 0..3 {
        let c = moved(&m, 9, 1.0);
        next(&mut m, c);
    }
    assert_eq!(m.history_form(), (0, 0));
    let after = state(&m);
    assert!(m.undo() && state(&m) == before);
    assert!(m.redo() && state(&m) == after);
}

/// Runs `later` as a continuation and checks that it was treated as an untracked change (the history is converted), with
/// the same undo and redo results as `apply_derived` gives.
fn falls_back(what: &str, later: impl Fn(&ProjectManager) -> C) {
    let (mut m, mut reference) = (started(), started());
    let c = later(&m);
    next(&mut m, c.clone());
    frame(&mut reference, c);
    assert_eq!(m.history_form().1, 1, "{what}: converted");
    assert_eq!(m.history_form(), reference.history_form(), "{what}");
    loop {
        assert_eq!(state(&m), state(&reference), "{what}: undo");
        let (a, b) = (m.undo(), reference.undo());
        assert_eq!(a, b, "{what}");
        if !a {
            break;
        }
    }
    while reference.redo() {
        assert!(m.redo(), "{what}");
        assert_eq!(state(&m), state(&reference), "{what}: redo");
    }
}

#[test]
fn anything_the_step_cannot_take_back_is_still_untracked() {
    falls_back("another clip", |m| moved(m, 2, 0.25));
    falls_back("another clip with it", |m| {
        let (C::SetClips { clips: mut a }, C::SetClips { clips: b }) =
            (moved(m, 1, 0.25), moved(m, 2, 0.25))
        else {
            unreachable!()
        };
        a.extend(b);
        C::SetClips { clips: a }
    });
    falls_back("an added clip", |_| C::AddClips {
        clips: vec![Clip::new_audio(9, 1, "", 8.0, 1.0)],
    });
    falls_back("a removed clip", |_| C::RemoveClips { clips: vec![1] });
    falls_back("a new order", |_| C::SetClipOrder {
        order: vec![2, 1, 3, 4],
    });
}

#[test]
fn after_an_undo_the_gesture_is_over() {
    let (mut m, mut reference) = (started(), started());
    assert!(m.undo() && reference.undo());
    let c = moved(&m, 1, 0.25);
    next(&mut m, c.clone());
    frame(&mut reference, c);
    assert_eq!(m.history_form(), reference.history_form());
    assert_eq!(m.history_form().1, 1);
    assert_eq!(state(&m), state(&reference));
}

#[test]
fn a_project_saved_during_the_gesture_is_unsaved_after_it_moves_on() {
    let mut m = started();
    m.mark_saved();
    assert!(!m.is_modified());
    let c = moved(&m, 1, 0.25);
    next(&mut m, c);
    assert!(m.is_modified());
    // neither end of the step is the saved state any more
    assert!(m.undo() && m.is_modified());
    assert!(m.redo() && m.is_modified());
}

#[test]
fn a_state_saved_before_the_gesture_is_reached_by_undoing_it() {
    let mut m = ProjectManager::new(project());
    m.mark_saved();
    m.begin_step();
    let c = moved(&m, 1, 0.5);
    frame(&mut m, c);
    assert!(m.end_step());
    let c = moved(&m, 1, 0.5);
    next(&mut m, c);
    assert!(m.is_modified());
    assert!(m.undo() && !m.is_modified());
}

#[test]
fn a_refused_frame_changes_nothing() {
    let mut m = started();
    let before = state(&m);
    let revision = m.revision();
    let view = m.project().clone();
    let bad = moved(&m, 1, -100.0);
    assert!(m.apply_continuation(vec![bad], &view).is_err());
    assert_eq!((state(&m), m.revision(), m.depth()), (before, revision, 2));
    assert_eq!(m.history_form(), (0, 0));
}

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

/// Mostly the clips the gesture's first frame changed moving further, as a drag does; sometimes anything else.
fn later(r: &mut Rng, m: &ProjectManager, first: &C) -> C {
    let ids: Vec<i64> = match first {
        C::SetClips { clips } | C::AddClips { clips } => clips.iter().map(|c| c.id).collect(),
        _ => Vec::new(),
    };
    let clips: Vec<Clip> = m
        .project()
        .clips
        .iter()
        .filter(|c| ids.contains(&c.id))
        .map(|c| {
            let mut c = c.clone();
            c.start += 0.25;
            c
        })
        .collect();
    if clips.is_empty() || r.below(8) == 0 {
        change(r, m)
    } else {
        C::SetClips { clips }
    }
}

/// A change of one or two clips, now and then an added or a removed one.
fn change(r: &mut Rng, m: &ProjectManager) -> C {
    let clips = &m.project().clips;
    let next_id = clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    match r.below(10) {
        0 => C::AddClips {
            clips: vec![Clip::new_audio(next_id, 1, "", 9.0, 1.0)],
        },
        1 if clips.len() > 2 => C::RemoveClips {
            clips: vec![clips[r.below(clips.len() as u64) as usize].id],
        },
        n => {
            // mostly the first two clips, so that frames often meet the clips their step holds
            let mut ids = vec![clips[r.below(2) as usize].id];
            if n == 2 {
                ids.push(clips[r.below(clips.len() as u64) as usize].id);
                ids.dedup();
            }
            C::SetClips {
                clips: ids
                    .iter()
                    .map(|id| {
                        let mut c = clips.iter().find(|c| c.id == *id).unwrap().clone();
                        c.start += 0.25 + r.below(4) as f64;
                        c
                    })
                    .collect(),
            }
        }
    }
}

#[test]
fn random_gestures_undo_and_redo_as_untracked_frames_did() {
    let (mut kept, mut converted) = (0, 0);
    for seed in 1..=400u64 {
        let r = &mut Rng(seed);
        let mut m = ProjectManager::new(project());
        let mut reference = ProjectManager::new(project());
        for _ in 0..6 {
            match r.below(8) {
                0 => assert_eq!(m.undo(), reference.undo(), "seed {seed}"),
                1 => assert_eq!(m.redo(), reference.redo(), "seed {seed}"),
                _ => {
                    m.begin_step();
                    reference.begin_step();
                    let c = change(r, &m);
                    frame(&mut m, c.clone());
                    frame(&mut reference, c.clone());
                    assert_eq!(m.end_step(), reference.end_step(), "seed {seed}");
                    for _ in 0..r.below(5) {
                        let c = later(r, &m, &c);
                        next(&mut m, c.clone());
                        frame(&mut reference, c);
                    }
                }
            }
            assert_eq!(m.project(), reference.project(), "seed {seed}");
            assert_eq!(m.depth(), reference.depth(), "seed {seed}");
        }
        if m.history_form().1 == 0 {
            kept += 1;
        } else {
            converted += 1;
        }
        while reference.undo() {
            assert!(m.undo(), "seed {seed}");
            assert_eq!(m.project(), reference.project(), "seed {seed}: undo");
        }
        assert!(!m.undo(), "seed {seed}");
        while reference.redo() {
            assert!(m.redo(), "seed {seed}");
            assert_eq!(m.project(), reference.project(), "seed {seed}: redo");
        }
    }
    assert!(
        kept > 20 && converted > 20,
        "{kept} kept, {converted} converted"
    );
}
