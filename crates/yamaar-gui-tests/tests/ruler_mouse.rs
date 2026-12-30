//! The ruler above the arrangement answers the mouse: a click puts the playhead there (and tells the engine), a drag scrubs
//! it, and while the loop is on the two edges of the loop range can be dragged. AUTOMATED headless; real mouse path.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::app::TransportRequest;

fn shell() -> StudioShell {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("yamaar-ruler-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("ruler", "Ruler");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("r.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.requests.clear();
    sh
}

fn x_of(sh: &StudioShell, beat: f64) -> f32 {
    let g = yamaar_ui::studio::nav_geometry();
    g.hbar.x + (beat * sh.app.studio.view.ppb - sh.app.studio.view.scroll_x) as f32
}

#[test]
fn a_click_on_the_ruler_moves_the_playhead_and_seeks_the_engine() {
    let mut sh = shell();
    sh.app.studio.snap_index = 3;
    let snap = sh.app.studio.snap_beats();
    let x = x_of(&sh, 8.0) + 1.0;
    assert!(sh.app.mouse_down(x, 130.0));
    sh.app.mouse_up_at(Some((x, 130.0)));
    let want = sh.app.studio.snap(8.0 + 1.0 / sh.app.studio.view.ppb);
    assert!(
        (sh.app.studio.view.playhead_beats - want).abs() < 1e-9,
        "{} vs {want} (snap {snap})",
        sh.app.studio.view.playhead_beats
    );
    assert!(sh
        .app
        .requests
        .iter()
        .any(|r| matches!(r, TransportRequest::Seek(b) if (*b - want).abs() < 1e-9)));
}

#[test]
fn dragging_along_the_ruler_scrubs_the_playhead() {
    let mut sh = shell();
    sh.app.studio.snap_index = 0; // snap off: exact
    let x0 = x_of(&sh, 2.0);
    sh.app.mouse_down(x0, 130.0);
    for beat in [3.0, 5.0, 9.5] {
        sh.app.mouse_drag(x_of(&sh, beat), 130.0);
    }
    sh.app.mouse_up_at(Some((x_of(&sh, 9.5), 130.0)));
    assert!((sh.app.studio.view.playhead_beats - 9.5).abs() < 1e-6);
    let seeks = sh
        .app
        .requests
        .iter()
        .filter(|r| matches!(r, TransportRequest::Seek(_)))
        .count();
    assert!(seeks >= 4, "every move seeks: {seeks}");
    // never before the start
    sh.app.mouse_down(x_of(&sh, 2.0), 130.0);
    sh.app
        .mouse_drag(yamaar_ui::studio::nav_geometry().hbar.x - 100.0, 130.0);
    sh.app.mouse_up();
    assert_eq!(sh.app.studio.view.playhead_beats, 0.0);
}

#[test]
fn the_loop_edges_drag_only_while_the_loop_is_on_and_keep_a_range() {
    let mut sh = shell();
    sh.app.studio.snap_index = 0;
    sh.app.studio.view.loop_start = 4.0;
    sh.app.studio.view.loop_end = 12.0;
    let before_playhead = sh.app.studio.view.playhead_beats;
    // loop off: a press near the edge is a plain playhead click
    sh.app.studio.header.loop_on = false;
    sh.app.studio.view.loop_on = false;
    sh.app.mouse_down(x_of(&sh, 12.0), 130.0);
    sh.app.mouse_up();
    assert_eq!(sh.app.studio.view.loop_end, 12.0);
    assert_ne!(sh.app.studio.view.playhead_beats, before_playhead);
    // loop on: the end edge follows the pointer and the engine hears the new range
    sh.app.studio.header.loop_on = true;
    sh.app.studio.view.loop_on = true;
    sh.app.requests.clear();
    sh.app.mouse_down(x_of(&sh, 12.0) + 2.0, 130.0);
    sh.app.mouse_drag(x_of(&sh, 16.0), 130.0);
    sh.app.mouse_up();
    assert!((sh.app.studio.view.loop_end - 16.0).abs() < 1e-6);
    assert!(sh.app.requests.iter().any(|r| matches!(r, TransportRequest::Loop { on: true, start, end } if *start == 4.0 && (*end - 16.0).abs() < 1e-6)));
    // the start edge cannot cross the end
    sh.app.mouse_down(x_of(&sh, 4.0), 130.0);
    sh.app.mouse_drag(x_of(&sh, 40.0), 130.0);
    sh.app.mouse_up();
    assert!(sh.app.studio.view.loop_start < sh.app.studio.view.loop_end);
    assert!(sh.app.studio.view.loop_end - sh.app.studio.view.loop_start >= 0.25 - 1e-9);
}
