//! Clicks in the Studio screen body: tool bar, track headers and the arrangement.

use super::*;

impl StudioApp {
    /// Runs the action armed by `Drag::ActionButton(i, ..)` once the button is released over itself (`mouse_up_at`).
    pub(super) fn fire_action_button(&mut self, i: usize) {
        match i {
            0 => {
                self.key(AppKey::Delete);
            }
            1 => {
                self.edit(Self::reverse_selected);
            }
            2 => {
                // NOT `track_menu_action(row, false, 5)`: that dispatches through the right-click context menu's
                // numbered items, not "toggle show_automation". Toggling the field
                // directly is correct for every track row: all share the same
                // `lane.show_automation` / `lane.points()`, which this never touches.
                let row = self.studio.tracks.iter().position(|t| {
                    t.header.selected && t.kind != RowKind::Master && !t.lane.is_pattern
                });
                match row {
                    Some(row) => {
                        self.edit(move |a| {
                            let l = &mut a.studio.tracks[row].lane;
                            l.show_automation = !l.show_automation;
                            a.studio.selected_auto = None;
                            true
                        });
                    }
                    None => {
                        self.studio.status_message =
                            "Select a track to show its automation lane.".into()
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn studio_click(&mut self, x: f32, y: f32) -> bool {
        crate::studio::set_panel_state(self.studio.panel);
        if self.panel_click(x, y) {
            self.cancel_header_edits(); // as every click in the body does: an unfinished BPM / signature edit is cancelled
            return true;
        }
        // Full: the arrangement is not drawn, so its area takes no clicks (the side browser and the header still do).
        if self.arrangement_hidden_at(x, y) {
            self.cancel_header_edits();
            return true;
        }
        if self.strip_click(x, y) {
            self.cancel_header_edits();
            return true;
        }
        if self.insert_click(x, y) {
            return true;
        }
        if self.mixer_click(x, y) {
            return true;
        }
        if self.device_click(x, y) {
            return true;
        }
        if self.plugins_click(x, y) {
            return true;
        }
        if self.rack_click(x, y) {
            return true;
        }
        if self.ruler_click(x, y) {
            return true;
        }
        if self.arrangement_click(x, y) {
            return true;
        }
        // The clip bar: EDITOR and Start / End / Length (JUCE's ClipPropertiesBar)
        if self.clip_field_click(x, y) {
            return true;
        }
        // Snap and Insert: JUCE's `SongEditor` owns both combos; the popups store into `StudioState` fields.
        let (snap, ins) = crate::clipbar::combo_rects(Rect::new(
            crate::studio::side_w(),
            88.0,
            crate::studio::vw() - crate::studio::side_w(),
            32.0,
        ));
        if hit(snap, x, y) {
            self.open_combo(PopupKind::Snap);
            return true;
        }
        if hit(ins, x, y) {
            self.open_combo(PopupKind::Insert);
            return true;
        }
        let bpm_rect = Rect::new(566.0, 8.0, 76.0, 36.0);
        if hit(bpm_rect, x, y) && self.bpm_edit.is_none() {
            self.cancel_sig_edit();
            // `BpmField::mouseDown`: a press arms the drag but changes nothing yet; a press that never moves past the
            // threshold is a click, which starts text-editing instead, at `mouse_up` (`bpm_click_to_edit`).
            let start = self.header_bpm().unwrap_or(120.0);
            // The label text is centred and roughly "120.00" (an integer part, the point, two decimals): a fixed
            // split of the rect, not real glyph metrics (unavailable here, outside drawing), tells the two apart -
            // good enough to choose which half of the number a drag changes, as the original's own pixel hit test does.
            let part =
                crate::studio::bpm_part_at(x - bpm_rect.x, bpm_rect.w * 0.42, bpm_rect.w * 0.58);
            self.drag = Some(Drag::HeaderBpm {
                start,
                anchor_y: y,
                fine: false, // Shift-held fine-stepping needs the modifier on every mouse event; not carried today (see AGENTS notes)
                part,
                moved: false,
            });
            return true;
        }
        // The SIGNATURE display (JUCE `SigField` parity): drag to scrub, right-click for presets, click to type.
        let sig_rect = Rect::new(650.0, 8.0, 72.0, 36.0);
        if hit(sig_rect, x, y) && self.sig_edit.is_none() {
            self.cancel_bpm_edit();
            let (num, den) = crate::studio::parse_signature_entry(&self.studio.header.signature)
                .unwrap_or((4, 4));
            self.drag = Some(Drag::HeaderSig {
                start_num: num,
                start_den: den,
                anchor_y: y,
                den_mode: false, // Shift + drag for the denominator needs the same modifier plumbing as above
                moved: false,
            });
            return true;
        }
        self.cancel_header_edits();
        if self.transport_click(x, y) {
            return true;
        }
        // navigation bars and zoom buttons
        let g = nav_geometry();
        let st = &mut self.studio;
        let hmax = st.max_scroll_x();
        let hthumb_x = if hmax > 0.0 {
            (st.view.scroll_x / hmax) as f32 * (g.hbar.w - 2.0 - st.h_thumb_len()).max(0.0)
        } else {
            0.0
        };
        let hthumb = Rect::new(
            g.hbar.x + hthumb_x + 1.0,
            g.hbar.y + 1.0,
            st.h_thumb_len(),
            g.hbar.h - 2.0,
        );
        // the ends of the thumb zoom the timeline; the middle moves it
        let hk = crate::navzoom::handle_at(hthumb.x, hthumb.w, x);
        if hit(g.hbar, x, y) && hk != 0 {
            let arr_w = f64::from(g.arr_w);
            let ppb0 = st.view.ppb;
            let scroll0 = st.view.scroll_x;
            let left = hk < 0;
            self.drag = Some(Drag::NavZoomH {
                left,
                start_beat: scroll0 / ppb0,
                end_beat: (scroll0 + arr_w) / ppb0,
                ppb0,
                edge0: if left { scroll0 } else { scroll0 + arr_w },
                x0: x,
                // the range the bar spans (the timeline width, or the view when it is wider) per bar pixel
                unit: (hmax + arr_w) / f64::from(g.hbar.w),
            });
            return true;
        }
        if hit(hthumb, x, y) {
            self.drag = Some(Drag::H(x, st.view.scroll_x));
            return true;
        }
        if hit(g.hbar, x, y) {
            // click in the track: page towards the pointer
            let dir = if x < hthumb.x { -1.0 } else { 1.0 };
            st.view.scroll_x = (st.view.scroll_x + dir * g.arr_w as f64 * 0.8).clamp(0.0, hmax);
            return true;
        }
        let vmax = st.max_scroll_y();
        let vthumb_y = if vmax > 0.0 {
            st.nav.scroll_y / vmax * (g.vbar.h - 2.0 - st.v_thumb_len()).max(0.0)
        } else {
            0.0
        };
        let vthumb = Rect::new(
            g.vbar.x + 1.0,
            g.vbar.y + vthumb_y + 1.0,
            g.vbar.w - 2.0,
            st.v_thumb_len(),
        );
        let vk = crate::navzoom::handle_at(vthumb.y, vthumb.h, y);
        if hit(g.vbar, x, y) && vk != 0 {
            let view = f64::from(st.visible_list_h());
            let zoom0 = f64::from(st.track_zoom);
            let scroll0 = f64::from(st.nav.scroll_y);
            let top = vk < 0;
            self.drag = Some(Drag::NavZoomV {
                top,
                start: scroll0 / zoom0,
                end: (scroll0 + view) / zoom0,
                zoom0,
                edge0: if top { scroll0 } else { scroll0 + view },
                y0: y,
                unit: f64::from(st.content_height().max(st.visible_list_h())) / f64::from(g.vbar.h),
            });
            return true;
        }
        if hit(vthumb, x, y) {
            self.drag = Some(Drag::V(y, st.nav.scroll_y));
            return true;
        }
        if hit(g.vbar, x, y) {
            let dir = if y < vthumb.y { -1.0 } else { 1.0 };
            let desired = st.nav.scroll_y + dir * 300.0;
            let vmax = st.max_scroll_y();
            st.nav.scroll_y = desired.clamp(0.0, vmax);
            return true;
        }
        if hit(g.h_zoom_in, x, y) {
            st.zoom_h(ZOOM_STEP);
            return true;
        }
        if hit(g.h_zoom_out, x, y) {
            st.zoom_h(1.0 / ZOOM_STEP);
            return true;
        }
        if hit(g.v_zoom_in, x, y) {
            st.zoom_v(st.track_zoom * TRACK_ZOOM_STEP);
            return true;
        }
        if hit(g.v_zoom_out, x, y) {
            st.zoom_v(st.track_zoom / TRACK_ZOOM_STEP);
            return true;
        }
        // header: a click on the master meter clears its peak holds and clip lamp
        if let Some(mr) = crate::header::header_right(crate::studio::vw()).meter {
            if hit(mr, x, y) {
                self.studio.header.clear_master_meter();
                self.studio.meter_clip = false;
                return true;
            }
        }
        // header: the Notes button opens / closes the Notes panel
        if let Some(nr) = crate::header::header_right(crate::studio::vw()).notes {
            if hit(nr, x, y) {
                self.toggle_notes();
                return true;
            }
        }
        // header: the Render button opens the Render page
        if let Some(rr) = crate::header::header_right(crate::studio::vw()).render {
            if hit(rr, x, y) {
                self.show_render_page();
                return true;
            }
        }
        // rail: the Dashboard button is the 8th (y 52 + 6 + 7 * 38)
        if hit(Rect::new(5.0, 52.0 + 6.0 + 7.0 * 38.0, 34.0, 34.0), x, y) {
            self.show_dashboard();
            return true;
        }
        // toolbar: tools and editor-bar buttons (y 56..84)
        if self.on_toolbar_button(x, y) {
            self.studio.toolbar_press = Some((x, y));
        }
        if self.add_toolbar_click(x, y) {
            return true;
        }
        for (i, (_, tx)) in TOOL_BUTTONS.iter().enumerate() {
            if hit(
                Rect::new(crate::toolbar::button_x(*tx), 56.0, 30.0, 28.0),
                x,
                y,
            ) {
                self.studio.selected_tool = i;
                return true;
            }
        }
        // action buttons (Delete / Reverse / Automation): mouse-down only arms the press — the command fires on
        // mouse-up, and only if the pointer is still over the same button then (see `Drag::ActionButton` and
        // `mouse_up_at`'s handling of it). This is what lets the button show a real pressed state while held, clears
        // cleanly with no stuck state when released outside, and still runs its action exactly once per valid click.
        for i in 0..crate::toolbar::ACTION_BUTTONS.len() {
            let r = action_button_rect(i);
            if hit(r, x, y) {
                self.studio.action_press = Some(i);
                self.drag = Some(Drag::ActionButton(i, r));
                return true;
            }
        }
        let slots = crate::toolbar::editor_slots(
            crate::studio::side_w(),
            crate::studio::vw() - crate::studio::side_w(),
        );
        for (i, slot) in slots.iter().enumerate() {
            let Some((tx, tw)) = *slot else { continue };
            if hit(Rect::new(tx, 56.0, tw, 28.0), x, y) {
                let action = crate::studio::toolbar_action(
                    self.studio.panel.hidden,
                    self.studio.open_page,
                    i,
                );
                match action {
                    crate::studio::EditorAction::Open | crate::studio::EditorAction::Switch => {
                        self.open_editor_tab(i)
                    }
                    crate::studio::EditorAction::Close => self.set_editor_hidden(true),
                }
                return true;
            }
        }
        // track list
        if let Some((i, top)) = self.track_at_top(x, y) {
            return self.track_click(i, x - crate::studio::side_w(), y - top, x, y);
        }
        false
    }

    /// True when (x, y) is on a button of the toolbar row. Only such a press is a toolbar press: it shows the pressed
    /// look and starts no editing drag, so `mouse_down` drops its gesture. Anything else on the row keeps the gesture.
    fn on_toolbar_button(&self, x: f32, y: f32) -> bool {
        use crate::toolbar::{button_x, ACTION_BUTTONS, ADD_BUTTONS};
        let at = |design_x: f32, w: f32| hit(Rect::new(button_x(design_x), 56.0, w, 28.0), x, y);
        ADD_BUTTONS.iter().any(|b| at(b.1, 30.0))
            || TOOL_BUTTONS.iter().any(|b| at(b.1, 30.0))
            || (0..ACTION_BUTTONS.len()).any(|i| hit(action_button_rect(i), x, y))
            || crate::toolbar::editor_slots(
                crate::studio::side_w(),
                crate::studio::vw() - crate::studio::side_w(),
            )
            .iter()
            .flatten()
            .any(|&(tx, tw)| hit(Rect::new(tx, 56.0, tw, 28.0), x, y))
    }

    /// The resize cursor to show while hovering a grip of either navigation-bar thumb: JUCE's
    /// `TimelineNavBar::setHover` shows the horizontal resize cursor on the horizontal bar's grips and the vertical
    /// one on the vertical bar's, and gives the thumb's middle (and the rest of the bar) no special cursor at all —
    /// so neither does this. Same geometry as the press handling above, read-only.
    pub(super) fn nav_resize_hover(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        let g = nav_geometry();
        let st = &self.studio;
        if hit(g.hbar, x, y) {
            let hmax = st.max_scroll_x();
            let hthumb_x = if hmax > 0.0 {
                (st.view.scroll_x / hmax) as f32 * (g.hbar.w - 2.0 - st.h_thumb_len()).max(0.0)
            } else {
                0.0
            };
            let hthumb_start = g.hbar.x + hthumb_x + 1.0;
            if crate::navzoom::handle_at(hthumb_start, st.h_thumb_len(), x) != 0 {
                return Some(crate::input::Cursor::ResizeH);
            }
        }
        if hit(g.vbar, x, y) {
            let vmax = st.max_scroll_y();
            let vthumb_y = if vmax > 0.0 {
                st.nav.scroll_y / vmax * (g.vbar.h - 2.0 - st.v_thumb_len()).max(0.0)
            } else {
                0.0
            };
            let vthumb_start = g.vbar.y + vthumb_y + 1.0;
            if crate::navzoom::handle_at(vthumb_start, st.v_thumb_len(), y) != 0 {
                return Some(crate::input::Cursor::ResizeV);
            }
        }
        None
    }

    /// The cursor to show over a handful of static, always-the-same-cursor header and panel controls (none of
    /// them position-dependent within their own rect, matching each JUCE component's constructor-time
    /// `setMouseCursor`): the BPM and Signature fields (`BpmField`/`SigField`, drag up/down to change, double-click
    /// to type) show the vertical-resize cursor; the master
    /// meter (`MasterMeterView`, click to reset the peak-hold and clip lamp) and the editor panel's Hide/Show
    /// button (`PanelToggleButton`) show a hand. The panel's Full and Detach/Dock buttons are plain `IconButton`s
    /// with no cursor override in JUCE, so they are deliberately left out here (not an oversight).
    pub(super) fn header_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        if hit(Rect::new(566.0, 8.0, 76.0, 36.0), x, y)
            || hit(Rect::new(650.0, 8.0, 72.0, 36.0), x, y)
        {
            return Some(crate::input::Cursor::ResizeV);
        }
        if let Some(mr) = crate::header::header_right(crate::studio::vw()).meter {
            if hit(mr, x, y) {
                return Some(crate::input::Cursor::Hand);
            }
        }
        if !self.studio.panel.floating || crate::studio::in_floating_view() {
            let (_, _, hide) =
                crate::editorbar::zone_control_rects(crate::studio::tab_y(), crate::studio::vw());
            if hit(hide, x, y) {
                return Some(crate::input::Cursor::Hand);
            }
        }
        None
    }

    /// The lower zone's own controls: Hide, Full and Detach / Dock, and the tab strip (each tab shows its editor and
    /// shows the panel). The rectangles are the ones the controls are drawn in.
    pub(super) fn panel_click(&mut self, x: f32, y: f32) -> bool {
        // a floating editor is in its own window: the main window has no lower zone to press
        if self.studio.panel.floating && !crate::studio::in_floating_view() {
            return false;
        }
        let (full, detach, hide) =
            crate::editorbar::zone_control_rects(crate::studio::tab_y(), crate::studio::vw());
        if hit(hide, x, y) {
            self.set_editor_hidden(!self.studio.panel.hidden);
            return true;
        }
        if hit(full, x, y) {
            self.set_editor_full(!self.studio.panel.full);
            return true;
        }
        if hit(detach, x, y) {
            self.set_editor_floating(!self.studio.panel.floating);
            return true;
        }
        let off = crate::studio::tab_strip_offset_x();
        let xs = self.studio.lower_xs();
        let Some(i) = LOWER_TABS
            .iter()
            .enumerate()
            .find_map(|(i, (_, _, _, tw))| {
                hit(
                    Rect::new(xs[i] - off, crate::studio::tab_y(), *tw, 30.0),
                    x,
                    y,
                )
                .then_some(i)
            })
        else {
            return false;
        };
        self.open_editor_tab(i);
        true
    }

    /// Height of the scrolling row area (list area minus the pinned Master).
    pub(super) fn visible_rows_h(&self) -> f32 {
        let g = nav_geometry();
        let has_master = self
            .studio
            .tracks
            .last()
            .is_some_and(|t| matches!(t.kind, crate::arrangement::RowKind::Master));
        let master = if has_master {
            crate::studio::MASTER_H
        } else {
            0.0
        };
        let room = g.hbar.y - 144.0 - master;
        room - crate::strip::height(&self.studio, room)
    }

    /// `lx`, `ly`: position inside the header; `(x, y)` the window position.
    /// The R / M / S button of track `i` under the header-local point, if any.
    pub(super) fn header_button_at(&self, i: usize, lx: f32, ly: f32) -> Option<char> {
        // the last button containing the point wins, as before
        self.header_button_rects(i)
            .into_iter()
            .rfind(|(_, r)| hit(*r, lx, ly))
            .map(|(ch, _)| ch)
    }

    /// The R / M / S buttons of track `i`'s header, header-local, in drawing order. Clicks (`header_button_at`) and the
    /// tooltips use these same rectangles.
    pub(super) fn header_button_rects(&self, i: usize) -> Vec<(char, Rect)> {
        let tr = &self.studio.tracks[i];
        let indent = if tr.header.parent_colour.is_some() {
            10.0
        } else {
            0.0
        };
        let (base_h, show_arm, show_solo) = (tr.base_h(), tr.header.show_arm, tr.header.show_solo);
        if base_h < crate::tracklist::COMPACT_BASE_H {
            let (buttons, _) =
                crate::tracklist::compact_layout(0.0, base_h, indent, show_arm, show_solo);
            return buttons.into_iter().collect();
        }
        // mirrors `tracklist::draw_track_header_ex`'s own `row2_h`: the buttons shrink (never clip or overlap) as
        // the header is resized toward its 44 px floor, so the clickable rect always matches what is actually drawn.
        let row2_h = (base_h - 6.0 - 22.0 - 4.0).clamp(0.0, 20.0);
        let mut bx = 9.0 + indent;
        let mut labels = vec![];
        if show_arm {
            labels.push('R');
        }
        labels.push('M');
        if show_solo {
            labels.push('S');
        }
        let mut out = Vec::with_capacity(labels.len());
        for b in labels {
            out.push((b, Rect::new(bx, 29.0, 22.0, row2_h)));
            bx += 24.0;
        }
        out
    }

    pub(super) fn track_click(&mut self, i: usize, lx: f32, ly: f32, x: f32, y: f32) -> bool {
        let tr = &self.studio.tracks[i];
        let (kind, base_h) = (tr.kind, tr.base_h());
        // the bottom 4 px of the body resize the track (44..200)
        if kind != RowKind::Master && !tr.lane.minimized && ly >= base_h - 4.0 && ly <= base_h {
            for (k, t) in self.studio.tracks.iter_mut().enumerate() {
                t.header.selected = k == i;
            }
            self.studio.selected_track_name = self.studio.tracks[i].header.name.clone();
            self.drag = Some(Drag::HeaderEdge(i, tr_height(&self.studio, i), y));
            return true;
        }
        let hitbtn = self.header_button_at(i, lx, ly);
        let menu = base_h >= crate::tracklist::COMPACT_BASE_H
            && hit(Rect::new(HEADER_W - 34.0, 5.0, 18.0, 18.0), lx, ly);
        if let Some(b) = hitbtn {
            if b == 'R'
                && self.studio.tracks[i].lane.frozen.is_some()
                && !self.studio.tracks[i].header.armed
            {
                let name = self.studio.tracks[i].header.name.clone();
                self.studio.status_message = frozen_message(&name);
                return true;
            }
            let h = &self.studio.tracks[i].header;
            let (arm, mute, solo) = (!h.armed, !h.mute, !h.solo);
            let typed = match b {
                'R' => self.typed_track(i, |track| yamaar_edit::Command::SetArm {
                    track,
                    value: arm,
                }),
                'M' => self.typed_track(i, |track| yamaar_edit::Command::SetMute {
                    track,
                    value: mute,
                }),
                _ => self.typed_track(i, |track| yamaar_edit::Command::SetSolo {
                    track,
                    value: solo,
                }),
            };
            if !typed {
                let h = &mut self.studio.tracks[i].header;
                match b {
                    'R' => h.armed = arm,
                    'M' => h.mute = mute,
                    _ => h.solo = solo,
                }
            }
            return true;
        }
        for (k, t) in self.studio.tracks.iter_mut().enumerate() {
            t.header.selected = k == i;
        }
        self.studio.selected_track_name = self.studio.tracks[i].header.name.clone();
        if menu {
            self.open_track_menu(i, x, y);
        }
        true
    }
}

/// Window-space hit rect of `toolbar::ACTION_BUTTONS[i]` (Delete / Reverse / Automation).
pub(super) fn action_button_rect(i: usize) -> Rect {
    Rect::new(
        crate::toolbar::button_x(crate::toolbar::ACTION_BUTTONS[i].1),
        56.0,
        30.0,
        28.0,
    )
}
