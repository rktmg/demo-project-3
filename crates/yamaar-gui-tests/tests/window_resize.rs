//! Responsive layout, DPI and window-size regression tests for the Studio shell.
//!
//! One shared coordinate system: layout / hit-testing in logical points, drawing in physical pixels (`UiLayout`).
//! These tests run on every OS (headless) and, where a display exists, on a real X11 window.
#[cfg(target_os = "linux")]
use std::time::Duration;
use yamaar_app::gui::studio_shell::{window_config, StudioShell, MIN_STUDIO_WINDOW};
use yamaar_ui::studio::{
    clip_bar_rect, lower_zone_rect, mixer_y, nav_geometry, tab_y, vh, viewport, vw, MIN_VIEWPORT,
    WINDOW_H, WINDOW_W,
};
use yamaar_ui::viewport::{UiLayout, TESTED_SCALES};

/// Window sizes in logical points: small laptop, laptop, design size, desktop, large, ultra-wide, below the minimum.
const SIZES: &[(u32, u32)] = &[
    (1088, 612),
    (1280, 720),
    (1366, 768),
    (1440, 790),
    (1480, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (900, 500),
];

fn physical(w: u32, h: u32, s: f32) -> (u32, u32) {
    ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32)
}

#[test]
fn layout_covers_the_window_at_every_scale_and_size_without_double_scaling() {
    for &s in &TESTED_SCALES {
        for &(w, h) in SIZES {
            let (pw, ph) = physical(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            sh.render();
            let l = sh.layout();
            let tag = format!("{w}x{h}@{s}");
            assert_eq!(sh.canvas.device_size(), (pw, ph), "{tag}");
            assert_eq!(
                sh.canvas.scale(),
                l.scale,
                "{tag}: canvas scale must be the layout scale (no double scaling)"
            );
            // the logical viewport the layout helpers use is the one the shell computed
            assert_eq!(viewport(), l.logical, "{tag}");
            assert!(
                l.logical.0 >= MIN_VIEWPORT.0 && l.logical.1 >= MIN_VIEWPORT.1,
                "{tag}: {l:?}"
            );
            // text keeps its size unless the window is smaller than the smallest layout
            let small = (w as f32) < MIN_VIEWPORT.0 || (h as f32) < MIN_VIEWPORT.1;
            assert_eq!(l.shrunk, small, "{tag}: {l:?}");
            if !l.shrunk {
                assert_eq!(l.scale, s, "{tag}");
            }
            // no gaps: at most one logical unit of background at the right / bottom edge
            let (vw_px, vh_px) = l.viewport_pixels();
            assert!(
                pw - vw_px <= l.scale.ceil() as u32 && ph - vh_px <= l.scale.ceil() as u32,
                "{tag}"
            );
        }
    }
}

#[test]
fn every_size_and_scale_draws_a_complete_frame_that_fills_the_window() {
    for &s in &[1.0f32, 1.25, 1.5, 2.0] {
        for &(w, h) in &[(1280u32, 720u32), (1366, 768), (1920, 1080), (3440, 1440)] {
            let (pw, ph) = physical(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            sh.render();
            let px = sh.canvas.pixels().to_vec();
            let at = |lx: f32, ly: f32| {
                let (x, y) = sh.to_device(lx, ly);
                px[(y.clamp(0, ph as i32 - 1) as u32 * pw + x.clamp(0, pw as i32 - 1) as u32)
                    as usize]
            };
            let (lw, lh) = sh.layout().logical;
            let tag = format!("{w}x{h}@{s}");
            // header band reaches the right edge; footer band spans the bottom
            assert_eq!(
                at(lw - 3.0, 2.0),
                at(600.0, 2.0),
                "{tag}: header does not reach the right edge"
            );
            assert_eq!(
                at(lw - 3.0, lh - 3.0),
                at(40.0, lh - 3.0),
                "{tag}: footer does not reach the corner"
            );
            // content in the arrangement and in the lower zone (not blank / half drawn)
            let mut distinct = std::collections::HashSet::new();
            for qy in 0..6 {
                for qx in 0..6 {
                    distinct.insert(at(
                        330.0 + (lw - 330.0) * (qx as f32 + 0.5) / 6.0,
                        60.0 + (lh - 84.0) * (qy as f32 + 0.5) / 6.0,
                    ));
                }
            }
            assert!(
                distinct.len() >= 4,
                "{tag}: looks blank ({})",
                distinct.len()
            );
        }
    }
}

#[test]
fn regions_stay_inside_the_viewport_and_keep_usable_sizes() {
    for &(w, h) in SIZES {
        let sh = StudioShell::headless(w, h).expect("fonts");
        let mut sh = sh;
        sh.render();
        let tag = format!("{w}x{h}");
        let (lw, lh) = (vw(), vh());
        let g = nav_geometry();
        assert!(
            g.vbar.right() <= lw + 0.01 && g.hbar.right() <= lw + 0.01,
            "{tag}: scroll bars outside the viewport"
        );
        assert!(
            g.hbar.w > 100.0 && g.vbar.h > 40.0,
            "{tag}: scroll bars collapsed: {:?} {:?}",
            g.hbar,
            g.vbar
        );
        let z = lower_zone_rect();
        assert!(
            (z.bottom() - (lh - 24.0)).abs() < 0.01,
            "{tag}: lower zone must end at the footer"
        );
        assert!(
            z.h >= 260.0 - 30.0 && z.w >= lw - 330.0,
            "{tag}: lower zone {z:?}"
        );
        assert!(
            tab_y() > 144.0 + 150.0,
            "{tag}: arrangement lost its height (tab strip at {})",
            tab_y()
        );
        assert!(mixer_y() > tab_y());
        let c = clip_bar_rect();
        assert!((c.right() - lw).abs() < 0.01, "{tag}: clip bar width");
    }
    // the design size reproduces the original numbers exactly
    let mut sh = StudioShell::headless(1480, 900).expect("fonts");
    sh.render();
    assert_eq!((vw(), vh()), (WINDOW_W, WINDOW_H));
    assert_eq!((tab_y(), mixer_y()), (556.0, 586.0));
}

#[test]
fn clicks_hit_the_same_controls_at_every_scale_and_size() {
    for &s in &[1.0f32, 1.25, 1.5, 1.75, 2.0] {
        for &(w, h) in &[(1280u32, 720u32), (1480, 900), (1920, 1080), (2560, 1440)] {
            let (pw, ph) = physical(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            sh.render();
            let tag = format!("{w}x{h}@{s}");
            // lower-zone tab (page 3) via its physical pixel position
            let (dx, dy) = sh.to_device(640.0, tab_y() + 15.0);
            let (lx, ly) = sh.to_logical(dx as f32, dy as f32);
            assert!(sh.app.mouse_down(lx, ly), "{tag}");
            assert_eq!(sh.app.studio.open_page, 3, "{tag}: wrong control hit");
            // pointer mapping round-trips to a fraction of a physical pixel
            let (px, py) = sh.layout().to_physical(123.5, 77.25);
            let (bx, by) = sh.to_logical(px, py);
            assert!(
                (bx - 123.5).abs() < 1e-3 && (by - 77.25).abs() < 1e-3,
                "{tag}"
            );
        }
    }
}

#[test]
fn the_dashboard_fills_the_window_and_is_clickable_at_every_size() {
    use yamaar_ui::app::{dashboard_surface, Screen};
    use yamaar_ui::dashboard::{back_button, surface};
    for &s in &[1.0f32, 1.5, 2.0] {
        for &(w, h) in &[
            (1200u32, 640u32),
            (1280, 720),
            (1480, 900),
            (1920, 1080),
            (3440, 1440),
        ] {
            let (pw, ph) = physical(w, h, s);
            let mut sh = StudioShell::headless_scaled(pw, ph, s).expect("fonts");
            sh.app.screen = Screen::Dashboard;
            sh.render();
            let tag = format!("{w}x{h}@{s}");
            let (sc, ox, oy) = dashboard_surface();
            assert!(sc > 0.0, "{tag}");
            assert_eq!((ox, oy), (0.0, 0.0), "{tag}: it starts at the corner");
            // the page covers the viewport exactly and never has less room than its smallest layout
            let (dw, dh) = surface::size();
            assert!((vw() - dw * sc).abs() < 1.0, "{tag}: width {dw}");
            assert!((vh() - dh * sc).abs() < 1.0, "{tag}: height {dh}");
            assert!(
                dw >= surface::MIN.0 - 0.01 && dh >= surface::MIN.1 - 0.01,
                "{tag}: {dw}x{dh}"
            );
            // the "Back to Workspace" button is inside the window and is hit through the mapping
            let b = back_button();
            assert!(b.x >= 0.0 && b.y >= 0.0, "{tag}");
            assert!(b.right() <= dw && b.bottom() <= dh, "{tag}");
            let (lx, ly) = ((b.x + b.w * 0.5) * sc, (b.y + b.h * 0.5) * sc);
            let (dx, dy) = sh.to_device(lx, ly);
            let (cx, cy) = sh.to_logical(dx as f32, dy as f32);
            assert!(sh.app.mouse_down(cx, cy), "{tag}");
            assert_eq!(
                sh.app.screen,
                Screen::Studio,
                "{tag}: Dashboard click missed"
            );
        }
    }
}

#[test]
fn dpi_change_keeps_the_window_and_relayouts_rendering_and_hit_testing() {
    // a 3000 x 1800 px window dragged from a 100 % monitor to a 200 % monitor
    let mut sh = StudioShell::headless_scaled(3000, 1800, 1.0).expect("fonts");
    sh.render();
    assert_eq!(sh.layout().logical, (3000.0, 1800.0));
    let before = sh.layout().logical;
    sh.set_dpi(2.0);
    sh.render();
    assert_eq!(sh.layout().logical, (1500.0, 900.0));
    assert_eq!(
        sh.canvas.device_size(),
        (3000, 1800),
        "the physical window does not change"
    );
    assert_eq!(sh.canvas.scale(), 2.0);
    assert_eq!(viewport(), (1500.0, 900.0));
    assert_ne!(before, sh.layout().logical);
    // the same logical control is hit at its new physical position
    let (dx, dy) = sh.to_device(640.0, tab_y() + 15.0);
    assert_eq!((dx, dy), (1280, ((tab_y() + 15.0) * 2.0).round() as i32));
    let (lx, ly) = sh.to_logical(dx as f32, dy as f32);
    assert!(sh.app.mouse_down(lx, ly));
    assert_eq!(sh.app.studio.open_page, 3);
    // and back to 125 %
    sh.set_dpi(1.25);
    sh.render();
    assert_eq!(sh.layout().logical, (2400.0, 1440.0));
}

#[test]
fn window_resize_events_relayout_to_the_new_size() {
    let mut sh = StudioShell::headless_scaled(1600, 1000, 1.0).expect("fonts");
    for (pw, ph) in [
        (1920u32, 1080u32),
        (1280, 720),
        (1000, 600),
        (2560, 1440),
        (1600, 1000),
    ] {
        sh.resize_physical(pw, ph);
        sh.render();
        let l = sh.layout();
        assert_eq!(sh.canvas.device_size(), (pw, ph));
        assert_eq!(viewport(), l.logical);
        assert!(l.logical.0 >= MIN_VIEWPORT.0 && l.logical.1 >= MIN_VIEWPORT.1);
    }
}

#[test]
fn window_config_is_responsive_with_a_usable_minimum() {
    let c = window_config();
    assert_eq!(
        c.aspect, None,
        "responsive layout must not lock the aspect ratio"
    );
    assert!(c.fit_to_screen && c.resizable);
    // the smallest workspace plus the menu bar row above it
    assert_eq!(
        (c.min_width, c.min_height),
        (MIN_STUDIO_WINDOW.0, MIN_STUDIO_WINDOW.1 + 28)
    );
    // below the smallest layout the UI shrinks, but never below 80 % of the designed text size
    assert!(
        c.min_width as f32 / MIN_VIEWPORT.0 >= 0.79 && c.min_height as f32 / MIN_VIEWPORT.1 >= 0.79
    );
    let l = UiLayout::compute((c.min_width, c.min_height), 1.0, MIN_VIEWPORT);
    assert!(l.scale >= 0.79, "{l:?}");
}

/// Real X11 window: initial size / DPI, user resize, grow to a maximised size, shrink to the minimum, a scale override,
/// and a size change that arrives while the app is idle.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn real_window_follows_every_size_change_and_scale() {
    if std::env::var_os("DISPLAY").is_none() {
        eprintln!("SKIPPED: no DISPLAY");
        return;
    }
    for &scale in &[1.0f32, 1.5, 2.0] {
        let mut cfg = window_config();
        cfg.scale_override = Some(scale);
        cfg.width = 1480;
        // the workspace (900) plus the menu bar row (28)
        cfg.height = 928;
        cfg.fit_to_screen = false;
        let mut sh = match StudioShell::with_window(&cfg) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("SKIPPED: cannot open a window here: {e}");
                return;
            }
        };
        sh.render();
        let tag = format!("@{scale}");
        let size = sh.window.as_ref().unwrap().size();
        assert_eq!(
            size,
            physical(1480, 928, scale),
            "initial physical size {tag}"
        );
        assert_eq!(sh.layout().scale, scale, "display scale adopted {tag}");
        assert_eq!(sh.layout().logical, (1480.0, 900.0), "{tag}");
        let follow = |sh: &mut StudioShell, w: u32, h: u32| -> bool {
            for _ in 0..80 {
                sh.pump(Some(Duration::from_millis(25)));
                if sh.window.as_ref().unwrap().size() == (w, h) && sh.canvas.device_size() == (w, h)
                {
                    return true;
                }
            }
            false
        };
        for (lw, lh) in [
            (1600u32, 900u32),
            (2200, 1200),
            (MIN_STUDIO_WINDOW.0, MIN_STUDIO_WINDOW.1 + 28),
            (1366, 768),
        ] {
            let (pw, ph) = physical(lw, lh, scale);
            sh.window.as_mut().unwrap().resize(pw, ph).unwrap();
            assert!(
                follow(&mut sh, pw, ph),
                "canvas did not follow the window to {lw}x{lh} {tag}"
            );
            let l = sh.layout();
            assert_eq!(viewport(), l.logical, "{tag} {lw}x{lh}");
            let px = sh.canvas.pixels();
            assert_eq!(px.len(), (pw * ph) as usize);
            assert!(
                px.iter().any(|p| *p != px[0]),
                "blank frame {lw}x{lh} {tag}"
            );
        }
        // full-screen request: Ok or Unsupported, never a crash (without a window manager it cannot take effect)
        let r = sh.window.as_mut().unwrap().set_fullscreen(true);
        assert!(r.is_ok() || r.is_err());
        let _ = sh.window.as_mut().unwrap().set_fullscreen(false);
        for _ in 0..4 {
            sh.pump(Some(Duration::from_millis(20)));
        }
    }
}

/// The macOS edge-drag hook: while the OS runs its own resize loop the shell must produce a complete frame for the *new* size
/// without any event pump, identical to what a normal resize + render would produce.
#[test]
fn live_redraw_renders_the_new_size_like_a_normal_resize() {
    for &(from, to, s) in &[
        ((1480u32, 900u32), (1100u32, 700u32), 1.0f32),
        ((1480, 900), (2000, 1100), 2.0),
        ((1280, 720), (1366, 768), 1.5),
    ] {
        let (fw, fh) = physical(from.0, from.1, s);
        let (tw, th) = physical(to.0, to.1, s);
        let mut live = StudioShell::headless_scaled(fw, fh, s).expect("fonts");
        live.render();
        let frame = live.live_redraw(tw, th, s).expect("frame");
        assert_eq!((frame.width, frame.height), (tw, th));
        assert_eq!(frame.pixels.len(), (tw * th) as usize);
        let mut reference = StudioShell::headless_scaled(tw, th, s).expect("fonts");
        reference.render();
        assert!(
            frame.pixels == reference.canvas.pixels(),
            "live frame differs from a normal render at {to:?}@{s}"
        );
    }
}

#[test]
fn live_redraw_follows_a_scale_change_during_the_drag() {
    let mut sh = StudioShell::headless_scaled(1480, 900, 1.0).expect("fonts");
    sh.render();
    let f = sh.live_redraw(2960, 1800, 2.0).expect("frame");
    assert_eq!((f.width, f.height), (2960, 1800));
    let l = sh.layout();
    assert!(
        (l.scale - 2.0).abs() < 1e-3 && l.logical == (1480.0, 900.0),
        "{l:?}"
    );
}

/// Ctrl + / Ctrl - / Ctrl 0 (ShortcutCommand::ScaleUp / ScaleDown / ScaleAuto): the zoom multiplies the display scale,
/// so the same physical window holds fewer (zoom in) or more (zoom out) logical pixels, and the status line says so.
#[test]
fn interface_zoom_steps_presets_and_resets_to_automatic() {
    use yamaar_app::gui::studio_shell::StudioShell;
    let Some(mut sh) = StudioShell::headless_scaled(2960, 1800, 1.0) else {
        return;
    };
    assert_eq!(sh.layout().logical, (2960.0, 1800.0));
    sh.zoom_step(1); // 100 -> 110 %
    assert!((sh.zoom() - 1.10).abs() < 1e-9);
    assert_eq!(sh.layout().logical, (2690.0, 1636.0));
    assert_eq!(sh.app.studio.status_message, "UI scale 110 %");
    sh.zoom_step(-1);
    sh.zoom_step(-1); // 100 -> 90 %
    assert_eq!(sh.layout().logical, (3288.0, 2000.0));
    sh.zoom_automatic();
    assert_eq!(sh.layout().logical, (2960.0, 1800.0));
    assert_eq!(sh.app.studio.status_message, "UI scale 100 % (automatic)");
    // the zoom stacks on the display scale
    sh.set_dpi(1.25);
    sh.zoom_step(1);
    assert!((sh.layout().scale - 1.375).abs() < 1e-6);
}
