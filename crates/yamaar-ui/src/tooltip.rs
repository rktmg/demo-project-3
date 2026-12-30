//! The DAW-wide tooltip engine: timing, text layout, placement and painting, shared by every screen.
//!
//! Behaviour reference: JUCE `TooltipWindow` as the original application creates it (`TooltipWindow (this, 600)`,
//! `MainComponent.cpp`) with the original look (`YamAarLookAndFeel::drawTooltip`). This module re-implements that behaviour
//! in Rust; no JUCE code is used.
//!
//! * A tip appears once the pointer has rested on a control for [`DELAY_SECS`] (600 ms).
//! * While a tip shows, moving within the same control keeps it where it is (no flicker). Moving onto another control
//!   that has a tip replaces it at once; moving onto nothing hides it.
//! * Within [`RESHOW_SECS`] of a tip going away, the next control's tip appears without the delay (sweeping along a
//!   toolbar reads each tip immediately), as `TooltipWindow` does.
//! * A pointer movement of more than [`QUICK_MOVE_PX`] while no tip shows starts the wait again.
//! * A button press hides the tip, and it stays hidden until the pointer moves (JUCE: no tip at the last mouse-down
//!   position). A wheel movement hides it too; it may come back after the delay.
//! * Nothing shows while the caller reports the tip as blocked (tips switched off, a menu or prompt open, a drag).
//! * Each resolved tip carries a context number (screen, page, panel state...). A tip whose context is no longer the
//!   current one is never painted, so switching screens or workspaces cannot leave a stale or stuck tip.
//!
//! The box is the original's: a raised gradient plate with a 4 px corner, the 12 px interface font, 6 / 3 px padding, at
//! most [`MAX_WIDTH`] wide with lines broken at spaces (an explicit `\n` starts a new line). It is placed like
//! `LookAndFeel::getTooltipBounds` (below right of the pointer, or above / left of it in the lower / right half of the
//! window), kept inside the window, and moved above or below the control it explains when it would cover it.
//!
//! The engine never handles clicks: a tip is only painted, so it cannot intercept the pointer or change a hit box.
//! Nothing here runs on, or blocks, the audio thread.

use std::borrow::Cow;
use yamaar_gfx::{Canvas, Rect};

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::Palette;

/// How long the pointer must rest on a control before its tip shows (`TooltipWindow (this, 600)`).
pub const DELAY_SECS: f64 = 0.6;
/// After a tip goes away, the next control's tip shows without the delay for this long (`TooltipWindow`: 500 ms).
pub const RESHOW_SECS: f64 = 0.5;
/// A pointer movement larger than this (logical px) while no tip shows starts the wait again (`TooltipWindow`: 12 px).
pub const QUICK_MOVE_PX: f32 = 12.0;
/// Widest box (logical px), as JUCE's tooltip layout (`maxToolTipWidth`).
pub const MAX_WIDTH: f32 = 400.0;
/// Font size of the tip text (`YamAarLookAndFeel::drawTooltip`: `theme::font (12.0f)`).
pub const FONT_PX: f32 = 12.0;
/// Height of one line of tip text.
pub const LINE_PX: f32 = 15.0;
/// Inner padding of the box (`drawFittedText` area reduced by 6 / 3).
pub const PAD_X: f32 = 6.0;
pub const PAD_Y: f32 = 3.0;
/// Most lines a tip shows (`drawFittedText (..., 8)`); longer text ends with "...".
pub const MAX_LINES: usize = 8;
/// Space kept between the box and the control it is moved away from.
pub const GAP: f32 = 4.0;

/// The stable identity of a control for the tooltip system: a static name and, for repeated controls (a mixer strip, a
/// rack row, a step), an index. Two targets with the same key and the same text are the same tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TipKey {
    pub id: &'static str,
    pub index: u32,
}

impl TipKey {
    pub const fn new(id: &'static str) -> TipKey {
        TipKey { id, index: 0 }
    }

    pub fn at(id: &'static str, index: usize) -> TipKey {
        TipKey {
            id,
            index: u32::try_from(index).unwrap_or(u32::MAX),
        }
    }
}

/// A control under the pointer that has a description: its identity, its rectangle in window coordinates (the same
/// rectangle its clicks use) and the text. Static texts are borrowed, so resolving them allocates nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct TipTarget {
    pub key: TipKey,
    pub area: Rect,
    pub text: Cow<'static, str>,
}

impl TipTarget {
    pub fn new(id: &'static str, area: Rect, text: impl Into<Cow<'static, str>>) -> TipTarget {
        TipTarget {
            key: TipKey::new(id),
            area,
            text: text.into(),
        }
    }

    pub fn indexed(
        id: &'static str,
        index: usize,
        area: Rect,
        text: impl Into<Cow<'static, str>>,
    ) -> TipTarget {
        TipTarget {
            key: TipKey::at(id, index),
            area,
            text: text.into(),
        }
    }

    /// The same target with its rectangle moved by `(dx, dy)` (zone-local to window coordinates).
    pub fn offset(mut self, dx: f32, dy: f32) -> TipTarget {
        self.area = Rect::new(self.area.x + dx, self.area.y + dy, self.area.w, self.area.h);
        self
    }

    /// Same control, same words: the shown tip stays as it is.
    pub fn same_as(&self, o: &TipTarget) -> bool {
        self.key == o.key && self.text == o.text
    }
}

/// A tip on screen: what it explains and the pointer position it appeared at (the box does not follow the pointer).
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub target: TipTarget,
    pub anchor: (f32, f32),
}

/// The tooltip state of one window. All times are the caller's clock in seconds.
#[derive(Clone, Debug)]
pub struct TipState {
    pointer: Option<(f32, f32)>,
    target: Option<TipTarget>,
    context: u64,
    /// When the pointer last arrived on a new target (or moved quickly, or a tip was dismissed).
    dwell_since: f64,
    /// The tip that is showing, once a movement has fixed it (a tip that appeared after the delay is derived).
    shown: Option<Shown>,
    last_hide: f64,
    /// A press happened here: no tip until the pointer leaves this point.
    press_at: Option<(f32, f32)>,
}

impl Default for TipState {
    fn default() -> TipState {
        TipState::new()
    }
}

fn same(a: &Option<TipTarget>, b: &Option<TipTarget>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same_as(b),
        (None, None) => true,
        _ => false,
    }
}

impl TipState {
    pub fn new() -> TipState {
        TipState {
            pointer: None,
            target: None,
            context: 0,
            dwell_since: 0.0,
            shown: None,
            last_hide: f64::NEG_INFINITY,
            press_at: None,
        }
    }

    /// The pointer moved to `(x, y)`, where `target` is the control under it (resolved in `context`). `blocked`: tips may
    /// not show right now (they are switched off, a menu is open...).
    pub fn pointer_moved(
        &mut self,
        now: f64,
        x: f32,
        y: f32,
        target: Option<TipTarget>,
        context: u64,
        blocked: bool,
    ) {
        let quick = self
            .pointer
            .is_none_or(|(px, py)| (x - px).hypot(y - py) > QUICK_MOVE_PX);
        if self.press_at.is_some_and(|p| p != (x, y)) {
            self.press_at = None;
        }
        self.update(now, Some((x, y)), target, context, blocked, quick);
    }

    /// The control under a pointer that has not moved may have changed (a page switched, a control was removed or its
    /// text changed): `target` is what is under the pointer now.
    pub fn retarget(&mut self, now: f64, target: Option<TipTarget>, context: u64, blocked: bool) {
        let p = self.pointer;
        self.update(now, p, target, context, blocked, false);
    }

    fn update(
        &mut self,
        now: f64,
        pointer: Option<(f32, f32)>,
        target: Option<TipTarget>,
        context: u64,
        blocked: bool,
        quick: bool,
    ) {
        let was = self.current(now, self.context, blocked);
        let changed = context != self.context || !same(&self.target, &target);
        if changed || quick {
            self.dwell_since = now;
        }
        self.pointer = pointer;
        self.context = context;
        let anchor = pointer.unwrap_or((0.0, 0.0));
        self.shown = match (was, &target) {
            // a tip was showing: the same control keeps it, another one replaces it at once, nothing hides it
            (Some(s), Some(t)) if s.target.same_as(t) => Some(Shown {
                target: t.clone(),
                anchor: s.anchor,
            }),
            (Some(_), Some(t)) => Some(Shown {
                target: t.clone(),
                anchor,
            }),
            (Some(_), None) => {
                self.last_hide = now;
                None
            }
            // no tip: one shows at once only just after another went away
            (None, Some(t))
                if changed
                    && !blocked
                    && self.press_at.is_none()
                    && now < self.last_hide + RESHOW_SECS =>
            {
                Some(Shown {
                    target: t.clone(),
                    anchor,
                })
            }
            (None, _) => None,
        };
        self.target = target;
    }

    /// A button press (`press = true`) or a wheel movement: the tip goes away. After a press it stays away until the
    /// pointer moves.
    pub fn dismiss(&mut self, now: f64, press: bool) {
        if self.current(now, self.context, false).is_some() {
            self.last_hide = now;
        }
        self.shown = None;
        self.dwell_since = now;
        if press {
            self.press_at = self.pointer;
        }
    }

    /// Forget the pointer (it left the window): nothing shows until it comes back.
    pub fn leave(&mut self, now: f64) {
        if self.shown.is_some() {
            self.last_hide = now;
        }
        self.pointer = None;
        self.target = None;
        self.shown = None;
    }

    /// The tip to paint now, if any. `context` is the caller's current context: a tip resolved in another one is stale.
    pub fn current(&self, now: f64, context: u64, blocked: bool) -> Option<Shown> {
        if blocked || context != self.context {
            return None;
        }
        let p = self.pointer?;
        if self.press_at == Some(p) {
            return None;
        }
        if let Some(s) = &self.shown {
            return Some(s.clone());
        }
        let t = self.target.as_ref()?;
        (now - self.dwell_since >= DELAY_SECS).then(|| Shown {
            target: t.clone(),
            anchor: p,
        })
    }

    /// The control under the pointer (whether or not its tip shows yet).
    pub fn target(&self) -> Option<&TipTarget> {
        self.target.as_ref()
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    pub fn context(&self) -> u64 {
        self.context
    }

    /// When the tip of the control under the pointer will appear (for a host that sleeps between frames), if it is not
    /// showing yet.
    pub fn next_wake(&self) -> Option<f64> {
        (self.target.is_some() && self.shown.is_none()).then_some(self.dwell_since + DELAY_SECS)
    }
}

/// Breaks `text` into lines no wider than `max_w` (measured by `measure`), at spaces; `\n` starts a new line. A word wider
/// than a line gets a line of its own. At most [`MAX_LINES`] lines; cut text ends with "...".
pub fn layout_lines(text: &str, max_w: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ').filter(|w| !w.is_empty()) {
            if cur.is_empty() {
                cur.push_str(word);
                continue;
            }
            let cand_w = measure(&cur) + measure(" ") + measure(word);
            if cand_w <= max_w {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(std::mem::take(&mut cur));
                cur.push_str(word);
            }
        }
        lines.push(cur);
    }
    while lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(l) = lines.last_mut() {
            l.push_str("...");
        }
    }
    lines
}

/// The size of the box for these lines.
pub fn box_size(lines: &[String], measure: &dyn Fn(&str) -> f32) -> (f32, f32) {
    let text_w = lines.iter().map(|l| measure(l)).fold(0.0f32, f32::max);
    let w = (text_w.ceil() + 2.0 * PAD_X + 2.0).min(MAX_WIDTH + 2.0 * PAD_X);
    let h = lines.len().max(1) as f32 * LINE_PX + 2.0 * PAD_Y;
    (w, h)
}

fn keep_inside(r: Rect, bounds: Rect) -> Rect {
    let x = r.x.min(bounds.x + bounds.w - r.w).max(bounds.x);
    let y = r.y.min(bounds.y + bounds.h - r.h).max(bounds.y);
    Rect::new(x, y, r.w, r.h)
}

fn fits(r: Rect, bounds: Rect) -> bool {
    r.x >= bounds.x
        && r.y >= bounds.y
        && r.x + r.w <= bounds.x + bounds.w
        && r.y + r.h <= bounds.y + bounds.h
}

/// Where a `w` x `h` box goes for a pointer at `anchor` over `control`, inside `bounds` (the window).
/// `LookAndFeel::getTooltipBounds`: right of and below the pointer (24 / 6 px), or left of / above it when the pointer is
/// in the right / lower half; then kept inside the window. If the box then covers the control, it moves just below (or,
/// in the lower half, just above) the control when that fits.
pub fn place(anchor: (f32, f32), control: Rect, w: f32, h: f32, bounds: Rect) -> Rect {
    let (ax, ay) = anchor;
    let lower = ay > bounds.y + bounds.h * 0.5;
    let x = if ax > bounds.x + bounds.w * 0.5 {
        ax - (w + 12.0)
    } else {
        ax + 24.0
    };
    let y = if lower { ay - (h + 6.0) } else { ay + 6.0 };
    let r = keep_inside(Rect::new(x, y, w, h), bounds);
    if !r.intersects(&control) {
        return r;
    }
    let below = Rect::new(r.x, control.y + control.h + GAP, w, h);
    let above = Rect::new(r.x, control.y - GAP - h, w, h);
    let order = if lower {
        [above, below]
    } else {
        [below, above]
    };
    order.into_iter().find(|c| fits(*c, bounds)).unwrap_or(r)
}

/// The box a tip occupies when painted (for repaint regions and tests).
pub fn tip_rect(f: &UiFonts, s: &Shown, bounds: Rect) -> Rect {
    let text = crate::i18n::tr(&s.target.text);
    let measure = |t: &str| f.regular.text_width(t, FONT_PX);
    let lines = layout_lines(&text, MAX_WIDTH, &measure);
    let (w, h) = box_size(&lines, &measure);
    place(s.anchor, s.target.area, w, h, bounds)
}

/// Paints a tip in window coordinates: the original's raised plate and the wrapped text (in the active language).
pub fn draw(c: &mut Canvas, p: &Palette, f: &UiFonts, s: &Shown, bounds: Rect) {
    let text = crate::i18n::tr(&s.target.text);
    let measure = |t: &str| f.regular.text_width(t, FONT_PX);
    let lines = layout_lines(&text, MAX_WIDTH, &measure);
    let (w, h) = box_size(&lines, &measure);
    let r = place(s.anchor, s.target.area, w, h, bounds);
    crate::lookandfeel::draw_tooltip_box(c, p, r);
    for (k, l) in lines.iter().enumerate() {
        draw_text(
            c,
            &f.regular,
            l,
            Rect::new(
                r.x + PAD_X,
                r.y + PAD_Y + k as f32 * LINE_PX,
                r.w - 2.0 * PAD_X + 2.0,
                LINE_PX,
            ),
            FONT_PX,
            Justify::Left,
            p.text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &'static str, text: &'static str) -> Option<TipTarget> {
        Some(TipTarget::new(id, Rect::new(0.0, 0.0, 20.0, 20.0), text))
    }

    #[test]
    fn a_tip_waits_for_the_delay() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        assert!(s.current(0.5, 1, false).is_none());
        assert_eq!(s.current(0.6, 1, false).unwrap().target.text, "A");
    }

    #[test]
    fn small_moves_on_the_same_control_keep_the_tip() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        s.pointer_moved(1.0, 6.0, 5.0, t("a", "A"), 1, false);
        let shown = s.current(1.0, 1, false).expect("still showing");
        assert_eq!(
            shown.anchor,
            (5.0, 5.0),
            "the box does not follow the pointer"
        );
    }

    #[test]
    fn another_control_replaces_the_tip_at_once_and_nothing_hides_it() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        s.pointer_moved(1.0, 30.0, 5.0, t("b", "B"), 1, false);
        assert_eq!(s.current(1.0, 1, false).unwrap().target.text, "B");
        s.pointer_moved(1.1, 60.0, 5.0, None, 1, false);
        assert!(s.current(1.1, 1, false).is_none());
        // just after it went away, the next control's tip shows without the delay
        s.pointer_moved(1.3, 90.0, 5.0, t("c", "C"), 1, false);
        assert!(s.current(1.3, 1, false).is_some());
    }

    #[test]
    fn a_press_hides_the_tip_until_the_pointer_moves() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        assert!(s.current(0.7, 1, false).is_some());
        s.dismiss(0.7, true);
        assert!(s.current(2.0, 1, false).is_none());
        s.pointer_moved(2.0, 6.0, 5.0, t("a", "A"), 1, false);
        assert!(
            s.current(2.0, 1, false).is_some(),
            "moved away from the press point"
        );
    }

    #[test]
    fn a_changed_context_never_shows_a_stale_tip() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        assert!(s.current(1.0, 2, false).is_none());
        s.retarget(1.0, t("b", "B"), 2, false);
        assert!(
            s.current(1.0, 2, false).is_some(),
            "switched straight to the new control"
        );
    }

    #[test]
    fn changed_text_on_the_same_control_updates_the_tip() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "Step 1 (off)"), 1, false);
        assert!(s.current(0.7, 1, false).is_some());
        s.retarget(0.8, t("a", "Step 1 (on)"), 1, false);
        assert_eq!(s.current(0.8, 1, false).unwrap().target.text, "Step 1 (on)");
    }

    #[test]
    fn blocked_tips_do_not_show() {
        let mut s = TipState::new();
        s.pointer_moved(0.0, 5.0, 5.0, t("a", "A"), 1, false);
        assert!(s.current(1.0, 1, true).is_none());
        assert!(s.current(1.0, 1, false).is_some());
    }

    #[test]
    fn lines_break_at_spaces_and_on_newlines() {
        let m = |s: &str| s.chars().count() as f32;
        assert_eq!(layout_lines("aaa bbb ccc", 7.0, &m), vec!["aaa bbb", "ccc"]);
        assert_eq!(layout_lines("one\ntwo", 50.0, &m), vec!["one", "two"]);
        assert_eq!(layout_lines("x", 5.0, &m), vec!["x"]);
        let many = "a\n".repeat(20);
        let l = layout_lines(&many, 50.0, &m);
        assert_eq!(l.len(), MAX_LINES);
        assert!(l[MAX_LINES - 1].ends_with("..."));
    }

    #[test]
    fn placement_stays_inside_and_avoids_the_control() {
        let win = Rect::new(0.0, 0.0, 1000.0, 800.0);
        // upper left: below right of the pointer
        let r = place(
            (100.0, 100.0),
            Rect::new(90.0, 90.0, 20.0, 20.0),
            120.0,
            21.0,
            win,
        );
        assert_eq!((r.x, r.y), (124.0, 106.0));
        // right edge: left of the pointer, inside the window
        let r = place(
            (990.0, 100.0),
            Rect::new(980.0, 90.0, 20.0, 20.0),
            200.0,
            21.0,
            win,
        );
        assert!(r.x + r.w <= 1000.0 && r.x >= 0.0);
        // a tall control under the box: the box goes below it
        let ctl = Rect::new(80.0, 90.0, 200.0, 60.0);
        let r = place((100.0, 100.0), ctl, 120.0, 21.0, win);
        assert!(!r.intersects(&ctl));
        assert_eq!(r.y, ctl.y + ctl.h + GAP);
        // lower half: above the pointer, and above the control when it would cover it
        let ctl = Rect::new(80.0, 700.0, 200.0, 40.0);
        let r = place((100.0, 710.0), ctl, 120.0, 21.0, win);
        assert!(r.y + r.h <= ctl.y);
    }
}
