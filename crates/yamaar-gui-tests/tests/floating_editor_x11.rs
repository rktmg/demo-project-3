//! The floating editor as a real window on X11: the window is opened, titled, moved, resized, closed and reopened by the
//! window system, and the presses are X events delivered through the client's own event queue (`Synthetic`). Runs under
//! a display (`xvfb-run -a cargo test --test floating_editor_x11`); without one the tests say they are skipped.
//! Linux / X11 only: the Windows and macOS back-ends are not exercised here.

#![cfg(all(unix, not(target_os = "macos")))]

use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::editorbar::{zone_control_rects, EDITOR_TABS, LOWER_TABS};
use yamaar_ui::studio::{
    full_editor_size, tab_strip_offset_x, tab_y, vw, FloatingView, PanelState,
};
use yamaar_window::{self as w, MouseButton, Synthetic};

fn have_display() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
}

/// A Studio shell whose main window is a real X11 window (1480 x 900) and whose editor may float.
fn shell() -> Option<StudioShell> {
    if !have_display() {
        eprintln!("SKIPPED: no DISPLAY (run under xvfb-run)");
        return None;
    }
    let cfg = w::WindowConfig {
        title: "YamAarStudio test".into(),
        width: 1480,
        height: 900,
        min_width: 1184,
        min_height: 576,
        ..Default::default()
    };
    let main = w::Window::open(&cfg).ok()?;
    let mut sh = StudioShell::headless(1480, 900)?;
    sh.window = Some(main);
    sh.enable_floating_windows();
    pump_for(&mut sh, 60);
    Some(sh)
}

/// Runs the event loop for `ms` milliseconds (what the frame loop does between frames).
fn pump_for(sh: &mut StudioShell, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        sh.pump(Some(Duration::from_millis(5)));
    }
}

fn panel(sh: &StudioShell) -> PanelState {
    sh.app.studio.panel
}

type Pick = fn((yamaar_gfx::Rect, yamaar_gfx::Rect, yamaar_gfx::Rect)) -> yamaar_gfx::Rect;

/// Presses one of the lower zone's controls with X events: in the main window while docked; in the floating window while
/// it floats, laid out for that window's logical size (`fw` x `fh`).
fn press_zone(sh: &mut StudioShell, pick: Pick, fw: f32, fh: f32) {
    let floating = panel(sh).floating;
    let r = if floating {
        let _v = FloatingView::enter(fw, fh);
        pick(zone_control_rects(tab_y(), vw()))
    } else {
        pick(zone_control_rects(tab_y(), vw()))
    };
    let (x, y) = ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
    let win = if floating {
        sh.floating_window_mut()
            .expect("the floating window is open")
    } else {
        sh.window.as_mut().expect("main window")
    };
    win.synthesize(Synthetic::MouseDown {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    win.synthesize(Synthetic::MouseUp {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    pump_for(sh, 80);
}

fn detach(sh: &mut StudioShell) {
    press_zone(sh, |(_, d, _)| d, 0.0, 0.0);
}

fn editor_button(sh: &mut StudioShell, i: usize) {
    let (_, _, tx, tw) = EDITOR_TABS[i];
    let win = sh.window.as_mut().unwrap();
    let (x, y) = ((tx + tw / 2.0) as i32, 56 + 14);
    win.synthesize(Synthetic::MouseDown {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    win.synthesize(Synthetic::MouseUp {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    pump_for(sh, 80);
}

fn floating_bounds(sh: &StudioShell) -> (i32, i32, u32, u32) {
    sh.floating_bounds_now()
        .expect("the floating window is open")
}

/// Runs the event loop until the floating window has closed (a close request is handled a few events later).
fn wait_closed(sh: &mut StudioShell) {
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if !sh.floating_window_open() {
            return;
        }
        pump_for(sh, 20);
    }
    panic!("the floating window did not close after its close request");
}

/// Runs the event loop until the window system confirms the floating window's client size `(w, h)`: a resize is
/// confirmed by a `ConfigureNotify` some events later, so the test waits for that rather than for a fixed time.
fn wait_confirmed(sh: &mut StudioShell, (w, h): (u32, u32)) {
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if sh.floating_confirmed_size() == Some((w, h)) {
            return;
        }
        pump_for(sh, 20);
    }
    panic!(
        "the window system never confirmed {w}x{h}; it reports {:?}",
        sh.floating_confirmed_size()
    );
}

#[test]
fn detach_opens_a_native_window_titled_after_the_editor_and_closing_it_docks_the_editor() {
    let Some(mut sh) = shell() else { return };
    sh.app.studio.open_page = 3; // Plugins
    detach(&mut sh);
    assert!(panel(&sh).floating && !panel(&sh).hidden);
    assert!(sh.floating_window_open(), "Detach opens a native window");
    assert_eq!(sh.floating_title(), "Plugins");
    assert!(
        sh.floating_painted_pixels().unwrap() > 1000,
        "the editor is painted into it"
    );

    // the window's own close button (WM_DELETE_WINDOW) docks the editor back
    sh.floating_window_mut().unwrap().request_close().unwrap();
    wait_closed(&mut sh);
    assert!(!sh.floating_window_open(), "closing the window closes it");
    assert!(!panel(&sh).floating, "and docks the editor back");
    assert!(!panel(&sh).hidden);
    assert_eq!(sh.app.studio.open_page, 3, "the same editor");
}

#[test]
fn a_floating_window_is_moved_and_resized_and_keeps_its_bounds_across_dock() {
    let Some(mut sh) = shell() else { return };
    detach(&mut sh);
    {
        let win = sh.floating_window_mut().unwrap();
        win.set_position(120, 160).unwrap();
        win.resize(900, 420).unwrap();
    }
    wait_confirmed(&mut sh, (900, 420));
    assert_eq!(
        floating_bounds(&sh),
        (120, 160, 900, 420),
        "the window system kept the move and the size"
    );

    // Dock with the window's own Dock button, pressed with X events
    press_zone(&mut sh, |(_, d, _)| d, 900.0, 420.0);
    assert!(!sh.floating_window_open());
    assert!(!panel(&sh).floating);

    // Detach again: the window comes back where it was, at the same size
    detach(&mut sh);
    assert_eq!(
        floating_bounds(&sh),
        (120, 160, 900, 420),
        "Dock keeps the floating bounds"
    );
}

#[test]
fn full_on_a_floating_window_takes_the_arrangement_area_and_full_off_restores_it() {
    let Some(mut sh) = shell() else { return };
    detach(&mut sh);
    {
        let win = sh.floating_window_mut().unwrap();
        win.set_position(50, 50).unwrap();
        win.resize(700, 300).unwrap();
    }
    wait_confirmed(&mut sh, (700, 300));
    assert_eq!(floating_bounds(&sh), (50, 50, 700, 300));

    press_zone(&mut sh, |(f, _, _)| f, 700.0, 300.0);
    assert!(panel(&sh).full && panel(&sh).floating);
    let (lw, lh) = full_editor_size();
    wait_confirmed(&mut sh, (lw.round() as u32, lh.round() as u32));
    let (_, _, w, h) = floating_bounds(&sh);
    assert_eq!(
        (w as f32, h as f32),
        (lw.round(), lh.round()),
        "Full: the arrangement area's size"
    );

    // Full off, pressed with the window's own Full button (laid out for its new size)
    press_zone(&mut sh, |(f, _, _)| f, lw.round(), lh.round());
    assert!(!panel(&sh).full);
    wait_confirmed(&mut sh, (700, 300));
    assert_eq!(
        floating_bounds(&sh),
        (50, 50, 700, 300),
        "Full off: the bounds before Full"
    );
}

#[test]
fn hide_closes_the_window_and_show_reopens_it_where_it_was() {
    let Some(mut sh) = shell() else { return };
    detach(&mut sh);
    {
        let win = sh.floating_window_mut().unwrap();
        win.set_position(200, 220).unwrap();
        win.resize(640, 380).unwrap();
    }
    wait_confirmed(&mut sh, (640, 380));
    press_zone(&mut sh, |(_, _, h)| h, 640.0, 380.0);
    assert!(
        panel(&sh).hidden && panel(&sh).floating,
        "hidden, still floating"
    );
    assert!(
        !sh.floating_window_open(),
        "Hide closes the floating window"
    );

    // the Editor Bar shows it again: the same editor in its window, not a copy
    let shown = sh.app.studio.open_page;
    editor_button(&mut sh, shown);
    assert!(sh.floating_window_open(), "Show reopens the window");
    assert_eq!(
        floating_bounds(&sh),
        (200, 220, 640, 380),
        "at its last bounds"
    );
}

#[test]
fn an_editor_bar_button_switches_the_floating_editor_and_retitles_its_window() {
    let Some(mut sh) = shell() else { return };
    sh.app.studio.open_page = 0; // Mixer
    detach(&mut sh);
    assert_eq!(sh.floating_title(), "Mixer");
    editor_button(&mut sh, 4); // Audio Editor, from the main window's Editor Bar
    assert_eq!(sh.app.studio.open_page, 4);
    assert!(sh.floating_window_open(), "switching keeps the window open");
    assert_eq!(sh.floating_title(), "Audio Editor");
}

#[test]
fn shrinking_to_the_480x200_floor_and_back_up_repaints_the_normal_layout() {
    // A real resize, through the window system: `resize()` asks for the new client size, `wait_confirmed` waits for
    // the `ConfigureNotify` the window manager sends back, and the shell repaints into `fe.canvas` at that confirmed
    // size (not an independently rendered probe at an assumed size) — `floating_painted_pixels` reads that same
    // canvas, so equal counts before and after mean the real runtime path produced the same layout again, not
    // something still sized or laid out for the shrunken window.
    let Some(mut sh) = shell() else { return };
    sh.app.studio.open_page = 0; // Mixer: the densest layout of the six, most likely to show a stuck small-window state
    detach(&mut sh);
    let win = sh.floating_window_mut().unwrap();
    win.resize(900, 420).unwrap();
    wait_confirmed(&mut sh, (900, 420));
    let normal_pixels = sh
        .floating_painted_pixels()
        .expect("the window is open and painted");
    assert!(
        normal_pixels > 1000,
        "the normal layout actually paints something"
    );

    let win = sh.floating_window_mut().unwrap();
    win.resize(480, 200).unwrap();
    wait_confirmed(&mut sh, (480, 200));
    assert!(
        sh.floating_painted_pixels().unwrap() > 0,
        "the 480x200 floor still paints something, not a blank window"
    );

    let win = sh.floating_window_mut().unwrap();
    win.resize(900, 420).unwrap();
    wait_confirmed(&mut sh, (900, 420));
    assert_eq!(
        sh.floating_painted_pixels(),
        Some(normal_pixels),
        "back at 900x420 the window repaints exactly the same layout it had before shrinking"
    );
}

#[test]
fn a_lower_tab_pressed_in_the_floating_window_switches_its_editor() {
    let Some(mut sh) = shell() else { return };
    sh.app.studio.open_page = 0;
    detach(&mut sh);
    let win = sh.floating_window_mut().unwrap();
    win.resize(1000, 500).unwrap();
    wait_confirmed(&mut sh, (1000, 500));
    // the Beat Station tab, in the floating window's own layout (its strip starts at the window's left edge)
    let (x, y) = {
        let _v = FloatingView::enter(1000.0, 500.0);
        let (_, _, tx, tw) = LOWER_TABS[5];
        ((tx - tab_strip_offset_x() + tw / 2.0) as i32, 15)
    };
    let win = sh.floating_window_mut().unwrap();
    win.synthesize(Synthetic::MouseDown {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    win.synthesize(Synthetic::MouseUp {
        x,
        y,
        button: MouseButton::Left,
    })
    .unwrap();
    pump_for(&mut sh, 120);
    assert_eq!(
        sh.app.studio.open_page, 5,
        "the tab pressed in the window opened Beat Station"
    );
    assert_eq!(sh.floating_title(), "Beat Station");
}

#[test]
fn repeated_detach_and_close_cycles_keep_working() {
    let Some(mut sh) = shell() else { return };
    for _ in 0..4 {
        detach(&mut sh);
        assert!(sh.floating_window_open());
        sh.floating_window_mut().unwrap().request_close().unwrap();
        wait_closed(&mut sh);
        assert!(!sh.floating_window_open());
        assert!(!panel(&sh).floating);
    }
}

#[test]
fn reopening_below_the_jucé_resize_floor_clamps_back_up_to_it() {
    // JUCE's `FloatingEditorWindow` constructor: `setResizeLimits (480, 200, 8192, 8192)`. A window shrunk below
    // that before it was docked (programmatic resize, unlike an interactive drag, is never clamped by the window
    // manager's size hints) must come back at the floor, not at the too-small bounds it was closed at.
    let Some(mut sh) = shell() else { return };
    detach(&mut sh);
    {
        let win = sh.floating_window_mut().unwrap();
        win.set_position(80, 90).unwrap();
        win.resize(300, 150).unwrap();
    }
    wait_confirmed(&mut sh, (300, 150));
    press_zone(&mut sh, |(_, d, _)| d, 300.0, 150.0); // Dock
    assert!(!sh.floating_window_open());

    detach(&mut sh);
    assert_eq!(
        floating_bounds(&sh),
        (80, 90, 480, 200),
        "reopens at the same position but no smaller than JUCE's 480 x 200 floor"
    );
}
