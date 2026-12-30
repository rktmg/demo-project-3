//! Tooltip resolvers of the side panel (Browser, Render, Settings), the Device tab, the MIDI Editor, the Audio Editor and
//! the Dashboard. Each mirrors the click code of its area (`browser_ui`, `render_ui`, `settings_ui`, `browser_ui/devices`,
//! `piano_edit` / `piano_extra`, `audio_edit`, `dashboard_ui`) and uses the same rectangles. See `tooltips.rs`.

use super::*;
use crate::browser::{BrowserLayout, PlayerState};
use crate::pianoroll::{prop_field_rect, toolbar_rect, TbItem, PROPS_H, TOOLBAR_H};
use crate::settings::Ctl;
use crate::sidebar::Page;
use crate::tips;
use crate::tooltip::TipTarget;

/// A distinct index per settings control (repeated rows get their own).
fn ctl_index(c: Ctl) -> usize {
    let (kind, n) = match c {
        Ctl::ShortcutKey(i) => (1, i),
        Ctl::ShortcutReset(i) => (2, i),
        Ctl::MidiInput(i) => (3, i),
        Ctl::PluginRow(i) => (4, i),
        Ctl::PluginFolder(i) => (5, i),
        _ => (0, 0),
    };
    kind * 100_000 + n
}

impl StudioApp {
    /// The settings panel laid out in `panel` (the Studio's side panel or the Dashboard's embedded one).
    fn settings_tip(&self, panel: Rect, x: f32, y: f32) -> Option<TipTarget> {
        let lay = crate::settings::layout::compute_panel(panel, &self.studio.settings);
        let (ctl, r) = lay.control_at(x, y)?;
        Some(TipTarget::indexed(
            "settings",
            ctl_index(ctl),
            r,
            tips::settings::ctl(ctl),
        ))
    }

    /// The side panel right of the rail: the Browser, the Render page or the Settings page.
    pub(super) fn side_panel_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        if crate::studio::side_collapsed() {
            return None;
        }
        let area = super::settings_ui::side_area();
        if x < crate::settings::layout::RAIL_W
            || x >= area.right()
            || y < area.y
            || y >= area.bottom()
        {
            return None;
        }
        match self.studio.sidebar_page {
            Page::Setting => {
                let panel = super::settings_ui::side_panel();
                if y < panel.y + crate::settings::layout::TITLE_H {
                    return None;
                }
                self.settings_tip(panel, x, y)
            }
            Page::Render => {
                if y < area.y + crate::settings::layout::TITLE_H {
                    return None;
                }
                let lay = crate::render_page::compute_layout(area, &self.studio.render);
                let (c, r) = lay.control_at(x, y)?;
                Some(TipTarget::indexed(
                    "render",
                    c as usize,
                    r,
                    tips::render::ctl(c),
                ))
            }
            Page::Browser => self.browser_tip(x, y),
            _ => None,
        }
    }

    /// The Browser (the rectangles of `browser_click`, `filter_chip_click` and `player_click`).
    fn browser_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use tips::browser as t;
        let area = super::settings_ui::side_area();
        let b = &self.studio.browser;
        if x < 44.0 {
            return None;
        }
        if y < area.y + 30.0 {
            if !crate::browser::has_filters(b.open) {
                return None;
            }
            let (sort, cat) = crate::sidebar::filter_chips(area);
            if hit(sort, x, y) {
                return Some(TipTarget::new("browser.sort", sort, t::SORT));
            }
            if hit(cat, x, y) {
                return Some(TipTarget::new("browser.category", cat, t::CATEGORY));
            }
            return None;
        }
        if y < area.y + 31.0 {
            return None;
        }
        let lay = BrowserLayout::for_state(area, b);
        if hit(lay.player, x, y) {
            if matches!(b.open, Some(2) | Some(3)) {
                return Some(TipTarget::new(
                    "browser.add_to_track",
                    lay.player,
                    "Add the selected row to the selected track",
                ));
            }
            let (play, stop, lp, vol) = crate::browser::player_buttons_ex(lay.player);
            let play_text = match b.player.state {
                PlayerState::Playing => t::PAUSE,
                PlayerState::Paused => t::RESUME,
                PlayerState::Idle => t::PLAY,
            };
            return [
                ("browser.play", play, play_text),
                ("browser.stop", stop, t::STOP),
                ("browser.loop", lp, t::LOOP),
                ("browser.volume", vol, t::VOLUME),
            ]
            .into_iter()
            .find(|(_, r, _)| hit(*r, x, y))
            .map(|(id, r, text)| TipTarget::new(id, r, text));
        }
        if b.open == Some(crate::browser::SETTINGS) {
            if let Some(list) = lay.list.filter(|l| hit(*l, x, y)) {
                return self.browser_settings_tip(list, x, y);
            }
        }
        if let Some(strip) = lay.crumbs {
            if hit(strip, x, y) {
                let boxes = crate::browser::crumb_boxes(strip, &b.crumbs());
                let (k, bx) = boxes
                    .iter()
                    .enumerate()
                    .find(|(_, bx)| hit(bx.rect, x, y) && !bx.last)?;
                return Some(TipTarget::indexed(
                    "browser.crumb",
                    k,
                    bx.rect,
                    t::crumb(&bx.text),
                ));
            }
        }
        if hit(lay.search, x, y) {
            if !b.search.is_empty() && hit(lay.clear, x, y) {
                return Some(TipTarget::new("browser.clear", lay.clear, t::CLEAR));
            }
            return Some(TipTarget::new("browser.search", lay.search, t::SEARCH));
        }
        for i in 0..crate::browser::SECTIONS {
            if hit(lay.chips[i], x, y) {
                let name = crate::sidebar::BROWSER_SECTIONS[i];
                return Some(TipTarget::indexed(
                    "browser.section",
                    i,
                    lay.chips[i],
                    t::section(name, b.open == Some(i)),
                ));
            }
        }
        let k = lay.row_at(b, x, y)?;
        let l = lay.list?;
        let it = b.rows.get(k)?;
        let row = Rect::new(
            l.x,
            l.y + k as f32 * crate::browser::ROW_H - b.scroll,
            l.w,
            crate::browser::ROW_H,
        );
        if it.kind == "header" {
            return None;
        }
        if it.favoritable() && x >= l.right() - 30.0 {
            let star = Rect::new(l.right() - 30.0, row.y, 30.0, row.h);
            return Some(TipTarget::indexed("browser.favorite", k, star, t::FAVORITE));
        }
        if it.is_audio() {
            return Some(TipTarget::indexed("browser.sample", k, row, t::SAMPLE));
        }
        if it.is_folder() {
            return Some(TipTarget::indexed("browser.folder", k, row, t::FOLDER));
        }
        None
    }

    /// The Browser Settings page (sample folders): the path field, the two Add buttons, Remove and the folder rows
    /// (the rectangles of `settings_click` / `SettingsLayout`).
    fn browser_settings_tip(&self, area: Rect, x: f32, y: f32) -> Option<TipTarget> {
        use crate::browser::SettingsLayout;
        use tips::browser_settings as t;
        let sl = SettingsLayout::new(area);
        if hit(sl.field, x, y) {
            return Some(TipTarget::new("browser.settings.field", sl.field, t::FIELD));
        }
        if hit(sl.add_samples, x, y) {
            return Some(TipTarget::new(
                "browser.settings.add_samples",
                sl.add_samples,
                t::ADD_SAMPLES,
            ));
        }
        if hit(sl.add_files, x, y) {
            return Some(TipTarget::new(
                "browser.settings.add_files",
                sl.add_files,
                t::ADD_FILES,
            ));
        }
        if hit(sl.remove, x, y) {
            let on = self.studio.browser.folder_sel.is_some();
            return Some(TipTarget::new(
                "browser.settings.remove",
                sl.remove,
                if on { t::REMOVE } else { t::REMOVE_NONE },
            ));
        }
        let n = self.studio.browser.folders.len();
        let k = sl.row_at(n, x, y)?;
        let r = Rect::new(
            sl.list.x,
            sl.list.y + k as f32 * crate::browser::SETTINGS_ROW_H,
            sl.list.w,
            crate::browser::SETTINGS_ROW_H,
        );
        let (path, files) = self.studio.browser.folders.get(k)?;
        Some(TipTarget::indexed(
            "browser.settings.row",
            k,
            r,
            t::row(path, *files),
        ))
    }

    /// The Device tab (the rectangles of `device_click`).
    pub(super) fn device_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::device::{add_button, quick_buttons};
        use tips::device as t;
        let zone = crate::studio::lower_zone_rect();
        if self.studio.open_page != 1 || !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let local = |t: TipTarget| Some(t.offset(zone.x, zone.y));
        for (i, r) in quick_buttons(zone.h).iter().enumerate() {
            if hit(*r, lx, ly) {
                return local(TipTarget::indexed("device.quick", i, *r, t::QUICK[i]));
            }
        }
        let d = crate::studio::device_state(&self.studio);
        d.track?;
        let add = add_button(zone.w);
        if hit(add, lx, ly) {
            return local(TipTarget::new("device.add", add, t::ADD));
        }
        let flags: Vec<bool> = d.rows.iter().map(|r| r.expanded).collect();
        let (vtop, vbottom) = crate::device::viewport(zone.h);
        if ly < vtop || ly >= vbottom {
            return None;
        }
        let scroll = self.studio.device_scroll_for(zone.h, &flags);
        for (slot, g) in crate::device::row_rects_at(zone.w, &flags, scroll)
            .iter()
            .enumerate()
        {
            let row = d.rows.get(slot)?;
            let found = [
                ("device.power", g.power, t::POWER, true),
                ("device.bypass", g.bypass, t::BYPASS, true),
                ("device.up", g.up, t::UP, row.can_up),
                ("device.down", g.down, t::DOWN, row.can_down),
                ("device.remove", g.remove, t::REMOVE, true),
                ("device.expand", g.expand, t::EXPAND, true),
                ("device.edit", g.edit, t::EDIT, true),
            ]
            .into_iter()
            .find(|(_, r, _, on)| *on && hit(*r, lx, ly));
            if let Some((id, r, text, _)) = found {
                return local(TipTarget::indexed(id, slot, r, text));
            }
        }
        None
    }

    /// The MIDI Editor's tool bar and properties row (the rectangles of `piano_press` / `piano_press_extra`).
    pub(super) fn piano_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use tips::piano as t;
        let zone = self.piano_zone()?;
        if !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let local = |t: TipTarget| Some(t.offset(zone.x, zone.y));
        if ly < TOOLBAR_H {
            for i in 0..5 {
                let r = toolbar_rect(TbItem::Tool(i));
                if hit(r, lx, ly) {
                    return local(TipTarget::indexed("piano.tool", i, r, t::TOOLS[i]));
                }
            }
            let items = [
                ("piano.grid", TbItem::Grid, t::GRID),
                ("piano.key", TbItem::Key, t::KEY),
                ("piano.scale_snap", TbItem::ScaleSnap, t::SCALE_SNAP),
                ("piano.ghost", TbItem::Ghost, t::GHOST),
                ("piano.quantize", TbItem::Quantize, t::QUANTIZE),
                ("piano.velocity", TbItem::Velocity, t::VELOCITY),
                ("piano.chords", TbItem::Chords, t::CHORDS),
                ("piano.tools", TbItem::Tools, t::TOOLS_MENU),
                ("piano.audition", TbItem::Audition, t::AUDITION),
                ("piano.follow", TbItem::Follow, t::FOLLOW),
                ("piano.view", TbItem::View, t::VIEW),
            ];
            return items
                .into_iter()
                .map(|(id, it, text)| (id, toolbar_rect(it), text))
                .find(|(_, r, _)| hit(*r, lx, ly))
                .and_then(|(id, r, text)| local(TipTarget::new(id, r, text)));
        }
        if ly < TOOLBAR_H + PROPS_H {
            for i in 0..5 {
                let r = prop_field_rect(i);
                if hit(r, lx, ly) {
                    return local(TipTarget::indexed("piano.field", i, r, t::FIELDS[i]));
                }
            }
            let r = toolbar_rect(TbItem::Insert);
            if hit(r, lx, ly) {
                return local(TipTarget::new("piano.insert", r, t::INSERT));
            }
        }
        None
    }

    /// The Audio Editor's tool bar, view buttons and its clip's Insert selector (the rectangles of `audio_press`).
    pub(super) fn audio_editor_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::audioeditor::{audio_editor_state_rects, zoom_rects};
        if self.studio.open_page != 4 {
            return None;
        }
        let zone = crate::studio::audio_zone_rect(&self.studio);
        if !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let st = crate::studio::audio_editor_state(&self.studio);
        let local = |t: TipTarget| Some(t.offset(zone.x, zone.y));
        if st.pop_rect().is_some_and(|r| hit(r, lx, ly)) {
            return self.audio_pop_tip(&st, lx, ly).and_then(local);
        }
        if let Some(h) = st.host().filter(|h| !h.popover) {
            if let Some(t) = self.audio_inspector_tip(&st, h, lx, ly) {
                return local(t);
            }
        }
        if let Some(r) = st.insert_rect() {
            if hit(r, lx, ly) && crate::studio::audio_clip_index(&self.studio).is_some() {
                return local(TipTarget::new("audio.insert", r, tips::audio::INSERT));
            }
        }
        for (tool, r) in audio_editor_state_rects(&st) {
            if hit(r, lx, ly) {
                return local(TipTarget::indexed(
                    "audio.tool",
                    tool as usize,
                    r,
                    tips::audio::tool(tool),
                ));
            }
        }
        for (cmd, r) in zoom_rects(&st) {
            if hit(r, lx, ly) {
                return local(TipTarget::indexed(
                    "audio.view",
                    cmd as usize,
                    r,
                    tips::audio::view(cmd, st.spectral),
                ));
            }
        }
        None
    }

    /// A toolbar pop-over of the Audio Editor: the Trim actions, the View menu, or the Settings pages shown as a
    /// pop-over instead of the docked column (the rectangles of `audio_pop_click`). `lx, ly` are zone-local.
    fn audio_pop_tip(
        &self,
        st: &crate::audioeditor::AudioEditorState,
        lx: f32,
        ly: f32,
    ) -> Option<TipTarget> {
        use crate::audioeditor::{Pop, ViewItem};
        use tips::audio as t;
        match st.pop? {
            Pop::Trim(_) => {
                let b = st.trim_buttons()?;
                let names = [
                    t::TRIM_START,
                    t::TRIM_END,
                    t::TRIM_TO_SELECTION,
                    t::TRIM_NEW_CLIP,
                ];
                let (i, r) = b.into_iter().enumerate().find(|(_, r)| hit(*r, lx, ly))?;
                Some(TipTarget::indexed("audio.trim_action", i, r, names[i]))
            }
            Pop::View(_) => {
                let (it, r) = st.view_items().into_iter().find(|(_, r)| hit(*r, lx, ly))?;
                let text = match it {
                    ViewItem::ZoomIn => t::view(crate::audioeditor::ViewCmd::ZoomIn, st.spectral),
                    ViewItem::ZoomOut => t::view(crate::audioeditor::ViewCmd::ZoomOut, st.spectral),
                    ViewItem::Whole => t::view(crate::audioeditor::ViewCmd::Fit, st.spectral),
                    ViewItem::Waveform => t::VIEW_WAVEFORM,
                    ViewItem::Spectral => t::VIEW_SPECTRAL,
                };
                Some(TipTarget::indexed("audio.view_item", it as usize, r, text))
            }
            Pop::Settings(_) => {
                let h = st.host()?;
                self.audio_inspector_tip(st, h, lx, ly)
            }
        }
    }

    /// The inspector pages of the Audio Editor (Selection / Processing / Fades / Tempo / Markers / Info): the tab
    /// strip and each page's own fields (the rectangles of `audio_inspector_click`). `lx, ly` are zone-local; `host`
    /// is the docked column or the open pop-over, whichever is shown.
    fn audio_inspector_tip(
        &self,
        st: &crate::audioeditor::AudioEditorState,
        host: crate::audioeditor::Host,
        lx: f32,
        ly: f32,
    ) -> Option<TipTarget> {
        use crate::audioeditor::inspector_tab_rect;
        use crate::audiopages;
        use tips::audio_inspector as t;
        let page_w = host.page_w();
        for i in 0..6 {
            let r = inspector_tab_rect(page_w, i);
            if hit(r, lx, ly) {
                return Some(TipTarget::indexed("audio.inspector_tab", i, r, t::TABS[i]));
            }
        }
        if !st.ready() {
            return None;
        }
        for &ctl in audiopages::field_ctls(st.inspector_tab) {
            if let Some(r) = audiopages::value_box(ctl, page_w) {
                if hit(r, lx, ly) {
                    return Some(TipTarget::indexed(
                        "audio.inspector_value",
                        ctl as usize,
                        r,
                        t::value_box(ctl),
                    ));
                }
            }
        }
        let (ctl, r) = audiopages::controls(st.inspector_tab, page_w)
            .into_iter()
            .find(|(_, r)| hit(*r, lx, ly))?;
        Some(TipTarget::indexed(
            "audio.inspector_ctl",
            ctl as usize,
            r,
            t::ctl(ctl),
        ))
    }

    /// The Dashboard: the pointer is turned into the 1480 x 900 design's coordinates, resolved like `dashboard_click`,
    /// and the control's rectangle is turned back into window coordinates.
    pub(super) fn dashboard_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        let (sc, ox, oy) = dashboard_surface();
        let (lx, ly) = (x / sc - ox, y / sc - oy);
        let mut t = self.dashboard_tip_local(lx, ly)?;
        let r = t.area;
        t.area = Rect::new((r.x + ox) * sc, (r.y + oy) * sc, r.w * sc, r.h * sc);
        Some(t)
    }

    fn dashboard_tip_local(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::dashboard as dash;
        use tips::dashboard as t;
        let d = &self.dashboard;
        let back = dash::back_button();
        if hit(back, x, y) {
            return Some(TipTarget::new("dash.back", back, t::BACK_TO_STUDIO));
        }
        for (slot, &page) in dash::nav_order(&d.favorite_sections).iter().enumerate() {
            let r = dash::nav_slot_rect(slot);
            if hit(r, x, y) {
                let name = dash::NAV_ITEMS.get(page).map_or("", |n| n.0);
                return Some(TipTarget::indexed("dash.nav", page, r, t::section(name)));
            }
        }
        if x < dash::surface::nav_w() {
            return None;
        }
        let panel = dash::settings_panel();
        if d.page == crate::dashboard_pages::SETTINGS_PAGE && hit(panel, x, y) {
            return self.settings_tip(panel, x, y);
        }
        // the page is moved by its scroll position; the tip points at the control where it is on screen
        let scroll = dash::scroll_of(d);
        let on_screen = |mut tip: TipTarget| {
            tip.area.y -= scroll;
            tip
        };
        let y = y + scroll;
        if d.page == crate::pluginmgr::PAGE {
            return self.pluginmgr_tip(x, y).map(on_screen);
        }
        if d.page == dash::INTERFACE_PAGE && d.theme_picker.is_some() {
            for (id, r, text) in [
                ("dash.picker_sv", dash::picker_sv(), t::PICKER_SV),
                ("dash.picker_hue", dash::picker_hue(), t::PICKER_HUE),
            ] {
                if hit(r, x, y) {
                    return Some(on_screen(TipTarget::new(id, r, text)));
                }
            }
        }
        let (k, c) = dash::controls(d)
            .into_iter()
            .enumerate()
            .find(|(_, c)| hit(c.rect, x, y))?;
        if !c.enabled && c.action == dash::DashAction::ShowExport {
            return None;
        }
        let text = self.dash_action_text(&c.action)?;
        Some(on_screen(TipTarget::indexed("dash.ctl", k, c.rect, text)))
    }

    /// The Dashboard's Plugin Manager page (the rectangles of `PmState::click` / `pluginmgr::layout`).
    fn pluginmgr_tip(&self, x: f32, y: f32) -> Option<TipTarget> {
        use crate::pluginmgr as pm;
        use tips::pluginmgr as t;
        let st = &self.dashboard.plugins;
        let l = pm::layout(st);
        if !hit(l.card, x, y) {
            return None;
        }
        for (i, r) in l.tabs.iter().enumerate() {
            if hit(*r, x, y) {
                return Some(TipTarget::indexed("pm.tab", i, *r, t::TABS[i]));
            }
        }
        if st.tab != 2 {
            let found = [
                ("pm.search", l.search, t::SEARCH),
                ("pm.vendor", l.vendor, t::VENDOR),
                ("pm.category", l.category, t::CATEGORY),
                ("pm.view", l.view, t::VIEW),
                ("pm.fav", l.fav, t::FAVORITE),
                ("pm.enable", l.enable, t::ENABLE),
                ("pm.add", l.add, t::ADD),
            ]
            .into_iter()
            .find(|(_, r, _)| hit(*r, x, y));
            if let Some((id, r, text)) = found {
                return Some(TipTarget::new(id, r, text));
            }
            if hit(l.table, x, y) {
                let rows = st.visible();
                let first = st.scroll;
                let i = ((y - l.table.y - 24.0) / 30.0).floor();
                if i >= 0.0 {
                    let k = first + i as usize;
                    if let Some(row) = rows.get(k) {
                        let r = Rect::new(l.table.x, l.table.y + 24.0 + i * 30.0, l.table.w, 30.0);
                        return Some(TipTarget::indexed("pm.row", k, r, t::row(&row.name)));
                    }
                }
                return Some(TipTarget::new("pm.table", l.table, t::TABLE));
            }
        } else {
            let found = [
                ("pm.scan", l.scan, t::SCAN),
                ("pm.rescan", l.rescan, t::RESCAN),
                ("pm.cancel", l.cancel, t::CANCEL),
                ("pm.folder_input", l.folder_input, t::FOLDER_INPUT),
                ("pm.browse_folder", l.browse_folder, t::BROWSE_FOLDER),
                ("pm.add_folder", l.add_folder, t::ADD_FOLDER),
                ("pm.remove_folder", l.remove_folder, t::REMOVE_FOLDER),
                ("pm.problems", l.problems, t::PROBLEMS),
                ("pm.duplicates", l.duplicates, t::DUPLICATES),
                ("pm.folders", l.folders, t::FOLDERS),
                ("pm.progress", l.progress, t::PROGRESS),
                ("pm.status", l.status, t::STATUS),
            ]
            .into_iter()
            .find(|(_, r, _)| hit(*r, x, y));
            if let Some((id, r, text)) = found {
                return Some(TipTarget::new(id, r, text));
            }
        }
        None
    }

    /// A Dashboard button's description: the catalog's text for what it does, or for a template the template's own.
    fn dash_action_text(
        &self,
        a: &crate::dashboard::DashAction,
    ) -> Option<std::borrow::Cow<'static, str>> {
        use crate::dashboard::{DashAction as A, TEMPLATES};
        match a {
            A::Template(i) | A::SelectTemplate(i) => {
                if let Some((name, what)) = TEMPLATES.get(*i) {
                    return Some(format!("{name}: {what}").into());
                }
                let custom = self.dashboard.custom_templates.get(i - TEMPLATES.len())?;
                Some(format!("Custom template \"{}\"", custom.0).into())
            }
            A::Recent(i) => {
                let names = crate::dashboard::recent_matches(&self.dashboard);
                names.get(*i).map(|n| tips::dashboard::recent(&n.0).into())
            }
            A::OpenPinned(i) => self
                .dashboard
                .pinned
                .get(*i)
                .map(|p| tips::dashboard::recent(&p.0).into()),
            A::SetTheme(i) => {
                let name = crate::palette::PRESET_NAMES.get(*i)?;
                Some(tips::dashboard::theme(name).into())
            }
            A::GoToPage(i) => {
                let name = crate::dashboard::NAV_ITEMS.get(*i)?.0;
                Some(tips::dashboard::section(name).into())
            }
            other => tips::dashboard::action(other).map(Into::into),
        }
    }
}
