//! The Browser's folder tree, for every category that has real folders:
//! - search reads inside folders that are still collapsed (up to a depth limit and a row budget), and says so when the
//!   budget stops it;
//! - a category filter keeps the folders, so the tree can still be opened while a category is chosen;
//! - Instruments and Effects group their plug-ins by vendor, with the built-ins in their own group, and a group is a
//!   folder that is never a favourite;
//! - Samples is a tree of the configured sample folders, read on demand from the real file system.
//!
//! Layer: the tree logic is tested through `BrowserState::rebuild` with an in-memory `BrowserSource`, and the Samples
//! folder reading through the real `FsSource` on a temporary folder tree. No window is opened.
use std::cell::Cell;
use std::collections::HashMap;

use yamaar_app::browser_source::FsSource;
use yamaar_gfx::Rect;
use yamaar_ui::browser::{
    branch_end, tree_links, BrowserItem, BrowserLayout, BrowserSource, BrowserState, Composite,
    Listing, StaticSource, SEARCH_ROW_BUDGET,
};
use yamaar_ui::sidebar::{SECTION_EFFECTS, SECTION_FILES, SECTION_INSTRUMENTS, SECTION_SAMPLES};

/// An in-memory folder tree served as the Files / Samples lists: `top` is the root, `dirs` maps a folder key to its
/// children.
#[derive(Default)]
struct Tree {
    top: Vec<BrowserItem>,
    dirs: HashMap<String, Vec<BrowserItem>>,
}

impl BrowserSource for Tree {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing> {
        if section != SECTION_FILES && section != SECTION_SAMPLES {
            return None;
        }
        let items = match folder {
            None => self.top.clone(),
            Some(f) => self.dirs.get(f).cloned().unwrap_or_default(),
        };
        Some(Listing {
            items,
            hint: String::new(),
        })
    }
    fn all_categories(&self, _section: usize) -> Vec<String> {
        let mut cats: Vec<String> = self
            .top
            .iter()
            .chain(self.dirs.values().flatten())
            .filter(|i| i.kind == "sample")
            .map(yamaar_ui::browser::category_of)
            .filter(|c| !c.is_empty())
            .collect();
        cats.sort_by_key(|c| c.to_lowercase());
        cats.dedup();
        cats
    }
}

/// Counts the reads a rebuild makes, to prove a keystroke does not read the folders again.
struct Counting<'a> {
    inner: &'a Tree,
    calls: Cell<usize>,
}

impl BrowserSource for Counting<'_> {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing> {
        self.calls.set(self.calls.get() + 1);
        self.inner.list(section, folder)
    }
    fn all_categories(&self, section: usize) -> Vec<String> {
        self.inner.all_categories(section)
    }
}

fn folder(name: &str, key: &str) -> BrowserItem {
    BrowserItem::new("folder", name, "Folder", key)
}

fn sample(name: &str, key: &str) -> BrowserItem {
    BrowserItem::new("sample", name, "WAV  1 KB", key)
}

/// `Drums/` holds `Kicks/` (with `deep kick.wav`) and `snare.wav`; the root also holds `Loose.wav`.
fn drums_tree() -> Tree {
    let mut t = Tree {
        top: vec![
            folder("Drums", "/s/Drums"),
            sample("Loose.wav", "/s/Loose.wav"),
        ],
        ..Default::default()
    };
    t.dirs.insert(
        "/s/Drums".into(),
        vec![
            folder("Kicks", "/s/Drums/Kicks"),
            sample("snare.wav", "/s/Drums/snare.wav"),
        ],
    );
    t.dirs.insert(
        "/s/Drums/Kicks".into(),
        vec![sample("deep kick.wav", "/s/Drums/Kicks/deep kick.wav")],
    );
    t
}

fn source_for(
    host: Option<&dyn BrowserSource>,
    plugins: Vec<(BrowserItem, bool, String)>,
) -> Composite<'_> {
    Composite {
        host,
        fallback: StaticSource {
            project_name: "Test".into(),
            track_count: 1,
            plugins,
            unassigned: Vec::new(),
        },
    }
}

fn rebuild(
    st: &mut BrowserState,
    host: Option<&dyn BrowserSource>,
    plugins: Vec<(BrowserItem, bool, String)>,
) {
    let src = source_for(host, plugins);
    st.rebuild(&src);
}

fn names(st: &BrowserState) -> Vec<(String, u8)> {
    st.rows.iter().map(|r| (r.name.clone(), r.depth)).collect()
}

fn fresh(section: usize) -> BrowserState {
    BrowserState {
        open: Some(section),
        ..Default::default()
    }
}

#[test]
fn a_collapsed_folder_hides_its_contents_when_not_searching() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_FILES);
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        names(&st),
        vec![("Drums".to_string(), 0), ("Loose.wav".to_string(), 0)],
        "without a search, folders show their contents only when opened"
    );
}

#[test]
fn a_search_finds_a_file_inside_collapsed_nested_folders_with_its_folder_path() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_FILES);
    st.search = "kick".into();
    rebuild(&mut st, Some(&tree), vec![]);
    let found = names(&st);
    let kick = st
        .rows
        .iter()
        .find(|r| r.name == "deep kick.wav")
        .expect("a match inside Drums/Kicks is found without opening either folder");
    assert_eq!(
        kick.context, "Drums / Kicks",
        "the result names the folders it sits in"
    );
    assert_eq!(
        kick.depth, 0,
        "results form one flat list, so each row sits at the top with its path"
    );
    let folder = st
        .rows
        .iter()
        .find(|r| r.name == "Kicks")
        .expect("the matching folder stays in the result");
    assert_eq!(folder.context, "Drums");
    assert!(
        !found
            .iter()
            .any(|(n, _)| n == "snare.wav" || n == "Loose.wav"),
        "files that do not match are not listed: {found:?}"
    );
    st.search.clear();
    rebuild(&mut st, Some(&tree), vec![]);
    assert!(
        st.rows.iter().all(|r| r.context.is_empty()),
        "without a search, rows carry no path context"
    );
}

#[test]
fn a_search_that_reads_more_than_the_budget_says_so() {
    let mut tree = Tree {
        top: vec![folder("Big", "/big")],
        ..Default::default()
    };
    tree.dirs.insert(
        "/big".into(),
        (0..SEARCH_ROW_BUDGET + 500)
            .map(|i| {
                sample(
                    &format!("take {i:05}.wav"),
                    &format!("/big/take {i:05}.wav"),
                )
            })
            .collect(),
    );
    let mut st = fresh(SECTION_FILES);
    st.search = "take".into();
    rebuild(&mut st, Some(&tree), vec![]);
    assert!(
        st.hint
            .contains(&format!("first {SEARCH_ROW_BUDGET} items")),
        "a search that stopped at the budget tells the user, got: {:?}",
        st.hint
    );
    assert!(
        st.rows.len() <= SEARCH_ROW_BUDGET,
        "the results never exceed the rows read: {}",
        st.rows.len()
    );
}

#[test]
fn a_category_filter_keeps_the_folders_so_the_tree_stays_navigable() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_SAMPLES);
    st.open_folders = vec!["/s/Drums".into(), "/s/Drums/Kicks".into()];
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        st.categories,
        vec!["Drums".to_string(), "Kicks".to_string(), "s".to_string()],
        "the categories are the folders the samples sit in, sorted case-insensitively"
    );
    st.category = Some("Kicks".into());
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        names(&st),
        vec![
            ("Drums".to_string(), 0),
            ("Kicks".to_string(), 1),
            ("deep kick.wav".to_string(), 2),
        ],
        "only the samples of the chosen category are kept; their folders stay in place"
    );
}

#[test]
fn an_open_folder_keeps_its_state_across_a_rebuild() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_FILES);
    st.open_folders = vec!["/s/Drums".into()];
    rebuild(&mut st, Some(&tree), vec![]);
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        names(&st),
        vec![
            ("Drums".to_string(), 0),
            ("Kicks".to_string(), 1),
            ("snare.wav".to_string(), 1),
            ("Loose.wav".to_string(), 0),
        ],
        "an expanded folder is still expanded after a rebuild"
    );
}

fn vendor_plugins() -> Vec<(BrowserItem, bool, String)> {
    vec![
        (
            BrowserItem::new(
                "plugin",
                "Alpha Synth",
                "VendorA  -  Instrument  -  VST3",
                "k1",
            ),
            true,
            "VendorA".into(),
        ),
        (
            BrowserItem::new(
                "plugin",
                "Beta Synth",
                "VendorB  -  Instrument  -  VST3",
                "k2",
            ),
            true,
            "VendorB".into(),
        ),
        (
            BrowserItem::new("plugin", "Gamma Verb", "VendorA  -  Reverb  -  VST3", "k3"),
            false,
            "VendorA".into(),
        ),
        (
            BrowserItem::new("plugin", "Loose Plug", "  -  Effect  -  VST3", "k4"),
            false,
            String::new(),
        ),
    ]
}

#[test]
fn instruments_group_plugins_by_vendor_with_the_built_ins_in_their_own_group() {
    let mut st = fresh(SECTION_INSTRUMENTS);
    rebuild(&mut st, None, vendor_plugins());
    assert_eq!(
        names(&st),
        vec![
            ("Built-in".to_string(), 0),
            ("VendorA".to_string(), 0),
            ("VendorB".to_string(), 0),
        ],
        "Instruments shows one group per vendor, not a flat list of plug-ins"
    );
    assert!(st.rows.iter().all(|r| r.kind == "group"));
}

#[test]
fn opening_a_vendor_group_lists_only_its_instruments() {
    let mut st = fresh(SECTION_INSTRUMENTS);
    st.open_folders = vec!["group:2:vendor:VendorA".into()];
    rebuild(&mut st, None, vendor_plugins());
    let rows = names(&st);
    assert!(
        rows.contains(&("Alpha Synth".to_string(), 1)),
        "VendorA's instrument is inside the group: {rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|(n, _)| n == "Gamma Verb" || n == "Beta Synth"),
        "an effect, or another vendor's instrument, is not listed under VendorA: {rows:?}"
    );
}

#[test]
fn opening_the_built_in_group_lists_the_built_in_instruments() {
    let mut st = fresh(SECTION_INSTRUMENTS);
    st.open_folders = vec!["group:2:builtin".into()];
    rebuild(&mut st, None, vendor_plugins());
    assert!(
        names(&st).contains(&("Nebula Synth".to_string(), 1)),
        "the built-in instrument is inside the Built-in group"
    );
}

#[test]
fn effects_group_their_plugins_by_vendor_and_keep_unknown_vendors_apart() {
    let mut st = fresh(SECTION_EFFECTS);
    rebuild(&mut st, None, vendor_plugins());
    let top = names(&st);
    assert_eq!(
        top,
        vec![
            ("Built-in".to_string(), 0),
            ("VendorA".to_string(), 0),
            ("Unknown vendor".to_string(), 0),
        ],
        "a plug-in with no vendor goes into an 'Unknown vendor' group"
    );
    st.open_folders = vec!["group:3:vendor:".into(), "group:3:vendor:VendorA".into()];
    rebuild(&mut st, None, vendor_plugins());
    let rows = names(&st);
    assert!(rows.contains(&("Loose Plug".to_string(), 1)), "{rows:?}");
    assert!(rows.contains(&("Gamma Verb".to_string(), 1)), "{rows:?}");
    assert!(!rows.iter().any(|(n, _)| n == "Alpha Synth"), "{rows:?}");
}

/// The effect was called "Yam Aar Tune" before. Who still types the old spelling finds it, in capitals or not and before the
/// word is complete; its shown name and its key are those of today.
#[test]
fn the_old_spelling_yam_aar_still_finds_yamaar_tune() {
    for query in [
        "Yam Aar",
        "yam aar",
        "YAM AAR",
        "  Yam   Aar  ",
        "Yam Aar Tune",
        "yam aar tu",
        "Yam",
        "Aar Tune",
        "YamAar",
        "YamAar Tune",
        "tune",
    ] {
        let mut st = fresh(SECTION_EFFECTS);
        st.search = query.into();
        rebuild(&mut st, None, vec![]);
        let found: Vec<_> = st.rows.iter().filter(|r| r.key == "builtin:6").collect();
        assert_eq!(found.len(), 1, "{query:?} finds it once: {:?}", names(&st));
        assert_eq!(found[0].name, "YamAar Tune", "{query:?}");
        assert!(
            !query.to_lowercase().contains("tu") || st.rows.iter().all(|r| r.key == "builtin:6"),
            "{query:?} finds nothing else: {:?}",
            names(&st)
        );
    }
    let mut st = fresh(SECTION_EFFECTS);
    st.search = "Yam Aar Reverb".into();
    rebuild(&mut st, None, vec![]);
    assert!(st.rows.iter().all(|r| r.key != "builtin:6"));
}

#[test]
fn a_vendor_group_is_a_folder_but_never_a_favourite() {
    let group = BrowserItem::new("group", "VendorA", "1 plug-in", "group:2:vendor:VendorA");
    assert!(group.is_folder(), "a group opens in place like a folder");
    assert!(
        !group.favoritable(),
        "a group's key is not a path, so it must never be stored as a favourite"
    );
}

#[test]
fn samples_is_a_tree_of_the_sample_folders_read_from_the_disk() {
    let base = std::env::temp_dir().join(format!("yamaar-browser-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("MySamples");
    std::fs::create_dir_all(root.join("Drums/Kicks")).unwrap();
    std::fs::write(root.join("Drums/Kicks/deep kick.wav"), b"RIFF").unwrap();
    std::fs::write(root.join("Drums/snare.wav"), b"RIFF").unwrap();
    std::fs::write(root.join("top.wav"), b"RIFF").unwrap();

    let src = FsSource::without_prefs(base.clone());
    src.add_folder(root.to_str().unwrap(), false)
        .expect("the sample folder is accepted");
    let host: &dyn BrowserSource = &src;

    let mut st = fresh(SECTION_SAMPLES);
    rebuild(&mut st, Some(host), vec![]);
    assert_eq!(
        names(&st),
        vec![("MySamples".to_string(), 0)],
        "the Samples tree starts at the sample folder, not a flat list of every file"
    );
    assert_eq!(
        st.rows[0].kind, "folder",
        "the sample folder opens in place"
    );

    st.open_folders = vec![root.to_string_lossy().to_string()];
    rebuild(&mut st, Some(host), vec![]);
    assert_eq!(
        names(&st),
        vec![
            ("MySamples".to_string(), 0),
            ("Drums".to_string(), 1),
            ("top.wav".to_string(), 1),
        ],
        "opening it shows its sub-folders and audio, read from disk"
    );

    st.open_folders.clear();
    st.search = "deep".into();
    rebuild(&mut st, Some(host), vec![]);
    let hit = st
        .rows
        .iter()
        .find(|r| r.name == "deep kick.wav")
        .expect("a search finds a sample three folders down without anything being opened");
    assert_eq!(hit.kind, "sample");
    assert_eq!(
        hit.context,
        format!("{} / Drums / Kicks", "MySamples"),
        "its path names the sample folder and the folders below it"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sorting_keeps_each_folders_children_under_it_at_every_depth() {
    let mut t = Tree {
        top: vec![folder("Zeta", "/s/Zeta"), sample("mid.wav", "/s/mid.wav")],
        ..Default::default()
    };
    t.dirs.insert(
        "/s/Zeta".into(),
        vec![
            sample("b.wav", "/s/Zeta/b.wav"),
            sample("a.wav", "/s/Zeta/a.wav"),
        ],
    );

    let mut st = fresh(SECTION_SAMPLES); // sorting applies in the sections with filters
    st.open_folders.push("/s/Zeta".into());

    st.sort = 1; // A-Z
    rebuild(&mut st, Some(&t), Vec::new());
    assert_eq!(
        names(&st),
        vec![
            ("mid.wav".to_string(), 0),
            ("Zeta".to_string(), 0),
            ("a.wav".to_string(), 1),
            ("b.wav".to_string(), 1),
        ],
        "A-Z orders the top level, and the children stay under Zeta"
    );

    st.sort = 2; // Z-A
    rebuild(&mut st, Some(&t), Vec::new());
    assert_eq!(
        names(&st),
        vec![
            ("Zeta".to_string(), 0),
            ("b.wav".to_string(), 1),
            ("a.wav".to_string(), 1),
            ("mid.wav".to_string(), 0),
        ],
        "Z-A orders the children of Zeta too, and they stay under it"
    );
}

#[test]
fn a_keystroke_filters_the_search_index_without_reading_the_folders_again() {
    let tree = drums_tree();
    let counted = Counting {
        inner: &tree,
        calls: Cell::new(0),
    };
    let mut st = fresh(SECTION_FILES);
    st.search = "kick".into();
    rebuild(&mut st, Some(&counted), vec![]);
    assert!(
        counted.calls.get() > 0,
        "the first search of a session reads the folders"
    );
    counted.calls.set(0);
    st.search = "kick deep".into();
    rebuild(&mut st, Some(&counted), vec![]);
    st.search = "deep kic".into();
    rebuild(&mut st, Some(&counted), vec![]);
    assert_eq!(
        counted.calls.get(),
        0,
        "later keystrokes of the same search are answered from memory"
    );
    assert!(st.rows.iter().any(|r| r.name == "deep kick.wav"));
    st.search.clear();
    rebuild(&mut st, Some(&counted), vec![]);
    assert!(
        st.search_index.is_none(),
        "the index is dropped when the search is emptied"
    );
}

#[test]
fn a_large_library_is_read_once_per_search_and_the_limit_is_said_out_loud() {
    let mut tree = Tree {
        top: vec![folder("Big", "/big")],
        ..Default::default()
    };
    let total = SEARCH_ROW_BUDGET + 500;
    tree.dirs.insert(
        "/big".into(),
        (0..total)
            .map(|i| {
                sample(
                    &format!("take {i:05}.wav"),
                    &format!("/big/take {i:05}.wav"),
                )
            })
            .collect(),
    );
    let counted = Counting {
        inner: &tree,
        calls: Cell::new(0),
    };
    let mut st = fresh(SECTION_FILES);
    st.search = "take".into();
    let started = std::time::Instant::now();
    rebuild(&mut st, Some(&counted), vec![]);
    let first = started.elapsed();
    // the index holds the budget: the Big folder is one of its rows, so the matches are one fewer
    assert_eq!(
        st.rows.len(),
        SEARCH_ROW_BUDGET - 1,
        "every indexed sample matches, and the folder row does not"
    );
    assert!(
        st.hint
            .contains(&format!("first {SEARCH_ROW_BUDGET} items")),
        "a truncated search says which part it covered: {:?}",
        st.hint
    );
    counted.calls.set(0);
    let started = std::time::Instant::now();
    st.search = "take 00042".into();
    rebuild(&mut st, Some(&counted), vec![]);
    let keystroke = started.elapsed();
    assert_eq!(
        counted.calls.get(),
        0,
        "a keystroke over the large library reads nothing"
    );
    assert_eq!(
        names(&st),
        vec![("take 00042.wav".to_string(), 0)],
        "a narrower search still finds the one file inside the index"
    );
    eprintln!(
        "large library ({total} rows): first search {first:?}, keystroke after it {keystroke:?}"
    );
}

#[test]
fn a_selected_category_survives_collapsing_the_folders_that_show_it() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_SAMPLES);
    st.open_folders = vec!["/s/Drums".into(), "/s/Drums/Kicks".into()];
    rebuild(&mut st, Some(&tree), vec![]);
    st.category = Some("Kicks".into());
    rebuild(&mut st, Some(&tree), vec![]);
    st.open_folders = vec!["/s/Drums".into()];
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        st.category.as_deref(),
        Some("Kicks"),
        "collapsing Kicks keeps the chosen category"
    );
    assert!(st.categories.contains(&"Kicks".to_string()));
    st.open_folders.clear();
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        st.category.as_deref(),
        Some("Kicks"),
        "collapsing everything keeps it too"
    );
    assert_eq!(
        st.categories,
        vec!["Drums".to_string(), "Kicks".to_string(), "s".to_string()],
        "the category menu lists the whole section, not the rows that are open"
    );
}

#[test]
fn effects_list_every_category_while_their_groups_are_still_collapsed() {
    let mut st = fresh(SECTION_EFFECTS);
    rebuild(&mut st, None, vendor_plugins());
    assert!(
        st.rows.iter().all(|r| r.kind == "group"),
        "the groups are closed by default: {:?}",
        names(&st)
    );
    for cat in ["Dynamics", "EQ", "Reverb", "Effect"] {
        assert!(
            st.categories.contains(&cat.to_string()),
            "the category {cat} is offered before any group opens: {:?}",
            st.categories
        );
    }
    st.category = Some("Reverb".into());
    rebuild(&mut st, None, vendor_plugins());
    assert_eq!(
        st.category.as_deref(),
        Some("Reverb"),
        "the chosen category holds"
    );
}

#[test]
fn the_built_in_synth_is_an_instrument_in_the_category_menu() {
    let mut st = fresh(SECTION_INSTRUMENTS);
    rebuild(&mut st, None, vendor_plugins());
    assert!(
        st.categories.contains(&"Instrument".to_string()),
        "Nebula Synth is listed under Instrument, not the sentence in its detail: {:?}",
        st.categories
    );
    assert!(
        !st.categories.iter().any(|c| c.contains("every MIDI track")),
        "{:?}",
        st.categories
    );
}

#[test]
fn the_selected_row_stays_selected_when_rows_above_it_open_or_close() {
    let tree = drums_tree();
    let mut st = fresh(SECTION_FILES);
    st.open_folders = vec!["/s/Drums".into()];
    rebuild(&mut st, Some(&tree), vec![]);
    let at = st
        .rows
        .iter()
        .position(|r| r.name == "snare.wav")
        .expect("snare.wav is listed");
    st.selected = Some(at);
    st.open_folders.push("/s/Drums/Kicks".into());
    rebuild(&mut st, Some(&tree), vec![]);
    let selected = st.selected.map(|i| st.rows[i].name.clone());
    assert_eq!(
        selected.as_deref(),
        Some("snare.wav"),
        "the selection follows the row, although its number moved"
    );
    st.open_folders.clear();
    rebuild(&mut st, Some(&tree), vec![]);
    assert_eq!(
        st.selected, None,
        "a row that drops out of the list is no longer selected"
    );
}

#[test]
fn the_search_notice_sits_under_the_list_never_over_a_row() {
    let area = Rect::new(0.0, 52.0, 320.0, 824.0);
    for open in [SECTION_FILES, SECTION_SAMPLES, SECTION_EFFECTS] {
        let lay = BrowserLayout::new(area, Some(open));
        let list = lay.list.expect("an open category has a list");
        assert!(
            lay.hint.y >= list.bottom(),
            "the notice in section {open} starts at {} but the list ends at {}",
            lay.hint.y,
            list.bottom()
        );
    }
}

#[test]
fn a_sample_folder_that_is_gone_is_an_unavailable_row_not_a_file() {
    let base =
        std::env::temp_dir().join(format!("yamaar-browser-tree-gone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let gone = base.join("Vanished");
    let plain = base.join("Plain");
    std::fs::create_dir_all(&gone).unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("hit.wav"), b"RIFF").unwrap();
    let src = FsSource::without_prefs(base.clone());
    src.add_folder(gone.to_str().unwrap(), false)
        .expect("accepted while it exists");
    src.add_folder(plain.to_str().unwrap(), false)
        .expect("accepted");
    std::fs::remove_dir_all(&gone).unwrap();

    let items = src
        .list(SECTION_SAMPLES, None)
        .expect("the Samples list")
        .items;
    let row = items
        .iter()
        .find(|i| i.name == "Vanished")
        .expect("the missing folder stays listed, so it can be removed in Browser Settings");
    assert_eq!(row.kind, "missing", "it is an unavailable row, not a file");
    assert!(row.detail.starts_with("Missing folder"), "{}", row.detail);
    assert!(!row.is_folder(), "it does not open");
    assert!(
        row.drag_description().is_none(),
        "it cannot be dragged anywhere"
    );
    assert!(!row.favoritable(), "it cannot be starred");

    let host: &dyn BrowserSource = &src;
    let mut st = fresh(SECTION_SAMPLES);
    rebuild(&mut st, Some(host), vec![]);
    let shown = st
        .rows
        .iter()
        .find(|r| r.name == "Vanished")
        .expect("shown in the tree");
    assert_eq!(shown.kind, "missing");
    assert!(st
        .rows
        .iter()
        .any(|r| r.name == "Plain" && r.kind == "folder"));

    // a root that now holds a file instead of a folder is unavailable too, and says so
    std::fs::write(&gone, b"not a folder").unwrap();
    let items = src
        .list(SECTION_SAMPLES, None)
        .expect("the Samples list")
        .items;
    let row = items
        .iter()
        .find(|i| i.name == "Vanished")
        .expect("still listed");
    assert_eq!(row.kind, "missing");
    assert!(row.detail.starts_with("Not a folder"), "{}", row.detail);

    let _ = std::fs::remove_dir_all(&base);
}

fn tree_row(kind: &str, name: &str, depth: usize) -> BrowserItem {
    let mut it = BrowserItem::new(kind, name, "", name);
    it.depth = depth as u8;
    it
}

#[test]
fn connectors_join_each_open_folder_to_its_direct_children_at_every_level() {
    // lib (folder) > Drums (folder) > Kick.wav, Snare.wav ; Fx (folder) > Verb.wav ; Loose.wav
    let rows = vec![
        tree_row("folder", "lib", 0),
        tree_row("folder", "Drums", 1),
        tree_row("sample", "Kick.wav", 2),
        tree_row("sample", "Snare.wav", 2),
        tree_row("folder", "Fx", 1),
        tree_row("sample", "Verb.wav", 2),
        tree_row("sample", "Loose.wav", 1),
    ];
    let links = tree_links(&rows);
    let pairs: Vec<(usize, Vec<usize>)> = links
        .iter()
        .map(|l| (l.parent, l.children.clone()))
        .collect();
    assert_eq!(
        pairs,
        vec![(0, vec![1, 4, 6]), (1, vec![2, 3]), (4, vec![5])],
        "each folder links only to its direct children, in list order"
    );
}

#[test]
fn a_collapsed_folder_and_a_header_draw_no_connectors() {
    let rows = vec![
        tree_row("folder", "Closed", 0),
        tree_row("header", "Next", 0),
        tree_row("folder", "Open", 0),
        tree_row("sample", "a.wav", 1),
    ];
    let links = tree_links(&rows);
    assert_eq!(links.len(), 1, "only the open folder has children");
    assert_eq!((links[0].parent, links[0].children.clone()), (2, vec![3]));
}

#[test]
fn a_child_never_links_to_a_folder_that_is_not_its_parent_depth() {
    // a depth jump with no intermediate folder has no parent to attach to
    let rows = vec![
        tree_row("folder", "top", 0),
        tree_row("sample", "deep.wav", 2),
    ];
    assert!(tree_links(&rows).is_empty());
}

#[test]
fn a_sibling_block_ends_the_previous_subtree() {
    let rows = vec![
        tree_row("folder", "A", 0),
        tree_row("folder", "A1", 1),
        tree_row("sample", "x.wav", 2),
        tree_row("sample", "B.wav", 0),
        tree_row("folder", "C", 0),
        tree_row("sample", "y.wav", 1),
    ];
    let pairs: Vec<(usize, Vec<usize>)> = tree_links(&rows)
        .iter()
        .map(|l| (l.parent, l.children.clone()))
        .collect();
    assert_eq!(pairs, vec![(0, vec![1]), (1, vec![2]), (4, vec![5])]);
}

#[test]
fn a_folder_branch_stops_short_of_its_disclosure_triangle() {
    let tri_x = 42.0;
    let end = branch_end(tri_x, tri_x + 10.0, true);
    assert!(
        end < tri_x - yamaar_ui::browser::DISCLOSURE_HALF,
        "the branch must not cross the triangle"
    );
    assert!(
        end > tri_x - 14.0,
        "the branch still reaches the triangle's side"
    );
}

#[test]
fn a_file_branch_runs_to_its_icon() {
    let tri_x = 42.0;
    assert_eq!(branch_end(tri_x, tri_x + 10.0, false), tri_x + 7.0);
}
