//! The zoom rules of the original (`Tests/UiScaleTests.cpp`): same values.
use yamaar_ui::uiscale::*;

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn any_value_becomes_a_valid_zoom() {
    near(clamp_zoom(f64::NAN), 1.0);
    near(clamp_zoom(f64::INFINITY), 1.0);
    near(clamp_zoom(0.0), 0.75);
    near(clamp_zoom(40.0), 1.5);
    near(clamp_zoom(1.07), 1.05);
    near(clamp_zoom(1.08), 1.10);
    assert_eq!(
        (to_percent(1.25), to_percent(0.0), to_percent(9.0)),
        (125, 75, 150)
    );
}

#[test]
fn typical_screens_limit_and_choose_the_zoom() {
    // (name, usable w, usable h, max zoom, auto zoom) - the table of the original's test
    let screens = [
        ("MacBook 1440x900", 1440, 843, 1.30, 1.00),
        ("laptop 1366x768 at 100 %", 1366, 696, 1.05, 1.00),
        ("1080p at 100 %", 1920, 1008, 1.50, 1.00),
        ("1080p at 125 %", 1536, 792, 1.20, 1.00),
        ("1080p at 150 %", 1280, 648, 1.00, 1.00),
        ("1440p / 4K at 150 %", 2560, 1368, 1.50, 1.25),
        ("4K at 100 %", 3840, 2088, 1.50, 1.50),
        ("5K iMac", 2880, 1531, 1.50, 1.25),
        ("old 1024x768", 1024, 708, 1.00, 1.00),
        ("800x600", 800, 536, 0.80, 0.80),
    ];
    for (name, w, h, max, auto) in screens {
        println!("{name}");
        near(max_zoom_for_area((w, h)), max);
        near(auto_zoom((w, h)), auto);
    }
    near(auto_zoom((0, 0)), 1.0);
    near(auto_zoom((-5, 900)), 1.0);
    near(auto_zoom((300, 200)), 0.75);
    near(auto_zoom((2499, 1400)), 1.0);
    near(auto_zoom((2500, 1329)), 1.0);
    near(auto_zoom((2500, 1330)), 1.25);
    near(auto_zoom((3000, 1599)), 1.25);
    near(auto_zoom((3000, 1600)), 1.5);
}

#[test]
fn manual_zoom_is_limited_by_the_screen_and_automatic_ignores_it() {
    let small = (1280, 648);
    let manual = Prefs {
        automatic: false,
        zoom: 1.5,
    };
    near(effective_zoom(&manual, small), 1.0);
    near(effective_zoom(&manual, (0, 0)), 1.5);
    near(effective_zoom(&Prefs::default(), (3840, 2088)), 1.5);
    assert!(status_text(&manual, 1.0).contains("you chose 150 %"));
    assert_eq!(
        status_text(&Prefs::default(), 1.0),
        "UI scale 100 % (automatic)"
    );
    assert_eq!(status_text(&manual, 1.5), "UI scale 150 %");
}

#[test]
fn stepping_walks_the_presets_and_stops_at_the_ends() {
    let up = [0.75, 0.80, 0.90, 1.00, 1.10, 1.25, 1.50];
    let mut z = 0.75;
    for p in &up[1..] {
        z = step_zoom(z, 1);
        near(z, *p);
    }
    for p in up[..up.len() - 1].iter().rev() {
        z = step_zoom(z, -1);
        near(z, *p);
    }
    near(step_zoom(0.75, -1), 0.75);
    near(step_zoom(1.5, 1), 1.5);
    near(step_zoom(1.05, 1), 1.10);
    near(step_zoom(1.05, -1), 1.00);
    near(step_zoom(1.0, 0), 1.0);
    near(step_zoom(f64::NAN, 1), 1.10);
}
