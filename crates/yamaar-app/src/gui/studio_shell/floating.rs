//! The floating editor window of the real-window shell. The editor panel's state (`StudioState::panel`) says whether the
//! window is open, its title and its Full size; this module makes the native window match it, paints the editor into it
//! and routes its input to the same editor code the main window uses (through `FloatingView`).
//!
//! Positions and sizes are physical pixels (the window layer's units). The bounds the window had when it closed are kept,
//! so the next Detach opens it where it was.

use super::*;
use yamaar_ui::studio::{docked_normal_h, full_editor_size, FloatingView};
/// Height of the tab strip and of the footer (the layout constants, as the editor lays them out).
const TAB_STRIP_H: f32 = 30.0;
const FOOTER_BAR_H: f32 = 24.0;
/// The floating editor window's resize floor (JUCE `FloatingEditorWindow`'s constructor: `setResizeLimits (480, 200,
/// 8192, 8192)`). Below this the Device / Plugins / MIDI Editor content JUCE was sized for starts to clip; keeping
/// the same floor here, instead of a smaller one of our own, is what "responsive resizing" means for this window.
const MIN_FLOAT_W: u32 = 480;
const MIN_FLOAT_H: u32 = 200;

/// A window rectangle in physical pixels: origin on the screen, client size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// The open floating editor window and its canvas.
pub(crate) struct FloatingEditor {
    pub win: w::Window,
    pub canvas: Canvas,
    /// The size this shell asked the window system for, until its `Resized` confirms it. The window system confirms
    /// asynchronously, so until then `size()` still reports the old size; reads that must see the requested size use this.
    pending_size: Option<(u32, u32)>,
}

/// Where a window stands now: its origin and client size, the requested size while the window system has not yet
/// confirmed it. `None` where the window system cannot tell.
fn read_bounds(fe: &FloatingEditor) -> Option<Bounds> {
    let (x, y) = fe.win.position().ok()?;
    let (w, h) = fe.pending_size.unwrap_or_else(|| fe.win.size());
    Some(Bounds { x, y, w, h })
}

impl StudioShell {
    /// Lets the editor open in its own window. Real windows turn it on; headless shells keep only the state.
    pub fn enable_floating_windows(&mut self) {
        self.float_enabled = true;
    }

    /// True while the floating editor's native window is open.
    pub fn floating_window_open(&self) -> bool {
        self.float.is_some()
    }

    /// The title the floating window shows (empty while it is closed).
    pub fn floating_title(&self) -> &str {
        &self.float_title
    }

    /// Where the floating window is now and its client size, physical pixels (`None` while it is closed).
    pub fn floating_bounds_now(&self) -> Option<(i32, i32, u32, u32)> {
        let fe = self.float.as_ref()?;
        let b = read_bounds(fe)?;
        Some((b.x, b.y, b.w, b.h))
    }

    /// The client size the window system reports for the floating window (its last confirmed size, not the requested one).
    pub fn floating_confirmed_size(&self) -> Option<(u32, u32)> {
        self.float.as_ref().map(|fe| fe.win.size())
    }

    /// Pixels of the floating window's canvas that differ from its first pixel (its background): what was painted last.
    pub fn floating_painted_pixels(&self) -> Option<usize> {
        let fe = self.float.as_ref()?;
        let px = fe.canvas.pixels();
        let bg = *px.first()?;
        Some(px.iter().filter(|p| **p != bg).count())
    }

    /// The native window of the floating editor, for the window system's own operations (tests move, resize and close it).
    pub fn floating_window_mut(&mut self) -> Option<&mut w::Window> {
        self.float.as_mut().map(|fe| &mut fe.win)
    }

    /// Makes the floating editor window match the editor panel's state: opened when the editor floats and is shown,
    /// closed when it docks or is hidden, resized for Full, and titled after the open editor.
    pub fn sync_floating(&mut self) {
        let p = self.app.studio.panel;
        if !self.float_enabled || !p.window_open() {
            self.close_floating();
            return;
        }
        if self.float.is_none() && !self.open_floating() {
            return;
        }
        self.apply_floating_title();
        self.apply_floating_full(self.app.studio.panel.full);
    }

    /// Closes the floating window, keeping where it was (the size before Full, when Full was on).
    fn close_floating(&mut self) {
        if let Some(fe) = self.float.take() {
            let kept = if self.float_full_applied {
                self.float_saved
            } else {
                read_bounds(&fe)
            };
            if kept.is_some() {
                self.float_bounds = kept;
            }
            // `fe` is dropped here: the native window closes
        }
        self.float_full_applied = false;
        self.float_saved = None;
    }

    /// Opens the native window at the remembered bounds, or at the size of the docked panel. Returns false (and docks
    /// the editor back, with a notice) when the window system refuses.
    fn open_floating(&mut self) -> bool {
        let title = yamaar_ui::app::editor_window_title(self.app.studio.open_page);
        // created at the size it reopens at, so the window's own size is right from the first moment (a resize after
        // creation would be confirmed only later by the window system, and reads in between would see the old size)
        let docked = self.docked_size_bounds(1.0);
        let want = self.float_bounds.unwrap_or(docked);
        let cfg = w::WindowConfig {
            title: title.to_string(),
            width: want.w.max(MIN_FLOAT_W),
            height: want.h.max(MIN_FLOAT_H),
            min_width: MIN_FLOAT_W,
            min_height: MIN_FLOAT_H,
            resizable: true,
            ..Default::default()
        };
        let win = match w::Window::open(&cfg) {
            Ok(win) => win,
            Err(e) => {
                self.notice = Some(format!("The editor window could not be opened: {e}"));
                self.app.floating_closed();
                return false;
            }
        };
        let scale = win.scale_factor();
        let (pw, ph) = win.size();
        let mut fe = FloatingEditor {
            win,
            canvas: Canvas::new(pw.max(1), ph.max(1), scale),
            pending_size: None,
        };
        let b = self
            .float_bounds
            .unwrap_or_else(|| self.docked_size_bounds(scale));
        // a window system that cannot place the window keeps its own choice: the editor still works
        let _ = fe.win.set_position(b.x, b.y);
        // JUCE's `setEditorFloating`: `editorWindow->setVisible(true); editorWindow->toFront(true);` — raised and
        // given keyboard focus on open, not left to whatever the window manager does with an unfocused new window.
        let _ = fe.win.raise();
        let _ = fe.win.focus();
        self.float = Some(fe);
        self.float_title.clear();
        self.float_full_applied = false;
        self.float_saved = None;
        self.float_dirty = true;
        true
    }

    /// The docked panel's size as a floating window: its width, body height, tab strip and footer; placed over the
    /// main window's editor area when the main window's position is known.
    fn docked_size_bounds(&self, scale: f32) -> Bounds {
        let lw = (yamaar_ui::studio::vw() - yamaar_ui::studio::side_w()).max(MIN_FLOAT_W as f32);
        let lh = docked_normal_h() + TAB_STRIP_H + FOOTER_BAR_H;
        // the docked panel's top, in the main window
        let panel_top = yamaar_ui::studio::vh() - FOOTER_BAR_H - docked_normal_h() - TAB_STRIP_H;
        let (dx, dy) = match self.window.as_ref().and_then(|m| m.position().ok()) {
            Some((mx, my)) => (
                mx + (yamaar_ui::studio::side_w() * scale) as i32,
                my + ((panel_top + self.bar_h()) * scale) as i32,
            ),
            None => (0, 0),
        };
        Bounds {
            x: dx,
            y: dy,
            w: (lw * scale).round() as u32,
            h: (lh * scale).round() as u32,
        }
    }

    /// Titles the window after the editor it shows.
    fn apply_floating_title(&mut self) {
        let title = yamaar_ui::app::editor_window_title(self.app.studio.open_page);
        if title == self.float_title {
            return;
        }
        if let Some(fe) = self.float.as_mut() {
            fe.win.set_title(title);
            self.float_title = title.to_string();
            self.float_dirty = true;
        }
    }

    /// Full: the window takes the arrangement area's size (the bounds before are kept for Full off).
    fn apply_floating_full(&mut self, full: bool) {
        if full == self.float_full_applied {
            return;
        }
        let Some(fe) = self.float.as_mut() else {
            return;
        };
        let scale = fe.win.scale_factor();
        if full {
            if let Some(cur) = read_bounds(fe) {
                self.float_saved = Some(cur);
            }
            let (lw, lh) = full_editor_size();
            let size = ((lw * scale).round() as u32, (lh * scale).round() as u32);
            let _ = fe.win.resize(size.0, size.1);
            fe.pending_size = Some(size);
        } else if let Some(sv) = self.float_saved.take() {
            let _ = fe.win.set_position(sv.x, sv.y);
            let _ = fe.win.resize(sv.w, sv.h);
            fe.pending_size = Some((sv.w, sv.h));
        }
        self.float_full_applied = full;
        self.float_dirty = true;
    }

    /// Handles the floating window's pending events (never blocks).
    pub(super) fn drive_floating_events(&mut self) {
        let mut evs = Vec::new();
        if let Some(fe) = self.float.as_mut() {
            fe.win.poll_events(&mut evs);
        }
        for ev in evs {
            self.floating_event(ev);
        }
    }

    /// The floating window's logical size and scale: its coordinates are those of the editor's layout.
    fn floating_logical(&self) -> Option<(f32, f32, f32)> {
        let fe = self.float.as_ref()?;
        let scale = fe.win.scale_factor().max(0.1);
        let (pw, ph) = fe.win.size();
        Some((pw as f32 / scale, ph as f32 / scale, scale))
    }

    fn floating_event(&mut self, ev: w::WindowEvent) {
        match ev {
            w::WindowEvent::CloseRequested => {
                // the close button docks the editor back (the sync below closes the window)
                self.app.floating_closed();
                self.dirty = true;
            }
            w::WindowEvent::Resized { width, height } => {
                // the window system has confirmed the size this shell asked for (or the user changed it)
                if let Some(fe) = self.float.as_mut() {
                    if fe.pending_size == Some((width, height)) {
                        fe.pending_size = None;
                    }
                }
                self.float_dirty = true;
            }
            w::WindowEvent::Expose | w::WindowEvent::ScaleChanged { .. } => self.float_dirty = true,
            w::WindowEvent::MouseDown {
                x,
                y,
                button: w::MouseButton::Left,
                mods,
            } => {
                let Some((lw, lh, scale)) = self.floating_logical() else {
                    return;
                };
                self.app.shift = mods.shift;
                self.app.alt = mods.alt;
                self.app.ctrl = mods.ctrl || mods.meta;
                let (lx, ly) = (x / scale, y / scale);
                let _view = FloatingView::enter(lw, lh);
                self.app.floating_mouse_down(lx, ly, &self.fonts);
                self.float_dirty = true;
                self.dirty = true;
            }
            w::WindowEvent::MouseMove { x, y } => {
                let Some((lw, lh, scale)) = self.floating_logical() else {
                    return;
                };
                let _view = FloatingView::enter(lw, lh);
                if self.app.floating_mouse_move(x / scale, y / scale) {
                    self.float_dirty = true;
                    self.dirty = true;
                }
            }
            w::WindowEvent::MouseUp { x, y, .. } => {
                let Some((lw, lh, scale)) = self.floating_logical() else {
                    return;
                };
                let _view = FloatingView::enter(lw, lh);
                self.app.floating_mouse_up(x / scale, y / scale);
                self.float_dirty = true;
                self.dirty = true;
            }
            w::WindowEvent::Wheel { x, y, dx, dy } => {
                let Some((lw, lh, scale)) = self.floating_logical() else {
                    return;
                };
                let _view = FloatingView::enter(lw, lh);
                if self.app.floating_wheel(x / scale, y / scale, dx, dy) {
                    self.float_dirty = true;
                    self.dirty = true;
                }
            }
            w::WindowEvent::KeyDown { key, mods } => {
                if self.handle_key_down(&key, &mods) {
                    self.dirty = true;
                }
            }
            w::WindowEvent::Text(ch) => {
                if self.handle_text(ch) {
                    self.dirty = true;
                }
            }
            w::WindowEvent::Focus(false) => {
                self.app.focus_lost();
                self.dirty = true;
            }
            _ => {}
        }
    }

    /// Paints the floating editor into its own window.
    pub(super) fn render_floating(&mut self) {
        let Some(mut fe) = self.float.take() else {
            return;
        };
        let (pw, ph) = fe.win.size();
        let scale = fe.win.scale_factor().max(0.1);
        if fe.canvas.device_size() != (pw.max(1), ph.max(1))
            || (fe.canvas.scale() - scale).abs() > 1e-4
        {
            fe.canvas.resize(pw.max(1), ph.max(1), scale);
        }
        fe.canvas.begin_frame(None);
        self.app.draw_floating(
            &mut fe.canvas,
            &self.fonts,
            pw as f32 / scale,
            ph as f32 / scale,
        );
        let (dw, dh) = fe.canvas.device_size();
        fe.win.present(fe.canvas.pixels(), dw, dh, None);
        self.float = Some(fe);
        self.float_dirty = false;
    }
}
