//! Campaign 9: the stand-alone demo Studio keeps its own `Mix` undo list (there is no project for a ProjectManager to own), and it
//! must never compete with a project's history: opening a project forgets it, opening the demo forgets the project's history, and
//! replacing a project that has unsaved changes keeps them as a recovery copy. AUTOMATED headless tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::TrackId;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::browser::ProjectRequest;

fn dir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "yamaar-dh-{tag}-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn project_file(d: &std::path::Path) -> String {
    let mut p = Project::new("dh", "Dh");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = d.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    path.to_string_lossy().to_string()
}

fn shell(d: &std::path::Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(d.join("cfg")));
    sh
}

fn open(sh: &mut StudioShell, path: &str) {
    sh.app
        .project_requests
        .push(ProjectRequest::OpenFile(path.into()));
    sh.pump_project_requests();
    sh.pump(Some(Duration::ZERO));
}

fn recovery_files(d: &std::path::Path) -> usize {
    std::fs::read_dir(d.join("cfg").join("recovery"))
        .map(|r| r.count())
        .unwrap_or(0)
}

#[test]
fn opening_a_project_forgets_the_demos_history_and_only_the_manager_undoes_afterwards() {
    let d = dir("open");
    let file = project_file(&d);
    let mut sh = shell(&d);
    // a demo edit with its own undo step
    sh.app.studio.tracks[0].header.name = "Demo edit".into();
    sh.app.remember_for_undo();
    assert!(
        sh.app.studio.header.can_undo,
        "the demo has its own history"
    );
    open(&mut sh, &file);
    assert!(sh.app.manager.is_some());
    assert!(!sh.app.studio.header.can_undo, "the demo's step is gone");
    assert!(
        !sh.app.undo(),
        "nothing to undo: the demo history cannot reach the project"
    );
    let before = sh.app.manager.as_ref().unwrap().project().clone();
    // one project edit -> one manager step; undo restores exactly; the demo list stays empty
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(C::RenameTrack {
            track: TrackId::new(1),
            name: "Lead".into(),
        })
        .unwrap();
    sh.app.show_model();
    assert!(sh.app.undo());
    assert_eq!(sh.app.manager.as_ref().unwrap().project(), &before);
    assert!(!sh.app.undo(), "exactly one step existed");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn replacing_a_project_with_unsaved_changes_keeps_them_as_a_recovery_copy_and_a_clean_one_writes_nothing(
) {
    let d = dir("keep");
    let file = project_file(&d);
    let mut sh = shell(&d);
    open(&mut sh, &file);
    // clean project -> demo: nothing to protect
    sh.app.project_requests.push(ProjectRequest::OpenDemo);
    sh.pump_project_requests();
    assert_eq!(
        recovery_files(&d),
        0,
        "a clean project leaves no recovery copy"
    );
    // unsaved change -> demo: kept
    open(&mut sh, &file);
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(C::RenameTrack {
            track: TrackId::new(1),
            name: "Changed".into(),
        })
        .unwrap();
    sh.app.project_requests.push(ProjectRequest::OpenDemo);
    sh.pump_project_requests();
    assert_eq!(recovery_files(&d), 1, "the unsaved change was kept");
    assert!(
        sh.app.studio.status_message.contains("recovery copy"),
        "{}",
        sh.app.studio.status_message
    );
    assert!(sh.app.manager.is_none(), "the demo has no project");
    assert!(
        !sh.app.studio.header.can_undo,
        "and no history of the project"
    );
    // the same when another project replaces a changed one
    open(&mut sh, &file);
    sh.app
        .manager
        .as_mut()
        .unwrap()
        .apply(C::RenameTrack {
            track: TrackId::new(1),
            name: "Again".into(),
        })
        .unwrap();
    open(&mut sh, &file);
    assert!(recovery_files(&d) >= 1);
    assert_eq!(
        sh.app
            .manager
            .as_ref()
            .unwrap()
            .project()
            .track(1)
            .unwrap()
            .name,
        "Vox",
        "the file was reopened as saved"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn demo_project_demo_cycles_never_carry_a_step_across() {
    let d = dir("cycle");
    let file = project_file(&d);
    let mut sh = shell(&d);
    for round in 0..3 {
        sh.app.project_requests.push(ProjectRequest::OpenDemo);
        sh.pump_project_requests();
        assert!(
            !sh.app.studio.header.can_undo,
            "round {round}: a fresh demo has no history"
        );
        sh.app.studio.tracks[0].header.name = format!("Demo {round}");
        sh.app.remember_for_undo();
        assert!(sh.app.undo(), "round {round}: the demo's own undo works");
        open(&mut sh, &file);
        assert!(
            !sh.app.studio.header.can_undo,
            "round {round}: a project starts without history"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}
