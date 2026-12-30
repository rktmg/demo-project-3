//! File > Export MIDI File... through the real shell: the save dialog (a stand-in program prints the path), the file written
//! and checked, clip placement, loops, overlaps and the refusal without MIDI tracks. AUTOMATED.

use std::cell::RefCell;
use std::time::{Duration, Instant};
use yamaar_app::export_midi::song_from_project;
use yamaar_app::file_dialog::{FileDialog, Kind};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, ClipKind, Note, Project, Track, TrackKind};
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
}
fn note(id: i64, pitch: i64, start: f64, length: f64) -> Note {
    Note {
        id,
        pitch,
        velocity: 100.0,
        start,
        length,
        raw: Default::default(),
    }
}
fn project() -> Project {
    let mut p = Project::new("exp", "Export Song");
    p.settings.bpm = 100.0;
    let mut keys = Track::new(1, "Keys", TrackKind::Midi);
    keys.midi_channel = 2;
    p.tracks = vec![
        keys,
        Track::new(2, "Vox", TrackKind::Audio),
        Track::new(3, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(10, 1, "", 4.0, 4.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![
        note(1, 60, 0.0, 1.0),
        note(2, 64, 1.0, 5.0),
        note(3, 67, 9.0, 1.0),
    ]
    .into();
    p.clips.push(c);
    p
}

#[test]
fn export_writes_a_checked_file_with_notes_at_their_timeline_place() {
    let dir = std::env::temp_dir().join(format!("yamaar-expmidi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&project())).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.set_file_dialog_starter(starter);
    sh.pump(Some(Duration::ZERO));
    ANSWER.with(|a| *a.borrow_mut() = dir.join("out").display().to_string());
    sh.app.menu_command(cmd::EXPORT_MIDI);
    settle(&mut sh);
    assert!(
        sh.app
            .studio
            .status_message
            .starts_with("MIDI file written and checked"),
        "{}",
        sh.app.studio.status_message
    );
    let bytes = std::fs::read(dir.join("out.mid")).unwrap();
    let parts = yamaar_midi::read_smf(&bytes, "out.mid").unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].name, "Keys");
    // clip at beat 4, length 4: the note at 1.0 is cut at the clip end, the one at 9.0 is after it and not exported
    let n = &parts[0].notes;
    assert_eq!(n.len(), 2, "{n:?}");
    assert!((n[0].start - 4.0).abs() < 1e-3 && (n[0].length - 1.0).abs() < 1e-3);
    assert!(
        (n[1].start - 5.0).abs() < 1e-3 && (n[1].length - 3.0).abs() < 1e-3,
        "{:?}",
        n[1]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_looped_clip_is_written_out_and_a_project_without_midi_tracks_is_refused() {
    let mut p = project();
    p.clips[0]
        .raw
        .set("loopLength", yamaar_core::Value::Num(2.0));
    let s = song_from_project(&p, true).unwrap();
    // the content before the loop point (two notes start before beat 2: 0.0 and 1.0) repeats until the clip end
    let starts: Vec<f64> = s.tracks[0].notes.iter().map(|n| n.start).collect();
    assert_eq!(starts, vec![4.0, 5.0, 6.0, 7.0]);
    let mut q = project();
    q.tracks.retain(|t| t.kind != TrackKind::Midi);
    q.clips.clear();
    assert_eq!(
        song_from_project(&q, true).unwrap_err(),
        "The project has no MIDI tracks to export."
    );
    // muted tracks are skipped unless asked for
    let mut m = project();
    m.tracks[0].mute = true;
    assert!(song_from_project(&m, false).is_err());
    assert!(song_from_project(&m, true).is_ok());
}
