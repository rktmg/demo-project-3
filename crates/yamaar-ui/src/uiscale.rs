//! User interface zoom rules (`Theme/UiScale.cpp`, pure functions): one user zoom between 75 % and 150 % on top of the
//! operating system's display scale, in 5 % steps, chosen automatically from the screen or manually.
//!
//! Sizes are logical pixels. `usable` is the usable area of a display at zoom 100 % (`(0, 0)` = unknown, e.g. headless:
//! nothing limits the zoom).

pub const MIN_ZOOM: f64 = 0.75;
pub const MAX_ZOOM: f64 = 1.5;
pub const DEFAULT_ZOOM: f64 = 1.0;
/// Smallest window the panels fit in; the largest zoom is the one at which it still fits the screen.
pub const MIN_WINDOW: (i32, i32) = (1000, 640);
/// Presets the keyboard shortcuts step through.
const PRESETS: [f64; 7] = [0.75, 0.80, 0.90, 1.00, 1.10, 1.25, 1.50];

/// The user's choice: automatic, or a manual zoom (kept while automatic is on, so switching back restores it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefs {
    pub automatic: bool,
    pub zoom: f64,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            automatic: true,
            zoom: DEFAULT_ZOOM,
        }
    }
}

/// Any value (NaN, infinity, 0, 40 ...) becomes a valid zoom: 75 % .. 150 % in whole 5 % steps.
pub fn clamp_zoom(zoom: f64) -> f64 {
    if !zoom.is_finite() {
        return DEFAULT_ZOOM;
    }
    let pct = ((zoom * 100.0 / 5.0).round() * 5.0).clamp(75.0, 150.0);
    pct / 100.0
}

pub fn to_percent(zoom: f64) -> i32 {
    (clamp_zoom(zoom) * 100.0).round() as i32
}

/// The largest zoom at which the smallest window still fits the screen (5 % steps, 75 % .. 150 %).
pub fn max_zoom_for_area(usable: (i32, i32)) -> f64 {
    if usable.0 <= 0 || usable.1 <= 0 {
        return DEFAULT_ZOOM;
    }
    let raw = (usable.0 as f64 / MIN_WINDOW.0 as f64).min(usable.1 as f64 / MIN_WINDOW.1 as f64);
    ((raw * 20.0 + 1e-9).floor() / 20.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Automatic zoom: 100 % on ordinary screens, lower where the minimum window does not fit, 125 % from 2500 x 1330 and
/// 150 % from 3000 x 1600.
pub fn auto_zoom(usable: (i32, i32)) -> f64 {
    if usable.0 <= 0 || usable.1 <= 0 {
        return DEFAULT_ZOOM;
    }
    let wanted = if usable.0 >= 3000 && usable.1 >= 1600 {
        1.5
    } else if usable.0 >= 2500 && usable.1 >= 1330 {
        1.25
    } else {
        DEFAULT_ZOOM
    };
    wanted.min(max_zoom_for_area(usable))
}

/// The zoom really applied: automatic, or the manual choice limited to what this screen can show.
pub fn effective_zoom(prefs: &Prefs, usable: (i32, i32)) -> f64 {
    if prefs.automatic {
        return auto_zoom(usable);
    }
    if usable.0 <= 0 || usable.1 <= 0 {
        return clamp_zoom(prefs.zoom);
    }
    clamp_zoom(prefs.zoom).min(max_zoom_for_area(usable))
}

/// Keyboard zoom: the next preset above (`direction > 0`) or below (`< 0`) `current`.
pub fn step_zoom(current: f64, direction: i32) -> f64 {
    let c = clamp_zoom(current);
    if direction > 0 {
        PRESETS
            .iter()
            .copied()
            .find(|p| *p > c + 1e-6)
            .unwrap_or(MAX_ZOOM)
    } else if direction < 0 {
        PRESETS
            .iter()
            .rev()
            .copied()
            .find(|p| *p < c - 1e-6)
            .unwrap_or(MIN_ZOOM)
    } else {
        c
    }
}

/// Status line after a zoom change (`ScaleController::statusText`).
pub fn status_text(prefs: &Prefs, zoom: f64) -> String {
    let mut text = format!("UI scale {} %", to_percent(zoom));
    if prefs.automatic {
        text.push_str(" (automatic)");
    } else if clamp_zoom(prefs.zoom) > zoom + 1e-6 {
        text.push_str(&format!(
            " (you chose {} %, but this screen is too small for it)",
            to_percent(prefs.zoom)
        ));
    }
    text
}
