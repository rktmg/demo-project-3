//! ADR-0007 ownership through the real shell: the ProjectManager owns the project and its history, the Studio is a view of it.
//! Edits that have a typed command go through it (one atomic, undoable step each); everything else is recorded as an `Edit` step
//! of the Studio's write-back. AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand;
use yamaar_model::{ClipKind, Project};

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-own-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p: Project = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn pump(sh: &mut StudioShell) -> Project {
    sh.pump(Some(Duration::ZERO));
    sh.project().unwrap().clone()
}

fn select_first_pattern_clip(sh: &mut StudioShell) -> i64 {
    let id = pump(sh)
        .clips
        .iter()
        .find(|c| c.kind == ClipKind::Pattern)
        .expect("a pattern clip")
        .id;
    for c in &mut sh.app.studio.clips {
        c.selected = c.id == id;
    }
    id
}

fn last(sh: &StudioShell) -> ProjectCommand {
    // `ProjectCommand` is not Clone: compare through its Debug text
    let m = sh.app.manager.as_ref().expect("a project is open");
    let c = m.last_command().expect("a step was recorded");
    match c {
        ProjectCommand::Batch(v) => ProjectCommand::Batch(
            v.iter()
                .map(|c| match c {
                    ProjectCommand::DeleteClip { clip } => {
                        ProjectCommand::DeleteClip { clip: *clip }
                    }
                    ProjectCommand::LinkedCopy { clip } => {
                        ProjectCommand::LinkedCopy { clip: *clip }
                    }
                    ProjectCommand::MakeUnique { clip } => {
                        ProjectCommand::MakeUnique { clip: *clip }
                    }
                    _ => ProjectCommand::Edit,
                })
                .collect(),
        ),
        _ => ProjectCommand::Edit,
    }
}

#[test]
fn deleting_a_clip_is_one_typed_manager_step_with_exact_undo_and_redo() {
    let mut sh = shell();
    let id = select_first_pattern_clip(&mut sh);
    let before = pump(&mut sh);
    assert!(sh.app.key(yamaar_ui::app::AppKey::Delete));
    let after = pump(&mut sh);
    assert!(after.clips.iter().all(|c| c.id != id), "the clip is gone");
    let ProjectCommand::Batch(list) = last(&sh) else {
        panic!("a typed command, not a write-back");
    };
    assert!(matches!(list.as_slice(), [ProjectCommand::DeleteClip { clip }] if clip.get() == id));
    assert!(sh.app.undo());
    assert_eq!(pump(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(pump(&mut sh), after, "redo returns the exact edit");
    assert!(sh.app.undo());
    assert!(!sh.app.undo(), "exactly one step was recorded");
}

#[test]
fn the_studio_is_a_view_of_the_project_after_undo_and_redo() {
    let mut sh = shell();
    select_first_pattern_clip(&mut sh);
    assert!(sh.app.key(yamaar_ui::app::AppKey::Delete));
    pump(&mut sh);
    for step in 0..2 {
        if step == 0 {
            assert!(sh.app.undo());
        } else {
            assert!(sh.app.redo());
        }
        let p = pump(&mut sh);
        let mut ids: Vec<i64> = sh.app.studio.clips.iter().map(|c| c.id).collect();
        let mut want: Vec<i64> = p.clips.iter().map(|c| c.id).collect();
        ids.sort();
        want.sort();
        assert_eq!(ids, want, "the clips shown are the project's clips");
    }
}

#[test]
fn no_second_copy_of_the_project_exists_in_the_shell() {
    // the shell reads the project only through the manager: what is saved is exactly what the manager holds
    let mut sh = shell();
    select_first_pattern_clip(&mut sh);
    assert!(sh.app.key(yamaar_ui::app::AppKey::Delete));
    let seen = pump(&mut sh);
    let held = sh.app.manager.as_ref().unwrap().project().clone();
    assert_eq!(seen, held);
}

#[test]
fn studio_mixer_strip_mute_and_fader_are_typed_project_commands() {
    // ADR-0007 family 2: a Studio track's Mute and fader are `Command` steps of the ProjectManager.
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let dir = std::env::temp_dir().join(format!("yamaar-own-studio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("own", "Own");
    p.tracks = vec![
        yamaar_model::Track::new(1, "Vox", yamaar_model::TrackKind::Audio),
        yamaar_model::Track::new(3, "Master", yamaar_model::TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let strip = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.id > 0)
        .expect("a track strip");
    let id = sh.app.studio.tracks[strip].id;
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let area_h = yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y();
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, area_h, &strips[strip]);
    let sx = yamaar_ui::studio::side_w() + strip as f32 * yamaar_ui::mixer::STRIP_W;
    let (x, y) = (
        sx + g.mute.x + g.mute.w / 2.0,
        yamaar_ui::studio::mixer_y() + g.mute.y + g.mute.h / 2.0,
    );
    let t0 = sh.app.manager.as_ref().unwrap().typed_count();
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    pump(&mut sh);
    let m = sh.app.manager.as_ref().unwrap();
    assert_eq!(m.typed_count(), t0 + 1, "Mute is one typed command");
    assert!(m.project().track(id).unwrap().mute, "the project holds it");
    assert!(sh.app.undo());
    pump(&mut sh);
    assert!(
        !sh.app
            .manager
            .as_ref()
            .unwrap()
            .project()
            .track(id)
            .unwrap()
            .mute
    );
    assert!(!sh.app.studio.tracks[strip].header.mute, "the view follows");
    assert!(!sh.app.undo(), "exactly one step was recorded");
}

#[test]
fn dragging_a_clip_is_one_typed_set_clips_step_with_exact_undo() {
    // ADR-0007 family 2: a clip move is committed as an atomic, validated `SetClips` (not an opaque write-back of the view).
    let mut sh = shell();
    let id = select_first_pattern_clip(&mut sh);
    let before = pump(&mut sh);
    let (x, y) = sh
        .app
        .clip_screen_center(id)
        .expect("the clip is on screen");
    sh.app.mouse_down(x, y);
    for s in 1..=6 {
        sh.app.mouse_drag(x + 12.0 * s as f32, y);
    }
    sh.app.mouse_up_at(Some((x + 72.0, y)));
    let after = pump(&mut sh);
    let was = before.clips.iter().find(|c| c.id == id).unwrap().start;
    let now = after.clips.iter().find(|c| c.id == id).unwrap().start;
    assert!(now > was, "the clip moved right ({was} -> {now})");
    let m = sh.app.manager.as_ref().unwrap();
    assert!(
        matches!(m.last_command(), Some(ProjectCommand::SetClips { clips }) if clips.iter().any(|c| c.id == id)),
        "recorded as a typed SetClips"
    );
    assert!(sh.app.undo());
    assert_eq!(pump(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(pump(&mut sh), after, "redo returns the exact edit");
}
