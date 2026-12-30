//! Dashboard "Plugin Manager" page (original `DashboardPages.cpp` `PluginManager`): tabs Instruments / Effects / Plugins,
//! a table with a favourite star, search + vendor / category / view filters, favourite and enable buttons, and on the
//! Plugins tab the scan controls, progress, problems, duplicates and the extra plug-in folders.
//!
//! This module is pure state + geometry + painting. It does not know any plug-in code: the application fills `rows`,
//! `folders`, `scan` ... from the plug-in manager back end (`yamaar-plugin-engine`) and carries out the `PmAction`s this
//! page queues. Every control on the page leads to a real action or is absent.
//!
//! Differences from the original (all deliberate, none hidden): the three filter boxes cycle their values on click (no drop-down
//! list); folders are typed as a path (the Rust GUI has no file dialog); there is a Status column and an Enable / Disable
//! button (the manager's enable gate, CP09e). "Add to selected track" (CP09h) queues `PmAction::AddToTrack`; the application
//! answers it through the mixer insert workflow, and while it cannot (no track selected, strip full ...) the button is dimmed
//! and the info line says why (`add_block`).

use crate::dashboard::kit::{Kit, PAD, T_BODY, T_CAPTION, T_SMALL, T_TITLE};
use crate::dashboard::surface;
use crate::glyphs::Glyph;
use crate::lcd::Justify;
use yamaar_gfx::Rect;

/// Index of "Plugin Manager" in `dashboard::NAV_ITEMS`.
pub const PAGE: usize = 3;
pub const TAB_NAMES: [&str; 3] = ["Instruments", "Effects", "Plugins"];
pub const VIEW_NAMES: [&str; 3] = ["All", "Favorites", "Recently used"];
const ROW_H: f32 = 30.0;
const HEAD_H: f32 = 24.0;
const TABLE_H: f32 = 360.0;
/// Rows that fit in the table.
pub const VISIBLE_ROWS: usize = ((TABLE_H - HEAD_H - 4.0) / ROW_H) as usize;
const LIST_LINES: usize = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PmRow {
    /// Class id (what the manager's calls take).
    pub key: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
    pub format: String,
    /// The manager's status text ("ready", "disabled", "suspect: ...").
    pub status: String,
    pub usable: bool,
    pub instrument: bool,
    pub favorite: bool,
    pub enabled: bool,
}

/// The name a built-in effect had before, for the search only: who knows it by that name still finds it.
fn former_name(key: &str) -> Option<&'static str> {
    (key == "builtin:tune").then_some("Yam Aar Tune")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PmScan {
    pub running: bool,
    pub progress: f32,
    pub status: String,
}

/// What the page asks the application to do.
#[derive(Clone, Debug, PartialEq)]
pub enum PmAction {
    Favorite(String, bool),
    Enable(String, bool),
    Scan {
        full: bool,
    },
    Cancel,
    AddFolder(String),
    RemoveFolder(String),
    /// Ask the system's folder dialog (only queued while `browse_available`).
    BrowseFolder,
    /// Put the plug-in in a free insert slot of the track selected in the Studio.
    AddToTrack {
        key: String,
        name: String,
        vendor: String,
        instrument: bool,
    },
}

#[derive(Clone, Debug, Default)]
pub struct PmState {
    pub tab: usize,
    pub search: String,
    pub search_focus: bool,
    /// "" = all.
    pub vendor: String,
    pub category: String,
    pub view: usize,
    pub selected: Option<String>,
    pub scroll: usize,
    pub rows: Vec<PmRow>,
    /// Keys, most recently used first.
    pub recent: Vec<String>,
    pub scan: PmScan,
    pub problems: Vec<String>,
    pub duplicates: Vec<String>,
    /// (path, custom).
    pub folders: Vec<(String, bool)>,
    pub folder_sel: Option<usize>,
    pub folder_text: String,
    pub folder_focus: bool,
    /// True when the host found a native folder dialog program to run (the "Browse..." button is dimmed otherwise).
    pub browse_available: bool,
    /// True while a folder dialog is open (the button is dimmed and does not start a second one).
    pub browse_open: bool,
    pub formats: String,
    pub totals: String,
    /// Last message from an action (shown under the buttons).
    pub note: String,
    /// False when scanning is impossible (no usable worker program; `scan.status` says why unless there simply is none).
    pub can_scan: bool,
    /// What the running plug-ins reported (a lost worker, a refused load, ...); shown with the scan problems.
    pub host_problems: Vec<String>,
    /// Why "Add to selected track" cannot be done now (the application sets it every frame); `None` = it can.
    pub add_block: Option<String>,
    /// Name of the track the plug-in would go to.
    pub add_target: String,
    pub actions: Vec<PmAction>,
}

/// All rectangles of the page, in Dashboard coordinates.
pub struct Lay {
    pub tabs: [Rect; 3],
    pub search: Rect,
    pub vendor: Rect,
    pub category: Rect,
    pub view: Rect,
    pub table: Rect,
    pub fav: Rect,
    pub enable: Rect,
    pub add: Rect,
    pub info: Rect,
    pub scan: Rect,
    pub rescan: Rect,
    pub cancel: Rect,
    pub progress: Rect,
    pub status: Rect,
    pub problems: Rect,
    pub duplicates: Rect,
    pub folders: Rect,
    pub folder_input: Rect,
    pub browse_folder: Rect,
    pub add_folder: Rect,
    pub remove_folder: Rect,
    pub card: Rect,
}

/// Dashboard coordinates of a point inside the table row shown at `row` (0 is the first row on screen), past the star
/// column. Used by the hit tests and the input tests.
pub fn row_point(st: &PmState, row: usize) -> (f32, f32) {
    let t = layout(st).table;
    (t.x + 200.0, t.y + HEAD_H + 2.0 + ROW_H * (row as f32 + 0.5))
}

pub fn layout(st: &PmState) -> Lay {
    let z = Rect::new(0.0, 0.0, 0.0, 0.0);
    let (cx, inner) = surface::column();
    let top = surface::body_top();
    let tabs = std::array::from_fn(|i| Rect::new(cx + i as f32 * 128.0, top, 124.0, 30.0));
    let y = top + 38.0;
    let mut l = Lay {
        tabs,
        search: z,
        vendor: z,
        category: z,
        view: z,
        table: z,
        fav: z,
        enable: z,
        add: z,
        info: z,
        scan: z,
        rescan: z,
        cancel: z,
        progress: z,
        status: z,
        problems: z,
        duplicates: z,
        folders: z,
        folder_input: z,
        browse_folder: z,
        add_folder: z,
        remove_folder: z,
        card: z,
    };
    let (x, w) = (cx + PAD, inner - 2.0 * PAD);
    if st.tab != 2 {
        let search_w = w * 2.0 / 5.0;
        l.search = Rect::new(x, y + 12.0, search_w, 30.0);
        let small = (w - search_w - 8.0 - 16.0) / 3.0;
        let fx = x + search_w + 8.0;
        l.vendor = Rect::new(fx, y + 12.0, small, 30.0);
        l.category = Rect::new(fx + small + 8.0, y + 12.0, small, 30.0);
        l.view = Rect::new(fx + 2.0 * (small + 8.0), y + 12.0, small, 30.0);
        let ty = y + 50.0;
        l.table = Rect::new(x, ty, w, TABLE_H);
        let by = ty + TABLE_H + 8.0;
        l.fav = Rect::new(x, by, 200.0, 30.0);
        l.enable = Rect::new(x + 208.0, by, 170.0, 30.0);
        l.add = Rect::new(x + 386.0, by, 220.0, 30.0);
        l.info = Rect::new(x, by + 40.0, w, 56.0);
        l.card = Rect::new(cx, y, inner, by + 40.0 + 56.0 + 12.0 - y);
    } else {
        let mut my = y + 16.0;
        my += 40.0; // formats text
        l.scan = Rect::new(x, my, 180.0, 30.0);
        l.rescan = Rect::new(x + 188.0, my, 130.0, 30.0);
        l.cancel = Rect::new(x + 326.0, my, 120.0, 30.0);
        my += 40.0;
        l.progress = Rect::new(x, my, w, 18.0);
        my += 24.0;
        l.status = Rect::new(x, my, w, 36.0);
        my += 42.0 + 30.0; // + totals line
        let col = (w - 16.0) / 2.0;
        l.problems = Rect::new(x, my + 24.0, col, 124.0);
        l.duplicates = Rect::new(x + col + 16.0, my + 24.0, col, 124.0);
        my += 24.0 + 124.0 + 12.0;
        // every folder has its line; the page scrolls when there are many
        let list_h = 12.0 + 16.0 * st.folders.len().max(4) as f32;
        l.folders = Rect::new(x, my + 24.0, w, list_h);
        my += 24.0 + list_h + 8.0;
        l.folder_input = Rect::new(x, my, w - 508.0, 30.0);
        l.browse_folder = Rect::new(x + w - 500.0, my, 120.0, 30.0);
        l.add_folder = Rect::new(x + w - 372.0, my, 160.0, 30.0);
        l.remove_folder = Rect::new(x + w - 204.0, my, 204.0, 30.0);
        my += 38.0;
        l.card = Rect::new(cx, y, inner, my - y + 8.0);
    }
    l
}

fn hit(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

impl PmState {
    /// The vendors / categories offered by the open tab (sorted, unique).
    pub fn vendors(&self) -> Vec<String> {
        self.distinct(|r| &r.vendor)
    }
    pub fn categories(&self) -> Vec<String> {
        self.distinct(|r| &r.category)
    }
    fn distinct(&self, f: impl Fn(&PmRow) -> &String) -> Vec<String> {
        let mut v: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.instrument == (self.tab == 0))
            .map(|r| f(r).clone())
            .filter(|s| !s.is_empty())
            .collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    /// The rows the table shows: the tab's kind, the filters, the search; "Recently used" in recency order.
    pub fn visible(&self) -> Vec<&PmRow> {
        let q = self.search.trim().to_lowercase();
        let mut v: Vec<&PmRow> = self
            .rows
            .iter()
            .filter(|r| r.instrument == (self.tab == 0))
            .filter(|r| self.vendor.is_empty() || r.vendor == self.vendor)
            .filter(|r| self.category.is_empty() || r.category == self.category)
            .filter(|r| self.view != 1 || r.favorite)
            .filter(|r| self.view != 2 || self.recent.contains(&r.key))
            .filter(|r| {
                q.is_empty()
                    || r.name.to_lowercase().contains(&q)
                    || former_name(&r.key).is_some_and(|n| n.to_lowercase().contains(&q))
                    || r.vendor.to_lowercase().contains(&q)
                    || r.category.to_lowercase().contains(&q)
            })
            .collect();
        if self.view == 2 {
            v.sort_by_key(|r| self.recent.iter().position(|k| *k == r.key));
        }
        v
    }

    pub fn selected_row(&self) -> Option<&PmRow> {
        let k = self.selected.as_ref()?;
        self.rows.iter().find(|r| &r.key == k)
    }

    fn empty_text(&self) -> String {
        let kind = if self.tab == 0 {
            "instrument"
        } else {
            "effect"
        };
        let any = self.rows.iter().any(|r| r.instrument == (self.tab == 0));
        match self.view {
            1 => "No favorites here yet. Click a star to mark one.".into(),
            2 => "Nothing used yet.".into(),
            _ if !any => format!("No {kind} plugins found yet. Open the Plugins tab to scan."),
            _ => "Nothing matches the filters.".into(),
        }
    }

    fn clamp_scroll(&mut self) {
        let n = self.visible().len();
        self.scroll = self.scroll.min(n.saturating_sub(VISIBLE_ROWS));
    }

    /// Wheel over the table: `dy` in notches (positive = down). True when it moved.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if self.tab == 2 || !hit(layout(self).table, x, y) {
            return false;
        }
        let before = self.scroll;
        let step = (dy * 3.0).round() as i64;
        self.scroll = (self.scroll as i64 + step).max(0) as usize;
        self.clamp_scroll();
        self.scroll != before
    }

    /// The filters changed: back to the top, drop a selection that is no longer listed.
    fn refilter(&mut self) {
        self.scroll = 0;
        if let Some(k) = &self.selected {
            if !self.visible().iter().any(|r| &r.key == k) {
                self.selected = None;
            }
        }
    }

    fn cycle(list: Vec<String>, cur: &str) -> String {
        // "" (all) -> first -> ... -> last -> ""
        match list.iter().position(|s| s == cur) {
            None if list.is_empty() => String::new(),
            None => list[0].clone(),
            Some(i) => list.get(i + 1).cloned().unwrap_or_default(),
        }
    }

    /// Replaces the data from the back end, keeping the user's place (tab, filters, selection, scroll).
    pub fn set_data(&mut self, rows: Vec<PmRow>, recent: Vec<String>) {
        self.rows = rows;
        self.recent = recent;
        if !self.vendors().contains(&self.vendor) {
            self.vendor.clear();
        }
        if !self.categories().contains(&self.category) {
            self.category.clear();
        }
        if self.selected_row().is_none() {
            self.selected = None;
        }
        self.clamp_scroll();
    }

    // ---- the same operations without geometry: the Dashboard page and Studio Settings > Plugin management both use them ----

    /// Instruments (0) or Effects (1) in the list; the filters and the selection are cleared.
    pub fn set_tab(&mut self, i: usize) {
        self.tab = i.min(2);
        self.vendor.clear();
        self.category.clear();
        self.selected = None;
        self.refilter();
    }

    /// All -> Favorites -> Recently used -> All.
    pub fn cycle_view(&mut self) {
        self.view = (self.view + 1) % VIEW_NAMES.len();
        self.refilter();
    }

    pub fn select(&mut self, key: &str) {
        if self.rows.iter().any(|r| r.key == key) {
            self.selected = Some(key.to_string());
        }
    }

    pub fn request_favorite(&mut self, key: &str, on: bool) {
        self.actions.push(PmAction::Favorite(key.to_string(), on));
    }

    pub fn request_enable(&mut self, key: &str, on: bool) {
        self.actions.push(PmAction::Enable(key.to_string(), on));
    }

    /// Starts a scan (when scanning is possible and none runs). `full`: a full rescan.
    pub fn request_scan(&mut self, full: bool) -> bool {
        if self.can_scan && !self.scan.running {
            self.actions.push(PmAction::Scan { full });
            return true;
        }
        false
    }

    pub fn request_cancel(&mut self) -> bool {
        if self.scan.running {
            self.actions.push(PmAction::Cancel);
            return true;
        }
        false
    }

    /// Adds the folder typed in the field.
    pub fn request_add_folder(&mut self) -> bool {
        if self.folder_text.trim().is_empty() {
            return false;
        }
        let t = std::mem::take(&mut self.folder_text).trim().to_string();
        self.actions.push(PmAction::AddFolder(t));
        true
    }

    /// Opens the system folder dialog, or explains why it cannot.
    pub fn request_browse(&mut self) {
        if self.browse_available && !self.browse_open {
            self.browse_open = true;
            self.actions.push(PmAction::BrowseFolder);
        } else if !self.browse_available {
            self.note = "No folder dialog program was found on this computer (looked for zenity, kdialog, powershell or osascript); type the path instead.".into();
        }
    }

    /// Removes the selected folder when it is one the user added.
    pub fn request_remove_folder(&mut self) -> bool {
        if let Some(i) = self.folder_sel {
            if let Some((p, true)) = self.folders.get(i).cloned() {
                self.actions.push(PmAction::RemoveFolder(p));
                self.folder_sel = None;
                return true;
            }
        }
        false
    }

    /// Double-click at Dashboard coordinates on a table row: adds that plugin to the selected track, as the
    /// "Add to selected track" button does (JUCE: the list's double-click activates the row). The favourite star column is
    /// left out, so its clicks only toggle the favourite. True when an add was queued.
    pub fn activate(&mut self, x: f32, y: f32) -> bool {
        let l = layout(self);
        if self.tab == 2 || !hit(l.table, x, y) || x < l.table.x + 34.0 {
            return false;
        }
        let row = ((y - l.table.y - HEAD_H - 2.0) / ROW_H).floor();
        if row < 0.0 {
            return false;
        }
        let idx = self.scroll + row as usize;
        let Some(r) = self.visible().get(idx).map(|r| (*r).clone()) else {
            return false;
        };
        self.selected = Some(r.key.clone());
        if !self.can_add(&r) {
            return false;
        }
        self.actions.push(PmAction::AddToTrack {
            key: r.key,
            name: r.name,
            vendor: r.vendor,
            instrument: r.instrument,
        });
        true
    }

    /// Click at Dashboard coordinates. True when something changed.
    pub fn click(&mut self, x: f32, y: f32) -> bool {
        let l = layout(self);
        let was_search = self.search_focus;
        let was_folder = self.folder_focus;
        self.search_focus = false;
        self.folder_focus = false;
        for (i, r) in l.tabs.iter().enumerate() {
            if hit(*r, x, y) {
                self.set_tab(i);
                return true;
            }
        }
        let focus_changed = was_search || was_folder;
        if self.tab != 2 {
            if hit(l.search, x, y) {
                self.search_focus = true;
                return true;
            }
            if hit(l.vendor, x, y) {
                self.vendor = Self::cycle(self.vendors(), &self.vendor);
                self.refilter();
                return true;
            }
            if hit(l.category, x, y) {
                self.category = Self::cycle(self.categories(), &self.category);
                self.refilter();
                return true;
            }
            if hit(l.view, x, y) {
                self.cycle_view();
                return true;
            }
            if hit(l.table, x, y) {
                let row = ((y - l.table.y - HEAD_H - 2.0) / ROW_H).floor();
                if row >= 0.0 {
                    let idx = self.scroll + row as usize;
                    let hit_row = self.visible().get(idx).map(|r| (r.key.clone(), r.favorite));
                    if let Some((key, fav)) = hit_row {
                        if x < l.table.x + 34.0 {
                            self.actions.push(PmAction::Favorite(key.clone(), !fav));
                        }
                        self.selected = Some(key);
                        return true;
                    }
                }
                return focus_changed;
            }
            if let Some(r) = self.selected_row().cloned() {
                if hit(l.fav, x, y) {
                    self.actions.push(PmAction::Favorite(r.key, !r.favorite));
                    return true;
                }
                if hit(l.enable, x, y) {
                    self.actions.push(PmAction::Enable(r.key, !r.enabled));
                    return true;
                }
                if hit(l.add, x, y) && self.can_add(&r) {
                    self.actions.push(PmAction::AddToTrack {
                        key: r.key,
                        name: r.name,
                        vendor: r.vendor,
                        instrument: r.instrument,
                    });
                    return true;
                }
            }
            return focus_changed;
        }
        if self.can_scan && !self.scan.running {
            if hit(l.scan, x, y) {
                return self.request_scan(false);
            }
            if hit(l.rescan, x, y) {
                return self.request_scan(true);
            }
        }
        if self.scan.running && hit(l.cancel, x, y) {
            return self.request_cancel();
        }
        if hit(l.folders, x, y) {
            let line = ((y - l.folders.y - 4.0) / 16.0).floor();
            if line >= 0.0 && (line as usize) < self.folders.len() {
                self.folder_sel = Some(line as usize);
                return true;
            }
            return focus_changed;
        }
        if hit(l.folder_input, x, y) {
            self.folder_focus = true;
            return true;
        }
        if hit(l.browse_folder, x, y) {
            self.request_browse();
            return true;
        }
        if hit(l.add_folder, x, y) && self.request_add_folder() {
            return true;
        }
        if self.folder_sel.is_some() && hit(l.remove_folder, x, y) && self.request_remove_folder() {
            return true;
        }
        focus_changed
    }

    /// True when a text field has the keyboard.
    pub fn typing(&self) -> bool {
        self.search_focus || self.folder_focus
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return self.typing();
        }
        if self.search_focus {
            if self.search.chars().count() < 60 {
                self.search.push(ch);
                self.refilter();
            }
            return true;
        }
        if self.folder_focus {
            if self.folder_text.chars().count() < 300 {
                self.folder_text.push(ch);
            }
            return true;
        }
        false
    }

    pub fn backspace(&mut self) -> bool {
        if self.search_focus {
            self.search.pop();
            self.refilter();
            true
        } else if self.folder_focus {
            self.folder_text.pop();
            true
        } else {
            false
        }
    }

    pub fn enter(&mut self) -> bool {
        if self.folder_focus {
            let t = std::mem::take(&mut self.folder_text).trim().to_string();
            if !t.is_empty() {
                self.actions.push(PmAction::AddFolder(t));
            }
            return true;
        }
        let was = self.search_focus;
        self.search_focus = false;
        was
    }

    pub fn escape(&mut self) -> bool {
        let was = self.typing();
        self.search_focus = false;
        self.folder_focus = false;
        was
    }

    pub fn take_actions(&mut self) -> Vec<PmAction> {
        std::mem::take(&mut self.actions)
    }

    /// Why the selected row cannot be added to a track, or `None` when it can.
    pub fn add_problem(&self, r: &PmRow) -> Option<String> {
        if !r.enabled {
            return Some("this plugin is disabled (use Enable plugin first)".into());
        }
        if !r.usable {
            return Some(format!("this plugin is not usable ({})", r.status));
        }
        self.add_block.clone()
    }

    pub fn can_add(&self, r: &PmRow) -> bool {
        self.add_problem(r).is_none()
    }

    #[cfg(test)]
    pub(crate) fn info_text_for_test(&self) -> String {
        self.info_text()
    }

    fn info_text(&self) -> String {
        match self.selected_row() {
            None => "Select a plugin in the list. Favorites keep their place in the plugin list; removing a favorite never removes the plugin.".into(),
            Some(r) => format!(
                "{}  -  {}  -  {}  -  {}\n{}",
                r.name,
                r.vendor,
                r.format,
                r.status,
                match self.add_problem(r) {
                    Some(why) => format!("Cannot add to a track: {why}."),
                    None => format!("Add to selected track puts it in the next free insert slot of '{}'.", self.add_target),
                }
            ),
        }
    }
}

/// The lowest y of the page.
pub(crate) fn bottom(st: &PmState) -> f32 {
    layout(st).card.bottom() + if st.note.is_empty() { 0.0 } else { 28.0 }
}

fn list_box(k: &mut Kit, r: Rect, lines: &[String], empty: &str) {
    k.well(r);
    if lines.is_empty() {
        let t = Rect::new(r.x + 12.0, r.y + 8.0, r.w - 24.0, 18.0);
        k.text(false, empty, t, T_SMALL, Justify::Left, k.p.text_dim);
        return;
    }
    for (i, l) in lines.iter().take(LIST_LINES).enumerate() {
        let last = i + 1 == LIST_LINES && lines.len() > LIST_LINES;
        let t = if last {
            format!("... and {} more", lines.len() - LIST_LINES + 1)
        } else {
            l.clone()
        };
        let at = Rect::new(r.x + 12.0, r.y + 5.0 + i as f32 * 16.0, r.w - 24.0, 16.0);
        k.text(false, &t, at, T_SMALL, Justify::Left, k.p.text);
    }
}

pub(crate) fn draw(k: &mut Kit, st: &PmState) {
    let l = layout(st);
    // the tabs of the editor bar: one hue for all, the open one lit
    for (i, r) in l.tabs.iter().enumerate() {
        k.button(*r, TAB_NAMES[i], st.tab == i, true);
    }
    k.card(l.card);
    if st.tab == 2 {
        draw_management(k, st, &l);
        return;
    }
    let hint = "Search by name, vendor or category...";
    k.field(
        l.search,
        &st.search,
        hint,
        st.search_focus,
        Some(Glyph::Search),
    );
    let or = |v: &str, all: &str| {
        if v.is_empty() {
            all.into()
        } else {
            v.to_string()
        }
    };
    k.combo(
        l.vendor,
        &or(&st.vendor, "All vendors"),
        !st.vendor.is_empty(),
    );
    k.combo(
        l.category,
        &or(&st.category, "All categories"),
        !st.category.is_empty(),
    );
    k.combo(l.view, VIEW_NAMES[st.view.min(2)], st.view > 0);
    draw_table(k, st, &l);
    let sel = st.selected_row();
    let fav = if sel.is_some_and(|r| r.favorite) {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    let enable = if sel.is_some_and(|r| !r.enabled) {
        "Enable plugin"
    } else {
        "Disable plugin"
    };
    k.button(l.fav, fav, false, sel.is_some());
    k.button(l.enable, enable, false, sel.is_some());
    k.primary(
        l.add,
        "Add to selected track",
        sel.is_some_and(|r| st.can_add(r)),
    );
    for (i, line) in st.info_text().lines().enumerate() {
        let at = Rect::new(l.info.x, l.info.y + i as f32 * 19.0, l.info.w, 19.0);
        let col = if i == 0 { k.p.text } else { k.p.text_dim };
        k.text(false, line, at, T_BODY, Justify::Left, col);
    }
}

/// The Plugins tab: scanning, what went wrong, and the folders.
fn draw_management(k: &mut Kit, st: &PmState, l: &Lay) {
    let (x, w) = (l.scan.x, l.card.w - 32.0);
    let at = Rect::new(x, l.scan.y - 40.0, w, 32.0);
    k.text(false, &st.formats, at, T_BODY, Justify::Left, k.p.text);
    let can = st.can_scan && !st.scan.running;
    k.primary(l.scan, "Scan for new plugins", can);
    k.button(l.rescan, "Full rescan", false, can);
    k.button(l.cancel, "Cancel scan", false, st.scan.running);
    let bar = Rect::new(l.progress.x, l.progress.y + 5.0, l.progress.w, 8.0);
    if st.scan.running || st.scan.progress > 0.0 {
        k.meter(bar, st.scan.progress, false);
    } else {
        k.well(bar);
    }
    let status = if !st.can_scan && st.scan.status.is_empty() {
        "No plug-in can be scanned or loaded: yamaar-plugin-worker was not found (cargo build --release -p yamaar-app -p yamaar-plugin-worker, or set YAMAAR_PLUGIN_WORKER)."
    } else if st.scan.status.is_empty() {
        "No scan yet in this session."
    } else {
        &st.scan.status
    };
    k.para(status, l.status, T_BODY, 2, k.p.text);
    let at = Rect::new(x, l.status.bottom() + 6.0, w, 20.0);
    k.text(false, &st.totals, at, T_SMALL, Justify::Left, k.p.text_dim);
    for (r, t) in [
        (l.problems, "Failed and unsupported files"),
        (l.duplicates, "Duplicates"),
        (
            l.folders,
            "Plugin folders (click an extra one to select it)",
        ),
    ] {
        k.left(true, t, r.x, r.y - 20.0, r.w, T_SMALL, k.p.text);
    }
    let none = "No failed or unsupported plugin files in the list.";
    list_box(k, l.problems, &st.problems, none);
    list_box(
        k,
        l.duplicates,
        &st.duplicates,
        "No duplicates in the plugin list.",
    );
    k.well(l.folders);
    for (i, (path, custom)) in st.folders.iter().enumerate() {
        let f = l.folders;
        let row = Rect::new(f.x + 3.0, f.y + 5.0 + i as f32 * 16.0, f.w - 6.0, 16.0);
        if st.folder_sel == Some(i) {
            k.row_wash(row, true);
        }
        let (kind, col) = if *custom {
            ("extra", k.p.text)
        } else {
            ("standard", k.p.text_dim)
        };
        let t = format!("{path}   ({kind})");
        let at = Rect::new(row.x + 9.0, row.y, row.w - 18.0, row.h);
        k.text(false, &t, at, T_SMALL, Justify::Left, col);
    }
    let hint = "Type a folder path, then Enter or Add folder";
    k.field(
        l.folder_input,
        &st.folder_text,
        hint,
        st.folder_focus,
        Some(Glyph::Folder),
    );
    let browse = st.browse_available && !st.browse_open;
    k.button(l.browse_folder, "Browse...", false, browse);
    let typed = !st.folder_text.trim().is_empty();
    k.button(l.add_folder, "Add folder", false, typed);
    let removable = st
        .folder_sel
        .and_then(|i| st.folders.get(i))
        .is_some_and(|(_, custom)| *custom);
    k.button(l.remove_folder, "Remove selected folder", false, removable);
    if !st.note.is_empty() {
        let at = Rect::new(x, l.card.bottom() + 6.0, w, 18.0);
        k.text(true, &st.note, at, T_SMALL, Justify::Left, k.p.accent);
    }
}

fn draw_table(k: &mut Kit, st: &PmState, l: &Lay) {
    let t = l.table;
    k.well(t);
    // columns after the star: name, vendor, category, format, status
    let rest = t.w - 30.0;
    let cols = [0.30, 0.18, 0.14, 0.09, 0.29];
    let mut xs = [0.0f32; 5];
    let mut acc = t.x + 30.0;
    for (x, w) in xs.iter_mut().zip(cols) {
        *x = acc;
        acc += rest * w;
    }
    let heads = ["Name", "Vendor", "Category", "Format", "Status"];
    for ((x, w), h) in xs.iter().zip(cols).zip(heads) {
        let at = Rect::new(x + 6.0, t.y + 2.0, rest * w - 6.0, HEAD_H);
        k.text(true, h, at, T_CAPTION, Justify::Left, k.p.text_dim);
    }
    let rows = st.visible();
    if rows.is_empty() {
        let title = if st.view > 0 || !st.search.is_empty() {
            "Nothing to show here"
        } else {
            "Your plug-ins will be listed here"
        };
        k.left(
            true,
            title,
            t.x + PAD,
            t.y + 40.0,
            t.w - 2.0 * PAD,
            T_TITLE,
            k.p.text,
        );
        let text = st.empty_text();
        k.left(
            false,
            &text,
            t.x + PAD,
            t.y + 64.0,
            t.w - 2.0 * PAD,
            T_BODY,
            k.p.text_dim,
        );
        return;
    }
    k.c.save();
    k.c.clip_rect(Rect::new(t.x, t.y + HEAD_H, t.w, t.h - HEAD_H));
    for (i, r) in rows
        .iter()
        .skip(st.scroll)
        .take(VISIBLE_ROWS + 1)
        .enumerate()
    {
        let y = t.y + HEAD_H + 2.0 + i as f32 * ROW_H;
        let row = Rect::new(t.x + 4.0, y + 1.0, t.w - 14.0, ROW_H - 2.0);
        k.row_wash(row, st.selected.as_deref() == Some(r.key.as_str()));
        k.star(t.x + 18.0, y + ROW_H / 2.0, r.favorite);
        for (n, v) in [&r.name, &r.vendor, &r.category, &r.format, &r.status]
            .into_iter()
            .enumerate()
        {
            let col = match n {
                0 if r.enabled => k.p.text,
                4 if !r.usable && r.enabled => k.p.warn,
                _ => k.p.text_dim,
            };
            let at = Rect::new(xs[n] + 6.0, y, rest * cols[n] - 10.0, ROW_H);
            let size = if n == 0 { T_BODY } else { T_SMALL };
            k.text(n == 0, v, at, size, Justify::Left, col);
        }
    }
    k.c.restore();
    k.scrollbar(
        Rect::new(
            t.right() - 10.0,
            t.y + HEAD_H + 4.0,
            8.0,
            t.h - HEAD_H - 8.0,
        ),
        st.scroll as f32,
        VISIBLE_ROWS as f32,
        rows.len() as f32,
    );
}

#[cfg(test)]
mod tests;
