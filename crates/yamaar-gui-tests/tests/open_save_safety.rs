//! P0 data safety (HI-1, HI-2): a failed open never changes where Save writes; a save is a temp file + rename; a damaged
//! file is moved aside and its backup is used; a newer file and an invalid one are reported. AUTOMATED headless.
use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::Project;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-safety-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn write(path: &PathBuf, p: &Project) {
    let mut p = p.clone();
    p.version = p.version.max(yamaar_project::migrate::TARGET_VERSION); // a current-format project: saving it asks nothing (ADR-0006)
    std::fs::write(path, yamaar_project::write_project_string(&p)).unwrap();
}
fn shell() -> StudioShell {
    StudioShell::headless(1480, 900).expect("a system font")
}

#[test]
fn a_failed_open_leaves_the_path_alone_so_save_does_not_touch_the_other_file() {
    let d = dir("fail");
    let (a, b) = (d.join("a.yamaarproject"), d.join("b.yamaarproject"));
    write(&a, &Project::new("a", "Alpha"));
    std::fs::write(&b, "this is not a project").unwrap();
    let mut sh = shell();
    sh.load_project(a.to_str().unwrap(), false).unwrap();
    assert!(sh.load_project(b.to_str().unwrap(), false).is_err());
    assert_eq!(sh.project_path(), a.to_str());
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    let saved = yamaar_project::read_project_bytes(&std::fs::read(&a).unwrap()).unwrap();
    assert_eq!(saved.name, "Alpha");
    // the unreadable file was moved aside, never overwritten with the open project
    assert!(!b.exists());
    let kept = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .contains("b.yamaarproject.damaged-")
                && std::fs::read_to_string(e.path()).unwrap() == "this is not a project"
        });
    assert!(kept);
}

#[test]
fn a_damaged_file_opens_its_backup_and_says_so() {
    let d = dir("bak");
    let f = d.join("p.yamaarproject");
    write(&f, &Project::new("p", "Good copy"));
    std::fs::copy(&f, d.join("p.yamaarproject.bak")).unwrap();
    std::fs::write(&f, "{ broken").unwrap();
    let mut sh = shell();
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    assert!(sh.notice.as_deref().unwrap_or("").contains("damaged"));
    assert_eq!(sh.project_path(), f.to_str());
    let again = yamaar_project::read_project_bytes(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!(again.name, "Good copy", "the backup was put back");
}

#[test]
fn a_newer_file_is_opened_with_a_warning() {
    let d = dir("newer");
    let f = d.join("n.yamaarproject");
    let mut p = Project::new("n", "From the future");
    p.version = 99;
    write(&f, &p);
    let mut sh = shell();
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    assert!(sh.notice.as_deref().unwrap_or("").contains("newer version"));
}

#[test]
fn saving_leaves_no_temp_file_and_keeps_a_backup_only_of_a_good_file() {
    let d = dir("save");
    let f = d.join("s.yamaarproject");
    write(&f, &Project::new("s", "One"));
    let mut sh = shell();
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.app.studio.settings.keep_backups = true;
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert!(!d.join("s.yamaarproject.tmp").exists());
    let bak = d.join("s.yamaarproject.bak");
    assert!(bak.exists());
    // a broken current file does not replace the good backup
    let good_bak = std::fs::read(&bak).unwrap();
    std::fs::write(&f, "{ broken").unwrap();
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert_eq!(std::fs::read(&bak).unwrap(), good_bak);
    yamaar_project::read_project_bytes(&std::fs::read(&f).unwrap()).expect("the new file is whole");
}

#[test]
fn a_save_that_cannot_finish_leaves_the_old_file_whole() {
    let d = dir("fail-save");
    let f = d.join("w.yamaarproject");
    write(&f, &Project::new("w", "Before"));
    // the temp file cannot be created: a directory sits where it would go
    std::fs::create_dir(d.join("w.yamaarproject.tmp")).unwrap();
    let mut sh = shell();
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert!(sh.notice.as_deref().unwrap_or("").contains("save failed"));
    let still = yamaar_project::read_project_bytes(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!(still.name, "Before");
}

#[test]
fn saving_a_newer_file_is_refused_and_leaves_the_file_and_no_backup_behind() {
    let d = dir("newer-save");
    let f = d.join("future.yamaarproject");
    let mut p = Project::new("f", "Future");
    p.version = 99;
    let bytes = yamaar_project::write_project_string(&p).into_bytes();
    std::fs::write(&f, &bytes).unwrap();
    let mut sh = shell();
    sh.app.studio.settings.keep_backups = true;
    sh.load_project(f.to_str().unwrap(), false).unwrap();
    sh.app.save_requested = true;
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        std::fs::read(&f).unwrap(),
        bytes,
        "the newer file is byte-for-byte unchanged"
    );
    assert!(
        !d.join("future.yamaarproject.bak").exists(),
        "no backup is made for a refused save"
    );
    assert!(sh.notice.as_deref().unwrap_or("").contains("newer version"));
}
