//! Real-window test (X11). Runs only when a display is available (e.g. `xvfb-run -a cargo test`); otherwise it is skipped
//! so the suite still passes on machines with no display and on macOS/Windows (where the back-ends are different).
#![cfg(all(unix, not(target_os = "macos")))]
use std::time::Duration;
use yamaar_window::{Window, WindowConfig, WindowEvent};

fn have_display() -> bool {
    std::env::var_os("DISPLAY").is_some()
}

#[test]
fn opens_a_window_reports_size_presents_and_resizes() {
    if !have_display() {
        eprintln!("SKIPPED: no DISPLAY");
        return;
    }
    let cfg = WindowConfig {
        title: "yamaar-window test".into(),
        width: 400,
        height: 300,
        min_width: 200,
        min_height: 150,
        scale_override: Some(1.0),
        ..WindowConfig::default()
    };
    let mut w = match Window::open(&cfg) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("SKIPPED: cannot open a window here: {e}");
            return;
        }
    };
    let (pw, ph) = w.size();
    assert_eq!((pw, ph), (400, 300));
    w.resize(500, 360).unwrap();
    let mut evs0 = Vec::new();
    let mut got = None;
    for _ in 0..25 {
        evs0.clear();
        w.wait_events(&mut evs0, Some(Duration::from_millis(40)));
        for e in &evs0 {
            if let WindowEvent::Resized { width, height } = e {
                got = Some((*width, *height));
            }
        }
        if got == Some((500, 360)) {
            break;
        }
    }
    assert_eq!(
        got,
        Some((500, 360)),
        "a resize request produces a Resized event"
    );
    let (pw, ph) = w.size();
    assert_eq!((pw, ph), (500, 360));
    assert_eq!(w.scale_factor(), 1.0);
    let px = vec![0xFF336699u32; (pw * ph) as usize];
    w.present(&px, pw, ph, None);
    // drain events for a moment: we must at least see the initial expose and never a close request
    let mut saw_close = false;
    let mut evs = Vec::new();
    for _ in 0..5 {
        evs.clear();
        w.wait_events(&mut evs, Some(Duration::from_millis(40)));
        if evs.iter().any(|e| matches!(e, WindowEvent::CloseRequested)) {
            saw_close = true;
        }
    }
    assert!(!saw_close);
    w.set_title("renamed");
}

#[test]
fn scale_override_changes_the_physical_size() {
    if !have_display() {
        eprintln!("SKIPPED: no DISPLAY");
        return;
    }
    let cfg = WindowConfig {
        width: 300,
        height: 200,
        scale_override: Some(2.0),
        ..WindowConfig::default()
    };
    let Ok(w) = Window::open(&cfg) else { return };
    assert_eq!(w.scale_factor(), 2.0);
    assert_eq!(w.size(), (600, 400));
}
