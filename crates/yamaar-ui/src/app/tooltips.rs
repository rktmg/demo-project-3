//! Tooltips of the Studio and the Dashboard: the glue between `StudioApp` and the shared engine (`crate::tooltip`), and the
//! resolvers that say which control is under the pointer.
//!
//! How it works: every pointer movement asks `tip_target_at` for the control under the pointer, a `TipTarget` with a
//! stable key, the control's window rectangle (the same rectangle its click uses) and its description from the text
//! catalog (`crate::tips`). `crate::tooltip::TipState` decides when the tip shows and hides (600 ms delay, JUCE
//! `TooltipWindow` rules) and `crate::tooltip::draw` paints it. A tip is only painted: it never receives a click.
//!
//! The resolvers mirror the click code of each area (`studio_click`, `zone_clicks`, `rack_ui`, `dashboard_ui` ...); a new
//! control gets its tip by adding its text to `crate::tips` and a branch to the resolver of its area here or in
//! `tip_panels.rs`. `describe_at` gives the same description for any point, also when tips are switched off, for an
//! accessibility layer and for tests.

use super::*;
use crate::arrangement::RowKind;
use crate::beatstation as bs;
use crate::palette::Palette;
use crate::settings::ShortcutCommand;
use crate::tips;
use crate::tooltip::{Shown, TipTarget};

impl StudioApp {
    /// Tips may not show now: switched off, a menu or prompt is open, or a drag is running.
    fn tip_blocked(&self) -> bool {
        !self.tooltips_on || self.popup.is_some() || self.prompt.is_some() || self.drag.is_some()
    }

    /// The layout the tip state works in: the floating editor window's while the pointer is in that window (set by
    /// `tip_moved`), otherwise the Studio's. Held for the duration of one tip operation.
    fn tip_layout(&self) -> Option<crate::studio::FloatingView> {
        self.tip_floating
            .map(|(w, h)| crate::studio::FloatingView::enter(w, h))
    }

    /// A number that changes whenever what is on screen under an unmoved pointer may change (screen, page, panel state,
    /// workspace...). A tip resolved under another context is stale and never painted.
    pub(super) fn tip_context(&self) -> u64 {
        let _layout = self.tip_layout();
        let st = &self.studio;
        let p = st.panel;
        let parts: [u64; 17] = [
            matches!(self.screen, Screen::Dashboard) as u64,
            st.open_page as u64,
            st.pattern_mode as u64,
            st.sidebar_page as u64,
            crate::studio::side_collapsed() as u64,
            p.full as u64,
            p.hidden as u64,
            p.floating as u64,
            st.browser.open.map_or(0, |o| o as u64 + 1),
            self.sends_panel.is_some() as u64,
            self.dashboard.page as u64,
            self.dashboard.theme_picker.is_some() as u64,
            st.settings.current_index() as u64,
            crate::studio::in_floating_view() as u64,
            self.mixer_graph.is_some() as u64,
            st.notes.open as u64,
            st.audioed.pop.is_some() as u64,
        ];
        parts.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
            (h ^ v).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// The pointer moved: the control under it is resolved once here (not on every frame). Used by both the main
    /// window and the floating editor window (`floating_mouse_move`), which share this one `TipState`.
    pub(super) fn tip_moved(&mut self, x: f32, y: f32) {
        // the window the pointer is in decides the layout its tip resolves in (the floating window's events run in it)
        self.tip_floating = crate::studio::in_floating_view().then(crate::studio::viewport);
        let _layout = self.tip_layout();
        let target = self.tip_target_at(x, y);
        let (ctx, blocked) = (self.tip_context(), self.tip_blocked());
        self.tips
            .pointer_moved(self.clock, x, y, target, ctx, blocked);
    }

    /// A button went down: the tip goes away until the pointer moves again.
    pub(super) fn tip_hide(&mut self) {
        self.tips.dismiss(self.clock, true);
    }

    /// The wheel moved: the tip goes away (it may come back after the delay).
    pub(super) fn tip_wheel(&mut self) {
        self.tips.dismiss(self.clock, false);
    }

    /// The pointer left the window.
    pub fn tip_leave(&mut self) {
        self.tips.leave(self.clock);
        self.tip_shown = false;
        self.tip_floating = None;
        // nothing in the painter layer may still look hovered once the pointer isn't even in the window
        self.studio.hover_pos = None;
        self.dashboard.hover = None;
    }

    /// The tip on screen now: what it explains and where it appeared.
    pub fn tooltip_shown(&self) -> Option<Shown> {
        let _layout = self.tip_layout();
        self.tips
            .current(self.clock, self.tip_context(), self.tip_blocked())
    }

    /// The tip to show now as (pointer x, pointer y where it appeared, text).
    pub fn tooltip_now(&self) -> Option<(f32, f32, String)> {
        let s = self.tooltip_shown()?;
        Some((s.anchor.0, s.anchor.1, s.target.text.into_owned()))
    }

    /// The description of the control at a window point, whether or not tips are switched on or the delay has passed
    /// (the accessibility description of that control). `None` where there is no described control.
    pub fn describe_at(&self, x: f32, y: f32) -> Option<String> {
        let _layout = self.tip_layout();
        self.tip_target_at(x, y).map(|t| t.text.into_owned())
    }

    /// Called from `tick`: true when the tip appeared, went away or changed. While a tip shows (or after the screen
    /// changed under a resting pointer) the control under the pointer is looked up again, so a removed control loses its
    /// tip and a changed state (a step switched on, Full toggled) shows the new text.
    pub(super) fn tip_tick(&mut self) -> bool {
        // the frame tick runs outside the pointer events, so it resolves under the layout the pointer is in
        let _layout = self.tip_layout();
        let (now, ctx, blocked) = (self.clock, self.tip_context(), self.tip_blocked());
        let mut content = false;
        if let Some((x, y)) = self.tips.pointer() {
            let showing = self
                .tips
                .current(now, self.tips.context(), blocked)
                .is_some();
            let stale = ctx != self.tips.context();
            if showing || stale {
                let t = self.tip_target_at(x, y);
                let same = match (self.tips.target(), &t) {
                    (Some(a), Some(b)) => a.same_as(b),
                    (None, None) => true,
                    _ => false,
                };
                if stale || !same {
                    self.tips.retarget(now, t, ctx, blocked);
                    content = showing;
                }
            }
        }
        let shown = self.tooltip_shown().is_some();
        let changed = shown != self.tip_shown || content;
        self.tip_shown = shown;
        changed
    }

    /// Paints the tip in window coordinates (Studio: after the overlays; Dashboard: after its scaled surface).
    pub(super) fn draw_tooltip(&self, c: &mut Canvas, p: &Palette, f: &UiFonts) {
        if let Some(s) = self.tooltip_shown() {
            let win = Rect::new(0.0, 0.0, crate::studio::vw(), crate::studio::vh());
            crate::tooltip::draw(c, p, f, &s, win);
        }
    }

    /// The described control at a window point, on the screen that is showing. The Mixer Graph overlay and the
    /// floating editor window each take over the whole pointer, so they are resolved before the normal screens.
    pub(super) fn tip_target_at(&self, x: f32, y: f32) -> Option<TipTarget> {
        if self.mixer_graph.is_some() {
            return self.mixer_graph_tip(x, y);
        }
        if crate::studio::in_floating_view() {
            return self.floating_tip(x, y);
        }
        match self.screen {
            Screen::Dashboard => self.dashboard_tip(x, y),
            Screen::Studio => self.studio_tip(x, y),
        }
    }

    /// The floating editor window: its own tab strip, then the same editor-content resolvers the docked panel uses.
    /// It has no header, rail, arrangement or track headers of its own.
    fn floating_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        self.zone_controls_tip(x, y)
            .or_else(|| self.tab_strip_tip(x, y))
            .or_else(|| self.sends_tip(x, y))
            .or_else(|| self.insert_strip_tip(x, y))
            .or_else(|| self.mixer_scroll_tip(x, y))
            .or_else(|| self.mixer_tip(x, y))
            .or_else(|| self.device_tip(x, y))
            .or_else(|| self.rack_tip(x, y))
            .or_else(|| self.piano_tip(x, y))
            .or_else(|| self.audio_editor_tip(x, y))
            .or_else(|| self.plugins_tip(x, y))
    }

    fn studio_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        crate::studio::set_panel_state(self.studio.panel);
        // the same order as the clicks: the lower zone's own controls first, then what lies under them
        self.header_tip(x, y)
            .or_else(|| self.editor_zone_tip(x, y))
            .or_else(|| self.notes_tip(x, y))
            .or_else(|| self.rail_tip(x, y))
            .or_else(|| self.side_panel_tip(x, y))
            .or_else(|| self.sends_tip(x, y))
            .or_else(|| self.insert_strip_tip(x, y))
            .or_else(|| self.mixer_scroll_tip(x, y))
            .or_else(|| self.mixer_tip(x, y))
            .or_else(|| self.device_tip(x, y))
            .or_else(|| self.rack_tip(x, y))
            .or_else(|| self.piano_tip(x, y))
            .or_else(|| self.audio_editor_tip(x, y))
            .or_else(|| self.plugins_tip(x, y))
            .or_else(|| self.arrangement_tip(x, y))
            .or_else(|| self.toolbar_tip(x, y))
            .or_else(|| self.track_header_tip(x, y))
    }

    /// The user's first key for a command, as shown in Settings (`Ctrl+Z`), if it has one.
    fn shortcut_key(&self, c: ShortcutCommand) -> Option<String> {
        self.studio
            .settings
            .shortcuts
            .keys(c)
            .first()
            .map(|k| k.display())
    }

    /// The header bar: file, history and transport buttons, displays, toggles and the right-hand group (the rectangles of
    /// `transport_click` / `studio_click`, as `header::draw_header` draws them).
    fn header_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        if y > 52.0 {
            return None;
        }
        let h = &self.studio.header;
        let pat = self.studio.pattern_mode;
        let small = |bx: f32| Rect::new(bx, 10.0, 30.0, 32.0);
        let big = |bx: f32| Rect::new(bx, 9.0, 34.0, 34.0);
        let right = crate::header::header_right(crate::studio::vw());
        let found = |id: &'static str, r: Rect| hit(r, x, y).then_some((id, r));
        let (id, r) = found("header.open", small(220.0))
            .or_else(|| found("header.save", small(254.0)))
            .or_else(|| found("header.undo", small(288.0)))
            .or_else(|| found("header.redo", small(322.0)))
            .or_else(|| found("header.start", big(366.0)))
            .or_else(|| found("header.play", big(404.0)))
            .or_else(|| found("header.pause", big(442.0)))
            .or_else(|| found("header.stop", big(480.0)))
            .or_else(|| found("header.record", big(518.0)))
            .or_else(|| found("header.bpm", Rect::new(566.0, 8.0, 76.0, 36.0)))
            .or_else(|| found("header.signature", Rect::new(650.0, 8.0, 72.0, 36.0)))
            .or_else(|| found("header.position", Rect::new(730.0, 8.0, 104.0, 36.0)))
            .or_else(|| found("header.time", Rect::new(842.0, 8.0, 100.0, 36.0)))
            .or_else(|| found("header.loop", small(954.0)))
            .or_else(|| found("header.metronome", small(988.0)))
            .or_else(|| found("header.follow", small(1022.0)))
            .or_else(|| found("header.read", small(1056.0)))
            .or_else(|| found("header.write", small(1090.0)))
            .or_else(|| {
                crate::header::preroll_button(crate::studio::vw())
                    .and_then(|r| found("header.preroll", r))
            })
            .or_else(|| right.meter.and_then(|r| found("header.meter", r)))
            .or_else(|| right.render.and_then(|r| found("header.render", r)))
            .or_else(|| right.notes.and_then(|r| found("header.notes", r)))?;
        use tips::header as t;
        let text: std::borrow::Cow<'static, str> = match id {
            "header.open" => t::OPEN.into(),
            "header.save" => t::save(self.shortcut_key(ShortcutCommand::Save)).into(),
            "header.undo" => t::undo(self.shortcut_key(ShortcutCommand::Undo), h.can_undo).into(),
            "header.redo" => t::redo(self.shortcut_key(ShortcutCommand::Redo), h.can_redo).into(),
            "header.start" => {
                t::to_start(self.shortcut_key(ShortcutCommand::ReturnToStart), pat).into()
            }
            "header.play" => t::play(
                self.shortcut_key(ShortcutCommand::PlayPause),
                h.playing,
                pat,
            )
            .into(),
            "header.pause" => t::PAUSE.into(),
            "header.stop" => t::STOP.into(),
            "header.record" if pat => t::RECORD_PAT.into(),
            "header.record" => t::RECORD.into(),
            "header.bpm" => t::BPM.into(),
            "header.signature" => t::SIGNATURE.into(),
            "header.position" => t::POSITION.into(),
            "header.time" => t::TIME.into(),
            "header.loop" => t::LOOP.into(),
            "header.metronome" => t::METRONOME.into(),
            "header.follow" => t::FOLLOW.into(),
            "header.read" => t::AUTO_READ.into(),
            "header.write" => t::AUTO_WRITE.into(),
            "header.preroll" => t::PREROLL.into(),
            "header.meter" => t::METER.into(),
            "header.render" => t::RENDER.into(),
            _ => t::NOTES.into(),
        };
        Some(TipTarget::new(id, r, text))
    }

    /// Hide / Show, Full and Detach (Dock while floating) of the editor panel, as JUCE's `LowerZone` and
    /// `PanelToggleButton` tips. A hidden panel offers only its Show button. The floating window uses the same
    /// geometry through `floating_tip`, so its own Dock control is reached here too.
    fn zone_controls_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let p = self.studio.panel;
        let (full, detach, hide) =
            crate::editorbar::zone_control_rects(crate::studio::tab_y(), crate::studio::vw());
        use tips::editor_zone as t;
        if hit(hide, x, y) {
            return Some(TipTarget::new(
                "zone.hide",
                hide,
                if p.hidden { t::SHOW } else { t::HIDE },
            ));
        }
        if p.hidden {
            return None;
        }
        if hit(full, x, y) {
            return Some(TipTarget::new(
                "zone.full",
                full,
                if p.full { t::FULL_ON } else { t::FULL_OFF },
            ));
        }
        if hit(detach, x, y) {
            let text = if p.floating { t::DOCK } else { t::DETACH };
            return Some(TipTarget::new("zone.detach", detach, text));
        }
        None
    }

    /// The docked editor panel in the main window: its zone controls, then its tab strip. Nothing while it floats.
    fn editor_zone_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        // docked only: while the panel floats, the main window has no zone controls to point at
        if self.studio.panel.floating {
            return None;
        }
        self.zone_controls_tip(x, y)
            .or_else(|| self.tab_strip_tip(x, y))
    }

    /// The lower zone's own tab strip (Mixer / Device / MIDI Editor / Plugins / Audio Editor / Beat Station): shown
    /// docked below the Hide / Full / Detach row, and from its own left edge in the floating editor window.
    fn tab_strip_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let off = crate::studio::tab_strip_offset_x();
        let xs = self.studio.lower_xs();
        LOWER_TABS
            .iter()
            .enumerate()
            .find_map(|(i, (_, _, _, tw))| {
                let r = Rect::new(xs[i] - off, crate::studio::tab_y(), *tw, 30.0);
                // JUCE gives only the Device tab of the lower strip a tip (LowerZone.cpp: deviceTabBtn)
                if i != 1 {
                    return None;
                }
                hit(r, x, y)
                    .then(|| TipTarget::indexed("zone.tab", i, r, tips::toolbar::editor_desc(i)))
            })
    }

    /// The icon rail: the seven pages and the Dashboard button (the rectangles of `settings_ui::rail_page_at`).
    fn rail_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        crate::sidebar::RAIL_PAGES
            .iter()
            .copied()
            .chain(std::iter::once(crate::sidebar::Page::Dashboard))
            .enumerate()
            .find_map(|(i, page)| {
                let r = Rect::new(5.0, 52.0 + 6.0 + i as f32 * 38.0, 34.0, 34.0);
                hit(r, x, y).then(|| TipTarget::indexed("rail", i, r, tips::rail::page(page)))
            })
    }

    /// The tool bar row (y 56..84): add-track buttons, PAT / SONG, tools, actions and the editor buttons. Full: the
    /// row is not drawn (the editor takes its place, up to right under the header), so it takes no tip either.
    fn toolbar_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        if !self.studio.panel.arrangement_visible() || !(56.0..84.0).contains(&y) {
            return None;
        }
        let btn = |bx: f32| Rect::new(bx, 56.0, 30.0, 28.0);
        use crate::glyphs::Glyph;
        use tips::toolbar as t;
        for (k, (g, bx)) in crate::toolbar::ADD_BUTTONS.iter().enumerate() {
            if hit(btn(crate::toolbar::button_x(*bx)), x, y) {
                let text = match g {
                    Glyph::AddAudio => t::ADD_AUDIO,
                    Glyph::AddMidi => t::ADD_MIDI,
                    Glyph::AddFolder => t::ADD_FOLDER,
                    Glyph::Minimize => t::MINIMIZE,
                    _ => t::EXPAND,
                };
                return Some(TipTarget::indexed("toolbar.add", k, btn(*bx), text));
            }
        }
        const TOOLS: [&str; 5] = [
            tips::toolbar::POINTER,
            tips::toolbar::LASSO,
            tips::toolbar::RANGE,
            tips::toolbar::STRETCH,
            tips::toolbar::KNIFE,
        ];
        for (i, (_, tx)) in TOOL_BUTTONS.iter().enumerate() {
            if hit(btn(crate::toolbar::button_x(*tx)), x, y) {
                return Some(TipTarget::indexed(
                    "toolbar.tool",
                    i,
                    btn(crate::toolbar::button_x(*tx)),
                    TOOLS[i],
                ));
            }
        }
        let actions = [t::DELETE, t::REVERSE, t::AUTOMATION];
        for (i, (_, ax)) in crate::toolbar::ACTION_BUTTONS.iter().enumerate() {
            let r = btn(crate::toolbar::button_x(*ax));
            if hit(r, x, y) {
                return Some(TipTarget::indexed("toolbar.action", i, r, actions[i]));
            }
        }
        for (i, (_, _, tx, tw)) in EDITOR_TABS.iter().enumerate() {
            let r = Rect::new(*tx, 56.0, *tw, 28.0);
            if hit(r, x, y) {
                return Some(TipTarget::indexed("toolbar.editor", i, r, t::editor_tab(i)));
            }
        }
        None
    }

    /// The clip bar, the ruler, the navigation bars
    /// and the zoom buttons around the arrangement.
    fn arrangement_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use tips::arrangement as t;
        if self.arrangement_hidden_at(x, y) {
            return None;
        }
        let bar = Rect::new(
            crate::studio::side_w(),
            88.0,
            crate::studio::vw() - crate::studio::side_w(),
            32.0,
        );
        let ed = crate::clipbar::editor_button_rect(bar);
        if hit(ed, x, y) {
            return Some(TipTarget::new("clipbar.editor", ed, t::EDITOR));
        }
        let fields = [t::FIELD_START, t::FIELD_END, t::FIELD_LENGTH];
        for (i, r) in crate::clipbar::field_rects(bar).iter().enumerate() {
            if r.w > 0.0 && hit(*r, x, y) {
                return Some(TipTarget::indexed("clipbar.field", i, *r, fields[i]));
            }
        }
        let (snap, ins) = crate::clipbar::combo_rects(bar);
        if snap.w > 0.0 && hit(snap, x, y) {
            return Some(TipTarget::new("clipbar.snap", snap, t::SNAP));
        }
        if ins.w > 0.0 && hit(ins, x, y) {
            return Some(TipTarget::new("clipbar.insert", ins, t::INSERT_LENGTH));
        }
        let ruler = Self::ruler_rect();
        if hit(ruler, x, y) && !self.studio.pattern_mode {
            let v = &self.studio.view;
            if v.loop_on && v.loop_end > v.loop_start {
                let at = |b: f64| ruler.x + (b * v.ppb - v.scroll_x) as f32;
                let (xs, xe) = (at(v.loop_start), at(v.loop_end));
                if (x - xe).abs() <= 6.0 {
                    let r = Rect::new(xe - 6.0, ruler.y, 12.0, ruler.h);
                    return Some(TipTarget::new("ruler.loop_end", r, t::LOOP_END));
                }
                if (x - xs).abs() <= 6.0 {
                    let r = Rect::new(xs - 6.0, ruler.y, 12.0, ruler.h);
                    return Some(TipTarget::new("ruler.loop_start", r, t::LOOP_START));
                }
            }
            if self.marker_at(x, y).is_some() {
                return Some(TipTarget::new("ruler.marker", ruler, t::MARKER));
            }
            return Some(TipTarget::new("ruler", ruler, t::RULER));
        }
        let g = nav_geometry();
        [
            ("nav.zoom_in", g.h_zoom_in, t::ZOOM_IN),
            ("nav.zoom_out", g.h_zoom_out, t::ZOOM_OUT),
            ("nav.track_zoom_in", g.v_zoom_in, t::TRACK_ZOOM_IN),
            ("nav.track_zoom_out", g.v_zoom_out, t::TRACK_ZOOM_OUT),
            ("nav.hbar", g.hbar, t::HBAR),
            ("nav.vbar", g.vbar, t::VBAR),
        ]
        .into_iter()
        .find(|(_, r, _)| hit(*r, x, y))
        .map(|(id, r, text)| TipTarget::new(id, r, text))
    }

    /// A track header: name (or the frozen note), R / M / S, the menu button and the resize edge.
    fn track_header_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let (i, top) = self.track_at_top(x, y)?;
        let sx = crate::studio::side_w();
        let (lx, ly) = (x - sx, y - top);
        let tr = &self.studio.tracks[i];
        let base_h = tr.base_h();
        use tips::track as t;
        if tr.kind != RowKind::Master && !tr.lane.minimized && ly >= base_h - 4.0 && ly <= base_h {
            let r = Rect::new(sx, top + base_h - 4.0, HEADER_W, 4.0);
            return Some(TipTarget::indexed("track.resize", i, r, t::RESIZE));
        }
        if let Some((ch, r)) = self
            .header_button_rects(i)
            .into_iter()
            .rfind(|(_, r)| hit(*r, lx, ly))
        {
            let text = match ch {
                'R' => t::arm(tr.kind),
                'M' if tr.lane.is_pattern => t::MUTE_PATTERN,
                'M' => t::MUTE,
                _ => t::SOLO,
            };
            return Some(
                TipTarget::indexed(
                    match ch {
                        'R' => "track.arm",
                        'M' => "track.mute",
                        _ => "track.solo",
                    },
                    i,
                    r,
                    text,
                )
                .offset(sx, top),
            );
        }
        let menu = Rect::new(HEADER_W - 34.0, 5.0, 18.0, 18.0);
        if base_h >= crate::tracklist::COMPACT_BASE_H && hit(menu, lx, ly) {
            return Some(TipTarget::indexed("track.menu", i, menu, t::MENU).offset(sx, top));
        }
        if tr.kind != RowKind::Master && ly < 29.0 && lx < HEADER_W - 34.0 {
            let text = if tr.lane.frozen.is_some() {
                t::FROZEN
            } else {
                t::RENAME
            };
            let r = Rect::new(sx, top, HEADER_W - 34.0, 29.0f32.min(base_h));
            return Some(TipTarget::indexed("track.name", i, r, text));
        }
        None
    }

    /// The open sends panel (`MixerView` send row).
    fn sends_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        self.sends_panel?;
        let (l, c) = self.sends_layout()?;
        if !hit(l.panel, x, y) {
            return None;
        }
        use tips::mixer as t;
        for (k, g) in l.rows.iter().take(c.rows.len()).enumerate() {
            let found = [
                ("sends.level", g.level, t::SEND_LEVEL),
                ("sends.on", g.on, t::SEND_ON),
                ("sends.pre", g.pre, t::SEND_PRE),
                ("sends.mute", g.mute, t::SEND_MUTE),
                ("sends.remove", g.remove, t::SEND_REMOVE),
            ]
            .into_iter()
            .find(|(_, r, _)| hit(*r, x, y));
            if let Some((id, r, text)) = found {
                return Some(TipTarget::indexed(id, k, r, text));
            }
        }
        None
    }

    /// The Studio Mixer's own scroll bar (`mixer_click`'s scrollbar rectangle; `StudioState::mixer_scroll`, not Beat
    /// Lab's `inserts.first`), shown only once there are more Studio tracks than fit.
    fn mixer_scroll_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::mixer::{MASTER_GAP, MASTER_W, SCROLL_H};
        use tips::mixer as t;
        let area = Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        );
        if self.studio.all_inserts || self.studio.open_page != 0 || !hit(area, x, y) {
            return None;
        }
        let vis = crate::insert_mixer::visible_count(area.w) as usize;
        if vis >= self.studio.strip_count() {
            return None;
        }
        let bar_y = area.y + area.h - SCROLL_H;
        let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
        if y >= bar_y && x < area.x + track_w + 2.0 {
            let r = Rect::new(area.x, bar_y, track_w + 2.0, SCROLL_H);
            return Some(TipTarget::new("mixer.scroll", r, t::MIXER_SCROLL));
        }
        None
    }

    /// A Studio Mixer strip: sends row, input, output, meter, arm, mute, solo, fader and pan.
    fn mixer_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let (idx, sx, sw, s, area) = self.mixer_strip_at(x, y)?;
        let g = crate::mixer::strip_geometry(sw, area.h, &s);
        let (lx, ly) = (x - sx, y - area.y);
        use tips::mixer as t;
        let tip = |id: &'static str, r: Rect, text: &'static str| {
            Some(TipTarget::indexed(id, idx, r, text).offset(sx, area.y))
        };
        if g.input.is_some_and(|r| hit(r, lx, ly)) {
            return tip("mixer.input", g.input?, t::INPUT);
        }
        let sends =
            crate::mixer::EFFECTS_BOTTOM..crate::mixer::EFFECTS_BOTTOM + crate::mixer::SENDS_H;
        if !s.master && sends.contains(&ly) {
            let r = Rect::new(0.0, crate::mixer::EFFECTS_BOTTOM, sw, crate::mixer::SENDS_H);
            return tip("mixer.sends", r, t::SENDS);
        }
        if g.output.is_some_and(|r| hit(r, lx, ly)) {
            return tip("mixer.output", g.output?, t::OUTPUT);
        }
        if let Some(r) = g.arm.filter(|r| hit(*r, lx, ly)) {
            return tip(
                "mixer.arm",
                r,
                tips::track::arm(self.studio.tracks[idx].kind),
            );
        }
        if hit(g.mute, lx, ly) {
            return tip("mixer.mute", g.mute, t::MUTE);
        }
        if hit(g.solo, lx, ly) {
            return tip("mixer.solo", g.solo, t::SOLO);
        }
        if hit(g.fader, lx, ly) {
            return tip("mixer.fader", g.fader, t::FADER);
        }
        if hit(g.pan, lx, ly) {
            return tip("mixer.pan", g.pan, t::PAN);
        }
        if hit(g.meter, lx, ly) {
            return tip("mixer.meter", g.meter, t::METER);
        }
        None
    }

    /// A Mixer Insert strip and the strip row's scroll bar (the rectangles of `insert_click`).
    fn insert_strip_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::mixer::{MASTER_GAP, MASTER_W};
        use tips::mixer as t;
        let area = Rect::new(
            crate::studio::side_w(),
            crate::studio::mixer_y(),
            crate::studio::vw() - crate::studio::side_w(),
            crate::studio::vh() - 24.0 - crate::studio::mixer_y(),
        );
        if !self.studio.all_inserts || self.studio.open_page != 0 || !hit(area, x, y) {
            return None;
        }
        let scroll_h = crate::mixer::SCROLL_H;
        let bar_y = area.y + area.h - scroll_h;
        let track_w = area.w - MASTER_W - MASTER_GAP - 2.0;
        if y >= bar_y && x < area.x + track_w + 2.0 {
            let r = Rect::new(area.x, bar_y, track_w + 2.0, scroll_h);
            return Some(TipTarget::new("inserts.scroll", r, t::INSERT_SCROLL));
        }
        let (n, sx, s, area) = self.insert_strip_at(x, y)?;
        let g = crate::mixer::strip_geometry(crate::mixer::STRIP_W, area.h - scroll_h, &s);
        let (lx, ly) = (x - sx, y - area.y);
        let n_idx = usize::try_from(n).unwrap_or(0);
        let tip = |id: &'static str, r: Rect, text: std::borrow::Cow<'static, str>| {
            Some(TipTarget::indexed(id, n_idx, r, text).offset(sx, area.y))
        };
        let bypass = Rect::new(crate::mixer::STRIP_W - 21.0, 6.0, 15.0, 15.0);
        if hit(bypass, lx, ly) {
            let text = if s.bypass_disabled {
                t::INSERT_BYPASS_OFF
            } else {
                t::INSERT_BYPASS
            };
            return tip("insert.bypass", bypass, text.into());
        }
        let mapped = self.studio.inserts.mapped.contains_key(&n);
        if crate::mixer::on_insert_rows(ly) {
            let r = Rect::new(
                0.0,
                crate::mixer::HEADER_H,
                crate::mixer::STRIP_W,
                crate::mixer::EFFECTS_BOTTOM - crate::mixer::HEADER_H,
            );
            let text = if mapped {
                t::INSERT_FX_MAPPED
            } else {
                t::INSERT_FX
            };
            return tip("insert.fx", r, text.into());
        }
        let sends =
            crate::mixer::EFFECTS_BOTTOM..crate::mixer::EFFECTS_BOTTOM + crate::mixer::SENDS_H;
        if sends.contains(&ly) {
            let r = Rect::new(
                0.0,
                crate::mixer::EFFECTS_BOTTOM,
                crate::mixer::STRIP_W,
                crate::mixer::SENDS_H,
            );
            let text = if mapped {
                t::INSERT_FX_MAPPED
            } else {
                t::INSERT_SENDS
            };
            return tip("insert.sends", r, text.into());
        }
        if let Some(r) = g.arm.filter(|r| hit(*r, lx, ly)) {
            let text = if s.arm_disabled {
                t::INSERT_ARM_NONE.into()
            } else {
                let feeders = self.studio.inserts.feeders.get(&n).map_or(0, |v| v.len());
                t::insert_arm(feeders).into()
            };
            return tip("insert.arm", r, text);
        }
        if hit(g.mute, lx, ly) {
            return tip("insert.mute", g.mute, t::MUTE.into());
        }
        if hit(g.solo, lx, ly) {
            return tip("insert.solo", g.solo, t::SOLO.into());
        }
        if hit(g.fader, lx, ly) {
            return tip("insert.fader", g.fader, t::FADER.into());
        }
        if hit(g.pan, lx, ly) {
            return tip("insert.pan", g.pan, t::PAN.into());
        }
        if hit(g.meter, lx, ly) {
            return tip("insert.meter", g.meter, t::METER.into());
        }
        None
    }

    /// The Beat Station: picker buttons, pattern chips, step-count buttons, channel rows, the add button and the velocity lane.
    fn rack_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let z = crate::studio::lower_zone_rect();
        if self.studio.open_page != 5 || !hit(z, x, y) {
            return None;
        }
        let (lx, ly) = (x - z.x, y - z.y);
        use tips::rack as t;
        let local = |t: TipTarget| Some(t.offset(z.x, z.y));
        if ly < bs::PICKER_H {
            let buttons = [
                ("rack.prev", bs::PREV_PATTERN_BTN, t::PREV_PATTERN),
                ("rack.next", bs::NEXT_PATTERN_BTN, t::NEXT_PATTERN),
                ("rack.add_pattern", bs::ADD_PATTERN_BTN, t::ADD_PATTERN),
                ("rack.dup_pattern", bs::DUP_PATTERN_BTN, t::DUP_PATTERN),
                (
                    "rack.delete_pattern",
                    bs::DELETE_PATTERN_BTN,
                    t::DELETE_PATTERN,
                ),
                (
                    "rack.rename_pattern",
                    bs::RENAME_PATTERN_BTN,
                    t::RENAME_PATTERN,
                ),
                ("rack.pat", bs::PAT_BTN, crate::tips::toolbar::PAT),
                ("rack.play", bs::PLAY_BTN, t::PLAY),
                ("rack.place", bs::PLACE_BTN, t::PLACE),
            ];
            if let Some((id, r, text)) = buttons.into_iter().find(|(_, r, _)| hit(*r, lx, ly)) {
                return local(TipTarget::new(id, r, text));
            }
            if let Some((n, r)) = bs::step_buttons()
                .into_iter()
                .find(|(_, r)| hit(*r, lx, ly))
            {
                return local(TipTarget::indexed("rack.steps", n, r, t::steps(n)));
            }
            let pats = &self.studio.rack.patterns;
            let names: Vec<String> = pats.iter().map(|p| p.name.clone()).collect();
            let (i, r) = bs::chip_rects_from(&names, self.studio.rack_chip_scroll)
                .into_iter()
                .enumerate()
                .find(|(_, r)| hit(*r, lx, ly))?;
            return local(TipTarget::indexed(
                "rack.chip",
                i,
                r,
                t::chip(&pats.get(i)?.name),
            ));
        }
        if ly >= z.h - bs::LANE_H {
            let lane = bs::lane_area(z.w, z.h);
            return hit(lane, lx, ly)
                .then(|| TipTarget::new("rack.lane", lane, t::LANE).offset(z.x, z.y));
        }
        let scroll = self.rack_scroll_y_now(z.h);
        self.rack_row_tip(lx, ly + scroll, z.w)
            .map(|t| t.offset(z.x, z.y - scroll))
    }

    /// A Beat Station row in content coordinates (`ly` includes the row scroll).
    fn rack_row_tip(&self, lx: f32, ly: f32, zone_w: f32) -> Option<TipTarget> {
        let rack = &self.studio.rack;
        use tips::rack as t;
        let add = bs::add_channel_btn(rack.channels.len());
        if hit(add, lx, ly) {
            return Some(TipTarget::new("rack.add_channel", add, t::ADD_CHANNEL));
        }
        let i = ((ly - bs::PICKER_H) / bs::ROW_H).floor();
        if i < 0.0 {
            return None;
        }
        let i = i as usize;
        let ch = rack.channels.get(i)?;
        let row = |id: &'static str, r: Rect, text: std::borrow::Cow<'static, str>| {
            Some(TipTarget::indexed(id, i, r, text))
        };
        if hit(bs::insert_selector(i), lx, ly) {
            return row("rack.insert", bs::insert_selector(i), t::INSERT.into());
        }
        if hit(bs::volume_knob(i), lx, ly) {
            return row("rack.volume", bs::volume_knob(i), t::VOLUME.into());
        }
        if hit(bs::pan_knob(i), lx, ly) {
            return row("rack.pan", bs::pan_knob(i), t::PAN.into());
        }
        if hit(bs::mute_btn(i), lx, ly) {
            return row("rack.mute", bs::mute_btn(i), t::MUTE.into());
        }
        if hit(bs::solo_btn(i), lx, ly) {
            return row("rack.solo", bs::solo_btn(i), t::SOLO.into());
        }
        if hit(bs::route_btn(i), lx, ly) {
            let route = if ch.insert > 0 {
                format!("Insert {}", ch.insert)
            } else {
                self.studio
                    .tracks
                    .iter()
                    .find(|t| t.id == ch.route_track && ch.route_track > 0)
                    .map_or("Master".to_string(), |t| t.header.name.clone())
            };
            return row("rack.route", bs::route_btn(i), t::route(&route).into());
        }
        if hit(bs::name_area(i), lx, ly) {
            let text = if ch.source == "sample" {
                t::SAMPLE_NAME
            } else {
                t::NAME
            };
            return row("rack.name", bs::name_area(i), text.into());
        }
        let steps = rack.pattern().map_or(16, |p| p.steps);
        let k = bs::step_at(lx, self.studio.rack_scroll, steps, zone_w)?;
        let cell = Rect::new(
            bs::CONTROLS_W + (k - self.studio.rack_scroll) as f32 * bs::CELL_W,
            bs::row_y(i),
            bs::CELL_W,
            bs::ROW_H,
        );
        if let Some(set) = rack.pattern().and_then(|p| p.notes_of(ch.id)) {
            if !set.notes.is_empty() {
                return row("rack.notes", cell, t::notes(set.notes.len()).into());
            }
        }
        let (on, vel) = rack.step(ch.id, k);
        // one key per step cell, so moving to the next step shows its own tip at once
        Some(TipTarget::indexed(
            "rack.step",
            i * 4096 + k,
            cell,
            t::step(k, on, vel),
        ))
    }
}
