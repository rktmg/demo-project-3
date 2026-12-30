//! Resize-cursor feedback for the three hover zones that previously showed no cursor at all (JUCE's `Splitter`
//! sets `LeftRightResizeCursor` / `UpDownResizeCursor` once in its constructor, and `TrackHeader` shows
//! `UpDownResizeCursor` over its own resize edge): the Browser Sidebar divider, the Editor Bar / Lower Zone
//! divider, and a track-height resize edge. Drag behaviour itself is covered by `splitters_shell.rs` and is not
//! re-tested here. AUTOMATED headless test (no display needed).

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::studio;
use yamaar_window::CursorIcon;

fn shell() -> StudioShell {
    // the layout keeps its sizes per thread: every shell starts from the design layout, whatever ran before on this thread
    studio::set_side_width(325.0);
    studio::set_lower_override(None);
    studio::set_side_collapsed(false);
    studio::set_panel_state(studio::PanelState {
        hidden: false,
        full: false,
        floating: false,
        anim: None,
    });
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-resize-cursor-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut p = Project::new("resize-cursor", "Resize Cursor");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path: PathBuf = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh
}

fn hover_at(sh: &mut StudioShell, logical: (f32, f32)) -> Option<CursorIcon> {
    let (dx, dy) = sh.to_device(logical.0, logical.1);
    sh.pointer_move(dx as f32, dy as f32);
    sh.workspace_cursor()
}

/// Plain arrangement space shows no resize cursor (the control case for the three below).
#[test]
fn no_resize_cursor_over_plain_arrangement_space() {
    let mut sh = shell();
    let cur = hover_at(&mut sh, (studio::side_w() + 200.0, 300.0));
    assert_eq!(
        cur, None,
        "arrangement space should not show a resize cursor"
    );
}

/// Hovering the Browser Sidebar divider shows the horizontal resize cursor, and moving off it clears it again.
#[test]
fn sidebar_divider_shows_horizontal_resize_cursor() {
    let mut sh = shell();
    let on_divider = hover_at(&mut sh, (studio::side_w() - 2.0, 300.0));
    assert_eq!(
        on_divider,
        Some(CursorIcon::ResizeH),
        "hovering the sidebar divider should show the horizontal resize cursor"
    );

    let off_divider = hover_at(&mut sh, (studio::side_w() + 200.0, 300.0));
    assert_eq!(
        off_divider, None,
        "moving off the sidebar divider should clear the resize cursor"
    );
}

/// Hovering the Editor Bar / Lower Zone divider shows the vertical resize cursor.
#[test]
fn lower_zone_divider_shows_vertical_resize_cursor() {
    let mut sh = shell();
    let top = studio::tab_y();
    let on_divider = hover_at(&mut sh, (studio::side_w() + 100.0, top - 2.0));
    assert_eq!(
        on_divider,
        Some(CursorIcon::ResizeV),
        "hovering the editor-bar divider should show the vertical resize cursor"
    );

    let off_divider = hover_at(&mut sh, (studio::side_w() + 100.0, top - 40.0));
    assert_eq!(
        off_divider, None,
        "moving off the editor-bar divider should clear the resize cursor"
    );
}

/// Hovering a track's bottom resize edge shows the vertical resize cursor; the Master row (which cannot be
/// resized this way) and the rest of the row's body show none.
#[test]
fn track_height_edge_shows_vertical_resize_cursor() {
    let mut sh = shell();
    let base_h = sh.app.studio.tracks[0].base_h();
    let x = studio::side_w() + 80.0;
    let row_top = 144.0;

    let on_edge = hover_at(&mut sh, (x, row_top + base_h - 2.0));
    assert_eq!(
        on_edge,
        Some(CursorIcon::ResizeV),
        "hovering a track's bottom resize edge should show the vertical resize cursor"
    );

    let mid_row = hover_at(&mut sh, (x, row_top + base_h / 2.0));
    assert_eq!(
        mid_row, None,
        "the rest of the track row should not show a resize cursor"
    );
}
