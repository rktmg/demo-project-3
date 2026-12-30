//! "Import audio file..." (File menu and the arrangement's context menu) through the real shell: the chooser request, the
//! dialog answer, the clip, its asset in the project, undo, and the refusals. The dialog is a stand-in program that prints a
//! fixed path (AUTOMATED); a real zenity / PowerShell / osascript dialog is not exercised here.

use std::cell::RefCell;
use std::time::{Duration, Instant};
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::appmenu::cmd;

thread_local! {
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}
fn starter(_k: &Kind, _t: &str) -> Result<FileDialog, String> {
    let a = ANSWER.with(|a| a.borrow().clone());
    Ok(FileDialog::answered(Ok((!a.is_empty()).then(|| a.into()))))
}
fn settle(sh: &mut StudioShell) {
    let t = Instant::now();
    loop {
        sh.pump_dialogs();
        sh.pump(Some(Duration::ZERO));
        if !sh.dialog_open() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "dialog never finished"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    sh.pump(Some(Duration::ZERO));
}

fn rig(name: &str, with_audio_track: bool) -> (StudioShell, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("yamaar-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = AudioBuffer::new(48000, 2, 96000);
    for i in 0..96000 {
        b.channels[0][i] = 0.3 * (i as f32 * 0.03).sin();
        b.channels[1][i] = b.channels[0][i];
    }
    let tone = dir.join("tone.wav");
    std::fs::write(&tone, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
    let mut p = Project::new("imp", "Import");
    p.settings.bpm = 120.0;
    p.tracks = if with_audio_track {
        vec![
            Track::new(1, "Vox", TrackKind::Audio),
            Track::new(2, "Master", TrackKind::Master),
        ]
    } else {
        vec![
            Track::new(1, "Keys", TrackKind::Midi),
            Track::new(2, "Master", TrackKind::Master),
        ]
    };
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.set_file_dialog_starter(starter);
    sh.pump(Some(Duration::ZERO));
    (sh, tone)
}

#[test]
fn file_menu_import_puts_the_chosen_file_on_the_audio_track_at_the_playhead() {
    let (mut sh, tone) = rig("menu", true);
    sh.app.studio.view.playhead_beats = 8.0;
    ANSWER.with(|a| *a.borrow_mut() = tone.display().to_string());
    sh.app.menu_command(cmd::IMPORT_AUDIO);
    settle(&mut sh);
    let p = sh.project().unwrap();
    assert_eq!(p.clips.len(), 1, "{}", sh.app.studio.status_message);
    let c = &p.clips[0];
    assert_eq!(c.track_id, 1);
    assert!((c.start - 8.0).abs() < 1e-9);
    assert!(!c.asset_id.is_empty());
    assert!(p.assets.iter().any(|a| a.id == c.asset_id));
    assert!(
        (c.length - 4.0).abs() < 0.05,
        "a 2 s file at 120 bpm is 4 beats, got {}",
        c.length
    );
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert!(sh.project().unwrap().clips.is_empty());
}

#[test]
fn a_file_the_engine_cannot_read_is_refused_and_a_project_without_an_audio_track_says_so() {
    let (mut sh, tone) = rig("refuse", true);
    let txt = tone.with_extension("txt");
    std::fs::write(&txt, "x").unwrap();
    ANSWER.with(|a| *a.borrow_mut() = txt.display().to_string());
    sh.app.menu_command(cmd::IMPORT_AUDIO);
    settle(&mut sh);
    assert!(sh.project().unwrap().clips.is_empty());
    assert!(sh.app.studio.status_message.contains("not a WAV"));
    let (mut sh, _) = rig("noaudio", false);
    sh.app.menu_command(cmd::IMPORT_AUDIO); // disabled: no audio track
    settle(&mut sh);
    assert!(!sh.dialog_open());
    assert!(sh.project().unwrap().clips.is_empty());
}

#[test]
fn a_cancelled_chooser_changes_nothing() {
    let (mut sh, _) = rig("cancel", true);
    ANSWER.with(|a| *a.borrow_mut() = String::new());
    sh.app.menu_command(cmd::IMPORT_AUDIO);
    settle(&mut sh);
    assert!(sh.project().unwrap().clips.is_empty());
    assert_eq!(sh.app.studio.status_message, "Cancelled.");
}

#[test]
fn the_context_menu_request_imports_at_the_clicked_row_and_beat() {
    let (mut sh, tone) = rig("ctx", true);
    ANSWER.with(|a| *a.borrow_mut() = tone.display().to_string());
    sh.app.request_audio_import(Some((0, 12.0)));
    settle(&mut sh);
    let p = sh.project().unwrap();
    assert_eq!(p.clips.len(), 1);
    assert!((p.clips[0].start - 12.0).abs() < 1e-9);
}
