//! `yamaar-gui --selftest`: opens a REAL native window, drives it with synthetic mouse/keyboard input delivered through the
//! window system's own event queue, and checks that the whole stack (window → events → UI → layout → renderer → present) reacts.
//! The X11 and the Win32 back-end can synthesise input, so this self-test runs on Linux (e.g. under Xvfb) and on Windows (and under
//! Wine); on macOS every check that needs input fails.

use std::time::{Duration, Instant};

use yamaar_gfx::Point;
use yamaar_ui::{Dropdown, Label, TextInput, Theme};
use yamaar_window::{Key, Modifiers, MouseButton, Synthetic, WindowConfig};

use super::shell::Shell;

struct Report {
    failed: u32,
}
impl Report {
    fn check(&mut self, ok: bool, what: &str) {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed += 1;
        }
    }
}

fn pump_until(sh: &mut Shell, timeout_ms: u64, mut cond: impl FnMut(&mut Shell) -> bool) -> bool {
    let start = Instant::now();
    loop {
        sh.step(false);
        if cond(sh) {
            return true;
        }
        if start.elapsed() > Duration::from_millis(timeout_ms) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn settle(sh: &mut Shell, ms: u64) {
    let _ = pump_until(sh, ms, |_| false);
}

fn phys(sh: &Shell, p: Point) -> (i32, i32) {
    let s = sh.canvas.scale();
    ((p.x * s).round() as i32, (p.y * s).round() as i32)
}

fn send(sh: &mut Shell, s: Synthetic) -> bool {
    matches!(sh.window.as_mut().map(|w| w.synthesize(s)), Some(Ok(())))
}

fn click(sh: &mut Shell, p: Point) -> bool {
    let (x, y) = phys(sh, p);
    let ok = send(sh, Synthetic::MouseMove { x, y })
        && send(
            sh,
            Synthetic::MouseDown {
                x,
                y,
                button: MouseButton::Left,
            },
        )
        && send(
            sh,
            Synthetic::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            },
        );
    settle(sh, 60);
    ok
}

fn key(sh: &mut Shell, k: Key, mods: Modifiers) {
    send(sh, Synthetic::KeyDown { key: k, mods });
    send(sh, Synthetic::KeyUp { key: k, mods });
    settle(sh, 25);
}

pub fn run(out: Option<&str>) -> i32 {
    let cfg = WindowConfig {
        title: "YamAarStudio self-test".into(),
        width: 1280,
        height: 800,
        min_width: super::MIN_WINDOW.0,
        min_height: super::MIN_WINDOW.1,
        ..WindowConfig::default()
    };
    let mut sh = match Shell::with_window(&cfg, Theme::studio()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("selftest: cannot open a window: {e}");
            return 2;
        }
    };
    let mut r = Report { failed: 0 };
    settle(&mut sh, 200);
    sh.render_and_present();
    let scale = sh.canvas.scale();
    let (pw, ph) = sh.window.as_ref().map_or((0, 0), |w| w.size());
    println!("window opened: {pw}x{ph} physical px, scale factor {scale}");
    r.check(pw > 0 && ph > 0, "1. a real native window opened");
    r.check(
        sh.canvas.device_size() == (pw, ph),
        "2. the renderer's frame buffer matches the window size",
    );
    r.check(
        sh.ui.rect(sh.demo.ids.root_panel).w > 0.0,
        "3. layout produced a non-empty tree",
    );
    let first_pixel_drawn = sh.canvas.pixels().iter().any(|&p| p != 0);
    r.check(
        first_pixel_drawn,
        "4. the renderer drew pixels and they were presented",
    );
    let theme_ok = sh.ui.theme().name == "Studio";
    r.check(theme_ok, "5. theme applied (Studio)");

    // Mouse: click Play.
    let play = sh.ui.rect(sh.demo.ids.play).center();
    r.check(
        click(&mut sh, play),
        "6a. synthetic mouse click delivered through the window system",
    );
    r.check(
        pump_until(&mut sh, 1000, |s| s.demo.state.borrow().playing),
        "6b. mouse click on the Play button toggled playback state",
    );
    settle(&mut sh, 300);
    r.check(
        sh.demo.state.borrow().playhead_beats > 6.5,
        "6c. the animation advanced the playhead (selective redraw loop)",
    );
    click(&mut sh, play);
    r.check(
        !sh.demo.state.borrow().playing,
        "6d. second click paused again",
    );

    // Keyboard: BPM field.
    let bpm = sh.ui.rect(sh.demo.ids.bpm).center();
    click(&mut sh, bpm);
    r.check(
        sh.ui.focused() == Some(sh.demo.ids.bpm),
        "7a. clicking the text input gives it keyboard focus",
    );
    key(
        &mut sh,
        Key::Char('a'),
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    for c in ['1', '4', '0'] {
        key(&mut sh, Key::Char(c), Modifiers::default());
    }
    let typed = sh
        .ui
        .get::<TextInput>(sh.demo.ids.bpm)
        .map(|t| t.text().to_string())
        .unwrap_or_default();
    r.check(
        typed == "140",
        &format!("7b. keyboard typing replaced the selection (field shows '{typed}')"),
    );
    key(&mut sh, Key::Enter, Modifiers::default());
    r.check(
        (sh.demo.state.borrow().bpm - 140.0).abs() < 1e-3,
        "7c. Enter submitted the new tempo",
    );

    // Tab focus traversal.
    let before = sh.ui.focused();
    key(&mut sh, Key::Tab, Modifiers::default());
    r.check(
        sh.ui.focused() != before && sh.ui.focused().is_some(),
        "8. Tab moved keyboard focus to the next widget",
    );

    // Dropdown + popup keyboard navigation.
    let snap = sh.ui.rect(sh.demo.ids.snap).center();
    click(&mut sh, snap);
    r.check(
        sh.ui.popup_open(),
        "9a. clicking the drop-down opened its popup menu",
    );
    key(&mut sh, Key::Down, Modifiers::default());
    key(&mut sh, Key::Enter, Modifiers::default());
    let sel = sh
        .ui
        .get::<Dropdown>(sh.demo.ids.snap)
        .map_or(0, |d| d.selected());
    r.check(
        !sh.ui.popup_open() && sel == 1,
        &format!("9b. keyboard chose an item (selected index {sel})"),
    );

    // Window resize updates the layout.
    let before = sh.ui.rect(sh.demo.ids.playlist);
    let new_w = (1220.0 * scale) as u32;
    let new_h = (680.0 * scale) as u32;
    if let Some(w) = sh.window.as_mut() {
        let _ = w.resize(new_w, new_h);
    }
    let resized = pump_until(&mut sh, 1500, |s| s.canvas.device_size() == (new_w, new_h));
    r.check(
        resized,
        "10a. the window system resized the window and the renderer followed",
    );
    let after = sh.ui.rect(sh.demo.ids.playlist);
    r.check(
        after.w < before.w && after.h < before.h,
        &format!(
            "10b. layout containers resized (playlist {:.0}x{:.0} -> {:.0}x{:.0} logical px)",
            before.w, before.h, after.w, after.h
        ),
    );
    let size_text = sh
        .ui
        .get::<Label>(sh.demo.ids.size_label)
        .map(|l| l.text().to_string())
        .unwrap_or_default();
    r.check(
        size_text.starts_with("1220 x 680"),
        &format!("10c. the status bar shows the new size ('{size_text}')"),
    );
    let root = sh.ui.rect(sh.demo.ids.root_panel);
    r.check(
        (root.w - 1220.0).abs() < 0.6 && (root.h - 680.0).abs() < 0.6,
        "10d. root layout fills the new window exactly",
    );

    // HiDPI.
    let logical_w = pw as f32 / scale;
    r.check(
        (logical_w - 1280.0).abs() < 1.0,
        &format!(
            "11. display scaling: {pw} physical px at scale {scale} = {logical_w:.0} logical px"
        ),
    );

    // Selective redraw: after the UI is idle, one hover repaints far less than the full frame.
    // Wait until the UI is idle (late Expose events after the resize repaint everything once).
    let mut last = sh.stats.frames;
    let mut quiet = 0;
    while quiet < 12 {
        settle(&mut sh, 20);
        if sh.stats.frames == last {
            quiet += 1;
        } else {
            quiet = 0;
            last = sh.stats.frames;
        }
    }
    let hover = sh.ui.rect(sh.demo.ids.record).center();
    let (hx, hy) = phys(&sh, hover);
    sh.stats = Default::default();
    send(&mut sh, Synthetic::MouseMove { x: hx, y: hy });
    settle(&mut sh, 80);
    let st = sh.stats;
    r.check(
        st.frames > 0 && st.presented_pixels * 20 < st.full_frame_pixels,
        &format!(
            "12. dirty-region redraw: hover repainted {} px of a {} px frame",
            st.presented_pixels, st.full_frame_pixels
        ),
    );

    sh.ui.invalidate_all();
    sh.render_and_present();
    if let Some(path) = out {
        match sh.save_png(path) {
            Ok(()) => println!("framebuffer saved to {path}"),
            Err(e) => {
                println!("FAIL could not save {path}: {e}");
                r.failed += 1;
            }
        }
    }
    if r.failed == 0 {
        println!("SELFTEST OK");
        0
    } else {
        println!("SELFTEST FAILED ({} checks)", r.failed);
        1
    }
}
