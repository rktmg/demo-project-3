//! Adding tracks through the real shell (checkpoint 08by): the toolbar buttons, the track list's menu, return tracks,
//! "New return track + send", Minimize / Expand all, undo and the saved project. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-addtrack-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("addtrack", "Addtrack");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

const ADD_AUDIO: (f32, f32) = (331.0 + 15.0, 56.0 + 14.0);
const ADD_MIDI: (f32, f32) = (363.0 + 15.0, 56.0 + 14.0);
const ADD_FOLDER: (f32, f32) = (395.0 + 15.0, 56.0 + 14.0);
const MINIMIZE: (f32, f32) = (427.0 + 15.0, 56.0 + 14.0);
const EXPAND: (f32, f32) = (459.0 + 15.0, 56.0 + 14.0);
/// Empty part of the track list (one 72 px track, then free room, the pinned Master lower down).
const EMPTY_LIST: (f32, f32) = (400.0, 300.0);

fn names(sh: &mut StudioShell) -> Vec<(String, TrackKind)> {
    sh.pump(Some(Duration::ZERO));
    sh.project()
        .unwrap()
        .tracks
        .iter()
        .map(|t| (t.name.clone(), t.kind.clone()))
        .collect()
}

fn pick(sh: &mut StudioShell, text: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    assert!(sh.app.mouse_down(e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0));
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn the_toolbar_buttons_add_tracks_before_the_master_select_them_and_undo_removes_them() {
    let mut sh = shell("tool");
    click(&mut sh, ADD_AUDIO);
    click(&mut sh, ADD_MIDI);
    click(&mut sh, ADD_FOLDER);
    let n = names(&mut sh);
    assert_eq!(
        n.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        ["Vox", "Audio Track", "MIDI Track", "Folder", "Master"]
    );
    assert_eq!(n[2].1, TrackKind::Midi);
    assert_eq!(n[3].1, TrackKind::Folder);
    let sel: Vec<_> = sh
        .app
        .studio
        .tracks
        .iter()
        .map(|t| t.header.selected)
        .collect();
    assert_eq!(
        sel,
        [false, false, false, true, false],
        "the new track is selected"
    );
    assert!(sh.app.undo() && sh.app.undo() && sh.app.undo());
    assert_eq!(names(&mut sh).len(), 2);
}

#[test]
fn the_track_list_menu_adds_returns_named_a_b_that_the_strips_know() {
    let mut sh = shell("ret");
    assert!(sh.app.context_click(EMPTY_LIST.0, EMPTY_LIST.1));
    let texts: Vec<_> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        texts,
        [
            "Add audio track",
            "Add MIDI track",
            "Add folder track",
            "Add return track (for sends)",
            "Add pattern track (Beat Station patterns)"
        ]
    );
    pick(&mut sh, "Add return track (for sends)");
    assert!(sh
        .app
        .studio
        .status_message
        .starts_with("Added return track."));
    assert!(sh.app.context_click(EMPTY_LIST.0, EMPTY_LIST.1));
    pick(&mut sh, "Add return track (for sends)");
    let n = names(&mut sh);
    assert_eq!(n[1], ("Return A".into(), TrackKind::Return));
    assert_eq!(n[2], ("Return B".into(), TrackKind::Return));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    assert_eq!(strips[1].sends_text.as_deref(), Some("Return: no sends"));
}

#[test]
fn new_return_track_plus_send_from_the_sends_editor_makes_both_in_two_undo_steps() {
    let mut sh = shell("newret");
    let row = (
        325.0 + 40.0,
        yamaar_ui::studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0,
    );
    click(&mut sh, row);
    let (l, _) = sh.app.sends_panel_view().expect("open");
    let a = l.add.unwrap();
    click(&mut sh, (a.x + a.w / 2.0, a.y + a.h / 2.0));
    pick(&mut sh, "New return track + send");
    let n = names(&mut sh);
    assert_eq!(n[1].0, "Return A");
    assert_eq!(sh.project().unwrap().tracks[0].sends.len(), 1);
    assert_eq!(
        sh.project().unwrap().tracks[0].sends[0].return_id,
        sh.project().unwrap().tracks[1].id
    );
    assert!(sh.app.undo(), "the send");
    assert_eq!(names(&mut sh).len(), 3);
    assert!(sh.app.undo(), "the return");
    assert_eq!(names(&mut sh).len(), 2);
}

#[test]
fn the_track_menu_has_a_sends_submenu_and_a_return_has_incoming_sends() {
    let mut sh = shell("menu");
    click(&mut sh, ADD_AUDIO);
    assert!(sh.app.context_click(EMPTY_LIST.0, EMPTY_LIST.1));
    pick(&mut sh, "Add return track (for sends)");
    // right button on the first track's header
    assert!(sh.app.context_click(420.0, 170.0));
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Sends")
        .expect("Sends");
    sh.app.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
    let sub: Vec<_> = sh
        .app
        .submenu_entries()
        .into_iter()
        .map(|e| (e.0, e.1))
        .collect();
    assert_eq!(
        sub,
        [
            ("Edit sends...".to_string(), true),
            ("Send to Return A".to_string(), true),
            ("New return track + send".to_string(), true)
        ]
    );
    let s = sh
        .app
        .submenu_entries()
        .into_iter()
        .find(|e| e.0 == "Send to Return A")
        .unwrap();
    assert!(sh.app.mouse_down(s.2.x + 10.0, s.2.y + 10.0));
    assert_eq!(sh.app.studio.tracks[0].lane.sends.len(), 1);
    // the return's own menu: "Incoming sends..." opens its editor
    let ret = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.lane.is_return)
        .unwrap();
    let y = 144.0 + 72.0 * ret as f32 + 20.0;
    assert!(sh.app.context_click(420.0, y.min(480.0)));
    assert!(sh
        .app
        .menu_entries()
        .iter()
        .any(|e| e.0 == "Incoming sends..."));
}

#[test]
fn minimize_and_expand_all_change_every_track_but_the_master() {
    let mut sh = shell("min");
    click(&mut sh, ADD_MIDI);
    click(&mut sh, MINIMIZE);
    let m: Vec<_> = sh
        .app
        .studio
        .tracks
        .iter()
        .map(|t| t.lane.minimized)
        .collect();
    assert_eq!(m, [true, true, false]);
    click(&mut sh, EXPAND);
    assert!(sh.app.studio.tracks.iter().all(|t| !t.lane.minimized));
}

#[test]
fn pattern_tracks_are_made_from_both_menus_named_coloured_and_saved_as_pattern() {
    let mut sh = shell("pat");
    assert!(sh.app.context_click(EMPTY_LIST.0, EMPTY_LIST.1));
    pick(&mut sh, "Add pattern track (Beat Station patterns)");
    // the lane menu on empty arrangement room has it too
    assert!(sh.app.context_click(900.0, 300.0));
    pick(&mut sh, "Add pattern track");
    let n = names(&mut sh);
    assert_eq!(
        n.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        ["Vox", "Pattern Track", "Pattern Track 2", "Master"]
    );
    assert_eq!(n[1].1, TrackKind::Pattern);
    assert_eq!(n[2].1, TrackKind::Pattern);
    let t = &sh.project().unwrap().tracks[1];
    assert_eq!(t.colour, 0xff8a6cff, "the original's pattern track colour");
    let h = &sh.app.studio.tracks[1].header;
    assert!(
        !h.show_arm && !h.show_knobs,
        "no arm button, no fader / pan knobs"
    );
    // its track menu: no automation lane, no sends
    assert!(sh.app.context_click(420.0, 170.0 + 72.0));
    let texts: Vec<_> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert!(
        !texts
            .iter()
            .any(|t| t == "Show automation lane" || t == "Sends"),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Minimize track"), "{texts:?}");
    sh.app.mouse_down(5.0, 5.0);
    // undo / redo, one step per track
    assert!(sh.app.undo() && sh.app.undo());
    assert_eq!(names(&mut sh).len(), 2);
    assert!(sh.app.redo() && sh.app.redo());
    assert_eq!(names(&mut sh)[2].1, TrackKind::Pattern);
}

#[test]
fn adding_tracks_makes_no_mixer_insert_and_no_rack_channel() {
    let mut sh = shell("noinsert");
    let before = sh.project().unwrap().tracks.len();
    let mapped = sh.app.studio.inserts.mapped.len();
    let channels = sh.app.studio.rack.channels.len();
    click(&mut sh, ADD_AUDIO);
    click(&mut sh, ADD_MIDI);
    sh.pump(Some(Duration::ZERO));
    let after = sh.project().unwrap();
    assert_eq!(after.tracks.len(), before + 2);
    assert_eq!(sh.app.studio.inserts.mapped.len(), mapped);
    assert_eq!(sh.app.studio.rack.channels.len(), channels);
    assert!(after.tracks.iter().all(|t| t.insert_number == 0));
}
