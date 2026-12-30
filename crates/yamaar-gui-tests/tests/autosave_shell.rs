//! Auto-save through the real shell (sidebar completion, part F): the Settings > General switch and interval, recovery copies,
//! manual Save, backups, persistence, and what is offered after a crash.
//!
//! AUTOMATED tests: real files in a temporary settings folder, real clicks on the Settings page, real shell frames. The
//! interval is shortened to one second for the tests. Nothing here says anything about a crash of a real process (the "crash"
//! is a shell that is dropped without a clean quit).

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::settings::layout::{compute, Ctl};

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

fn side() -> Rect {
    Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0)
}
fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn rig(name: &str, fresh: bool, with_project: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-asv-{name}-{}", std::process::id()));
    if fresh {
        let _ = std::fs::remove_dir_all(&dir);
    }
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    if with_project {
        let path = dir.join("song.json");
        if !path.exists() {
            let p = yamaar_app::project_view::sample_project();
            std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        }
        sh.load_project(path.to_str().unwrap(), false).unwrap();
        sh.pump(Some(Duration::ZERO));
    }
    Rig { sh, dir }
}

impl Rig {
    fn recovery_files(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.dir.join("cfg").join("recovery"))
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    }
    fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
        }
    }
    fn edit(&mut self, name: &str) {
        self.sh.app.studio.tracks[0].header.name = name.into();
        self.sh.pump(Some(Duration::ZERO));
    }
    fn open_general(&mut self) {
        self.sh.app.mouse_down(22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0);
        self.sh
            .app
            .mouse_up_at(Some((22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0)));
        self.sh.app.show_settings_section(3);
        self.sh.pump_settings();
    }
    fn click_ctl(&mut self, c: Ctl) {
        let r = compute(side(), &self.sh.app.studio.settings)
            .control_rect(c)
            .unwrap_or_else(|| panic!("no control {c:?}"));
        let p = centre(r);
        self.sh.app.mouse_down(p.0, p.1);
        self.sh.app.mouse_up_at(Some(p));
        self.sh.pump_settings();
    }
}

#[test]
fn an_edit_is_copied_on_the_interval_and_the_project_file_is_never_touched() {
    let mut r = rig("write", true, true);
    r.sh.app.set_auto_save(true, 1);
    let original = std::fs::read(r.dir.join("song.json")).unwrap();
    r.wait(1300);
    assert!(
        r.recovery_files().is_empty(),
        "nothing changed yet: nothing is copied"
    );
    r.edit("Edited by hand");
    r.wait(1500);
    let files = r.recovery_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let p = yamaar_app::autosave::open_recovered(&files[0]).unwrap();
    assert_eq!(p.tracks[0].name, "Edited by hand");
    assert_eq!(
        std::fs::read(r.dir.join("song.json")).unwrap(),
        original,
        "the original is untouched"
    );
}

#[test]
fn switched_off_nothing_is_written_and_a_manual_save_still_works_and_clears_the_copies() {
    let mut r = rig("off", true, true);
    r.sh.app.set_auto_save(false, 1);
    r.edit("While off");
    r.wait(1600);
    assert!(r.recovery_files().is_empty(), "auto-save is off: no copy");
    // switch it on, edit, wait: a copy appears
    r.sh.app.set_auto_save(true, 1);
    r.edit("While on");
    r.wait(1600);
    assert_eq!(r.recovery_files().len(), 1);
    // a manual save writes the project file (with a .bak of the old one) and removes the recovery copy
    r.sh.app.save_requested = true;
    r.sh.pump(Some(Duration::ZERO));
    let saved = std::fs::read_to_string(r.dir.join("song.json")).unwrap();
    assert!(saved.contains("While on"));
    assert!(
        r.dir.join("song.json.bak").exists(),
        "the backup is the previous file"
    );
    assert!(
        r.recovery_files().is_empty(),
        "saved work needs no recovery copy"
    );
    // and off again: manual Save keeps working
    r.sh.app.set_auto_save(false, 1);
    r.edit("Saved by hand only");
    r.sh.app.save_requested = true;
    r.sh.pump(Some(Duration::ZERO));
    assert!(std::fs::read_to_string(r.dir.join("song.json"))
        .unwrap()
        .contains("Saved by hand only"));
    assert!(r.recovery_files().is_empty());
}

#[test]
fn with_no_project_open_nothing_is_written_and_nothing_fails() {
    let mut r = rig("none", true, false);
    r.sh.app.set_auto_save(true, 1);
    r.wait(1500);
    assert!(r.recovery_files().is_empty());
    assert!(
        r.sh.app.studio.status_message.is_empty()
            || !r.sh.app.studio.status_message.contains("auto-save failed")
    );
}

#[test]
fn the_switch_and_the_interval_are_real_controls_and_are_remembered() {
    let mut r = rig("persist", true, false);
    r.open_general();
    assert!(r.sh.app.studio.settings.auto_save);
    r.click_ctl(Ctl::AutoSaveInterval);
    let names: Vec<String> = r.sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        [
            "15 seconds",
            "30 seconds",
            "1 minute",
            "2 minutes",
            "5 minutes"
        ]
    );
    let e =
        r.sh.app
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == "5 minutes")
            .unwrap();
    let p = centre(e.2);
    r.sh.app.mouse_down(p.0, p.1);
    r.sh.app.mouse_up_at(Some(p));
    r.sh.pump_settings();
    r.click_ctl(Ctl::AutoSave);
    assert!(!r.sh.app.studio.settings.auto_save);
    r.sh.pump(Some(Duration::ZERO));
    drop(r);
    let r2 = rig("persist", false, false);
    let s = &r2.sh.app.studio.settings;
    assert_eq!(
        (s.auto_save, s.auto_save_secs),
        (false, 300),
        "restored after a restart"
    );
    // with the switch off the interval box is disabled: clicking it opens nothing
    let mut r2 = r2;
    r2.open_general();
    r2.click_ctl(Ctl::AutoSaveInterval);
    assert!(r2.sh.app.menu_entries().is_empty());
    // the other preferences in the same file survive
    let text =
        std::fs::read_to_string(r2.dir.join("cfg").join("dashboard-preferences.json")).unwrap();
    assert!(
        text.contains("keepBackups") && text.contains("autoSave"),
        "{text}"
    );
}

#[test]
fn work_left_by_a_crashed_run_is_offered_and_opens_as_an_unsaved_copy() {
    use yamaar_ui::browser::{BrowserSource, ProjectRequest};
    let mut r = rig("crash", true, true);
    let original = std::fs::read(r.dir.join("song.json")).unwrap();
    // an earlier run (another process tag) left a copy behind
    let mut p = yamaar_app::project_view::sample_project();
    p.name = "Lost Song".into();
    p.tracks[0].name = "Unsaved track name".into();
    let entry = yamaar_project::recovery::Entry {
        session_id: "s1-1-0".into(),
        project_id: p.id.clone(),
        project_name: p.name.clone(),
        sequence: 1,
        saved_at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64,
        document_json: yamaar_project::write_project_string(&p),
    };
    let rec = r.dir.join("cfg").join("recovery");
    std::fs::create_dir_all(&rec).unwrap();
    let file = rec.join("s1-1-0-song-a.yrec");
    std::fs::write(&file, yamaar_project::recovery::encode(&entry)).unwrap();
    // the Projects page lists it first
    std::env::set_var("YAMAAR_CONFIG_DIR", r.dir.join("cfg"));
    let items = yamaar_app::browser_source::FsSource::new().recent_projects();
    std::env::remove_var("YAMAAR_CONFIG_DIR");
    assert!(
        items[0].name.starts_with("Recovered: Lost Song"),
        "{:?}",
        items.iter().map(|i| &i.name).collect::<Vec<_>>()
    );
    assert_eq!(items[0].key, file.to_string_lossy());
    // opening it gives an unsaved project with the recovered content, not tied to any file
    r.sh.app
        .project_requests
        .push(ProjectRequest::OpenFile(file.to_string_lossy().to_string()));
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(r.sh.app.studio.tracks[0].header.name, "Unsaved track name");
    assert!(
        r.sh.app.studio.status_message.contains("unsaved"),
        "{}",
        r.sh.app.studio.status_message
    );
    // Save has no file to write to, so it asks where (the original is never the target); the original is unchanged
    r.sh.app.save_requested = true;
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(std::fs::read(r.dir.join("song.json")).unwrap(), original);
    assert!(file.exists(), "the copy stays until the work is saved");
    // a damaged copy is reported, not opened
    let bad = rec.join("s1-1-0-bad-a.yrec");
    std::fs::write(&bad, b"YAMAAR-RECOVERY 1\ngarbage").unwrap();
    r.sh.app
        .project_requests
        .push(ProjectRequest::OpenFile(bad.to_string_lossy().to_string()));
    r.sh.pump(Some(Duration::ZERO));
    assert!(
        r.sh.app.studio.status_message.contains("bad-a.yrec"),
        "{}",
        r.sh.app.studio.status_message
    );
}
