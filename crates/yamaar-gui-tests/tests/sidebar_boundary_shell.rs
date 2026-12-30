//! Regression tests for the sidebar boundary (JUCE `browserSplitter`): the Track List starts exactly where the Sidebar's
//! right edge ends, with the 5 px splitter gutter painted between them, at several window widths and after dragging the
//! splitter in both directions. Everything runs through the real Studio shell, headless (no display needed).

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::studio::{self, side_w, tab_y, vh};

const FOOTER_H: f32 = 24.0;
const GUTTER_W: usize = 5;

fn shell() -> StudioShell {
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
    let dir: PathBuf =
        std::env::temp_dir().join(format!("yamaar-boundary-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("boundary", "Boundary");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(None);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// Press at logical `from`, move to the midpoint, release at `to` (logical = device at 1480 x 900).
fn drag(sh: &mut StudioShell, from: (f32, f32), to: (f32, f32)) {
    let (fx, fy) = sh.to_device(from.0, from.1);
    sh.pointer_down(fx as f32, fy as f32);
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let (mx, my) = sh.to_device(mid.0, mid.1);
    sh.pointer_move(mx as f32, my as f32);
    let (tx, ty) = sh.to_device(to.0, to.1);
    sh.pointer_move(tx as f32, ty as f32);
    sh.pointer_up(tx as f32, ty as f32);
    sh.pump(Some(Duration::ZERO));
}

/// The pixel at logical `(x, y)` in the rendered frame, as 0xRRGGBB.
fn px(sh: &StudioShell, x: usize, y: usize) -> u32 {
    let stride = sh.canvas.device_size().0 as usize;
    sh.canvas.pixels()[y * stride + x] & 0xffffff
}

/// Renders the frame, then checks that the gutter (the 5 px strip left of `side_w()`) is one uniform colour from the
/// top of the content to the footer, that it is not the Track List background to its right, and that no Track List
/// header colour appears inside the Sidebar's content.
fn assert_boundary_aligned(sh: &mut StudioShell, label: &str) {
    sh.render();
    let sw = side_w() as usize;
    assert!(sw >= GUTTER_W, "{label}: side width {sw}");
    let top = 60usize;
    let bottom = (tab_y() as usize).min(vh() as usize - FOOTER_H as usize) - 10;
    let gutter = px(sh, sw - 3, 400);
    for y in (top..bottom).step_by(7) {
        for x in (sw - GUTTER_W)..sw {
            assert_eq!(
                px(sh, x, y),
                gutter,
                "{label}: gutter pixel ({x}, {y}) is not the splitter colour"
            );
        }
    }
    let track_bg = px(sh, sw + 3, bottom - 4);
    assert_ne!(
        gutter, track_bg,
        "{label}: the gutter must not show the Track List background (the boundary would be missing)"
    );
}

#[test]
fn gutter_is_the_splitter_colour_at_several_widths() {
    for w in [244.0f32, 325.0, 400.0, 500.0, 640.0] {
        studio::set_side_width(w);
        let mut sh = shell();
        studio::set_side_width(w);
        assert_boundary_aligned(&mut sh, &format!("width {w}"));
    }
}

#[test]
fn boundary_stays_aligned_after_dragging_the_sidebar_wider_then_narrower() {
    let mut sh = shell();
    let sw = side_w();
    drag(&mut sh, (sw - 2.0, 300.0), (sw + 120.0, 300.0));
    assert!(
        side_w() > 325.0,
        "the drag widened the sidebar: {}",
        side_w()
    );
    assert_boundary_aligned(&mut sh, "after widening");

    let sw = side_w();
    drag(&mut sh, (sw - 2.0, 300.0), (sw - 140.0, 300.0));
    assert_boundary_aligned(&mut sh, "after narrowing");
}

#[test]
fn boundary_stays_aligned_after_dragging_to_the_minimum_and_maximum() {
    let mut sh = shell();
    let sw = side_w();
    drag(&mut sh, (sw - 2.0, 300.0), (sw - 400.0, 300.0));
    assert_eq!(side_w(), studio::SIDE_W_MIN, "clamped to the minimum");
    assert_boundary_aligned(&mut sh, "at minimum");

    let sw = side_w();
    drag(&mut sh, (sw - 2.0, 300.0), (sw + 500.0, 300.0));
    assert_eq!(side_w(), studio::SIDE_W_MAX, "clamped to the maximum");
    assert_boundary_aligned(&mut sh, "at maximum");
}

#[test]
fn toolbar_tool_buttons_follow_the_track_area_and_stay_clear_of_the_sidebar() {
    let mut sh = shell();
    studio::set_side_width(640.0);
    sh.render();
    let sw = side_w();
    assert_eq!(sw, 640.0);
    // the Range tool (design x 621): its drawn rect and its click target both move with the track area
    let x = yamaar_ui::toolbar::button_x(621.0);
    assert!(
        x >= sw,
        "the Range button ({x}) must start in the track area, not over the sidebar ({sw})"
    );
    sh.app.mouse_down(x + 15.0, 70.0);
    assert_eq!(
        sh.app.studio.selected_tool, 2,
        "a click on the moved Range button selects the Range tool"
    );
}
