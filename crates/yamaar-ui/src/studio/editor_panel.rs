//! The bottom editor panel's visibility state: Full (the editor fills the arrangement area) and Hidden (only the
//! lower-zone tab strip stays). One state object feeds the layout, the drawing, the hit-testing and the Editor Bar, so
//! they cannot disagree. Mirrors the original `EditorPanelLogic` (Open / Switch / Close) and `LowerZone` (Full / Hide).
//!
//! Invariant: Full and Hidden are never both set. Hiding leaves Full first; showing the panel never turns Full on.

use std::cell::Cell;

/// What a click on an Editor Bar button does to the panel (original `editorpanel::Action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorAction {
    /// The panel is hidden: show the requested editor.
    Open,
    /// The panel shows another editor: switch to the requested one.
    Switch,
    /// The panel shows the requested editor: hide the panel.
    Close,
}

/// Original `onToolbarButton`: closed -> Open; open on another editor -> Switch; open on the same editor -> Close.
pub fn toolbar_action(hidden: bool, shown_tab: usize, requested: usize) -> EditorAction {
    if hidden {
        EditorAction::Open
    } else if shown_tab == requested {
        EditorAction::Close
    } else {
        EditorAction::Switch
    }
}

/// Length of the Hide / Show slide (JUCE `LowerZone::slideTo`: 180 ms, ease-out).
pub const SLIDE_SECS: f32 = 0.18;

/// A running Hide / Show slide of the docked panel's body: the body height goes from `from` to `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelAnim {
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
}

impl PanelAnim {
    /// The body height now, eased out over `SLIDE_SECS`.
    pub fn current(&self) -> f32 {
        let t = (self.elapsed / SLIDE_SECS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }
    pub fn finished(&self) -> bool {
        self.elapsed >= SLIDE_SECS
    }
}

/// The panel's visibility. `Default` is the start state: docked at its normal height, not Full, not Hidden.
///
/// `floating`: the editor lives in its own window. `hidden` with `floating` means that window is closed (the state
/// of the editor is kept). Equality compares the visibility only, not a running slide.
#[derive(Clone, Copy, Debug, Default)]
pub struct PanelState {
    pub hidden: bool,
    pub full: bool,
    pub floating: bool,
    pub anim: Option<PanelAnim>,
}

impl PartialEq for PanelState {
    fn eq(&self, o: &Self) -> bool {
        self.hidden == o.hidden && self.full == o.full && self.floating == o.floating
    }
}

impl PanelState {
    /// Advances a running slide by `dt` seconds. True while the picture is still changing.
    pub fn tick(&mut self, dt: f64) -> bool {
        let Some(a) = self.anim.as_mut() else {
            return false;
        };
        a.elapsed += dt as f32;
        if a.finished() {
            self.anim = None;
            return true;
        }
        true
    }

    /// The floating editor's window should be open.
    pub fn window_open(&self) -> bool {
        self.floating && !self.hidden
    }

    /// Detach: the editor moves into its own window (and is shown).
    pub fn detach(&mut self) {
        self.floating = true;
        self.hidden = false;
    }

    /// Dock: the editor returns to the main window at its docked size (JUCE `onDock` always un-hides).
    pub fn dock(&mut self) {
        self.floating = false;
        self.hidden = false;
    }

    /// The Float / Dock button.
    pub fn toggle_floating(&mut self) {
        if self.floating {
            self.dock();
        } else {
            self.detach();
        }
    }

    /// Shows the panel at its docked size (Hide off). Never turns Full on.
    pub fn show(&mut self) {
        self.hidden = false;
    }

    /// Hides the panel. A Full panel leaves Full first, so the arrangement comes back with the panel hidden. A floating
    /// editor's window closes (its state is kept for the next Show).
    pub fn hide(&mut self) {
        self.full = false;
        self.hidden = true;
    }

    /// The Hide / Show button.
    pub fn toggle_hidden(&mut self) {
        if self.hidden {
            self.show();
        } else {
            self.hide();
        }
    }

    /// The Full button: Full -> docked; docked or hidden -> Full (a hidden panel is shown first).
    pub fn toggle_full(&mut self) {
        if self.full {
            self.full = false;
        } else {
            self.hidden = false;
            self.full = true;
        }
    }

    /// Whether the arrangement (track list, ruler, clip bar) is drawn and takes clicks.
    pub fn arrangement_visible(&self) -> bool {
        !self.full
    }

    /// The tab that is highlighted in the Editor Bar: none while the panel is hidden.
    pub fn highlighted(&self, open_page: usize) -> Option<usize> {
        if self.hidden {
            None
        } else {
            Some(open_page)
        }
    }

    /// Full and Hidden are never both on, and a running slide only exists for the docked panel.
    pub fn is_consistent(&self) -> bool {
        !(self.full && self.hidden) && !(self.anim.is_some() && self.floating)
    }
}

/// The body height of the docked panel for a visibility state (no slide): 0 when hidden, the Full height when Full,
/// otherwise the normal height. Layout and the Hide / Show animation both use it.
pub fn body_h_for(p: PanelState) -> f32 {
    use super::layout::{docked_normal_h, full_body_h};
    if p.hidden || p.floating {
        0.0
    } else if p.full {
        full_body_h()
    } else {
        docked_normal_h()
    }
}

thread_local! {
    /// The panel state the layout helpers read (`layout::lower_h` and friends). The shell and the Studio draw / click
    /// code set it from `StudioState::panel` before they lay anything out, the same way the viewport is set.
    static PANEL: Cell<PanelState> = const { Cell::new(PanelState { hidden: false, full: false, floating: false, anim: None }) };
}

/// Sets the panel state the layout helpers use on this thread.
pub fn set_panel_state(p: PanelState) {
    PANEL.with(|c| c.set(p));
}

/// The panel state the layout helpers use on this thread.
pub fn panel_state() -> PanelState {
    PANEL.with(|c| c.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_button_opens_switches_and_closes_like_the_original() {
        // closed: any editor opens
        for tab in 0..6 {
            assert_eq!(toolbar_action(true, tab, 2), EditorAction::Open);
        }
        // open on another editor: switch
        assert_eq!(toolbar_action(false, 0, 2), EditorAction::Switch);
        // open on the same editor: close
        assert_eq!(toolbar_action(false, 2, 2), EditorAction::Close);
    }

    #[test]
    fn full_toggles_and_docks_back_without_hiding() {
        let mut p = PanelState::default();
        p.toggle_full();
        assert!(p.full && !p.hidden);
        assert!(!p.arrangement_visible());
        p.toggle_full();
        assert!(!p.full && !p.hidden);
        assert!(p.arrangement_visible());
    }

    #[test]
    fn hide_leaves_full_first_and_reopen_comes_back_docked() {
        let mut p = PanelState::default();
        p.toggle_full();
        p.hide();
        assert!(p.hidden && !p.full, "hiding a Full panel exits Full");
        assert!(p.is_consistent());
        p.show();
        assert!(!p.hidden && !p.full, "reopening returns docked, not Full");
    }

    #[test]
    fn full_on_a_hidden_panel_shows_it_first() {
        let mut p = PanelState::default();
        p.hide();
        p.toggle_full();
        assert!(!p.hidden && p.full);
        assert!(p.is_consistent());
    }

    #[test]
    fn toggle_hidden_round_trips_and_never_leaves_full_with_hidden() {
        let mut p = PanelState::default();
        p.toggle_full();
        p.toggle_hidden();
        p.toggle_hidden();
        assert!(!p.hidden && !p.full);
        for _ in 0..3 {
            p.toggle_full();
            p.toggle_hidden();
            assert!(p.is_consistent());
        }
    }

    #[test]
    fn highlight_follows_visibility_and_keeps_the_editor() {
        let mut p = PanelState::default();
        assert_eq!(p.highlighted(3), Some(3));
        p.hide();
        assert_eq!(p.highlighted(3), None);
        p.show();
        assert_eq!(p.highlighted(3), Some(3), "reopening shows the same editor");
    }

    #[test]
    fn thread_local_state_round_trips() {
        let mut p = PanelState::default();
        p.hide();
        set_panel_state(p);
        assert_eq!(panel_state(), p);
        set_panel_state(PanelState::default());
    }

    #[test]
    fn detach_shows_the_editor_in_its_own_window_and_dock_brings_it_back() {
        let mut p = PanelState::default();
        p.detach();
        assert!(p.floating && !p.hidden && p.window_open());
        assert!(p.is_consistent());
        p.dock();
        assert!(!p.floating && !p.hidden, "dock always un-hides");
        assert!(!p.window_open());
    }

    #[test]
    fn toggle_floating_is_detach_then_dock() {
        let mut p = PanelState::default();
        p.toggle_floating();
        assert!(p.floating);
        p.toggle_floating();
        assert!(!p.floating);
    }

    #[test]
    fn hide_closes_a_floating_window_but_keeps_it_floating() {
        let mut p = PanelState::default();
        p.detach();
        p.hide();
        assert!(p.floating && p.hidden && !p.window_open());
        p.show();
        assert!(
            p.window_open(),
            "showing a hidden floating editor opens its window again"
        );
    }

    #[test]
    fn full_floating_keeps_both_flags_and_never_hides_the_panel() {
        let mut p = PanelState::default();
        p.detach();
        p.toggle_full();
        assert!(p.floating && p.full && !p.hidden);
        assert!(p.is_consistent());
        p.toggle_full();
        assert!(p.floating && !p.full);
    }

    #[test]
    fn a_slide_eases_out_over_the_slide_length_and_completes() {
        let mut p = PanelState {
            anim: Some(PanelAnim {
                from: 290.0,
                to: 0.0,
                elapsed: 0.0,
            }),
            ..PanelState::default()
        };
        assert!(p.tick(0.09));
        let mid = p.anim.unwrap().current();
        assert!(mid > 0.0 && mid < 290.0, "mid-slide height {mid}");
        assert!(
            p.tick(0.10),
            "the step that completes the slide still reports a change"
        );
        assert!(p.anim.is_none());
        assert!(!p.tick(0.01), "nothing moves once the slide is done");
    }

    #[test]
    fn slide_easing_runs_from_start_to_target() {
        let a = PanelAnim {
            from: 100.0,
            to: 300.0,
            elapsed: 0.0,
        };
        assert_eq!(a.current(), 100.0);
        let done = PanelAnim {
            elapsed: SLIDE_SECS,
            ..a
        };
        assert_eq!(done.current(), 300.0);
        assert!(done.finished());
    }

    #[test]
    fn equality_ignores_a_running_slide() {
        let a = PanelState {
            anim: Some(PanelAnim {
                from: 1.0,
                to: 2.0,
                elapsed: 0.0,
            }),
            ..PanelState::default()
        };
        assert_eq!(a, PanelState::default());
    }
}
