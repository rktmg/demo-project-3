//! The Mixer Insert number of a clip or a Channel Rack channel (the original's `InsertSelector`). It shows the number, a dash for 0
//! (no Insert: the signal takes its normal route). Ways to set it, all with the same result: press and drag up (higher) or down
//! (lower), a press without a drag types a number (Enter commits, Escape cancels), and the wheel steps by one. Any number from 0
//! to [`MAX_INSERT`] is accepted; letters, a minus sign, an empty entry or a number that is too large are refused and the old
//! value stays. The owner decides what a change means (the model can refuse it too).

use crate::lcd::UiFonts;
use crate::lcd::{draw_text, Justify};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Rect};

pub use yamaar_model::inserts::MAX_INSERT;

/// Pixels of drag per step of the number.
pub const DRAG_STEP: f32 = 6.0;

/// What the selector sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The Insert of the clip with this id.
    Clip(i64),
    /// The Insert of the Channel Rack channel with this id.
    Channel(i64),
}

/// A number being typed into a selector (`fresh`: the first key replaces the old text).
#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub target: Target,
    pub text: String,
    pub fresh: bool,
}

/// The number typed, or `None` when it is not accepted (empty, letters, a sign, too large).
pub fn parse_text(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.is_empty() || t.len() > 12 || !t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.parse::<i64>()
        .ok()
        .filter(|v| (0..=MAX_INSERT).contains(v))
}

/// The value after dragging `dy` px from a press at `start` (up = negative `dy` = higher), kept in range.
pub fn dragged(start: i64, dy: f32) -> i64 {
    let steps = (-dy / DRAG_STEP).round() as i64;
    start.saturating_add(steps).clamp(0, MAX_INSERT)
}

/// The text a selector shows for `v`.
pub fn shown(v: i64) -> String {
    if v <= 0 {
        "\u{2013}".into()
    } else {
        v.to_string()
    }
}

/// Draws a selector in `r`.
pub fn draw_selector(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    value: i64,
    editing: Option<&str>,
    enabled: bool,
) {
    c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
    let (txt, col) = match editing {
        Some(t) => (format!("{t}|"), p.text),
        None if !enabled => (shown(value), p.text_dim.with_alpha_f(0.5)),
        None if value > 0 => (shown(value), p.accent),
        None => (shown(value), p.text_dim),
    };
    draw_text(c, &f.bold, &txt, r, 11.5, Justify::Centre, col);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_are_accepted_or_refused_whole() {
        assert_eq!(parse_text("7"), Some(7));
        assert_eq!(parse_text(" 12 "), Some(12));
        assert_eq!(parse_text("0"), Some(0));
        assert_eq!(parse_text("1000000000"), Some(MAX_INSERT));
        for bad in [
            "",
            "  ",
            "-1",
            "+3",
            "1.5",
            "abc",
            "7a",
            "1000000001",
            "99999999999999999999",
        ] {
            assert_eq!(parse_text(bad), None, "{bad:?} must be refused");
        }
    }

    #[test]
    fn dragging_up_raises_and_the_value_stays_in_range() {
        assert_eq!(dragged(5, -12.0), 7);
        assert_eq!(dragged(5, 12.0), 3);
        assert_eq!(dragged(1, 600.0), 0);
        assert_eq!(dragged(MAX_INSERT, -600.0), MAX_INSERT);
        assert_eq!(dragged(5, 2.0), 5, "less than half a step changes nothing");
    }
}
