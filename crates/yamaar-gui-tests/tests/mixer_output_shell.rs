//! The mixer strip's OUT box through the real shell (checkpoint 08cs): what it says for an audio track, a MIDI track and
//! the Master, choosing a MIDI output (one undo step, saved) and "Sends (n)...". AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::studio::MidiPort;

fn shell() -> StudioShell {
    // one directory per call: the tests of this file run in parallel and must not remove each other's directory
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("yamaar-out-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("out", "Out");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Keys", TrackKind::Midi),
        Track::new(4, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.midi_outputs = vec![MidiPort {
        id: "out1".into(),
        name: "Synth A".into(),
        present: true,
    }];
    sh.app.studio.open_page = 0;
    sh.app.clear_history();
    sh
}

/// Opens the OUT menu of the strip in `slot` (left to right, Master excluded).
fn open_out(sh: &mut StudioShell, slot: usize) -> Vec<(String, bool, bool, f32, f32)> {
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 300.0, &strips[slot]);
    let o = g.output.expect("an output box");
    let x = 325.0 + slot as f32 * yamaar_ui::mixer::STRIP_W + o.x + 5.0;
    let y = yamaar_ui::studio::mixer_y() + o.y + 3.0;
    sh.app.mouse_down(x, y);
    sh.app.mouse_up();
    sh.app.popup_entries()
}

fn texts(e: &[(String, bool, bool, f32, f32)]) -> Vec<&str> {
    e.iter().map(|e| e.0.as_str()).collect()
}

#[test]
fn an_audio_track_says_where_it_goes_and_offers_its_sends() {
    let mut sh = shell();
    let e = open_out(&mut sh, 0);
    assert_eq!(texts(&e), vec!["Output: Master", "Sends (0)..."]);
    assert!(!e[0].2, "the line is information only");
}

#[test]
fn sends_entry_opens_the_sends_editor() {
    let mut sh = shell();
    let e = open_out(&mut sh, 0);
    sh.app.mouse_down(e[1].3, e[1].4);
    sh.app.mouse_up();
    let (_, c) = sh.app.sends_panel_view().expect("the editor is open");
    assert_eq!(c.title, "Sends of \"Vox\"");
}

#[test]
fn a_midi_track_lists_its_midi_output_and_the_choice_is_one_undo_step() {
    let mut sh = shell();
    let e = open_out(&mut sh, 1);
    assert_eq!(
        texts(&e),
        vec![
            "Sound: instrument -> Master",
            "No MIDI output",
            "Synth A",
            "Sends (0)..."
        ]
    );
    assert!(e[1].1, "no output is ticked at first");
    sh.app.mouse_down(e[2].3, e[2].4);
    sh.app.mouse_up();
    assert_eq!(sh.app.studio.tracks[1].lane.midi.output, "out1");
    let e = open_out(&mut sh, 1);
    assert!(e[2].1 && !e[1].1, "Synth A is ticked now");
    sh.app.key(yamaar_ui::app::AppKey::Escape);
    assert!(sh.app.undo());
    assert_eq!(sh.app.studio.tracks[1].lane.midi.output, "");
}

#[test]
fn the_master_names_the_audio_device() {
    let mut sh = shell();
    sh.app.studio.open_page = 0;
    let (_, master) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::MASTER_W, 300.0, &master);
    let o = g.output.expect("an output box");
    let mx = 325.0 + (yamaar_ui::studio::vw() - 325.0) - yamaar_ui::mixer::MASTER_W;
    sh.app
        .mouse_down(mx + o.x + 5.0, yamaar_ui::studio::mixer_y() + o.y + 3.0);
    sh.app.mouse_up();
    let e = sh.app.popup_entries();
    assert_eq!(texts(&e), vec!["Audio device: none"]);
}
