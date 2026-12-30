//! There is one copy of the project's data (ADR-0029): what the interface keeps of the project it shows is the ProjectManager's own
//! memory, in Studio Mode and in Beat Lab, after view edits, typed commands, undo and redo. And a view that is a step behind never
//! writes its old values back. Through the real shell.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_edit::Command;
use yamaar_model::ids::TrackId;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-one-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("one", "One");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Keys", TrackKind::Midi),
        Track::new(2, "Bass", TrackKind::Midi),
        Track::new(9, "Master", TrackKind::Master),
    ];
    for i in 0..6 {
        let mut c = Clip::new_audio(10 + i, 1 + i % 2, "", i as f64 * 4.0, 4.0);
        c.kind = ClipKind::Midi;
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
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn shares(sh: &mut StudioShell, when: &str) {
    sh.pump(Some(Duration::ZERO));
    assert!(sh.app.view_shares_the_project(), "{when}: a copy was made");
}

#[test]
fn the_interface_holds_no_copy_of_the_project() {
    let mut sh = shell("copy");
    shares(&mut sh, "opened");
    for all_inserts in [false, true] {
        if all_inserts {
            sh.app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        }
        shares(&mut sh, "view changed");
        let first = sh.project().unwrap().clone();
        // a view edit: the selected clip is duplicated
        for (k, c) in sh.app.studio.clips.iter_mut().enumerate() {
            c.selected = k == 2;
        }
        assert!(sh.app.key(AppKey::Duplicate));
        shares(&mut sh, "view edit");
        assert_eq!(sh.project().unwrap().clips.len(), first.clips.len() + 1);
        // a typed command
        sh.app
            .apply_command(C::RenameTrack {
                track: TrackId::new(1),
                name: format!("Piano {all_inserts}"),
            })
            .unwrap();
        shares(&mut sh, "typed command");
        let last = sh.project().unwrap().clone();
        assert!(sh.app.undo() && sh.app.undo());
        shares(&mut sh, "undo");
        assert_eq!(*sh.project().unwrap(), first);
        assert!(sh.app.redo() && sh.app.redo());
        shares(&mut sh, "redo");
        assert_eq!(*sh.project().unwrap(), last);
        // the untouched notes are the same memory in every one of these projects
        let notes = |p: &Project| p.clips[0].notes.as_ptr();
        assert_eq!(notes(&first), notes(sh.project().unwrap()));
    }
}

/// The manager's project moves on without the view (a MIDI controller, an engine thread's result applied by the host): the next frame
/// of the view keeps what it changed itself and must not take the other change back.
#[test]
fn a_view_that_is_a_step_behind_does_not_write_its_old_values_back() {
    let mut sh = shell("stale");
    let m = sh.app.manager.as_mut().unwrap();
    m.apply(C::Track(Command::SetVolume {
        track: 2,
        value: 0.25,
    }))
    .unwrap();
    m.apply(C::RemoveClips { clips: vec![11] }).unwrap();
    // the view still shows the old project, and changes something else
    assert!(sh.app.studio.clips.iter().any(|c| c.id == 11));
    let row = sh.app.studio.tracks.iter().position(|t| t.id == 1).unwrap();
    sh.app.studio.tracks[row].header.mute = true;
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap();
    assert_eq!(p.track(2).unwrap().volume, 0.25);
    assert!(p.clips.iter().all(|c| c.id != 11), "the clip stays deleted");
    assert!(
        p.track(1).unwrap().mute,
        "and the view's own change is there"
    );
}
