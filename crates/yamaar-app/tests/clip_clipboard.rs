//! Playlist clip Copy / Cut / Paste through the real UI state and the real project model: the pasted clip is a new project
//! clip with its own id and its source's notes, placed at the playhead on the right track; Cut + Paste keeps the clip's
//! data; Undo removes the paste; the result survives a save / load.

use yamaar_app::project_view::{apply_ui_to_project_keeping, sample_project, studio_from_project};
use yamaar_ui::app::{AppKey, StudioApp};

fn app() -> StudioApp {
    let mut a = StudioApp::new();
    a.studio = studio_from_project(&sample_project());
    for c in &mut a.studio.clips {
        c.selected = false;
    }
    a
}

#[test]
fn copy_then_paste_makes_a_new_clip_at_the_playhead() {
    let mut p = sample_project();
    let mut a = app();
    a.studio.clips[0].selected = true;
    assert!(a.key(AppKey::Copy));
    a.studio.view.playhead_beats = 16.0;
    assert!(a.key(AppKey::Paste));
    assert_eq!(a.studio.clips.len(), 3);
    let mut removed = Vec::new();
    assert!(apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed));
    assert_eq!(p.clips.len(), 3);
    let new = p.clips.iter().max_by_key(|c| c.id).unwrap();
    let src = &p.clips[0];
    assert!((new.start - 16.0).abs() < 1e-9, "start {}", new.start);
    assert_eq!(new.track_id, src.track_id);
    assert_eq!(new.notes.len(), src.notes.len());
    assert_ne!(new.id, src.id);
    // the pasted clip is the selection; the source stays
    assert_eq!(a.studio.clips.iter().filter(|c| c.selected).count(), 1);
}

#[test]
fn pasting_twice_gives_two_independent_clips_and_undo_removes_one() {
    let mut a = app();
    a.studio.clips[1].selected = true;
    a.key(AppKey::Copy);
    a.studio.view.playhead_beats = 8.0;
    a.key(AppKey::Paste);
    a.studio.view.playhead_beats = 24.0;
    a.key(AppKey::Paste);
    assert_eq!(a.studio.clips.len(), 4);
    let ids: std::collections::HashSet<i64> = a.studio.clips.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 4, "every clip has its own id");
    assert!(a.key(AppKey::Undo));
    assert_eq!(a.studio.clips.len(), 3);
}

#[test]
fn cut_removes_the_clip_and_paste_brings_its_data_back_on_a_later_edit() {
    let mut p = sample_project();
    let mut a = app();
    let notes = p.clips[0].notes.len();
    a.studio.clips[0].selected = true;
    assert!(a.key(AppKey::Cut));
    assert_eq!(a.studio.clips.len(), 1);
    let mut removed = Vec::new();
    assert!(apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed));
    assert_eq!(p.clips.len(), 1, "the cut clip left the project");
    a.studio.view.playhead_beats = 4.0;
    assert!(a.key(AppKey::Paste));
    assert!(apply_ui_to_project_keeping(&a.studio, &mut p, &mut removed));
    assert_eq!(p.clips.len(), 2, "the pasted clip exists in the project");
    let back = p
        .clips
        .iter()
        .find(|c| (c.start - 4.0).abs() < 1e-9)
        .unwrap();
    assert_eq!(back.notes.len(), notes, "the cut clip's notes came back");
    // saved and loaded again
    let q = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert_eq!(q.clips.len(), 2);
}

#[test]
fn paste_with_an_empty_clipboard_does_nothing() {
    let mut a = app();
    assert!(!a.key(AppKey::Paste));
    assert_eq!(a.studio.clips.len(), 2);
    assert!(!a.key(AppKey::Copy), "nothing selected, nothing copied");
}

#[test]
fn paste_onto_the_selected_track_moves_the_group_there() {
    let mut a = app();
    // the sample has two MIDI tracks: copy the clip of the first, select the second track, paste
    a.studio.clips[0].selected = true;
    a.key(AppKey::Copy);
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == 1;
    }
    a.studio.view.playhead_beats = 0.0;
    a.key(AppKey::Paste);
    let pasted = a.studio.clips.iter().find(|c| c.selected).unwrap();
    assert_eq!(pasted.row, 1);
}
