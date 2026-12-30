//! Bar:beat:tick time text, number parsing and the snap / length / tool name tables.

/// Integer value of the leading text (the original app's `getIntValue` behaviour): optional sign and leading digits after whitespace, anything else gives 0.
pub(crate) fn int_value(s: &str) -> i64 {
    let t = s.trim_start();
    let mut chars = t.chars().peekable();
    let neg = matches!(chars.peek(), Some('-'));
    if matches!(chars.peek(), Some('-') | Some('+')) {
        chars.next();
    }
    let digits: String = chars.take_while(|c| c.is_ascii_digit()).collect();
    let v: i64 = digits.parse().unwrap_or(0);
    if neg {
        -v
    } else {
        v
    }
}

/// `timefmt::parse`: "bar.beat.tick" (separators `. : , space`) to beats; `fallback` for an empty text.
pub fn parse_time(s: &str, sig: i32, zero_based: bool, fallback: f64) -> f64 {
    let parts: Vec<&str> = s
        .trim()
        .split(|c| ".:, ".contains(c))
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return fallback;
    }
    let mut bars = int_value(parts[0]) as f64;
    let mut beat = if parts.len() > 1 {
        int_value(parts[1]) as f64
    } else if zero_based {
        0.0
    } else {
        1.0
    };
    let tick = if parts.len() > 2 {
        int_value(parts[2]) as f64
    } else {
        0.0
    };
    if !zero_based {
        bars -= 1.0;
        beat -= 1.0;
    }
    bars * sig.max(1) as f64 + beat + tick / 960.0
}

/// `timefmt::position` / `duration`: bar.beat.tick (1-based for positions, 0-based for durations), 960 ticks per beat.
pub fn fmt_time(beats: f64, sig: i32, zero_based: bool) -> String {
    let sig = sig.max(1) as f64;
    let b = beats.max(0.0);
    let mut bar = (b / sig).floor() as i64;
    let in_bar = b - bar as f64 * sig;
    let mut beat = in_bar.floor() as i64;
    let mut tick = ((in_bar - beat as f64) * 960.0).round() as i64;
    if tick >= 960 {
        tick = 0;
        beat += 1;
    }
    if beat as f64 >= sig {
        beat = 0;
        bar += 1;
    }
    let off = if zero_based { 0 } else { 1 };
    format!("{}.{}.{:03}", bar + off, beat + off, tick)
}

/// Which part of "120.37" a press at `x` (label-local, text centred) is on, `bpmlogic::Part`/`partAt`: the integer part
/// (left of the point) or the decimals. `int_end`/`dot_end` are the x of the end of the integer digits / of the point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BpmPart {
    Integer,
    Decimal,
}

/// `bpmlogic::partAt`.
pub fn bpm_part_at(x: f32, int_end: f32, dot_end: f32) -> BpmPart {
    if x < (int_end + dot_end) * 0.5 {
        BpmPart::Integer
    } else {
        BpmPart::Decimal
    }
}

/// `bpmlogic::isDrag`: the press must move at least 4 px (either axis) before it is a drag, not a click.
pub fn bpm_is_drag(dx: f32, dy: f32) -> bool {
    dx.abs() >= 4.0 || dy.abs() >= 4.0
}

/// `bpmlogic::stepsFor`: one whole step for every 6 px the mouse has moved, matching the original's `pixelsPerStep`.
pub fn bpm_steps_for(pixels_up: f32) -> i32 {
    (pixels_up / 6.0).trunc() as i32
}

/// `bpmlogic::dragValue`: integer part, 1 BPM per step; decimals, 0.10 per step (0.01 held Shift). Always 2 decimals, 20..300.
pub fn bpm_drag_value(start_bpm: f64, steps: i32, part: BpmPart, fine: bool) -> f64 {
    let unit = match part {
        BpmPart::Integer => 1.0,
        BpmPart::Decimal => {
            if fine {
                0.01
            } else {
                0.10
            }
        }
    };
    let raw = start_bpm + f64::from(steps) * unit;
    let v = (raw * 100.0).round() / 100.0; // roundTo2
    v.clamp(20.0, 300.0)
}

/// `bpmlogic::presets`: the header BPM field's right-click menu.
pub const BPM_PRESETS: [f64; 6] = [60.0, 80.0, 100.0, 120.0, 140.0, 160.0];

/// `siglogic::stepsFor`: one step for every 10 px the mouse has moved (the signature field's own, coarser, pixelsPerStep).
pub fn sig_steps_for(pixels_up: f32) -> i32 {
    (pixels_up / 10.0).trunc() as i32
}

/// `siglogic::dragNumerator`: the numerator alone, clamped to 1..=16.
pub fn sig_drag_numerator(start: i64, steps: i32) -> i64 {
    (start + i64::from(steps)).clamp(1, 16)
}

/// `siglogic::dragDenominator`: moves along 2, 4, 8, 16 ("4/4 -> 4/8 -> 4/16"); a starting value off that list first
/// snaps to the nearest one.
pub fn sig_drag_denominator(start: i64, steps: i32) -> i64 {
    const DENOMINATORS: [i64; 4] = [2, 4, 8, 16];
    let (idx, _) = DENOMINATORS
        .iter()
        .enumerate()
        .min_by_key(|(_, d)| (*d - start).abs())
        .unwrap_or((1, &4));
    let idx = (idx as i32 + steps).clamp(0, 3) as usize;
    DENOMINATORS[idx]
}

/// `siglogic::presets`: the header SIGNATURE field's right-click menu.
pub const SIG_PRESETS: [(i64, i64); 8] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 8),
    (6, 8),
    (12, 8),
];

/// `siglogic::parseEntry`: "7/8", " 12 / 8 " - both parts whole numbers and a valid signature (1..=16 over 2, 4, 8 or
/// 16). `None` for anything else, matching the original's strict entry validation for the header's typed fields.
pub fn parse_signature_entry(text: &str) -> Option<(i64, i64)> {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let (num_s, den_s) = s.split_once('/')?;
    if num_s.is_empty() || den_s.is_empty() {
        return None;
    }
    let number = |t: &str| -> Option<i64> {
        if t.is_empty() || t.len() > 3 || !t.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse::<i64>().ok()
    };
    let (num, den) = (number(num_s)?, number(den_s)?);
    if (1..=16).contains(&num) && [2, 4, 8, 16].contains(&den) {
        Some((num, den))
    } else {
        None
    }
}

/// The original's arrangement snap choices (`MockProject::snapNames/snapValues`) and insert-length choices.
pub const SNAP_NAMES: [&str; 7] = ["Off", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/32"];
pub const SNAP_VALUES: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125];
pub const LENGTH_VALUES: [f64; 7] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
pub const LENGTH_NAMES: [&str; 7] = ["1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars", "4 bars"];
/// Tool names as the footer shows them (`MockProject::toolName`), in `TOOL_BUTTONS` order.
pub const TOOL_NAMES: [&str; 6] = [
    "Pointer",
    "Lasso",
    "Range",
    "Time Stretch",
    "Knife",
    "Pencil",
];
