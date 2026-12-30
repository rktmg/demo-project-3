//! Init Mode (ADR-0009) through the real shell: "New Project" (menu and Dashboard) starts from the default template of the open
//! project's creation mode, a project with no mode keeps starting empty, and the mode is saved and read back.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::creation::CreationMode;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::appmenu::cmd;
use yamaar_ui::browser::ProjectRequest;

fn shell(tag: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-im-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("im", "Im");
    p.tracks = vec![
        Track::new(1, "A", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.studio.header.unsaved = false;
    sh
}

fn new_template(sh: &mut StudioShell) -> String {
    sh.app.project_requests.clear();
    sh.app.menu_command(cmd::FILE_NEW);
    match sh.app.project_requests.pop() {
        Some(ProjectRequest::NewFromTemplate(n)) => n,
        other => panic!("no new-project request: {other:?}"),
    }
}

#[test]
fn new_project_follows_the_open_projects_creation_mode_and_the_mode_is_saved() {
    let mut sh = shell("follow");
    assert_eq!(
        new_template(&mut sh),
        "Empty Project",
        "no mode stored: as always"
    );
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(C::SetCreationMode {
            mode: CreationMode::BeatLab,
        })
        .unwrap();
    assert_eq!(new_template(&mut sh), "Beat Making");
    // the command is one exact undo step
    assert!(sh.app.manager.as_mut().unwrap().undo());
    assert_eq!(new_template(&mut sh), "Empty Project");
    assert!(sh.app.manager.as_mut().unwrap().redo());
    // saved and read back
    let text = yamaar_project::write_project_string(sh.app.manager.as_ref().unwrap().project());
    assert!(text.contains("\"creationMode\": \"beatLab\""), "{text}");
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(
        yamaar_model::creation::creation_mode(&back),
        CreationMode::BeatLab
    );
}
