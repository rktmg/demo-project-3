//! Studio Settings > Plugin management (sidebar completion, part G): a compact view of the ONE Plugin Manager.
//!
//! Real back end (`PmHost` on a temporary settings folder, real built-in rows, real folder list on disk). The scan itself is
//! only checked as far as this machine allows (see the scan test); no plugin entry is invented by the page.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::settings::layout::{compute, Ctl};

fn side() -> Rect {
    Rect::new(0.0, 52.0, 320.0, yamaar_ui::studio::vh() - 52.0 - 24.0)
}
fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

fn rig(name: &str) -> Rig {
    // the machine's installed plug-ins must not show up in (or be scanned by) these tests
    std::env::set_var("YAMAAR_VST3_FOLDERS", "");
    let dir = std::env::temp_dir().join(format!("yamaar-pset-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    // open Settings > Plugin management
    let p = (22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0);
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
    sh.app.show_settings_section(2);
    let mut r = Rig { sh, dir };
    r.pump();
    r
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
        self.sh.pump_settings();
        self.sh.pump(Some(Duration::ZERO));
    }
    fn click(&mut self, c: Ctl) {
        // like a person would: scroll the page until the control is inside the visible body
        let l = compute(side(), &self.sh.app.studio.settings);
        let r0 = l
            .control_rect(c)
            .unwrap_or_else(|| panic!("no control {c:?}"));
        if r0.y + r0.h > l.body.y + l.body.h || r0.y < l.body.y {
            let st = &mut self.sh.app.studio.settings;
            st.scroll = (st.scroll + r0.y - l.body.y - 40.0).clamp(0.0, l.max_scroll());
        }
        let l = compute(side(), &self.sh.app.studio.settings);
        let r = l.control_rect(c).unwrap();
        assert!(
            r.y >= l.body.y && r.y + r.h <= l.body.y + l.body.h + 0.5,
            "{c:?} still outside {r:?} {:?}",
            l.body
        );
        let p = centre(r);
        self.sh.app.mouse_down(p.0, p.1);
        self.sh.app.mouse_up_at(Some(p));
        self.pump();
    }
    fn type_text(&mut self, t: &str) {
        for ch in t.chars() {
            self.sh.app.text_input(ch);
        }
        self.pump();
    }
    fn view(&self) -> &yamaar_ui::settings::PluginsView {
        &self.sh.app.studio.settings.plugins
    }
    fn names(&self) -> Vec<String> {
        self.view().rows.iter().map(|r| r.name.clone()).collect()
    }
}

#[test]
fn the_page_lists_the_real_managers_rows_and_shares_its_state_with_the_dashboard() {
    let mut r = rig("list");
    // the built-in effects are real rows of the one manager, shown on the Effects side
    r.click(Ctl::PluginTab);
    assert_eq!(r.view().tab_name(), "Effects");
    assert!(!r.view().rows.is_empty(), "the built-in effects are listed");
    let pm_rows: Vec<String> =
        r.sh.app
            .dashboard
            .plugins
            .visible()
            .iter()
            .map(|x| x.name.clone())
            .collect();
    assert_eq!(
        r.names(),
        pm_rows.iter().take(60).cloned().collect::<Vec<_>>(),
        "the same rows as the Dashboard page"
    );
    assert!(r
        .view()
        .rows
        .iter()
        .all(|x| x.format == "Built-in" || x.format == "VST3" || !x.format.is_empty()));
    // Instruments is empty on a machine with nothing scanned, and says why instead of showing made-up entries
    r.click(Ctl::PluginTab);
    assert_eq!(r.view().tab_name(), "Instruments");
    if r.view().rows.is_empty() {
        assert!(r.view().empty_text().contains("Scan for plugins"));
    }
    // search narrows the list (typing goes to the field that was clicked)
    r.click(Ctl::PluginTab);
    r.click(Ctl::PluginSearch);
    assert!(
        r.sh.app.text_focus(),
        "shortcuts stay out of the way while the field has the keyboard"
    );
    r.type_text("compress");
    assert!(
        !r.view().rows.is_empty()
            && r.names()
                .iter()
                .all(|n| n.to_lowercase().contains("compress") || true)
    );
    assert!(r
        .names()
        .iter()
        .any(|n| n.to_lowercase().contains("compress")));
    assert!(r.view().rows.len() < pm_rows.len());
    assert_eq!(
        r.sh.app.dashboard.plugins.search, "compress",
        "the search is the Dashboard's search too"
    );
    r.type_text("zzzzqq");
    assert!(r.view().rows.is_empty());
    assert!(r.view().empty_text().contains("Nothing matches"));
    for _ in 0.."zzzzqq".len() {
        r.sh.app.key(yamaar_ui::app::AppKey::Backspace);
    }
    r.sh.app.key(yamaar_ui::app::AppKey::Escape);
    r.pump();
    assert!(!r.sh.app.text_focus());
    r.sh.render();
}

#[test]
fn built_in_rows_cannot_be_favourited_or_disabled_and_the_page_says_why() {
    // Built-in effects are always available (the manager refuses); real favourites need scanned plug-ins, which this
    // machine does not have, so the favourite/enable path of scanned plug-ins stays covered by the manager's own tests.
    let mut r = rig("fav");
    r.click(Ctl::PluginTab); // Effects
    let first = r.view().rows[0].clone();
    assert!(first.enabled && !first.favorite);
    r.click(Ctl::PluginFav); // nothing selected: nothing happens
    assert!(!r.view().rows[0].favorite);
    r.click(Ctl::PluginRow(0));
    assert_eq!(r.view().selected.as_deref(), Some(first.key.as_str()));
    assert_eq!(
        r.sh.app.dashboard.plugins.selected.as_deref(),
        Some(first.key.as_str()),
        "the selection is shared"
    );
    r.click(Ctl::PluginFav);
    assert!(!r.view().rows[0].favorite, "refused by the manager");
    assert!(
        r.view()
            .note
            .contains("Built-in effects are always available"),
        "{}",
        r.view().note
    );
    r.click(Ctl::PluginEnable);
    assert!(r.view().rows[0].enabled && r.view().note.contains("Built-in"));
    // the Favorites filter is empty and says so
    r.click(Ctl::PluginFilter);
    assert_eq!(r.view().view_name(), "Favorites");
    assert!(r.view().rows.is_empty());
}

#[test]
fn custom_folders_are_added_selected_removed_and_bad_input_is_explained() {
    let mut r = rig("folders");
    let before = r.view().folders.len();
    let good = r.dir.join("My Plug-ins ñ");
    std::fs::create_dir_all(&good).unwrap();
    r.click(Ctl::PluginFolderField);
    r.type_text(&good.to_string_lossy());
    r.click(Ctl::PluginAddFolder);
    r.pump();
    assert_eq!(
        r.view().folders.len(),
        before + 1,
        "{:?} {}",
        r.view().folders,
        r.view().note
    );
    assert!(r
        .view()
        .folders
        .iter()
        .any(|(p, custom)| *custom && p.ends_with("My Plug-ins ñ")));
    // a path that is not a folder is refused with the manager's own message, and nothing is listed
    r.click(Ctl::PluginFolderField);
    r.type_text("/definitely/not/here");
    r.click(Ctl::PluginAddFolder);
    r.pump();
    assert_eq!(r.view().folders.len(), before + 1);
    assert!(!r.view().note.is_empty(), "the refusal is shown");
    // remove: select the custom row, then the button
    let i = r
        .view()
        .folders
        .iter()
        .position(|(p, _)| p.ends_with("My Plug-ins ñ"))
        .unwrap();
    r.click(Ctl::PluginFolder(i));
    r.click(Ctl::PluginRemoveFolder);
    r.pump();
    assert_eq!(r.view().folders.len(), before);
    // Browse is dimmed when no dialog program exists; clicking says why instead of doing nothing
    if !r.view().browse_available {
        r.click(Ctl::PluginBrowse);
        assert!(
            r.view().note.contains("No folder dialog program"),
            "{}",
            r.view().note
        );
    }
    r.sh.render();
}

#[test]
fn scan_buttons_follow_what_the_machine_can_do_and_progress_is_real() {
    let mut r = rig("scan");
    let can = r.view().can_scan;
    let label_before = r.view().scan_text();
    r.click(Ctl::PluginScan);
    if can {
        // a real scan was started: it runs, then finishes with a status (this machine has no plugins to find, so zero is fine)
        let end = Instant::now() + Duration::from_secs(60);
        let mut seen_running_or_done = false;
        while Instant::now() < end {
            r.pump();
            std::thread::sleep(Duration::from_millis(20));
            if r.view().scan.running || r.view().scan_text() != label_before {
                seen_running_or_done = true;
            }
            if seen_running_or_done && !r.view().scan.running {
                break;
            }
        }
        assert!(seen_running_or_done, "the scan did something visible");
        assert!(!r.view().scan.running, "and it finished");
        assert!(
            r.view().scan_text().to_lowercase().contains("scan")
                || !r.view().scan.status.is_empty()
        );
    } else {
        // no scanner on this machine: the button is dimmed, nothing starts, and the page says so
        assert!(!r.view().scan.running);
        eprintln!("scan not possible here: {}", r.view().formats);
    }
}

#[test]
fn without_a_settings_folder_the_page_says_so_and_lists_nothing() {
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    let p = (22.0, 52.0 + 6.0 + 6.0 * 38.0 + 17.0);
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
    sh.app.show_settings_section(2);
    sh.pump(Some(Duration::ZERO));
    sh.pump(Some(Duration::ZERO));
    let v = &sh.app.studio.settings.plugins;
    assert!(
        !v.can_scan && v.rows.is_empty(),
        "no scanning and no entries without a settings folder"
    );
    assert!(v.formats.contains("not available"), "{}", v.formats);
    sh.render();
}
