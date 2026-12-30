//! Settings > Plugin management: a compact view of the Plugin Manager.
//!
//! There is ONE Plugin Manager. Its state (`pluginmgr::PmState`: the list, favourites, enable gate, scan progress, problems,
//! folders, filters, selection) lives with the Dashboard page and is driven by the same back end (`yamaar_app::plugin_manager`).
//! This page shows a snapshot of it and operates it through the same `PmState` methods the Dashboard page uses, so a scan
//! started here shows its progress on the Dashboard and vice versa, and a favourite is a favourite in both places.

use crate::pluginmgr::{PmRow, PmScan, PmState, VIEW_NAMES};

/// Rows listed on the page; more are reachable by narrowing the search.
pub const MAX_ROWS: usize = 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginsView {
    /// False until the host has opened the manager (no settings folder = never).
    pub available: bool,
    /// 0 Instruments, 1 Effects.
    pub tab: usize,
    pub view: usize,
    pub search: String,
    pub search_focus: bool,
    pub rows: Vec<PmRow>,
    /// Matching rows that are not listed because of `MAX_ROWS`.
    pub more: usize,
    pub selected: Option<String>,
    pub scan: PmScan,
    pub can_scan: bool,
    pub problems: Vec<String>,
    pub duplicates: Vec<String>,
    pub folders: Vec<(String, bool)>,
    pub folder_sel: Option<usize>,
    pub folder_text: String,
    pub folder_focus: bool,
    pub browse_available: bool,
    pub browse_open: bool,
    pub formats: String,
    pub totals: String,
    pub note: String,
}

impl PluginsView {
    pub fn from_pm(pm: &PmState) -> PluginsView {
        let vis = pm.visible();
        PluginsView {
            available: !pm.formats.is_empty() || !pm.rows.is_empty() || pm.can_scan,
            tab: usize::from(pm.tab != 0),
            view: pm.view,
            search: pm.search.clone(),
            search_focus: pm.search_focus,
            more: vis.len().saturating_sub(MAX_ROWS),
            rows: vis.into_iter().take(MAX_ROWS).cloned().collect(),
            selected: pm.selected.clone(),
            scan: pm.scan.clone(),
            can_scan: pm.can_scan,
            problems: pm.problems.clone(),
            duplicates: pm.duplicates.clone(),
            folders: pm.folders.clone(),
            folder_sel: pm.folder_sel,
            folder_text: pm.folder_text.clone(),
            folder_focus: pm.folder_focus,
            browse_available: pm.browse_available,
            browse_open: pm.browse_open,
            formats: pm.formats.clone(),
            totals: pm.totals.clone(),
            note: pm.note.clone(),
        }
    }

    pub fn tab_name(&self) -> &'static str {
        if self.tab == 0 {
            "Instruments"
        } else {
            "Effects"
        }
    }

    pub fn view_name(&self) -> &'static str {
        VIEW_NAMES[self.view.min(VIEW_NAMES.len() - 1)]
    }

    pub fn selected_row(&self) -> Option<&PmRow> {
        let k = self.selected.as_ref()?;
        self.rows.iter().find(|r| &r.key == k)
    }

    /// The scan line: percentage while it runs, else what the last scan said.
    pub fn scan_text(&self) -> String {
        if self.scan.running {
            format!(
                "Scanning... {}%  {}",
                (self.scan.progress.clamp(0.0, 1.0) * 100.0) as u32,
                self.scan.status
            )
        } else if !self.can_scan && !self.scan.status.is_empty() {
            self.scan.status.clone() // a worker was found, but this one cannot be used: why
        } else if !self.can_scan {
            "No plugin can be scanned or loaded: yamaar-plugin-worker was not found next to the program.\nPlugins are not run inside the application, because a crash in one would end it.\nBuild it: cargo build --release -p yamaar-app -p yamaar-plugin-worker, or set YAMAAR_PLUGIN_WORKER.".into()
        } else if self.scan.status.is_empty() {
            "No scan is running.".into()
        } else {
            self.scan.status.clone()
        }
    }

    /// Why the list is empty, in words.
    pub fn empty_text(&self) -> String {
        match self.view {
            1 => "No favorites here yet. Select a plugin and use Add to favorites.".into(),
            2 => "Nothing used yet.".into(),
            _ if !self.search.trim().is_empty() => "Nothing matches the search.".into(),
            _ => format!(
                "No {} found yet. Scan for plugins below.",
                self.tab_name().to_lowercase()
            ),
        }
    }

    pub fn problems_text(&self) -> String {
        let mut s = String::new();
        for p in &self.problems {
            s.push_str(&format!("Problem: {p}\n"));
        }
        for d in &self.duplicates {
            s.push_str(&format!("Duplicate: {d}\n"));
        }
        s.trim_end().to_string()
    }
}

#[cfg(test)]
mod scan_text_tests {
    use super::*;

    #[test]
    fn a_missing_scan_worker_is_said_in_words_with_the_fix() {
        let v = PluginsView::default();
        let t = v.scan_text();
        assert!(t.contains("-p yamaar-plugin-worker"), "{t}");
        // without the worker nothing can be loaded either, and the user is told why and what to do
        assert!(t.contains("loaded"), "{t}");
        assert!(t.contains("not run inside the application"), "{t}");
        assert!(t.contains("YAMAAR_PLUGIN_WORKER"), "{t}");
        let v = PluginsView {
            can_scan: true,
            ..Default::default()
        };
        assert_eq!(v.scan_text(), "No scan is running.");
    }
}
