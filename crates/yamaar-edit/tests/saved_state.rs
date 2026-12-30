//! Saved-state identity of the ProjectManager: `is_modified` is false exactly when the project is the state last saved (or loaded).
//! Undo and redo move along the history; a new step after undoing past the saved state, a trimmed saved step, and a replaced
//! project all make the saved state unreachable.

use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_model::{Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("s", "S");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p
}

fn volume(m: &mut ProjectManager, value: f64) {
    m.apply(C::Track(Command::SetVolume { track: 1, value }))
        .unwrap();
}

#[test]
fn a_new_or_loaded_project_is_saved() {
    let m = ProjectManager::new(project());
    assert!(!m.is_modified());
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    m.load(project());
    assert!(!m.is_modified(), "a loaded file is the saved state");
}

#[test]
fn undoing_back_to_the_loaded_state_is_saved_and_redo_leaves_it() {
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(!m.is_modified(), "back to the loaded state");
    assert!(m.redo());
    assert!(m.is_modified(), "redo leaves the saved state");
    assert!(m.undo());
    assert!(!m.is_modified());
}

#[test]
fn a_save_at_the_current_state_makes_it_the_saved_one() {
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    m.mark_saved();
    assert!(!m.is_modified());
    assert!(m.undo());
    assert!(m.is_modified(), "undo leaves the saved state");
    assert!(m.redo());
    assert!(!m.is_modified(), "redo returns to it");
}

#[test]
fn a_new_step_after_undoing_past_the_saved_state_makes_that_state_unreachable() {
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    m.mark_saved();
    assert!(m.undo());
    volume(&mut m, 0.9);
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(
        m.is_modified(),
        "the loaded state is not the saved one once a different step was recorded"
    );
    assert!(m.redo());
    assert!(
        m.is_modified(),
        "the new step is not the saved state either"
    );
}

#[test]
fn undoing_back_to_the_saved_state_after_an_earlier_edit_with_the_same_depth_is_still_correct() {
    // saved at depth 0; an edit, undo, and a different edit land at depth 1 again: the saved state is depth 0 and stays
    // reachable, so undoing the second edit gives it back
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    assert!(m.undo());
    volume(&mut m, 0.9);
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(!m.is_modified(), "depth 0 is the loaded state again");
}

#[test]
fn trimming_the_history_keeps_the_saved_state_identity() {
    // a history of two steps: after a third step the oldest is trimmed; the saved state (after step 2) is still reached
    let mut m = ProjectManager::with_limit(project(), 2);
    volume(&mut m, 0.1);
    volume(&mut m, 0.2);
    m.mark_saved();
    volume(&mut m, 0.3);
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(
        !m.is_modified(),
        "undo gives back the saved state after trimming"
    );
}

#[test]
fn trimming_away_the_saved_state_makes_it_unreachable() {
    let mut m = ProjectManager::with_limit(project(), 2);
    volume(&mut m, 0.1);
    volume(&mut m, 0.2);
    // the loaded state is the bottom of the history; a third step trims it away
    volume(&mut m, 0.3);
    assert!(m.undo());
    assert!(m.undo());
    assert!(
        m.is_modified(),
        "the loaded state was trimmed: no undo can reach it any more"
    );
}

#[test]
fn an_edit_that_is_not_recorded_yet_is_a_change() {
    let mut m = ProjectManager::new(project());
    m.apply_in_gesture(C::Track(Command::SetVolume {
        track: 1,
        value: 0.4,
    }))
    .unwrap();
    assert!(m.is_modified(), "a gesture in progress is a change");
    let pre = project();
    assert!(m.record_step(pre));
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(!m.is_modified(), "the recorded step undoes back to saved");
}

#[test]
fn replacing_the_project_is_a_change_until_history_is_cleared_or_saved() {
    let mut m = ProjectManager::new(project());
    m.replace(project());
    assert!(m.is_modified(), "a replaced project is not the saved state");
    m.mark_saved();
    assert!(!m.is_modified());
}

#[test]
fn an_unsaved_project_stays_unsaved_through_undo_and_redo() {
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    m.mark_unsaved();
    assert!(m.is_modified());
    assert!(m.undo());
    assert!(
        m.is_modified(),
        "a project without a file is never saved by undo"
    );
    m.mark_saved();
    assert!(!m.is_modified());
}

#[test]
fn clearing_the_history_makes_the_current_state_the_baseline() {
    let mut m = ProjectManager::new(project());
    volume(&mut m, 0.2);
    m.clear_history();
    assert!(!m.is_modified());
    assert!(!m.can_undo());
}
