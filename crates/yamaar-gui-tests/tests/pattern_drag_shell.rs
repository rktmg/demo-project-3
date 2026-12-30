//! Dragging a Beat Station pattern chip onto the arrangement through the real shell (checkpoint 08cg): the drop on a pattern
//! track, on another row, outside the arrangement, a press that barely moves, and one undo step. AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-pdrag-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 5;
    sh.app.clear_history();
    sh
}

fn chip_centre(sh: &StudioShell, i: usize) -> (f32, f32) {
    let z = yamaar_ui::studio::lower_zone_rect();
    let names: Vec<String> = sh
        .app
        .studio
        .rack
        .patterns
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let r = yamaar_ui::beatstation::chip_rects(&names)[i];
    (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5)
}

/// Pointer y of the middle of track `row` in the arrangement.
fn row_y(sh: &StudioShell, row: usize) -> f32 {
    let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
    144.0 + rows[row].y + rows[row].height * 0.5
}

fn drag_chip(sh: &mut StudioShell, from: (f32, f32), to: (f32, f32)) {
    sh.app.mouse_down(from.0, from.1);
    sh.app.mouse_drag(from.0 + 20.0, from.1 - 20.0);
    sh.app.mouse_drag(to.0, to.1);
    sh.app.mouse_up_at(Some(to));
    sh.pump(Some(Duration::ZERO));
}

fn clips_of(sh: &StudioShell, id: i64) -> Vec<(usize, f64)> {
    sh.app
        .studio
        .clips
        .iter()
        .filter(|c| c.pattern == id)
        .map(|c| (c.row, c.start))
        .collect()
}

fn x_of_beat(beat: f64) -> f32 {
    yamaar_ui::studio::nav_geometry().hbar.x + (beat * 40.0) as f32
}

#[test]
fn a_drop_on_a_pattern_track_places_the_clip_there_at_the_snapped_beat_and_undo_removes_it() {
    let mut sh = shell();
    let id = sh.app.studio.rack.patterns[0].id;
    let row = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.lane.is_pattern)
        .expect("a pattern track");
    let before = clips_of(&sh, id).len();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    let from = chip_centre(&sh, 0);
    let to = (x_of_beat(8.0) + 1.0, row_y(&sh, row));
    drag_chip(&mut sh, from, to);
    let now = clips_of(&sh, id);
    assert_eq!(now.len(), before + 1);
    assert!(now.contains(&(row, 8.0)), "{now:?}");
    assert!(sh.app.undo());
    assert_eq!(clips_of(&sh, id).len(), before);
}

#[test]
fn a_drop_on_another_kind_of_row_goes_to_the_first_pattern_track() {
    let mut sh = shell();
    let id = sh.app.studio.rack.patterns[0].id;
    let prow = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.lane.is_pattern)
        .unwrap();
    let other = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| !t.lane.is_pattern)
        .unwrap();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    let from = chip_centre(&sh, 0);
    let to = (x_of_beat(4.0) + 1.0, row_y(&sh, other));
    drag_chip(&mut sh, from, to);
    assert!(clips_of(&sh, id).iter().any(|c| c.0 == prow && c.1 == 4.0));
    assert!(clips_of(&sh, id).iter().all(|c| c.0 == prow));
}

#[test]
fn a_drop_outside_the_arrangement_or_a_tiny_move_places_nothing() {
    let mut sh = shell();
    let id = sh.app.studio.rack.patterns[0].id;
    let before = clips_of(&sh, id).len();
    let from = chip_centre(&sh, 0);
    // dropped back on the Beat Station itself
    drag_chip(&mut sh, from, (from.0 + 40.0, from.1 + 60.0));
    assert_eq!(clips_of(&sh, id).len(), before);
    // pressed and released almost in place, even over the arrangement: no ghost, no clip
    sh.app.mouse_down(from.0, from.1);
    sh.app.mouse_drag(from.0 + 2.0, from.1 + 1.0);
    sh.app.mouse_up_at(Some((x_of_beat(4.0), 200.0)));
    assert_eq!(clips_of(&sh, id).len(), before);
}

#[test]
fn the_chip_is_still_selected_by_the_press() {
    let mut sh = shell();
    sh.app.studio.rack.add_pattern();
    sh.app.studio.rack.selected_pattern = sh.app.studio.rack.patterns[0].id;
    let want = sh.app.studio.rack.patterns[1].id;
    let c = chip_centre(&sh, 1);
    sh.app.mouse_down(c.0, c.1);
    sh.app.mouse_up();
    assert_eq!(sh.app.studio.rack.selected_pattern, want);
}
