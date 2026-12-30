//! Phase D: the offline render built from a manager `EngineSnapshot` is sample-identical to the render of the same project
//! edited directly, for every command family the manager owns, and an undone command renders as the original did.
mod common;
use common::*;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_edit::Command;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_model::ids::{ClipId, InsertNo};
use yamaar_model::inserts::{assign_clip_insert, set_insert_settings, InsertSettings};
use yamaar_model::{Clip, Project, Track, TrackKind};

const FRAMES: usize = 4800;

fn render(p: &Project) -> Vec<f32> {
    let mut s = MemorySources::new();
    let a = sine(440.0, 0.1, FRAMES, FS);
    s.insert("a", stereo(a.clone(), a));
    let r = render_project(
        p,
        &s,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let mut v = r.audio.channels[0].clone();
    v.extend_from_slice(&r.audio.channels[1]);
    v
}

fn project() -> Project {
    let mut p = base_project();
    p.tracks.insert(0, Track::new(1, "A", TrackKind::Audio));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 1.0));
    p.clips.push(Clip::new_audio(11, -1, "a", 0.0, 1.0));
    p
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn a_snapshot_renders_like_the_directly_edited_project_and_undo_renders_the_original() {
    let half = InsertSettings {
        volume: 0.5,
        pan: -0.5,
        mute: false,
        solo: false,
    };
    let mut direct = project();
    set_insert_settings(&mut direct, 4, half).unwrap();
    assign_clip_insert(&mut direct, 11, 4).unwrap();
    direct.track_mut(1).unwrap().volume = 0.25;

    let mut m = ProjectManager::new(project());
    let original = render(&m.snapshot().project().clone());
    m.apply(C::SetInsertSettings {
        insert: InsertNo::new(4).unwrap(),
        settings: half,
    })
    .unwrap();
    m.apply(C::AssignClipInsert {
        clip: ClipId::new(11),
        insert: InsertNo::new(4).unwrap(),
    })
    .unwrap();
    m.apply(C::Track(Command::SetVolume {
        track: 1,
        value: 0.25,
    }))
    .unwrap();

    let snap = m.snapshot();
    let a = render(snap.project());
    assert_eq!(a, render(&direct), "snapshot render == direct render");
    assert!(peak(&a) > 1e-3, "the edited project is audible");
    assert_ne!(a, original, "the edits changed the sound");
    // the same snapshot rendered twice (live and offline would share it) is deterministic
    assert_eq!(render(snap.project()), a);

    while m.undo() {}
    assert_eq!(render(m.snapshot().project()), original);
    // the old snapshot still renders what it did (immutability)
    assert_eq!(render(snap.project()), a);
}
