//! Browser interaction: category rows (accordion), list rows (select, folders open in place, drag a sample out), search
//! field, wheel scrolling, and dropping an audio file on an audio track.

use super::*;
use crate::arrangement::RowKind;
use crate::browser::{
    BrowserLayout, BrowserSource, Composite, PlayerState, PreviewRequest, SettingsLayout,
    StaticSource, SETTINGS,
};
use crate::studio::ExpandedRows;

mod devices;
pub(super) mod inserts;
mod plugins_page;
mod preview;
mod projects;
mod tune;

fn side_area() -> Rect {
    Rect::new(
        0.0,
        52.0,
        crate::studio::side_w() - 5.0,
        crate::studio::vh() - 52.0 - 24.0,
    )
}

/// Menu ids of the installed plug-ins listed in the Device tab's "+ Add Effect" menu (`BASE + index into the manager's rows`).
const DEVICE_PLUGIN_BASE: u32 = 20_000;
const DEVICE_PLUGIN_MENU_MAX: usize = 60;

impl StudioApp {
    /// The host's lists (file system, plug-ins ...); without one the built-in lists are used.
    pub fn set_browser_source(&mut self, s: Box<dyn BrowserSource>) {
        self.browser_source = Some(s);
        self.refresh_dashboard_recent();
        self.refresh_library_root();
        self.refresh_browser();
    }

    pub(in crate::app) fn with_source<R>(&self, f: impl FnOnce(&Composite) -> R) -> R {
        let c = Composite {
            host: self.browser_source.as_deref(),
            fallback: StaticSource {
                project_name: self.studio.project_name.clone(),
                track_count: self.studio.tracks.len(),
                plugins: self.browser_plugins(),
                unassigned: self.unassigned_items(),
            },
        };
        f(&c)
    }

    /// The installed third-party plug-ins the Browser lists (usable and enabled ones, by name).
    fn browser_plugins(&self) -> Vec<(crate::browser::BrowserItem, bool, String)> {
        let mut v: Vec<_> = self
            .dashboard
            .plugins
            .rows
            .iter()
            // `PluginBrowserPage`: only the built-ins (added separately below) and the third-party plug-ins marked
            // Favorite in the Dashboard's Plugin Manager - not every installed, enabled plug-in.
            .filter(|r| r.usable && r.enabled && r.favorite)
            .map(|r| {
                let detail = [r.vendor.as_str(), r.category.as_str(), r.format.as_str()]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join("  -  ");
                (
                    crate::browser::BrowserItem::new("plugin", &r.name, &detail, &r.key),
                    r.instrument,
                    r.vendor.trim().to_string(),
                )
            })
            .collect();
        v.sort_by_key(|(i, _, _)| i.name.to_lowercase());
        v
    }

    /// Adds the installed plug-in `key` to the selected track (double click, the row menu, Enter): the host does the work.
    pub(super) fn add_plugin_row_to_selected(&mut self, key: &str) {
        let Some(r) = self
            .dashboard
            .plugins
            .rows
            .iter()
            .find(|r| r.key == key)
            .cloned()
        else {
            self.studio.status_message = "That plug-in is no longer installed.".into();
            return;
        };
        let Some(row) = self
            .studio
            .tracks
            .iter()
            .position(|t| t.header.selected && t.kind != RowKind::Folder)
        else {
            self.studio.status_message = "Select a track first.".into();
            return;
        };
        self.plugin_requests.push(PluginRequest::Add {
            row,
            key: r.key,
            name: r.name,
            vendor: r.vendor,
            instrument: r.instrument,
        });
    }

    /// Files breadcrumb: shows the real folder `path` (empty = back to the roots view, where folders open in place).
    /// A folder that is missing or cannot be read shows the reason and keeps the breadcrumb, so a parent can be clicked.
    pub fn navigate_files(&mut self, path: &str) {
        let b = &mut self.studio.browser;
        b.files_dir = (!path.is_empty()).then(|| path.to_string());
        b.open_folders.clear();
        b.selected = None;
        b.scroll = 0.0;
        self.refresh_browser();
    }

    pub fn refresh_browser(&mut self) {
        let mut st = std::mem::take(&mut self.studio.browser);
        self.with_source(|s| st.rebuild(s));
        self.studio.browser = st;
    }

    // Kept for the browser layout helpers and tests that read the list height; not called by the shell today.
    #[allow(dead_code)]
    fn browser_view_h(&self) -> f32 {
        BrowserLayout::for_state(side_area(), &self.studio.browser)
            .list
            .map_or(0.0, |l| l.h)
    }

    /// The sort / category chips of the title strip (Instruments, Effects, Samples): opens their menus.
    fn filter_chip_click(&mut self, x: f32, y: f32) -> bool {
        use super::arr::{MenuItem, Popup, PopupKind};
        if !crate::browser::has_filters(self.studio.browser.open) {
            return false;
        }
        let (sort, cat) = crate::sidebar::filter_chips(side_area());
        let b = &self.studio.browser;
        if hit(sort, x, y) {
            let items = crate::browser::SORT_NAMES
                .iter()
                .enumerate()
                .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
                .collect();
            let cur = b.sort;
            self.popup = Some(Popup::new(
                PopupKind::BrowserSort,
                sort.x,
                sort.bottom() + 1.0,
                sort.w.max(110.0),
                items,
                Some(cur),
            ));
            return true;
        }
        if hit(cat, x, y) {
            let mut items = vec![MenuItem::new(1, "All categories")];
            items.extend(
                b.categories
                    .iter()
                    .enumerate()
                    .map(|(i, n)| MenuItem::new(i as u32 + 2, n)),
            );
            let cur = b
                .category
                .as_ref()
                .and_then(|c| b.categories.iter().position(|k| k == c))
                .map_or(0, |i| i + 1);
            self.popup = Some(Popup::new(
                PopupKind::BrowserCategory,
                (cat.right() - 150.0).max(0.0),
                cat.bottom() + 1.0,
                150.0,
                items,
                Some(cur),
            ));
            return true;
        }
        false
    }

    pub(super) fn browser_filter_action(&mut self, kind: &super::arr::PopupKind, id: u32) {
        let i = (id as usize).saturating_sub(1);
        match kind {
            super::arr::PopupKind::BrowserSort => self.studio.browser.sort = i.min(3),
            _ => {
                let b = &mut self.studio.browser;
                b.category = if i == 0 {
                    None
                } else {
                    b.categories.get(i - 1).cloned()
                };
            }
        }
        self.studio.browser.selected = None;
        self.studio.browser.scroll = 0.0;
        self.refresh_browser();
    }

    /// Left press inside the side panel. `None`: not ours.
    pub(super) fn browser_click(&mut self, x: f32, y: f32) -> Option<bool> {
        if self.screen == Screen::Studio
            && self.studio.sidebar_page == crate::sidebar::Page::Browser
            && !crate::studio::side_collapsed()
            && x >= 44.0
            && x < side_area().right()
            && y >= side_area().y
            && y < side_area().y + 30.0
            && self.filter_chip_click(x, y)
        {
            return Some(true);
        }
        if self.screen != Screen::Studio
            || self.studio.sidebar_page != crate::sidebar::Page::Browser
            || x < 44.0
            || x >= side_area().right()
            || y < side_area().y + 31.0
            || y >= side_area().bottom()
        {
            if self.studio.browser.search_focus {
                self.studio.browser.search_focus = false;
            }
            return None;
        }
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        self.studio.browser.path_focus = false;
        if let Some(r) = self.player_click(&lay, x, y) {
            return Some(r);
        }
        if self.studio.browser.open == Some(SETTINGS) {
            if let Some(l) = lay.list {
                if hit(l, x, y) {
                    return Some(self.settings_click(l, x, y));
                }
            }
        }
        if let Some(strip) = lay.crumbs {
            if hit(strip, x, y) {
                let boxes = crate::browser::crumb_boxes(strip, &self.studio.browser.crumbs());
                if let Some(bx) = boxes.iter().find(|b| hit(b.rect, x, y)) {
                    if !bx.last {
                        self.navigate_files(&bx.path);
                    }
                }
                return Some(true);
            }
        }
        if hit(lay.search, x, y) {
            if !self.studio.browser.search.is_empty() && hit(lay.clear, x, y) {
                self.studio.browser.search.clear();
                self.refresh_browser();
            }
            self.studio.browser.search_focus = true;
            return Some(true);
        }
        self.studio.browser.search_focus = false;
        for i in 0..crate::browser::SECTIONS {
            if hit(lay.chips[i], x, y) {
                let b = &mut self.studio.browser;
                b.open = if b.open == Some(i) { None } else { Some(i) };
                b.selected = None;
                b.scroll = 0.0;
                self.refresh_browser();
                return Some(true);
            }
        }
        if let Some(k) = lay.row_at(&self.studio.browser, x, y) {
            let it = self.studio.browser.rows[k].clone();
            if it.kind == "header" {
                if it.key == crate::browser::UNASSIGNED_HEADER {
                    self.show_unassigned();
                }
                return Some(true);
            }
            if it.favoritable() && x >= lay.list.map_or(0.0, |l| l.right()) - 30.0 {
                self.toggle_favorite(k);
                return Some(true);
            }
            let was = self.studio.browser.selected;
            self.studio.browser.selected = Some(k);
            if it.kind == "unassigned" {
                self.unassigned_select(&it);
                self.drag = Some(Drag::BrowserRow(k, x, y));
                return Some(true);
            }
            if it.is_audio() {
                // `autoPreview`: selecting a sample plays it; clicking the selected one again plays it again
                let _ = was;
                // the metadata a placement needs is worked out in the background from here on, so a drop never waits
                // for a compressed file to be decoded on the interface's thread
                let key = it.key.clone();
                self.with_source(|s| s.prewarm_audio(&key));
                self.start_preview(&it.key);
            }
            if it.kind == "action" && self.project_action(&it.key) {
                return Some(true);
            }
            if it.kind == "action" && it.key == "addsamplefolder" {
                let b = &mut self.studio.browser;
                b.open = Some(SETTINGS);
                b.path_focus = true;
                self.refresh_browser();
                return Some(true);
            }
            if it.is_folder() {
                let b = &mut self.studio.browser;
                if let Some(p) = b.open_folders.iter().position(|f| *f == it.key) {
                    b.open_folders.remove(p);
                } else {
                    b.open_folders.push(it.key.clone());
                }
                self.refresh_browser();
            } else if it.drag_description().is_some() {
                self.drag = Some(Drag::BrowserRow(k, x, y));
            }
            return Some(true);
        }
        Some(lay.content.is_some_and(|c| hit(c, x, y)))
    }

    pub(super) fn browser_drag(&mut self, k: usize, x0: f32, y0: f32, x: f32, y: f32) -> bool {
        if (x - x0).abs() + (y - y0).abs() < 5.0 && self.studio.browser.drag.is_none() {
            return false;
        }
        let Some(it) = self.studio.browser.rows.get(k).cloned() else {
            return false;
        };
        if it.is_audio() {
            let key = it.key.clone();
            self.with_source(|s| s.prewarm_audio(&key));
        }
        self.studio.browser.drag = Some((it.name.clone(), x, y));
        self.drop_hint = self.drop_target_at(&it, x, y);
        true
    }

    /// The drag ended at `(x, y)`. One drop does one thing: the target the hint showed (`drop_target.rs`) is asked again
    /// and acted on once, so a release can never place two clips or load two effects.
    pub(super) fn browser_drop(&mut self, k: usize, x: f32, y: f32) {
        self.studio.browser.drag = None;
        self.drop_hint = None;
        let Some(it) = self.studio.browser.rows.get(k).cloned() else {
            return;
        };
        if self.screen != Screen::Studio {
            return;
        }
        if it.kind == "unassigned" {
            if hit(self.arr_area(), x, y) {
                self.unassigned_drop(&it, x, y);
            }
            return;
        }
        let Some(target) = self.drop_target_at(&it, x, y) else {
            return;
        };
        if !target.ok() {
            let why = target.why();
            self.studio.status_message = if why.is_empty() {
                "Drop audio on an audio track.".into()
            } else {
                why.to_string()
            };
            return;
        }
        match target {
            drop_target::DropTarget::Timeline { row, beat, .. } => {
                if it.kind == "file" {
                    self.import_midi(&it);
                } else {
                    self.add_audio_clip(&it, row, beat);
                }
            }
            drop_target::DropTarget::TrackFx { row, slot, .. } => {
                self.drop_fx_on_track(&it, row, slot)
            }
            drop_target::DropTarget::InsertFx { insert, slot, .. } => {
                self.drop_fx_on_insert(&it, insert, slot)
            }
        }
    }

    /// The refusal for a file-backed audio item the host cannot read, or `None` when it may be placed.
    ///
    /// File-backed means a `sample` or `recording` item whose key is an absolute path (`BrowserItem::is_audio`). Such an
    /// item is refused, with no clip and no undo step, when the host cannot give its audio info: a missing file, a corrupt
    /// one or one the decoder does not support. Built-in, demo and generated sources have no file path, so they are never
    /// checked and place as before. Like JUCE's `importAudio`, the check is on the decoded file and not on the name.
    pub(super) fn unreadable_file_message(
        &self,
        it: &crate::browser::BrowserItem,
    ) -> Option<String> {
        if !it.is_audio() || !std::path::Path::new(&it.key).is_absolute() {
            return None;
        }
        self.unreadable_audio_message(&it.key)
    }

    /// The refusal for the file at `key` when the host cannot give its audio info, or `None`. Used by every audio file
    /// placement, Import included, so a file is refused the same way however it arrives.
    pub(super) fn unreadable_audio_message(&self, key: &str) -> Option<String> {
        if self.with_source(|s| s.audio_seconds(key)).is_some() {
            return None;
        }
        Some(if std::path::Path::new(key).is_file() {
            format!("Import failed: {key} is not a readable audio file. Nothing was placed.")
        } else {
            format!("Import failed: the file does not exist: {key}")
        })
    }

    /// `BrowserPanel::addToProject`: an audio clip with the file's length on `row` at `beat`. Returns `false` and places
    /// nothing when the file-backed item cannot be read (see `unreadable_file_message`).
    pub(super) fn add_audio_clip(
        &mut self,
        it: &crate::browser::BrowserItem,
        row: usize,
        beat: f64,
    ) -> bool {
        if let Some(message) = self.unreadable_file_message(it) {
            self.studio.status_message = message;
            return false;
        }
        let bpm = self
            .studio
            .header
            .bpm
            .trim()
            .parse::<f64>()
            .unwrap_or(120.0)
            .max(1.0);
        let secs = self.with_source(|s| s.audio_seconds(&it.key));
        let in_song = |s: f64| self.studio.song_length(beat, false, s * bpm / 60.0);
        let length = secs.map_or(4.0, |s| in_song(s).max(0.25));
        let name = std::path::Path::new(&it.key)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&it.name)
            .to_string();
        let seed = it
            .key
            .bytes()
            .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
            % 97;
        let key = it.key.clone();
        self.edit(move |a| {
            for c in &mut a.studio.clips {
                c.selected = false;
            }
            let nid = a.next_clip_id();
            a.studio.clips.push(crate::arrangement::ArrClip {
                id: nid,
                origin: 0,
                trim_beats: 0.0,
                row,
                start: beat,
                length,
                name,
                wave_seed: seed as i32,
                selected: true,
                notes: Vec::new(),
                source: Some(key),
                pattern: 0,
                controls: Vec::new(),
                audio_edit: None,
            });
            true
        });
        self.studio.refresh_clip_bar();
        true
    }

    /// Double click on an audio row: adds it to the selected audio track at the playhead.
    pub(super) fn browser_double_click(&mut self, x: f32, y: f32) -> bool {
        if self.studio.sidebar_page != crate::sidebar::Page::Browser {
            return false;
        }
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        let Some(k) = lay.row_at(&self.studio.browser, x, y) else {
            return false;
        };
        let it = self.studio.browser.rows[k].clone();
        if !it.is_audio() {
            match it.kind.as_str() {
                "unassigned" => {
                    self.unassigned_double_click(&it);
                    return true;
                }
                "template" => {
                    self.new_from_template(&it);
                    return true;
                }
                "demo" | "project" => {
                    self.open_project_row(&it);
                    return true;
                }
                "builtin" => {
                    self.add_insert_to_selected(&it);
                    return true;
                }
                "plugin" => {
                    let key = it.key.clone();
                    self.add_plugin_row_to_selected(&key);
                    return true;
                }
                "file" => {
                    self.import_midi(&it);
                    return true;
                }
                // an unavailable sample folder (missing or no longer a folder) and a group do nothing on a double click
                "missing" | "group" => return false,
                _ => return false,
            }
        }
        let row = self
            .studio
            .tracks
            .iter()
            .position(|t| t.header.selected && t.kind == RowKind::Audio)
            .or_else(|| {
                self.studio
                    .tracks
                    .iter()
                    .position(|t| t.kind == RowKind::Audio)
            });
        let Some(row) = row else {
            self.studio.status_message = "Add an audio track first to import a sample.".into();
            return true;
        };
        let beat = self.studio.snap(self.studio.view.playhead_beats);
        self.add_audio_clip(&it, row, beat);
        true
    }

    pub(super) fn browser_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if self.studio.sidebar_page != crate::sidebar::Page::Browser {
            return self.settings_wheel(x, y, dy);
        }
        let lay = BrowserLayout::for_state(side_area(), &self.studio.browser);
        let Some(l) = lay.list else { return false };
        if !hit(l, x, y) {
            return false;
        }
        let max = self.studio.browser.max_scroll(l.h);
        let b = &mut self.studio.browser;
        let next = (b.scroll + dy * 38.0).clamp(0.0, max);
        let moved = (next - b.scroll).abs() > f32::EPSILON;
        b.scroll = next;
        moved
    }

    /// Typing into the search field. Returns true when the key was consumed.
    pub(super) fn browser_text(&mut self, ch: char) -> bool {
        if self.studio.browser.path_focus {
            if !ch.is_control() && self.studio.browser.path_text.chars().count() < 200 {
                self.studio.browser.path_text.push(ch);
            }
            return true;
        }
        if !self.studio.browser.search_focus {
            return false;
        }
        if !ch.is_control() && self.studio.browser.search.chars().count() < 60 {
            self.studio.browser.search.push(ch);
            self.studio.browser.scroll = 0.0;
            self.refresh_browser();
        }
        true
    }

    pub(super) fn browser_key(&mut self, k: AppKey) -> Option<bool> {
        if self.studio.browser.path_focus {
            match k {
                AppKey::Backspace => {
                    self.studio.browser.path_text.pop();
                }
                AppKey::Escape => self.studio.browser.path_focus = false,
                AppKey::Enter => {
                    // Enter adds the typed folder to the sample folders
                    let path = self.studio.browser.path_text.trim().to_string();
                    self.studio.browser.forget_search_index();
                    match self.with_source(|s| s.add_folder(&path, false)) {
                        Ok(m) => {
                            self.studio.status_message = m;
                            self.studio.browser.path_text.clear();
                        }
                        Err(e) => self.studio.status_message = e,
                    }
                    self.refresh_browser();
                }
                AppKey::Char(_) | AppKey::Space => {}
                _ => return None,
            }
            return Some(true);
        }
        if !self.studio.browser.search_focus {
            return None;
        }
        match k {
            AppKey::Backspace => {
                self.studio.browser.search.pop();
                self.refresh_browser();
            }
            AppKey::Escape | AppKey::Enter => self.studio.browser.search_focus = false,
            AppKey::Char(_) | AppKey::Space => {} // printable text arrives through `text_input`
            _ => return None,
        }
        Some(true)
    }

    // Kept as the query twin of `browser_view_h`; not called by the shell today.
    #[allow(dead_code)]
    pub(super) fn browser_settings_open(&self) -> bool {
        self.studio.browser.open == Some(SETTINGS)
    }
}

#[cfg(test)]
mod hosted_insert_tests;
