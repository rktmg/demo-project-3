//! Integration tests of the demo application through the headless shell: layout, theme, interaction, resize, DPI,
//! selective redraw, screenshots, and event translation.
use yamaar_app::gui::{map_event, Shell};
use yamaar_gfx::{png, Point};
use yamaar_ui::*;
use yamaar_window as w;

fn shell(wd: u32, ht: u32, scale: f32) -> Shell {
    let mut s = Shell::headless(wd, ht, scale, Theme::studio());
    s.render();
    s
}
fn click(s: &mut Shell, p: Point) {
    s.feed(&Event::MouseMove { pos: p });
    s.feed(&Event::MouseDown {
        pos: p,
        button: MouseButton::Left,
    });
    s.feed(&Event::MouseUp {
        pos: p,
        button: MouseButton::Left,
    });
}

#[test]
fn demo_lays_out_inside_the_window_with_all_major_regions() {
    let s = shell(1280, 800, 1.0);
    let root = s.ui.rect(s.ui.root());
    assert_eq!((root.w, root.h), (1280.0, 800.0));
    let ids = &s.demo.ids;
    for (name, id) in [
        ("play", ids.play),
        ("bpm", ids.bpm),
        ("playlist", ids.playlist),
        ("browser", ids.browser_scroll),
        ("status", ids.status),
    ] {
        let r = s.ui.rect(id);
        assert!(r.w > 10.0 && r.h > 5.0, "{name} has no size: {r:?}");
        assert!(
            r.x >= 0.0 && r.y >= 0.0 && r.right() <= 1280.5 && r.bottom() <= 800.5,
            "{name} outside window: {r:?}"
        );
    }
    assert_eq!(s.demo.ids.meters.len(), 12);
    assert_eq!(s.demo.ids.volume.len(), 12);
}

#[test]
fn first_frame_draws_non_background_pixels_in_every_region() {
    let s = shell(1280, 800, 1.0);
    let theme = s.ui.theme().clone();
    let bg = yamaar_gfx::Color::premul(theme.colors.background, 255);
    let distinct = s.canvas.pixels().iter().filter(|p| **p != bg).count();
    assert!(
        distinct > 200_000,
        "the demo must fill most of the window, got {distinct}"
    );
    let top = s.ui.rect(s.demo.ids.play);
    let px = s
        .canvas
        .pixmap()
        .get(top.center().x as u32, top.center().y as u32);
    assert_ne!(px, bg, "the Play button is drawn");
}

#[test]
fn clicking_play_starts_animation_and_stop_resets() {
    let mut s = shell(1280, 800, 1.0);
    assert!(!s.demo.is_animating());
    let p = s.ui.rect(s.demo.ids.play).center();
    click(&mut s, p);
    assert!(s.demo.is_animating());
    let t0 =
        s.ui.get::<Label>(s.demo.ids.time_label)
            .unwrap()
            .text()
            .to_string();
    for i in 1..=30 {
        s.tick_to(i as f64 * 33.0);
    }
    let t1 =
        s.ui.get::<Label>(s.demo.ids.time_label)
            .unwrap()
            .text()
            .to_string();
    assert_ne!(t0, t1, "time display advances while playing");
    let st = s.ui.rect(s.demo.ids.stop).center();
    click(&mut s, st);
    assert!(!s.demo.is_animating());
}

#[test]
fn typing_in_bpm_field_with_keyboard_updates_state() {
    let mut s = shell(1280, 800, 1.0);
    let p = s.ui.rect(s.demo.ids.bpm).center();
    click(&mut s, p);
    assert_eq!(s.ui.focused(), Some(s.demo.ids.bpm));
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    s.feed(&Event::KeyDown {
        key: Key::Char('a'),
        mods: ctrl,
    });
    for c in "140".chars() {
        s.feed(&Event::Text(c));
    }
    s.feed(&Event::KeyDown {
        key: Key::Enter,
        mods: Modifiers::NONE,
    });
    assert_eq!(s.ui.get::<TextInput>(s.demo.ids.bpm).unwrap().text(), "140");
    assert!((s.demo.state.borrow().bpm - 140.0).abs() < 0.01);
}

#[test]
fn window_resize_updates_layout_and_status_text() {
    let mut s = shell(1280, 800, 1.0);
    let before = s.ui.rect(s.demo.ids.playlist);
    s.resize(1100, 680, 1.0);
    s.render();
    let after = s.ui.rect(s.demo.ids.playlist);
    assert!(
        after.w < before.w - 100.0 && after.h < before.h - 80.0,
        "{before:?} -> {after:?}"
    );
    assert_eq!(s.ui.rect(s.ui.root()).w, 1100.0);
    let status =
        s.ui.get::<Label>(s.demo.ids.size_label)
            .unwrap()
            .text()
            .to_string();
    assert!(
        status.contains("1100") && status.contains("680"),
        "status: {status}"
    );
    s.resize(1500, 900, 1.0);
    assert!(s.ui.rect(s.demo.ids.playlist).w > before.w);
}

#[test]
fn high_dpi_changes_pixels_not_logical_layout() {
    let a = shell(1000, 640, 1.0);
    let b = shell(1000, 640, 2.0);
    assert_eq!(a.canvas.device_size(), (1000, 640));
    assert_eq!(b.canvas.device_size(), (2000, 1280));
    for id in [a.demo.ids.play, a.demo.ids.playlist, a.demo.ids.bpm] {
        assert_eq!(
            a.ui.rect(id),
            b.ui.rect(id),
            "logical geometry is scale-independent"
        );
    }
    let sc = shell(1000, 640, 1.5);
    assert_eq!(sc.canvas.device_size(), (1500, 960));
}

#[test]
fn physical_to_logical_event_translation() {
    let ev = w::WindowEvent::MouseDown {
        x: 300.0,
        y: 150.0,
        button: w::MouseButton::Left,
        mods: w::Modifiers::default(),
    };
    match map_event(&ev, 2.0) {
        Some(Event::MouseDown {
            pos,
            button: MouseButton::Left,
        }) => assert_eq!((pos.x, pos.y), (150.0, 75.0)),
        o => panic!("{o:?}"),
    }
    let ev = w::WindowEvent::KeyDown {
        key: w::Key::Char('s'),
        mods: w::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    };
    match map_event(&ev, 1.0) {
        Some(Event::KeyDown {
            key: Key::Char('s'),
            mods,
        }) => assert!(mods.ctrl && !mods.shift),
        o => panic!("{o:?}"),
    }
    assert!(
        map_event(
            &w::WindowEvent::Resized {
                width: 1,
                height: 1
            },
            1.0
        )
        .is_none(),
        "resize is handled by the shell, not the UI"
    );
    assert!(map_event(&w::WindowEvent::CloseRequested, 1.0).is_none());
}

#[test]
fn hover_repaints_only_a_small_region() {
    let mut s = shell(1280, 800, 1.0);
    s.render();
    let _ = s.render(); // idle frame: nothing dirty
    let before = s.stats;
    let p = s.ui.rect(s.demo.ids.record).center();
    s.feed(&Event::MouseMove { pos: p });
    let b = s.render();
    assert!(!b.is_empty());
    let area = (b.width() as u64) * (b.height() as u64);
    assert!(
        area < (1280 * 800) / 20,
        "hover must repaint < 5% of the frame, got {area}"
    );
    assert_eq!(s.stats.frames, before.frames + 1);
    assert!(s.render().is_empty(), "nothing left dirty after painting");
}

#[test]
fn partial_repaint_is_pixel_identical_to_a_full_repaint() {
    let mut s = shell(900, 600, 1.0);
    let p = s.ui.rect(s.demo.ids.record).center();
    s.feed(&Event::MouseMove { pos: p });
    s.render();
    let partial: Vec<u32> = s.canvas.pixels().to_vec();
    s.ui.invalidate_all();
    s.render();
    assert_eq!(
        partial,
        s.canvas.pixels(),
        "dirty-region rendering must equal a full redraw"
    );
}

#[test]
fn both_theme_variants_render_with_different_accents() {
    let mut a = Shell::headless(900, 600, 1.0, Theme::studio());
    let mut b = Shell::headless(900, 600, 1.0, Theme::violet());
    a.render();
    b.render();
    assert_ne!(a.canvas.pixels(), b.canvas.pixels());
}

#[test]
fn screenshot_png_is_written_and_has_window_dimensions() {
    let s = shell(640, 400, 2.0);
    let path = std::env::temp_dir().join("yamaar_gui_test_shot.png");
    s.save_png(path.to_str().unwrap()).unwrap();
    let data = std::fs::read(&path).unwrap();
    assert_eq!(png::read_header(&data), Some((1280, 800)));
    let _ = std::fs::remove_file(path);
}

#[test]
fn context_menu_in_playlist_opens_and_closes() {
    let mut s = shell(1280, 800, 1.0);
    let r = s.ui.rect(s.demo.ids.playlist);
    let p = Point::new(r.x + 200.0, r.y + 120.0);
    s.feed(&Event::MouseMove { pos: p });
    s.feed(&Event::MouseDown {
        pos: p,
        button: MouseButton::Right,
    });
    s.feed(&Event::MouseUp {
        pos: p,
        button: MouseButton::Right,
    });
    assert!(s.ui.popup_open());
    s.feed(&Event::KeyDown {
        key: Key::Escape,
        mods: Modifiers::NONE,
    });
    assert!(!s.ui.popup_open());
}

#[test]
fn minimum_window_size_still_keeps_controls_visible() {
    let (mw, mh) = yamaar_app::gui::MIN_WINDOW;
    let s = shell(mw, mh, 1.0);
    for id in [
        s.demo.ids.play,
        s.demo.ids.bpm,
        s.demo.ids.snap,
        s.demo.ids.master,
    ] {
        let r = s.ui.rect(id);
        assert!(r.right() <= mw as f32 + 0.5 && r.w > 8.0, "{r:?}");
    }
}
