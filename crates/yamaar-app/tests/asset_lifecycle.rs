//! Deleting a clip (or a track) in the editor removes the project asset only when nothing else still plays it.
use yamaar_app::project_view::{apply_ui_shown, studio_from_project};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

fn project() -> Project {
    let mut p = Project::new("a", "Assets");
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "B", TrackKind::Audio));
    for id in ["one", "two"] {
        p.assets.push(Asset {
            id: id.into(),
            path: format!("/a/{id}.wav"),
            ..Default::default()
        });
    }
    p.clips.push(Clip::new_audio(10, 1, "one", 0.0, 4.0));
    p.clips.push(Clip::new_audio(11, 2, "two", 0.0, 4.0));
    p
}

fn sync(st: &mut yamaar_ui::studio::StudioState, p: &mut Project) {
    let mut removed = Vec::new();
    let mut removed_tracks = Vec::new();
    apply_ui_shown(st, p, &mut removed, &mut removed_tracks);
}

#[test]
fn deleting_a_clip_in_the_editor_prunes_its_unused_asset_only() {
    let mut p = project();
    let mut st = studio_from_project(&p);
    st.clips.retain(|c| c.id != 11); // the user deletes the clip that plays "two"
    sync(&mut st, &mut p);
    assert_eq!(p.clips.len(), 1);
    assert!(p.asset("two").is_none(), "the unused asset stayed behind");
    assert!(
        p.asset("one").is_some(),
        "an asset still in use was removed"
    );
}

#[test]
fn an_asset_used_by_a_second_clip_survives_the_delete_of_the_first() {
    let mut p = project();
    p.clips.push(Clip::new_audio(12, 2, "one", 8.0, 4.0));
    let mut st = studio_from_project(&p);
    st.clips.retain(|c| c.id != 10);
    sync(&mut st, &mut p);
    assert!(p.asset("one").is_some());
}
