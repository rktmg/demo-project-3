//! Pointer input and the custom title bar: frame edges, resize cursors, window controls and the menu bar.

use super::*;

impl StudioShell {
    /// Height of the menu bar row in logical pixels (0 without a menu bar).
    pub(super) fn bar_h(&self) -> f32 {
        if self.menu_bar {
            TITLE_BAR_H
        } else {
            0.0
        }
    }

    /// True when the pointer (physical window position) is over the menu bar row.
    pub(super) fn on_bar(&self, y: f32) -> bool {
        self.menu_bar && self.layout.to_logical(0.0, y).1 < TITLE_BAR_H
    }

    /// The resize edge under a device-pixel point of a window with no operating-system frame. The vertical navigation bar
    /// occupies the right border beside the workspace (its - / + buttons and thumb); there the border is left to the bar,
    /// so its clicks are not taken as a resize. The bottom border lies in the footer, which has no navigation bar.
    pub fn frame_edge_at(&self, x: f32, y: f32) -> Option<w::ResizeEdge> {
        if !self.app.window_caps.custom_titlebar {
            return None;
        }
        // macOS resizes from the window edges itself and cannot be asked to start one
        if self.window.as_ref().is_some_and(|w| w.native_edge_resize()) {
            return None;
        }
        let (pw, ph) = self.canvas.device_size();
        let border = (FRAME_BORDER * self.layout.scale).round();
        let edge = w::sizing::resize_edge_at(x, y, pw as f32, ph as f32, border)?;
        let (lx, ly) = self.layout.to_logical(x, y);
        let workspace_y = ly - self.bar_h();
        self.enter();
        let g = nav_geometry();
        let beside_vertical_bar =
            lx >= g.vbar.x && workspace_y >= g.vbar.y && workspace_y < g.hbar.y + g.hbar.h;
        let right_side = matches!(
            edge,
            w::ResizeEdge::Right | w::ResizeEdge::TopRight | w::ResizeEdge::BottomRight
        );
        if right_side && beside_vertical_bar {
            return None;
        }
        Some(edge)
    }

    /// Sets the resize cursor over the left / right and top / bottom edges of a frameless window, and the arrow again
    /// after leaving them; the corners show the diagonal shapes.
    pub(super) fn update_frame_cursor(&mut self, x: f32, y: f32) {
        if !self.app.window_caps.custom_titlebar {
            return;
        }
        let want = match self.frame_edge_at(x, y) {
            Some(w::ResizeEdge::Left | w::ResizeEdge::Right) => Some(w::CursorIcon::ResizeH),
            Some(w::ResizeEdge::Top | w::ResizeEdge::Bottom) => Some(w::CursorIcon::ResizeV),
            Some(w::ResizeEdge::TopLeft | w::ResizeEdge::BottomRight) => {
                Some(w::CursorIcon::ResizeNwSe)
            }
            Some(w::ResizeEdge::TopRight | w::ResizeEdge::BottomLeft) => {
                Some(w::CursorIcon::ResizeNeSw)
            }
            None => None,
        };
        if want == self.frame_cursor {
            return;
        }
        if let Some(win) = self.window.as_mut() {
            win.set_cursor(want.unwrap_or_default());
        }
        self.frame_cursor = want;
    }

    /// Press on the window's own frame when the window has no operating-system title bar: a resize from an edge, the
    /// window controls at the right of the title row, or a move / maximise-toggle on the empty title row. Returns true
    /// when the press was the window's; menu titles and the workspace are left to the application.
    pub(super) fn frame_press(&mut self, x: f32, y: f32) -> bool {
        if !self.app.window_caps.custom_titlebar {
            return false;
        }
        if let Some(edge) = self.frame_edge_at(x, y) {
            if let Some(win) = self.window.as_mut() {
                let _ = win.begin_resize(edge);
            }
            return true;
        }
        if !self.on_bar(y) {
            return false;
        }
        let (lx, _) = self.layout.to_logical(x, y);
        if let Some(button) = title_bar_button_at(self.layout.logical.0, lx) {
            // lit while pressed; the command runs on release over the same control. A disabled control takes the press
            // (it is the window's, so no move starts) and does nothing.
            if self.app.window_button_enabled(button) {
                self.app.set_window_button_state(Some(button), Some(button));
            }
            return true;
        }
        if menu_title_rects(&self.fonts)
            .iter()
            .any(|r| lx >= r.x && lx < r.x + r.w)
        {
            return false;
        }
        self.app.menu_bar_down(lx, &self.fonts);
        let now = Instant::now();
        let double = matches!(
            self.bar_click,
            Some((t, px)) if now.duration_since(t).as_millis() < 400 && (px - lx).abs() < 4.0
        );
        if double {
            self.bar_click = None;
            if let Some(win) = self.window.as_mut() {
                let _ = win.toggle_maximize();
            }
        } else {
            self.bar_click = Some((now, lx));
            if let Some(win) = self.window.as_mut() {
                let _ = win.begin_move();
            }
        }
        true
    }

    /// The window control under a device-pixel position of the custom title bar.
    pub(super) fn window_button_under(&self, x: f32, y: f32) -> Option<WindowButton> {
        if !self.app.window_caps.custom_titlebar || !self.on_bar(y) {
            return None;
        }
        let (lx, _) = self.layout.to_logical(x, y);
        // a disabled control is not under the pointer: it never lights and never acts
        title_bar_button_at(self.layout.logical.0, lx)
            .filter(|b| self.app.window_button_enabled(*b))
    }

    /// The left button was released: a pressed window control acts when the pointer is still over it (the same commands as
    /// the Window menu; Close keeps its unsaved-changes guard).
    pub(super) fn window_button_release(&mut self, x: f32, y: f32) {
        let (_, down) = self.app.window_button_state();
        let Some(pressed) = down else { return };
        let over = self.window_button_under(x, y);
        self.app.set_window_button_state(over, None);
        self.dirty = true;
        if over == Some(pressed) {
            let id = match pressed {
                WindowButton::Minimise => yamaar_ui::appmenu::cmd::WIN_MINIMIZE,
                WindowButton::Maximise => yamaar_ui::appmenu::cmd::WIN_MAXIMIZE,
                WindowButton::Close => yamaar_ui::appmenu::cmd::WIN_CLOSE,
            };
            self.app.menu_command(id);
            self.drive_menu();
        }
    }

    /// A left button press at a device-pixel position (the menu bar row, or the workspace below it).
    pub fn pointer_down(&mut self, x: f32, y: f32) {
        // whatever this press lands on (the menu bar, the Notes panel ...), an earlier drag's release was lost
        self.app.release_abandoned_drag();
        if self.frame_press(x, y) {
            self.drive_menu();
            self.dirty = true;
            return;
        }
        if self.on_bar(y) {
            let (lx, _) = self.layout.to_logical(x, y);
            self.dirty |= self.app.menu_bar_down(lx, &self.fonts);
        } else {
            let (lx, ly) = self.to_logical(x, y);
            let now = Instant::now();
            let clicks = match self.notes_click {
                Some((t, cx, cy, n))
                    if now.duration_since(t).as_millis() < 400
                        && (cx - lx).abs() < 4.0
                        && (cy - ly).abs() < 4.0 =>
                {
                    n + 1
                }
                _ => 1,
            };
            self.notes_click = Some((now, lx, ly, clicks));
            let shift = self.app.shift;
            self.dirty |= self.app.notes_down(lx, ly, shift, clicks, &self.fonts)
                || self.app.piano_lane_down(lx, ly, &self.fonts)
                || self.app.mouse_down(lx, ly);
        }
        self.save_dashboard_prefs();
        self.drive_menu();
    }

    /// The left button was released at a device-pixel position.
    pub fn pointer_up(&mut self, x: f32, y: f32) {
        self.window_button_release(x, y);
        let at = self.to_logical(x, y);
        // a held toolbar button is repainted unpressed even when its action changes nothing
        self.dirty |=
            self.app.studio.toolbar_press.is_some() || self.app.studio.action_press.is_some();
        self.app.mouse_up_at(Some(at));
    }

    /// The pointer moved to a device-pixel position (no button, or a drag).
    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.update_frame_cursor(x, y);
        let (_, down) = self.app.window_button_state();
        let over = self.window_button_under(x, y);
        self.dirty |= self.app.set_window_button_state(over, down);
        let over_bar = self.on_bar(y);
        if self.menu_bar {
            let (wx, _) = self.layout.to_logical(x, y);
            self.dirty |= self.app.menu_bar_move(over_bar.then_some(wx), &self.fonts);
        }
        if !over_bar {
            let (lx, ly) = self.to_logical(x, y);
            // the window frame's own resize edge (if any) takes priority over a workspace splitter/track edge
            let on_frame_edge = self.frame_edge_at(x, y).is_some();
            self.update_workspace_cursor(lx, ly, on_frame_edge);
            self.dirty |= self.app.notes_drag(lx, ly, &self.fonts)
                || (self.app.mouse_drag(lx, ly) | self.app.mouse_move(lx, ly));
        } else {
            self.update_workspace_cursor(0.0, 0.0, true);
        }
    }

    /// Sets the resize cursor while hovering the sidebar splitter, the editor-bar splitter or a track-height resize
    /// edge (`StudioApp::resize_cursor`), and the arrow again on leaving them. `suppress` skips this entirely (and
    /// quietly forgets the last cursor shown) while the title/menu bar or the window's own frame-edge resize cursor
    /// takes priority, so the two never both call `Window::set_cursor` for the same pointer position.
    fn update_workspace_cursor(&mut self, lx: f32, ly: f32, suppress: bool) {
        let want = if suppress {
            None
        } else {
            self.app.resize_cursor(lx, ly).map(|c| match c {
                yamaar_ui::Cursor::ResizeH => w::CursorIcon::ResizeH,
                yamaar_ui::Cursor::ResizeV => w::CursorIcon::ResizeV,
                yamaar_ui::Cursor::Crosshair => w::CursorIcon::Crosshair,
                yamaar_ui::Cursor::IBeam => w::CursorIcon::IBeam,
                yamaar_ui::Cursor::Hand => w::CursorIcon::Hand,
                yamaar_ui::Cursor::Move => w::CursorIcon::Move,
                yamaar_ui::Cursor::NotAllowed => w::CursorIcon::NotAllowed,
                yamaar_ui::Cursor::Arrow => w::CursorIcon::Arrow,
            })
        };
        if want == self.workspace_cursor {
            return;
        }
        if !suppress {
            if let Some(win) = self.window.as_mut() {
                win.set_cursor(want.unwrap_or_default());
            }
        }
        self.workspace_cursor = want;
    }

    /// Carries out what the menu asked for.
    pub(super) fn drive_menu(&mut self) {
        use yamaar_ui::appmenu::MenuRequest as R;
        use yamaar_ui::dashboard::DashDialog;
        for d in std::mem::take(&mut self.app.dashboard_dialogs) {
            match d {
                DashDialog::ImportMidi => self.start_dialog(
                    DialogFor::ImportMidi,
                    crate::file_dialog::Kind::OpenFile("mid"),
                    "Import MIDI file",
                ),
                DashDialog::AddSampleFolder => self.start_dialog(
                    DialogFor::AddSampleFolder,
                    crate::file_dialog::Kind::Folder,
                    "Add a sample folder",
                ),
                DashDialog::ImportTheme => self.start_dialog(
                    DialogFor::ImportTheme,
                    crate::file_dialog::Kind::OpenFile(crate::theme_file::THEME_EXT),
                    "Import theme",
                ),
                DashDialog::ExportTheme => self.start_dialog(
                    DialogFor::ExportTheme,
                    crate::file_dialog::Kind::SaveFile(
                        crate::theme_file::THEME_EXT,
                        "YamAar Theme.yamtheme".into(),
                    ),
                    "Export theme",
                ),
                DashDialog::ChooseLibraryFolder => self.start_dialog(
                    DialogFor::ChooseLibraryFolder,
                    crate::file_dialog::Kind::Folder,
                    "Choose Projects library folder",
                ),
            }
            self.dirty = true;
        }
        self.app.dashboard.project_on_disk = self
            .project_path
            .as_deref()
            .is_some_and(|p| std::path::Path::new(p).is_file());
        self.drive_dashboard();
        self.drive_studio_status();
        for at in self.app.take_audio_import_requests() {
            self.pending_import = Some(at);
            self.start_dialog(
                DialogFor::ImportAudio,
                crate::file_dialog::Kind::OpenAudio,
                "Import audio file",
            );
            self.dirty = true;
        }
        for r in self.app.take_menu_requests() {
            match r {
                R::Quit => self.quit = true,
                R::ZoomStep(d) => self.zoom_step(d),
                R::ZoomAutomatic => self.zoom_automatic(),
                R::ZoomManual => self.zoom_manual(),
                R::ResetLayout => {}
                R::Minimize => {
                    if let Some(w) = self.window.as_mut() {
                        let _ = w.minimize();
                    }
                }
                R::ToggleMaximize => {
                    if let Some(w) = self.window.as_mut() {
                        let _ = w.toggle_maximize();
                    }
                }
                R::ExportMidi => {
                    if self.app.manager.is_none() {
                        self.app.studio.status_message =
                            "There is no project to export: open or create one first.".into();
                    } else {
                        let name = self.app.studio.project_name.clone();
                        self.start_dialog(
                            DialogFor::ExportMidi,
                            crate::file_dialog::Kind::SaveFile("mid", name),
                            "Export MIDI file",
                        );
                    }
                }
            }
            self.dirty = true;
        }
    }
}
