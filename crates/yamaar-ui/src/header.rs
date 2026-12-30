//! The 52 px application header. STATUS: the controls whose look is implemented (logo, file group, transport,
//! four LCD displays, loop / metronome / follow, export, notes) are placed at the positions the original uses at a
//! 1480 px wide workspace. The automation read / write and pre-roll buttons are placed by `preroll_button` and the click handler in
//! `app/zone_clicks.rs`; the original's shrinking layout for narrower windows (`HeaderLayout`) is not built.

use crate::glyphs::{draw_icon_button, point_hovers, Glyph, IconButtonState};
use crate::lcd::{draw_lcd, draw_text, Justify, UiFonts};
use crate::palette::{dim, radius, Palette};
use yamaar_gfx::{Canvas, Rect};

/// Values and toggle states shown by the header.
#[derive(Clone, Debug)]
pub struct HeaderState {
    pub bpm: String,
    /// The tempo at the playhead in a song whose tempo changes; `bpm` is then the tempo at the start.
    pub bpm_now: Option<String>,
    pub signature: String,
    pub position: String,
    pub time: String,
    pub loop_on: bool,
    pub metronome_on: bool,
    /// Bars of clicks before a recording starts (0..=2, saved with the project).
    pub count_in_bars: i64,
    /// MIDI recording replaces the notes in the recorded range (saved with the project); false = overdub.
    pub midi_replace: bool,
    /// Pre-roll: a recording starts one bar before the playhead (not saved, like the original).
    pub preroll_on: bool,
    /// Punch in / out: only the loop range is recorded (not saved, like the original).
    pub punch_on: bool,
    /// Recording goes round the loop and every round is a take (not saved).
    pub loop_takes: bool,
    pub follow_on: bool,
    pub playing: bool,
    pub recording: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub project_name: String,
    /// The project has changes since it was last saved (JUCE `MockProject::dirty`). The single source of the saved /
    /// unsaved state: the project name's mark, the hint line, the footer and the unsaved-changes guard all read it.
    pub unsaved: bool,
    /// The transient status shown in the hint line for a few seconds after a message (JUCE `HintBar`); empty when none.
    pub transient_hint: String,
    /// The status message the hint last saw, when it changed, and whether the first message has been seen (so the
    /// message that was already there at start is not shown as new).
    pub hint_seen: String,
    pub hint_since: f64,
    pub hint_primed: bool,
    /// Master meter: (level, hold) per channel, linear 0..; clipping lamp.
    pub meter_left: (f32, f32),
    pub meter_right: (f32, f32),
    pub clipping: bool,
    pub auto_read: bool,
    /// Automation Write button (not saved with the project and off after a load, like the original).
    pub auto_write: bool,
    pub auto_mode: crate::autorecord::Mode,
}

impl Default for HeaderState {
    fn default() -> Self {
        HeaderState {
            bpm: "124.00".into(),
            bpm_now: None,
            signature: "4/4".into(),
            position: "1.1.000".into(),
            time: "00:00.000".into(),
            loop_on: false,
            metronome_on: false,
            count_in_bars: 1,
            midi_replace: false,
            preroll_on: false,
            punch_on: false,
            loop_takes: false,
            follow_on: true,
            playing: false,
            recording: false,
            can_undo: true,
            can_redo: false,
            project_name: "Neon Skyline".into(),
            unsaved: false,
            transient_hint: String::new(),
            hint_seen: String::new(),
            hint_since: 0.0,
            hint_primed: false,
            meter_left: (0.0, 0.0),
            meter_right: (0.0, 0.0),
            clipping: false,
            auto_read: true,
            auto_write: false,
            auto_mode: crate::autorecord::Mode::Write,
        }
    }
}

/// Paints the header into `Rect(0, 0, width, 52)`. `hover_pos` is `StudioState::hover_pos` (window-space; `None`
/// while the pointer is outside the window or its position is not yet known).
pub fn draw_header(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    width: f32,
    st: &HeaderState,
    hover_pos: Option<(f32, f32)>,
) {
    let h = dim::HEADER_H as f32;
    c.fill_rect(Rect::new(0.0, 0.0, width, h), p.panel);
    c.fill_rect(Rect::new(0.0, h - 1.0, width, 1.0), p.line());
    crate::controls::draw_logo(c, p, f, Rect::new(11.0, 12.0, 28.0, 28.0));

    let btn = |c: &mut Canvas, x: f32, y: f32, w: f32, hh: f32, g: Glyph, st: IconButtonState| {
        let r = Rect::new(x, y, w, hh);
        let hover = point_hovers(hover_pos, r, st.enabled);
        draw_icon_button(c, p, r, g, IconButtonState { hover, ..st });
    };
    let flat = |on: bool, enabled: bool| IconButtonState {
        enabled,
        on,
        flat: true,
        ..Default::default()
    };
    btn(
        c,
        220.0,
        10.0,
        30.0,
        32.0,
        Glyph::OpenFile,
        flat(false, true),
    );
    btn(c, 254.0, 10.0, 30.0, 32.0, Glyph::Save, flat(false, true));
    btn(
        c,
        288.0,
        10.0,
        30.0,
        32.0,
        Glyph::Undo,
        flat(false, st.can_undo),
    );
    btn(
        c,
        322.0,
        10.0,
        30.0,
        32.0,
        Glyph::Redo,
        flat(false, st.can_redo),
    );
    let tr = |on: bool, hue: Option<yamaar_gfx::Color>| IconButtonState {
        enabled: true,
        on,
        on_hue: hue,
        ..Default::default()
    };
    btn(c, 366.0, 9.0, 34.0, 34.0, Glyph::ToStart, tr(false, None));
    btn(
        c,
        404.0,
        9.0,
        34.0,
        34.0,
        Glyph::Play,
        tr(st.playing, Some(p.cyan())),
    );
    btn(c, 442.0, 9.0, 34.0, 34.0, Glyph::Pause, tr(false, None));
    btn(c, 480.0, 9.0, 34.0, 34.0, Glyph::Stop, tr(false, None));
    btn(
        c,
        518.0,
        9.0,
        34.0,
        34.0,
        Glyph::Record,
        tr(st.recording, Some(p.danger)),
    );
    let bpm = st.bpm_now.as_ref().unwrap_or(&st.bpm);
    draw_lcd(c, p, f, Rect::new(566.0, 8.0, 76.0, 36.0), "BPM", bpm);
    draw_lcd(
        c,
        p,
        f,
        Rect::new(650.0, 8.0, 72.0, 36.0),
        "SIGNATURE",
        &st.signature,
    );
    draw_lcd(
        c,
        p,
        f,
        Rect::new(730.0, 8.0, 104.0, 36.0),
        "BAR . BEAT . TICK",
        &st.position,
    );
    draw_lcd(
        c,
        p,
        f,
        Rect::new(842.0, 8.0, 100.0, 36.0),
        "TIME",
        &st.time,
    );
    let plate = |on: bool| IconButtonState {
        enabled: true,
        on,
        ..Default::default()
    };
    // reading and writing automation is violet, as automation is everywhere
    let auto = |on: bool| IconButtonState {
        on_hue: Some(p.violet()),
        ..plate(on)
    };
    btn(c, 954.0, 10.0, 30.0, 32.0, Glyph::Loop, plate(st.loop_on));
    btn(
        c,
        988.0,
        10.0,
        30.0,
        32.0,
        Glyph::Metronome,
        plate(st.metronome_on),
    );
    btn(
        c,
        1022.0,
        10.0,
        30.0,
        32.0,
        Glyph::Follow,
        plate(st.follow_on),
    );
    btn(
        c,
        1056.0,
        10.0,
        30.0,
        32.0,
        Glyph::AutoRead,
        auto(st.auto_read),
    );
    btn(
        c,
        1090.0,
        10.0,
        30.0,
        32.0,
        Glyph::AutoWrite,
        auto(st.auto_write),
    );
    if let Some(r) = preroll_button(width) {
        btn(c, r.x, r.y, r.w, r.h, Glyph::Preroll, plate(st.preroll_on));
    }
    draw_hint_bar(c, p, f, Rect::new(48.0, 5.0, 168.0, 42.0), st);
    let right = header_right(width);
    if let Some(r) = right.meter {
        draw_master_meter(c, p, f, r, st);
    }
    if let Some(r) = right.render {
        btn(c, r.x, r.y, r.w, r.h, Glyph::Render, flat(false, true));
    }
    if let Some(r) = right.notes {
        btn(c, r.x, r.y, r.w, r.h, Glyph::Notes, flat(false, true));
    }
}

/// The pre-roll button (`HeaderBar::resized`: optional, placed after Auto-read and Auto-write, only when it fits before
/// the right-hand group). At 1480 there is no room; it appears once the header is 52 points wider (the Auto-write
/// button, NOT PORTED, would appear 34 points earlier, at 18 points wider, and its place stays empty here).
pub fn preroll_button(width: f32) -> Option<Rect> {
    (width >= 1480.0 + 52.0).then(|| Rect::new(1124.0, 10.0, 30.0, 32.0))
}

/// Placement of the header's right-hand group for a header of `width` logical points.
#[derive(Clone, Copy, Debug)]
pub struct HeaderRight {
    pub meter: Option<Rect>,
    pub render: Option<Rect>,
    pub notes: Option<Rect>,
}

/// Right-hand header group, responsive to the width: at 1480 and wider it is anchored to the right edge (the design
/// layout at 1480); between 1404 and 1480 the export / notes buttons are dropped; below that the master meter goes
/// too and the right group stays right-aligned. The left group (logo ..
/// auto-read, up to x = 1086) is fixed.
pub fn header_right(width: f32) -> HeaderRight {
    let dx = (width - 1480.0).max(0.0);
    if width >= 1480.0 {
        HeaderRight {
            meter: Some(Rect::new(1236.0 + dx, 8.0, 160.0, 36.0)),
            render: Some(Rect::new(1402.0 + dx, 10.0, 32.0, 32.0)),
            notes: Some(Rect::new(1438.0 + dx, 10.0, 32.0, 32.0)),
        }
    } else if width >= 1404.0 {
        HeaderRight {
            meter: Some(Rect::new(1236.0, 8.0, 160.0, 36.0)),
            render: None,
            notes: None,
        }
    } else {
        HeaderRight {
            meter: None,
            render: None,
            notes: None,
        }
    }
}

/// How long a status message holds the hint line before the saved / unsaved text returns (JUCE `HintBar`: 4 s).
pub const HINT_SECS: f64 = 4.0;

/// "Unsaved changes" or "All changes saved": the saved state as the hint line and the Dashboard say it.
pub fn saved_text(unsaved: bool) -> &'static str {
    if unsaved {
        "Unsaved changes"
    } else {
        "All changes saved"
    }
}

/// Keeps `transient_hint` in step with the status message: a new message shows for `HINT_SECS` from `now`. The message
/// already present at the start is not shown. Returns true when the hint line changed.
pub fn update_hint(st: &mut HeaderState, status: &str, now: f64) -> bool {
    if !st.hint_primed {
        // the message already there is not new: it is marked as shown long ago
        st.hint_seen = status.to_string();
        st.hint_since = f64::NEG_INFINITY;
        st.hint_primed = true;
    } else if status != st.hint_seen {
        st.hint_seen = status.to_string();
        st.hint_since = now;
    }
    let shown = if !st.hint_seen.is_empty() && now - st.hint_since < HINT_SECS {
        st.hint_seen.as_str()
    } else {
        ""
    };
    if shown == st.transient_hint {
        return false;
    }
    st.transient_hint = shown.to_string();
    true
}

/// The hint bar: project name (12.5 bold, with " *" when there are unsaved changes) over a 10 px line that shows a
/// transient status for a few seconds, otherwise the saved / unsaved state, in a recessed box.
pub fn draw_hint_bar(c: &mut Canvas, p: &Palette, f: &UiFonts, b: Rect, st: &HeaderState) {
    c.fill_rounded_rect(b, radius::CONTROL, p.panel_sunken);
    c.stroke_rounded_rect(b, radius::CONTROL, 1.0, p.border);
    let r = Rect::new(b.x + 7.0, b.y + 3.0, b.w - 14.0, b.h - 6.0);
    let name = if st.unsaved {
        format!("{} *", st.project_name)
    } else {
        st.project_name.clone()
    };
    draw_text(
        c,
        &f.bold,
        &name,
        Rect::new(r.x, r.y, r.w, 15.0),
        12.5,
        Justify::Left,
        p.text,
    );
    let line = if st.transient_hint.is_empty() {
        saved_text(st.unsaved)
    } else {
        st.transient_hint.as_str()
    };
    let line = crate::lcd::ellipsis(&f.regular, line, 10.0, r.w);
    draw_text(
        c,
        &f.regular,
        &line,
        Rect::new(r.x, r.y + 15.0, r.w, 10.0),
        10.0,
        Justify::Left,
        p.text_dim,
    );
}

impl HeaderState {
    /// Feeds the real output peaks (linear, since the last call) into the header's master meter like `MasterMeterView`:
    /// level falls 24 dB/s, the hold keeps the loudest peak until cleared, the lamp lights at 1.0 or more.
    /// True if anything changed.
    pub fn feed_master_meter(&mut self, l: f32, r: f32, dt: f32) -> bool {
        let before = (self.meter_left, self.meter_right, self.clipping);
        let fall = 10f32.powf(-24.0 * dt / 20.0);
        for (ch, peak) in [(&mut self.meter_left, l), (&mut self.meter_right, r)] {
            let level = (ch.0 * fall).max(peak);
            *ch = (if level < 1e-4 { 0.0 } else { level }, ch.1.max(peak));
        }
        self.clipping |= l >= 1.0 || r >= 1.0;
        before != (self.meter_left, self.meter_right, self.clipping)
    }

    /// Click on the meter: forget the peak holds and the clip lamp.
    pub fn clear_master_meter(&mut self) {
        self.meter_left.1 = 0.0;
        self.meter_right.1 = 0.0;
        self.clipping = false;
    }
}

fn meter_pos(linear: f32) -> f32 {
    let db = if linear <= 0.0 {
        -200.0
    } else {
        20.0 * linear.log10()
    };
    ((db + 60.0) / 63.0).clamp(0.0, 1.0)
}

/// The master meter (160 x 36 full form): caption column, L / R bars, peak numbers, clip lamp.
pub fn draw_master_meter(c: &mut Canvas, p: &Palette, f: &UiFonts, b: Rect, st: &HeaderState) {
    c.fill_rounded_rect(b, radius::CONTROL, p.panel_sunken);
    c.stroke_rounded_rect(b, radius::CONTROL, 1.0, p.border);
    let mut inner = Rect::new(b.x + 5.0, b.y + 4.0, b.w - 10.0, b.h - 8.0);
    let lamp_c = yamaar_gfx::Point::new(inner.right() - 4.0, inner.y + inner.h * 0.5);
    inner.w -= 8.0 + 3.0;
    let clip = st.clipping;
    if clip {
        c.fill_circle(lamp_c, 5.0, p.danger.with_alpha_f(0.35));
    }
    c.fill_circle(lamp_c, 4.0, if clip { p.danger } else { p.border });
    let numbers = Rect::new(inner.right() - 31.0, inner.y, 31.0, inner.h);
    inner.w -= 31.0 + 3.0;
    if b.w >= 150.0 {
        let cap = Rect::new(inner.x, inner.y, 42.0, inner.h);
        inner.x += 42.0 + 3.0;
        inner.w -= 42.0 + 3.0;
        let half = cap.h * 0.5;
        draw_text(
            c,
            &f.bold,
            "MASTER",
            Rect::new(cap.x, cap.y + half - 9.5, cap.w, 9.5),
            9.5,
            Justify::Left,
            if clip { p.danger } else { p.text },
        );
        draw_text(
            c,
            &f.regular,
            "STEREO",
            Rect::new(cap.x, cap.y + half, cap.w, 8.5),
            8.5,
            Justify::Left,
            p.text_dim,
        );
    }
    let letters = Rect::new(inner.x, inner.y, 8.0, inner.h);
    inner.x += 8.0 + 2.0;
    inner.w -= 8.0 + 2.0;
    let bar_h = ((inner.h - 3.0) * 0.5).max(3.0);
    let top = Rect::new(inner.x, inner.y, inner.w, bar_h);
    let bottom = Rect::new(inner.x, inner.y + bar_h + 3.0, inner.w, bar_h);
    draw_text(
        c,
        &f.bold,
        "L",
        Rect::new(letters.x, top.y, letters.w, bar_h),
        8.5,
        Justify::Centre,
        p.text_dim,
    );
    draw_text(
        c,
        &f.bold,
        "R",
        Rect::new(letters.x, bottom.y, letters.w, bar_h),
        8.5,
        Justify::Centre,
        p.text_dim,
    );
    let mut bar = |r: Rect, (level, hold): (f32, f32)| {
        c.fill_rect_aa(r, p.panel);
        let lv = meter_pos(level);
        let (amber, red, zero) = (meter_pos(0.25), meter_pos(0.708), meter_pos(1.0));
        for (from, to, col) in [
            (0.0, amber, p.ok),
            (amber, red, p.warn),
            (red, 1.0, p.danger),
        ] {
            let (a, z) = (f32::min(from, lv), f32::min(to, lv));
            if z > a {
                c.fill_rect_aa(Rect::new(r.x + r.w * a, r.y, r.w * (z - a), r.h), col);
            }
        }
        c.fill_rect_aa(
            Rect::new(r.x + r.w * zero - 0.5, r.y, 1.0, r.h),
            p.text.with_alpha_f(0.28),
        );
        if hold > 0.0 {
            let hx = r.x + r.w * meter_pos(hold);
            c.fill_rect_aa(
                Rect::new(hx - 1.0, r.y, 2.0, r.h),
                if hold > 1.0 { p.danger } else { p.text },
            );
        }
    };
    bar(top, st.meter_left);
    bar(bottom, st.meter_right);
    for (r, (level, hold)) in [(top, st.meter_left), (bottom, st.meter_right)] {
        let held = f32::max(hold, level);
        let db = if held <= 0.0 {
            -200.0
        } else {
            20.0 * held.log10()
        };
        let txt = if db <= -60.0 {
            "-inf".to_string()
        } else {
            format!("{db:.1}")
        };
        draw_text(
            c,
            &f.bold,
            &txt,
            Rect::new(numbers.x, r.y, numbers.w, bar_h),
            9.5,
            Justify::Right,
            if held > 1.0 { p.danger } else { p.text },
        );
    }
}

#[cfg(test)]
mod responsive_tests {
    use super::*;

    #[test]
    fn right_group_collapses_in_steps() {
        let widths = [
            1280.0, 1340.0, 1403.0, 1404.0, 1479.0, 1480.0, 1600.0, 1920.0, 3440.0,
        ];
        let mut prev_items = 0;
        for w in widths {
            let r = header_right(w);
            let items =
                r.meter.is_some() as i32 + r.render.is_some() as i32 + r.notes.is_some() as i32;
            assert!(
                items >= prev_items,
                "items must not decrease as the window grows: {w}"
            );
            prev_items = items;
            for rect in [r.meter, r.render, r.notes].into_iter().flatten() {
                assert!(
                    rect.x >= 1086.0 + 8.0,
                    "{w}: overlaps the left group ({rect:?})"
                );
                assert!(
                    rect.right() <= w + 0.01,
                    "{w}: clipped by the window edge ({rect:?})"
                );
            }
            // groups do not overlap each other
            let all: Vec<Rect> = [r.meter, r.render, r.notes].into_iter().flatten().collect();
            for i in 0..all.len() {
                for j in i + 1..all.len() {
                    let (a, b) = (all[i], all[j]);
                    assert!(
                        a.right() <= b.x + 0.01 || b.right() <= a.x + 0.01,
                        "{w}: {a:?} overlaps {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn design_width_keeps_the_original_positions() {
        let r = header_right(1480.0);
        assert_eq!(
            (r.meter.unwrap().x, r.render.unwrap().x, r.notes.unwrap().x),
            (1236.0, 1402.0, 1438.0)
        );
    }

    #[test]
    fn wide_windows_anchor_the_group_to_the_right_edge() {
        let r = header_right(1920.0);
        assert_eq!(r.notes.unwrap().right(), 1920.0 - 10.0);
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    #[test]
    fn the_saved_state_text_follows_the_flag() {
        assert_eq!(saved_text(true), "Unsaved changes");
        assert_eq!(saved_text(false), "All changes saved");
    }

    #[test]
    fn a_status_message_holds_the_hint_for_four_seconds_then_the_saved_state_returns() {
        let mut st = HeaderState::default();
        // the message already there at start is not shown as new
        st.transient_hint.clear();
        assert!(!update_hint(&mut st, "Workspace ready", 0.0));
        assert_eq!(st.transient_hint, "");
        // a new message shows at once
        assert!(update_hint(&mut st, "Saved \"a.json\".", 10.0));
        assert_eq!(st.transient_hint, "Saved \"a.json\".");
        // still shown just before four seconds
        assert!(!update_hint(&mut st, "Saved \"a.json\".", 13.9));
        assert_eq!(st.transient_hint, "Saved \"a.json\".");
        // then it goes, and the saved / unsaved text is what the line shows
        assert!(update_hint(&mut st, "Saved \"a.json\".", 14.1));
        assert_eq!(st.transient_hint, "");
    }

    #[test]
    fn an_empty_status_shows_nothing() {
        let mut st = HeaderState::default();
        update_hint(&mut st, "Workspace ready", 0.0);
        assert!(!update_hint(&mut st, "", 1.0));
        assert_eq!(st.transient_hint, "");
    }

    #[test]
    fn the_default_header_is_clean() {
        let st = HeaderState::default();
        assert!(!st.unsaved, "a new project starts saved");
    }
}
