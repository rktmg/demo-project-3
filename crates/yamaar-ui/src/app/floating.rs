//! The floating editor window's side of the Studio: the one place where the editor panel's visibility changes are
//! applied (`panel_change`, which starts the Hide / Show slide), the input that the floating window routes to the
//! editor, and the picture it shows. The layout is the same code as the docked panel (`FloatingView`), so the editor is
//! the same content in either place, and its state is not copied.

use super::*;
use crate::studio::{body_h_for, FloatingView, PanelAnim, PanelState};

/// The title of the editor's window (JUCE `editorWindowTitle`).
pub fn editor_window_title(open_page: usize) -> &'static str {
    match open_page {
        0 => "Mixer",
        1 => "Device",
        2 => "MIDI Editor",
        3 => "Plugins",
        4 => "Audio Editor",
        _ => "Beat Station",
    }
}

impl StudioApp {
    /// Applies a change to the editor panel's visibility. A docked Hide or Show slides the body (180 ms, ease-out); a
    /// Full change, a Detach or a Dock changes at once. The change keeps the editor's state.
    pub(super) fn panel_change(&mut self, change: impl FnOnce(&mut PanelState)) {
        let old = self.studio.panel;
        // the height the body has on screen now (a running slide included), before the change
        let shown = crate::studio::lower_h();
        let mut p = old;
        p.anim = None;
        change(&mut p);
        let target = body_h_for(PanelState { anim: None, ..p });
        let slides = old.hidden != p.hidden && !old.floating && !p.floating;
        p.anim = if slides && (shown - target).abs() >= 0.5 {
            Some(PanelAnim {
                from: shown,
                to: target,
                elapsed: 0.0,
            })
        } else {
            None
        };
        self.studio.panel = p;
        crate::studio::set_panel_state(p);
    }

    /// Hide / Show of the editor panel (JUCE `MainComponent::setEditorHidden`). Hiding leaves Full first; the status text
    /// is the original's, and it depends on whether the panel is docked (the Editor Bar stays) or floating.
    pub(super) fn set_editor_hidden(&mut self, hide: bool) {
        if hide == self.studio.panel.hidden {
            return;
        }
        // JUCE `MainComponent::setEditorHidden` picks its status by `animate = editorWindow == nullptr && isShowing()
        // && !editorFull`: a docked panel in a showing window gets the "Editor Bar stays" text. Full is cleared by
        // `hide()` before the text is chosen, and every hide reaches here from the visible Studio, so `isShowing()` is
        // always true; only the docked / floating test decides the text.
        let floating = self.studio.panel.floating;
        if hide {
            self.panel_change(|p| p.hide());
            self.studio.status_message = if floating {
                "Editor panel hidden. Mixer, MIDI Editor, Plugins or Audio Editor in the toolbar shows it again.".into()
            } else {
                "Editor panel hidden. The Editor Bar stays: Show or any editor button brings the panel back.".into()
            };
        } else {
            self.panel_change(|p| p.show());
            self.studio.status_message = "Editor panel shown.".into();
        }
    }

    /// Full on / off (JUCE `MainComponent::setEditorFull`): a hidden panel is shown first, and the status text says which.
    pub(super) fn set_editor_full(&mut self, full: bool) {
        if full == self.studio.panel.full {
            return;
        }
        if full && self.studio.panel.hidden {
            self.set_editor_hidden(false);
        }
        self.panel_change(|p| p.toggle_full());
        self.studio.status_message = if full {
            "Editor Full: the editor fills the arrangement area. Press Full again to go back."
                .into()
        } else {
            "Editor back to its normal size.".into()
        };
    }

    /// Float / Dock (JUCE `MainComponent::setEditorFloating`): floating leaves Full first; both directions show the panel.
    pub(super) fn set_editor_floating(&mut self, floating: bool) {
        if floating == self.studio.panel.floating {
            return;
        }
        if self.studio.panel.full {
            self.set_editor_full(false);
        }
        self.panel_change(|p| p.toggle_floating());
        self.studio.status_message = if floating {
            "Editor panel opened in its own window. Close it or press Dock to put it back.".into()
        } else {
            "Editor panel docked.".into()
        };
    }

    /// Opens an editor on its page (JUCE `MainComponent::showEditorTab`): the page is set, and a hidden panel is shown.
    /// The caller sets its own status text afterwards, as the original does.
    pub(super) fn open_editor_tab(&mut self, page: usize) {
        self.studio.open_page = page;
        if self.studio.panel.hidden {
            self.set_editor_hidden(false);
        }
    }

    /// Advances the Hide / Show slide. True while the panel is still moving.
    pub fn tick_panel(&mut self, dt: f64) -> bool {
        let moving = self.studio.panel.tick(dt);
        crate::studio::set_panel_state(self.studio.panel);
        moving
    }

    /// While the editor is Full it covers the whole arrangement — toolbar, clip bar, ruler and track list, none of
    /// which is a separate top-level component (JUCE hides all of `songEditor` on `dockedFull`) — so none of that
    /// band takes presses or wheel turns. The side browser (and the header above it) are not part of it, and the
    /// editor below the tab strip takes its own input.
    pub fn arrangement_hidden_at(&self, x: f32, y: f32) -> bool {
        if self.studio.panel.arrangement_visible() {
            return false;
        }
        let top = crate::studio::arrangement_top();
        x >= crate::studio::side_w() && y >= top && y < crate::studio::tab_y()
    }

    /// The floating window's pointer press (logical coordinates of that window).
    pub fn floating_mouse_down(&mut self, x: f32, y: f32, f: &UiFonts) -> bool {
        // a menu opened from the main window is closed by a press anywhere else
        if self.popup.is_some() && !self.popup_in_floating {
            self.popup = None;
            return true;
        }
        if self.popup.is_some() {
            if let Some(r) = self.popup_click(x, y) {
                return r;
            }
        }
        self.tip_hide();
        self.gesture = Some((self.mix(), false));
        let had_popup = self.popup.is_some();
        let r = self.panel_click(x, y)
            || self.piano_lane_down(x, y, f)
            || self.piano_down(x, y)
            || self.audio_down(x, y)
            || self.insert_click(x, y)
            || self.mixer_click(x, y)
            || self.device_click(x, y)
            || self.plugins_click(x, y)
            || self.rack_click(x, y);
        self.commit_gesture();
        if !had_popup && self.popup.is_some() {
            self.popup_in_floating = true;
        }
        if self.popup.is_none() {
            self.popup_in_floating = false;
        }
        r
    }

    /// The floating window's pointer moved (a drag may be going on).
    pub fn floating_mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.mouse_drag(x, y) | self.mouse_move(x, y)
    }

    /// The floating window's button was released.
    pub fn floating_mouse_up(&mut self, x: f32, y: f32) {
        self.mouse_up_at(Some((x, y)));
    }

    /// The floating window's wheel.
    pub fn floating_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.wheel(x, y, dx, dy)
    }

    /// The window was closed with its close button: the editor docks back (JUCE `FloatingEditorWindow::closeButtonPressed`).
    pub fn floating_closed(&mut self) {
        self.set_editor_floating(false);
    }

    /// Paints the floating editor window (logical size `lw` x `lh`): the editor panel and the footer.
    pub fn draw_floating(&self, c: &mut Canvas, f: &UiFonts, lw: f32, lh: f32) {
        let _view = FloatingView::enter(lw, lh);
        let p = self.theme.palette();
        c.fill_rect(Rect::new(0.0, 0.0, lw, lh), p.bg);
        crate::studio::draw_floating_panel(c, p, &self.theme, f, &self.studio);
        if self.popup_in_floating {
            if let Some(pop) = &self.popup {
                super::arr::draw_popup(c, p, f, pop);
            }
        }
        // the floating window has its own pointer and its own tip, painted last in its own coordinates (`_view` above)
        self.draw_tooltip(c, p, f);
    }
}
