//! Step 2 of the UI/UX campaign: resizing a Track List lane down toward its floor must shrink R / M / S and the
//! Volume / Pan knobs responsively (never clip or hide them outright, matching `TrackHeader::resized`'s own
//! `jmin(20, row2.getHeight())` / `showKnobs = knob >= 12`) rather than letting the fixed-size row run past the header
//! and get clipped. Through the real shell with real mouse events, in both Studio Mode and Beat Lab Mode. AUTOMATED
//! headless tests.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Canvas;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;
use yamaar_ui::studio::{self, side_w};
use yamaar_ui::tracklist::HEADER_W;

const TOP0: f32 = 144.0; // window y of the first (non-Master) track's header, a fresh/unscrolled list

fn shell(name: &str) -> StudioShell {
    studio::set_side_width(325.0);
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "yamaar-tl-resize-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("tl", "Tl");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Keys", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// Drags track `i`'s bottom resize edge so its body ends up `target` tall (before the 44..200 clamp).
fn resize_track(sh: &mut StudioShell, top: f32, from_h: f32, target: f32) {
    let x = side_w() + 40.0;
    sh.app.mouse_down(x, top + from_h - 2.0); // inside the bottom 4 px resize zone
    sh.app.mouse_drag(x, top + target - 2.0);
    sh.app.mouse_up_at(Some((x, top + target - 2.0)));
}

/// Clicks where the FIRST row2 button is drawn and reports whether it toggled: `R` (Arm) where `show_arm` is true, as R is drawn
/// before M/S, else `M` (Mute). Row2 starts 29 px below the header's top (`base.y=3` + row1's 22 px + the 4 px gap); clicking
/// 2 px into it stays clear of the bottom resize zone at every height this file tests.
fn mute_button_hit(sh: &mut StudioShell, top: f32) -> bool {
    first_row2_button_hit(sh, 0, top)
}

fn first_row2_button_hit(sh: &mut StudioShell, row: usize, top: f32) -> bool {
    let show_arm = sh.app.studio.tracks[row].header.show_arm;
    let before = if show_arm {
        sh.app.studio.tracks[row].header.armed
    } else {
        sh.app.studio.tracks[row].header.mute
    };
    sh.app.mouse_down(side_w() + 9.0, top + 31.0);
    sh.app.mouse_up_at(Some((side_w() + 9.0, top + 31.0)));
    let after = if show_arm {
        sh.app.studio.tracks[row].header.armed
    } else {
        sh.app.studio.tracks[row].header.mute
    };
    after != before
}

mod responsive_row2 {
    use super::*;

    #[test]
    fn the_arm_button_stays_clickable_from_the_resize_floor_to_the_max_height() {
        {
            // 44 = the resize floor (`jlimit(44, 200, ..)`, row2 shrunk to its 12 px knob-visibility floor), 52 = where
            // row2 first reaches its full, unclamped 20 px again, 72 = the unresized default, 200 = the resize ceiling.
            for h in [44.0, 50.0, 52.0, 72.0, 200.0] {
                let mut sh = shell("mute");
                resize_track(&mut sh, TOP0, 72.0, h);
                assert!(
                    (sh.app.studio.tracks[0].height - h).abs() < 1.0,
                    "h={h}: resize must land at the requested height"
                );
                assert!(
                    mute_button_hit(&mut sh, TOP0),
                    "h={h}: the first R/M/S button must still be exactly where it is drawn"
                );
            }
        }
    }

    #[test]
    fn resizing_the_first_lane_moves_the_seconds_top_by_the_same_amount_no_overlap() {
        {
            for h in [44.0, 56.0, 100.0] {
                let mut sh = shell("neighbour");
                resize_track(&mut sh, TOP0, 72.0, h);
                let new_h = sh.app.studio.tracks[0].height;
                let second_top = TOP0 + new_h;
                // the second lane's own Mute button must now be exactly here: proves the row stack reflows with no
                // gap and no overlap, whatever the first lane's new (possibly very small) height.
                assert!(
                    mute_button_hit_row(&mut sh, 1, second_top),
                    "h={h}: the second lane must start exactly where the first one ends"
                );
            }
        }
    }

    fn mute_button_hit_row(sh: &mut StudioShell, row: usize, top: f32) -> bool {
        super::first_row2_button_hit(sh, row, top)
    }

    #[test]
    fn the_resize_handle_itself_keeps_working_after_shrinking_to_the_floor() {
        {
            let mut sh = shell("rehandle");
            resize_track(&mut sh, TOP0, 72.0, 44.0);
            assert!((sh.app.studio.tracks[0].height - 44.0).abs() < 1.0);
            // from the new (smaller) height, resize again, back up past the default
            resize_track(&mut sh, TOP0, 44.0, 90.0);
            assert!(
                (sh.app.studio.tracks[0].height - 90.0).abs() < 1.0,
                "a second resize from the shrunk height must still work"
            );
        }
    }

    /// At the resize floor, the Volume and Pan knobs (`show_knobs: true`, `COMPACT_BASE_H` not reached — this is the
    /// adaptive non-compact layout, not the one-row compact layout) must still be painted, at their shrunk 12 px size,
    /// not merely left in the model but invisible: their drawn pixels must actually change when the volume value does.
    #[test]
    fn volume_and_pan_knobs_are_still_painted_at_the_resize_floor() {
        let mut sh = shell("knobs");
        resize_track(&mut sh, TOP0, 72.0, 44.0);
        assert!((sh.app.studio.tracks[0].height - 44.0).abs() < 1.0);
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        // row2_h = (44 - 6 - 22 - 4).clamp(0, 20) = 12 px: row2 (R/M/S and the knobs) occupies local y in [29, 41).
        // Scan that whole strip rather than pin an exact knob x: wherever it lands, it must still be drawn.
        let render = |vol: f32| {
            let mut sh2 = shell("knobs-render");
            resize_track(&mut sh2, TOP0, 72.0, 44.0);
            sh2.app.studio.tracks[0].header.volume = vol;
            let mut c = Canvas::new(1480, 900, 1.0);
            c.begin_frame(None);
            yamaar_ui::studio::draw_studio(&mut c, &p, &sh2.app.theme, &f, &sh2.app.studio);
            c
        };
        let low = render(0.0);
        let high = render(1.25);
        let x0 = (side_w() + 5.0) as u32;
        let x1 = (side_w() + HEADER_W) as u32;
        let (y0, y1) = ((TOP0 + 29.0) as u32, (TOP0 + 41.0) as u32);
        let mut differs = false;
        for y in y0..y1 {
            for x in x0..x1 {
                if low.pixmap().get(x, y) != high.pixmap().get(x, y) {
                    differs = true;
                }
            }
        }
        assert!(
            differs,
            "the Volume knob must still be drawn (and reflect its value) at the resize floor, not clipped away"
        );
        let _ = sh; // the fixture above is only needed to assert the resize landed at 44 first
    }
}
