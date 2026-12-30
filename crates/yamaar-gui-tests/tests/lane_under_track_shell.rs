//! The lanes of sends and insert parameters under a track (checkpoint 08cc): the track menu's Automation entries (three menu
//! levels), the lane drawn / edited under the track, status texts, clearing, undo and the saved project. AUTOMATED headless
//! tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Effect, EffectKind, Project, Send, Track, TrackKind};
use yamaar_ui::studio::AutoParam;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-lane-under-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("lanes", "Lanes");
    let mut vox = Track::new(1, "Vox", TrackKind::Audio);
    vox.sends = vec![Send::new(7, 3, 0.5, false)];
    vox.effects = vec![Effect::new(
        20,
        EffectKind::Compressor,
        vec![0.5; yamaar_ui::fxeditor::param_count("compressor")],
    )];
    p.tracks = vec![
        vox,
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

/// Opens the track menu of row 0 and its "Automation" sub menu; returns the entries of the deepest open sub menu.
fn open_automation(sh: &mut StudioShell) -> Vec<(String, bool, yamaar_gfx::Rect)> {
    assert!(sh.app.context_click(420.0, 170.0));
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Automation")
        .expect("an Automation entry");
    sh.app.mouse_move(e.2.x + 20.0, e.2.y + 8.0);
    sh.app.submenu_entries()
}

fn click_entry(sh: &mut StudioShell, e: &yamaar_gfx::Rect) {
    assert!(sh.app.mouse_down(e.x + 10.0, e.y + 8.0));
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn the_automation_menu_lists_the_send_and_the_insert_and_a_send_lane_is_created_and_shown() {
    let mut sh = shell();
    let items = open_automation(&mut sh);
    let texts: Vec<_> = items.iter().map(|e| e.0.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.ends_with("Volume Automation"))
            && texts.contains(&"Clear Volume Automation")
            && texts.iter().any(|t| t.ends_with("Pan Automation"))
            && texts.contains(&"Clear Pan Automation"),
        "{texts:?}"
    );
    assert!(
        texts.contains(&"Compressor"),
        "one sub menu per insert: {texts:?}"
    );
    assert!(
        texts.contains(&"Create Send to Return A Automation"),
        "{texts:?}"
    );
    let e = items
        .iter()
        .find(|e| e.0 == "Create Send to Return A Automation")
        .unwrap();
    click_entry(&mut sh, &e.2);
    let l = &sh.app.studio.tracks[0].lane;
    assert!(l.show_automation);
    assert_eq!(l.param, AutoParam::Send(7));
    assert_eq!(l.points().len(), 1, "one point at the send's level");
    assert!((l.points()[0].value - 0.4).abs() < 1e-4, "0.5 / 1.25 = 0.4");
    assert_eq!(
        sh.app.studio.status_message,
        "Send to Return A automation created on 'Vox'. Double-click the lane to add points."
    );
    assert_eq!(sh.app.studio.lane_title(0), "Send to Return A");
    // the header names the lane
    assert!(yamaar_ui::studio::lane_caption("Send to Return A", l)
        .starts_with("Send to Return A automation"));
    // the entry now says Show, and there is a Clear entry
    let items = open_automation(&mut sh);
    let texts: Vec<_> = items.iter().map(|e| e.0.as_str()).collect();
    assert!(
        texts.contains(&"Show Send to Return A Automation"),
        "{texts:?}"
    );
    assert!(
        texts.contains(&"Clear Send to Return A Automation"),
        "{texts:?}"
    );
}

#[test]
fn a_point_added_in_the_send_lane_is_saved_with_the_send_and_undo_removes_the_lane() {
    let mut sh = shell();
    let items = open_automation(&mut sh);
    let e = items
        .iter()
        .find(|e| e.0.starts_with("Create Send to"))
        .unwrap();
    click_entry(&mut sh, &e.2);
    // double click in the lane (below the 72 px track body) adds a point
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
    let y = 144.0 + rows[0].y + rows[0].base_h + (rows[0].height - rows[0].base_h) / 2.0;
    assert!(sh.app.double_click(g.hbar.x + 200.0, y));
    assert_eq!(sh.app.studio.tracks[0].lane.points().len(), 2);
    // with YAMAAR_LANE_PNG=<file> the picture is saved so a person can look at it (no pixel comparison is made)
    if let Ok(path) = std::env::var("YAMAAR_LANE_PNG") {
        sh.render();
        sh.save_png(&path).unwrap();
    }
    assert!(
        sh.app
            .studio
            .status_message
            .starts_with("Added Send to Return A point:"),
        "{}",
        sh.app.studio.status_message
    );
    sh.pump(Some(Duration::ZERO));
    let n = sh.project().unwrap().tracks[0].sends[0]
        .raw
        .get("automation")
        .and_then(|v| v.as_arr())
        .map_or(0, |a| a.len());
    assert_eq!(n, 2, "both points are in the file's send");
    assert!(sh.app.undo()); // the point
    assert!(sh.app.undo()); // the lane
    assert!(sh.app.studio.tracks[0].lane.sends[0].automation.is_empty());
}

#[test]
fn an_insert_parameter_lane_is_made_from_the_knob_value_named_shown_and_cleared() {
    let mut sh = shell();
    let items = open_automation(&mut sh);
    let comp = items.iter().find(|e| e.0 == "Compressor").unwrap().clone();
    sh.app.mouse_move(comp.2.x + 20.0, comp.2.y + 8.0);
    let params = sh.app.submenu_entries();
    assert!(
        params.len() >= 4,
        "the parameters of the insert: {params:?}"
    );
    let (name, _, rect) = params[1].clone();
    click_entry(&mut sh, &rect);
    let l = &sh.app.studio.tracks[0].lane;
    assert_eq!(l.param, AutoParam::Effect { slot: 0, param: 1 });
    assert!(l.show_automation);
    assert_eq!(l.points().len(), 1);
    assert!((l.points()[0].value - 0.5).abs() < 1e-4, "the knob's value");
    assert_eq!(sh.app.studio.lane_title(0), format!("Compressor - {name}"));
    assert!(sh
        .app
        .studio
        .status_message
        .contains("automation created on 'Vox'"));
    // the lane is marked "(automated)" and has a Clear entry; clearing removes it again
    let items = open_automation(&mut sh);
    let comp = items.iter().find(|e| e.0 == "Compressor").unwrap().clone();
    sh.app.mouse_move(comp.2.x + 20.0, comp.2.y + 8.0);
    let params = sh.app.submenu_entries();
    assert!(
        params.iter().any(|e| e.0 == format!("{name}  (automated)")),
        "{params:?}"
    );
    let clear = params
        .iter()
        .find(|e| e.0 == format!("Clear {name} Automation"))
        .expect("a Clear entry")
        .clone();
    click_entry(&mut sh, &clear.2);
    assert!(sh.app.studio.tracks[0].lane.effect_lanes.is_empty());
    assert!(sh
        .app
        .studio
        .status_message
        .ends_with("automation removed. The knob applies again."));
    assert!(sh.app.undo());
    assert_eq!(
        sh.app.studio.tracks[0].lane.effect_lanes.len(),
        1,
        "undo brings it back"
    );
}

#[test]
fn a_pattern_track_has_no_automation_menu() {
    let mut sh = shell();
    // a pattern track from the track list menu
    assert!(sh.app.context_click(400.0, 400.0));
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0.starts_with("Add pattern track"))
        .expect("the entry");
    assert!(sh.app.mouse_down(e.2.x + 10.0, e.2.y + 8.0));
    let row = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.lane.is_pattern)
        .unwrap();
    let y = 170.0 + 72.0 * row as f32;
    assert!(sh.app.context_click(420.0, y));
    let texts: Vec<_> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert!(!texts.iter().any(|t| t == "Automation"), "{texts:?}");
}

#[test]
fn the_volume_and_pan_entries_say_create_then_show_and_clear_says_what_it_did() {
    let mut sh = shell();
    let items = open_automation(&mut sh);
    let create = items
        .iter()
        .find(|e| e.0 == "Create Pan Automation")
        .expect("an empty pan lane offers Create")
        .2;
    click_entry(&mut sh, &create);
    let name = sh.app.studio.tracks[0].header.name.clone();
    assert_eq!(
        sh.app.studio.status_message,
        format!("Pan automation created for '{name}'. Double-click the lane to add points.")
    );
    // the lane has its first point, so the entry now says Show (and Clear is enabled)
    let items = open_automation(&mut sh);
    assert!(items.iter().any(|e| e.0 == "Show Pan Automation"));
    let clear = items
        .iter()
        .find(|e| e.0 == "Clear Pan Automation")
        .expect("Clear");
    assert!(clear.1, "Clear is enabled once the lane has points");
    let clear = clear.2;
    click_entry(&mut sh, &clear);
    assert_eq!(
        sh.app.studio.status_message,
        format!("Pan automation of '{name}' removed. The pan control applies again.")
    );
    assert!(sh.app.studio.tracks[0].lane.pan.is_empty());
}
