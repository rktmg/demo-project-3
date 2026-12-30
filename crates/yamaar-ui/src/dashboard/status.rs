//! Studio Status: what the application reported about the audio side, the MIDI ports and the system. The figures are the
//! lines of `status_audio`, `status_midi` and `status_system`; the four tiles at the top repeat the most asked for ones.

use super::kit::{wrap, Kit, GAP, PAD, STRIP, T_BODY, T_SMALL, T_TITLE};
use super::surface::{body_top, cell, column};
use super::DashboardState;
use crate::glyphs::Glyph;
use crate::lcd::Justify;
use crate::palette::icon;
use yamaar_gfx::Rect;

const TILE_H: f32 = 64.0;
const ROW_H: f32 = 24.0;

/// "Sample rate:  48000 Hz" -> ("Sample rate", "48000 Hz"). A line without a value is a name of its own.
fn split(line: &str) -> (&str, &str) {
    match line.split_once(":  ") {
        Some((k, v)) => (k.trim(), v.trim()),
        None => (line.trim().trim_end_matches(':'), ""),
    }
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .map(split)
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

/// The part in "... (95 % used)".
fn used(v: &str) -> Option<f32> {
    let i = v.find(" % used)")?;
    let n = v[..i].rsplit('(').next()?;
    n.trim().parse::<f32>().ok().map(|p| p / 100.0)
}

fn cols() -> usize {
    if column().1 >= 1020.0 {
        3
    } else {
        2
    }
}

/// Lines the value of a row needs in a column of this width (two at most).
fn rows(st: &DashboardState) -> [Vec<(String, String)>; 3] {
    [&st.status_audio, &st.status_midi, &st.status_system].map(|t| {
        t.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let (a, b) = split(l);
                (a.to_string(), b.to_string())
            })
            .collect()
    })
}

fn height(rows: &[(String, String)]) -> f32 {
    // a long value goes under its name, on up to two lines of its own
    let body: f32 = rows.iter().map(|(_, v)| row_h(v)).sum();
    STRIP + 10.0 + body + 8.0
}
fn long(v: &str) -> bool {
    v.chars().count() > 24
}
fn row_h(v: &str) -> f32 {
    ROW_H
        + if !long(v) {
            0.0
        } else if v.chars().count() <= 42 {
            20.0
        } else {
            36.0
        }
        + if used(v).is_some() { 14.0 } else { 0.0 }
}

fn cards(st: &DashboardState) -> [Rect; 3] {
    let area = column();
    let y = body_top() + TILE_H + GAP;
    let h = rows(st).map(|r| height(&r));
    if cols() == 3 {
        let tall = h.iter().copied().fold(0.0f32, f32::max);
        return [0, 1, 2].map(|i| cell(area, 3, GAP, y, tall, i));
    }
    // two columns: audio above MIDI, the system beside them
    let a = cell(area, 2, GAP, y, h[0], 0);
    let s = cell(area, 2, GAP, y, h[2].max(h[0] + GAP + h[1]), 1);
    [
        a,
        Rect::new(a.x, a.bottom() + GAP, a.w, s.h - h[0] - GAP),
        s,
    ]
}

pub(crate) fn bottom(st: &DashboardState) -> f32 {
    cards(st).iter().map(Rect::bottom).fold(0.0, f32::max)
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    let na = "not available";
    let running = value(&st.status_audio, "Audio device status").unwrap_or(na);
    let state = if running == "running" {
        "Running"
    } else if running == na || running.is_empty() {
        na
    } else {
        "Not running"
    };
    let disk = value(&st.status_system, "Disk (folder below)").unwrap_or(na);
    let tiles = [
        ("Audio engine", state, Glyph::Audio),
        (
            "Sample rate",
            value(&st.status_audio, "Sample rate").unwrap_or(na),
            Glyph::Spectrum,
        ),
        (
            "Output latency",
            value(&st.status_audio, "Output latency").unwrap_or(na),
            Glyph::Metronome,
        ),
        (
            "Free disk space",
            disk.split(" free").next().unwrap_or(na),
            Glyph::Folder,
        ),
    ];
    for (i, (name, v, g)) in tiles.into_iter().enumerate() {
        let r = cell(column(), 4, GAP, body_top(), TILE_H, i);
        k.card(r);
        // the lamp of a state: on, off, or no answer
        let hue = match v {
            "Running" => k.p.ok,
            "Not running" => k.p.warn,
            v if v == na => k.p.text_dim,
            _ => k.p.accent,
        };
        let side = icon::PLATE;
        k.plate(
            Rect::new(r.x + PAD, r.y + (r.h - side) * 0.5, side, side),
            g,
            hue,
        );
        let x = r.x + PAD + side + 12.0;
        let w = r.right() - x - 8.0;
        k.left(false, name, x, r.y + 13.0, w, T_SMALL, k.p.text_dim);
        // "10.7 ms (estimated ...)": the figure is the news, the rest is in the card below
        let short = v.split(" (").next().unwrap_or(v);
        k.left(true, short, x, r.y + 30.0, w, T_TITLE, k.p.text);
    }
    let names = ["Audio", "MIDI", "System"];
    for ((r, rows), name) in cards(st).into_iter().zip(rows(st)).zip(names) {
        k.card(r);
        k.title(r, name);
        let mut y = r.y + STRIP + 8.0;
        for (key, v) in rows {
            row(k, r, y, &key, &v);
            y += row_h(&v);
        }
    }
}

fn row(k: &mut Kit, r: Rect, y: f32, key: &str, v: &str) {
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let kw = k.width(false, key, T_BODY).min(w * 0.72);
    k.text(
        false,
        key,
        Rect::new(
            x,
            y,
            if v.is_empty() || long(v) { w } else { kw + 2.0 },
            ROW_H,
        ),
        T_BODY,
        Justify::Left,
        if v.is_empty() { k.p.text } else { k.p.text_dim },
    );
    if long(v) {
        for (i, l) in wrap(&k.f.regular, v, w, T_SMALL).iter().take(2).enumerate() {
            let at = Rect::new(x, y + 21.0 + i as f32 * 17.0, w, 17.0);
            k.text(false, l, at, T_SMALL, Justify::Left, k.p.text);
        }
    } else {
        let at = Rect::new(x + kw + 10.0, y, w - kw - 10.0, ROW_H);
        k.text(true, v, at, T_BODY, Justify::Right, k.p.text);
    }
    if let Some(part) = used(v) {
        let bar = Rect::new(x, y + row_h(v) - 13.0, w, 6.0);
        k.meter(bar, part, part > 0.92);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_the_report_are_read_as_names_and_values() {
        assert_eq!(split("Sample rate:  48000 Hz"), ("Sample rate", "48000 Hz"));
        assert_eq!(
            split("    Keystation  (enabled)"),
            ("Keystation  (enabled)", "")
        );
        assert_eq!(value("A:  1\nB:  2", "B"), Some("2"));
        assert_eq!(value("A:  1", "C"), None);
        assert_eq!(used("13 GB free of 251 GB  (95 % used)"), Some(0.95));
        assert_eq!(used("not available"), None);
    }
}
