//! The Studio Status page, read through the shell: the page refreshes while it is shown, the audio, MIDI and System
//! cards carry the lines the original writes, and the disk and folder lines describe the folder of the open project.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::dashboard_pages::{content, STATUS_PAGE};

static LOCK: Mutex<()> = Mutex::new(());

fn setup(tag: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("yamaar-dash-status-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", &dir);
    (guard, dir)
}

fn shell_with_project(dir: &Path) -> StudioShell {
    let mut p = Project::new("status", "Status song");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("status.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.to_path_buf()));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh
}

/// Shows the Studio Status page and lets the shell read it.
fn show_status(sh: &mut StudioShell) {
    sh.app.show_dashboard();
    sh.app.dashboard.page = STATUS_PAGE;
    sh.pump(Some(Duration::ZERO));
    sh.pump(Some(Duration::ZERO));
}

fn cards(sh: &StudioShell) -> Vec<String> {
    let (_, _, cs) = content(STATUS_PAGE, &sh.app.dashboard).expect("a text page");
    cs.iter().map(|c| c.text.clone()).collect()
}

#[test]
fn the_page_reads_the_audio_side_when_it_is_shown() {
    let (_g, dir) = setup("audio");
    let mut sh = shell_with_project(&dir);
    show_status(&mut sh);
    let audio = &sh.app.dashboard.device_audio;
    assert!(audio.starts_with("Audio device status:  "), "{audio}");
    assert!(audio.contains("CPU usage (audio processing):  "), "{audio}");
    let shown = &cards(&sh)[0];
    assert!(shown.contains("Audio device status:  "), "{shown}");
    assert!(shown.contains("Output latency:  "), "{shown}");
}

#[test]
fn the_system_card_names_the_folder_of_the_open_project_and_its_disk() {
    let (_g, dir) = setup("system");
    let mut sh = shell_with_project(&dir);
    show_status(&mut sh);
    let system = &cards(&sh)[2];
    let folder = dir.display().to_string();
    assert!(
        system.contains(&format!("Open project folder:  {folder}")),
        "the folder is the project's: {system}"
    );
    // df is on every Linux machine that runs the tests: the disk line has real figures
    assert!(
        system.contains("Disk (folder below):  ") && system.contains("% used)"),
        "{system}"
    );
    assert!(system.contains("Operating system:  "), "{system}");
    assert!(system.contains("CPU:  "), "{system}");
    assert!(
        system.contains("Memory used by YamAarStudio:  "),
        "{system}"
    );
}

#[test]
fn the_midi_card_has_its_heading_and_a_count_for_each_side() {
    let (_g, dir) = setup("midi");
    let mut sh = shell_with_project(&dir);
    show_status(&mut sh);
    let midi = &cards(&sh)[1];
    assert!(midi.contains("MIDI inputs:  "), "{midi}");
    assert!(midi.contains("MIDI outputs:  "), "{midi}");
}
