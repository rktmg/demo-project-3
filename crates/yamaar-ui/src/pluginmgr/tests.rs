use super::*;

fn row(key: &str, name: &str, vendor: &str, cat: &str, instrument: bool) -> PmRow {
    PmRow {
        key: key.into(),
        name: name.into(),
        vendor: vendor.into(),
        category: cat.into(),
        format: "VST3".into(),
        status: "ready".into(),
        usable: true,
        instrument,
        favorite: false,
        enabled: true,
    }
}

fn state() -> PmState {
    let mut s = PmState {
        can_scan: true,
        ..Default::default()
    };
    s.set_data(
        vec![
            row("a", "Alpha Synth", "Acme", "Synth", true),
            row("b", "Beta Piano", "Bolt", "Piano", true),
            row("c", "Chorus", "Acme", "Modulation", false),
            row("d", "Delay", "Bolt", "Delay", false),
        ],
        vec!["d".into(), "a".into()],
    );
    s
}

fn names(s: &PmState) -> Vec<String> {
    s.visible().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn tabs_split_instruments_and_effects() {
    let mut s = state();
    assert_eq!(names(&s), ["Alpha Synth", "Beta Piano"]);
    s.tab = 1;
    assert_eq!(names(&s), ["Chorus", "Delay"]);
}

#[test]
fn search_matches_name_vendor_and_category_ignoring_case() {
    let mut s = state();
    s.tab = 1;
    s.search = "ACME".into();
    assert_eq!(names(&s), ["Chorus"]);
    s.search = "modul".into();
    assert_eq!(names(&s), ["Chorus"]);
    s.search = "zzz".into();
    assert!(names(&s).is_empty());
    assert_eq!(s.empty_text(), "Nothing matches the filters.");
}

/// The effect was called "Yam Aar Tune" before: the old name finds it, whole or in part, and so does today's.
#[test]
fn the_old_name_yam_aar_tune_still_finds_yamaar_tune() {
    let mut s = state();
    let tune = row(
        "builtin:tune",
        "YamAar Tune",
        "Yam Aar",
        "Built-in / Pitch correction",
        false,
    );
    s.rows.push(tune.clone());
    s.tab = 1;
    for q in [
        "Yam Aar Tune",
        "yam aar tune",
        "  YAM AAR TUNE ",
        "aar tu",
        "Yam Aar",
        "YamAar",
        "YamAar Tune",
        "Tune",
        "pitch",
    ] {
        s.search = q.into();
        assert_eq!(names(&s), ["YamAar Tune"], "{q:?}");
        assert_eq!(s.visible()[0], &tune, "{q:?}: the row is as it was");
    }
    // the old name belongs to this effect alone, and only where the other filters let it through
    s.search = "Yam Aar Tuner".into();
    assert!(names(&s).is_empty());
    s.search = "Yam Aar Tune".into();
    s.vendor = "Acme".into();
    assert!(names(&s).is_empty());
    s.vendor.clear();
    s.tab = 0;
    assert!(names(&s).is_empty());
}

#[test]
fn filters_cycle_through_the_tab_values_and_back_to_all() {
    let mut s = state();
    let l = layout(&s);
    let (x, y) = (l.vendor.x + 5.0, l.vendor.y + 5.0);
    assert_eq!(s.vendors(), ["Acme", "Bolt"]);
    assert!(s.click(x, y));
    assert_eq!(s.vendor, "Acme");
    assert_eq!(names(&s), ["Alpha Synth"]);
    s.click(x, y);
    assert_eq!(s.vendor, "Bolt");
    s.click(x, y);
    assert_eq!(s.vendor, "", "after the last value comes 'All' again");
    // switching tab resets the tab-specific filters
    s.click(x, y);
    let t = layout(&s).tabs[1];
    s.click(t.x + 5.0, t.y + 5.0);
    assert_eq!((s.tab, s.vendor.as_str()), (1, ""));
}

#[test]
fn favorites_and_recent_views() {
    let mut s = state();
    s.rows[0].favorite = true;
    s.view = 1;
    assert_eq!(names(&s), ["Alpha Synth"]);
    s.view = 2;
    s.tab = 1;
    assert_eq!(names(&s), ["Delay"]);
    s.tab = 0;
    assert_eq!(names(&s), ["Alpha Synth"]);
    // recency order
    s.recent = vec!["b".into(), "a".into()];
    assert_eq!(names(&s), ["Beta Piano", "Alpha Synth"]);
}

#[test]
fn clicking_the_star_queues_a_favorite_action_and_selects_the_row() {
    let mut s = state();
    let l = layout(&s);
    let y = l.table.y + HEAD_H + 2.0 + ROW_H * 1.5;
    assert!(s.click(l.table.x + 18.0, y));
    assert_eq!(s.take_actions(), vec![PmAction::Favorite("b".into(), true)]);
    assert_eq!(s.selected.as_deref(), Some("b"));
    // a click elsewhere in the row only selects
    assert!(s.click(l.table.x + 200.0, l.table.y + HEAD_H + 2.0 + 5.0));
    assert!(s.take_actions().is_empty());
    assert_eq!(s.selected.as_deref(), Some("a"));
}

#[test]
fn buttons_need_a_selection_and_queue_real_actions() {
    let mut s = state();
    let l = layout(&s);
    assert!(
        !s.click(l.fav.x + 3.0, l.fav.y + 3.0),
        "no selection: nothing happens"
    );
    assert!(s.take_actions().is_empty());
    s.selected = Some("a".into());
    s.click(l.fav.x + 3.0, l.fav.y + 3.0);
    s.click(l.enable.x + 3.0, l.enable.y + 3.0);
    assert_eq!(
        s.take_actions(),
        vec![
            PmAction::Favorite("a".into(), true),
            PmAction::Enable("a".into(), false)
        ]
    );
}

#[test]
fn the_search_field_takes_text_and_filters_as_you_type() {
    let mut s = state();
    let l = layout(&s);
    assert!(s.click(l.search.x + 4.0, l.search.y + 4.0));
    assert!(s.typing());
    for ch in "pia".chars() {
        assert!(s.type_char(ch));
    }
    assert_eq!(names(&s), ["Beta Piano"]);
    assert!(s.backspace());
    assert_eq!(s.search, "pi");
    assert!(s.enter());
    assert!(!s.typing());
    assert!(!s.type_char('x'), "no field has the keyboard");
}

#[test]
fn a_selection_that_is_filtered_out_is_dropped() {
    let mut s = state();
    s.selected = Some("b".into());
    s.search = "alpha".into();
    s.refilter();
    assert_eq!(s.selected, None);
}

#[test]
fn the_table_scrolls_and_never_past_the_end() {
    let mut s = PmState::default();
    let rows: Vec<PmRow> = (0..40)
        .map(|i| row(&format!("k{i}"), &format!("P{i:02}"), "V", "C", true))
        .collect();
    s.set_data(rows, vec![]);
    let l = layout(&s);
    let (x, y) = (l.table.x + 50.0, l.table.y + 80.0);
    assert!(s.wheel(x, y, 1.0));
    assert_eq!(s.scroll, 3);
    for _ in 0..50 {
        s.wheel(x, y, 1.0);
    }
    assert_eq!(s.scroll, 40 - VISIBLE_ROWS);
    assert!(!s.wheel(x, y, 1.0));
    assert!(s.wheel(x, y, -100.0) && s.scroll == 0);
    assert!(!s.wheel(5.0, 5.0, 1.0), "only over the table");
    // clicking a scrolled row picks the row that is drawn there
    s.scroll = 10;
    s.click(l.table.x + 100.0, l.table.y + HEAD_H + 2.0 + 3.0);
    assert_eq!(s.selected.as_deref(), Some("k10"));
}

#[test]
fn plugins_tab_scan_buttons_follow_the_scan_state() {
    let mut s = state();
    s.tab = 2;
    let l = layout(&s);
    s.click(l.scan.x + 3.0, l.scan.y + 3.0);
    s.click(l.rescan.x + 3.0, l.rescan.y + 3.0);
    assert!(
        !s.click(l.cancel.x + 3.0, l.cancel.y + 3.0),
        "cancel does nothing while idle"
    );
    assert_eq!(
        s.take_actions(),
        vec![
            PmAction::Scan { full: false },
            PmAction::Scan { full: true }
        ]
    );
    s.scan = PmScan {
        running: true,
        progress: 0.4,
        status: "Scanning: x".into(),
    };
    assert!(
        !s.click(l.scan.x + 3.0, l.scan.y + 3.0),
        "no second scan while one runs"
    );
    assert!(s.click(l.cancel.x + 3.0, l.cancel.y + 3.0));
    assert_eq!(s.take_actions(), vec![PmAction::Cancel]);
    // without a worker nothing can start
    s.scan.running = false;
    s.can_scan = false;
    s.click(l.scan.x + 3.0, l.scan.y + 3.0);
    assert!(s.take_actions().is_empty());
}

#[test]
fn folders_are_typed_added_and_only_extra_ones_can_be_removed() {
    let mut s = state();
    s.tab = 2;
    s.folders = vec![
        ("/usr/lib/vst3".into(), false),
        ("/home/u/plugs".into(), true),
    ];
    let l = layout(&s);
    s.click(l.folder_input.x + 4.0, l.folder_input.y + 4.0);
    assert!(s.folder_focus);
    for ch in "/opt/vst3".chars() {
        s.type_char(ch);
    }
    assert!(s.enter());
    assert_eq!(
        s.take_actions(),
        vec![PmAction::AddFolder("/opt/vst3".into())]
    );
    assert!(s.folder_text.is_empty());
    // the standard folder cannot be removed
    s.click(l.folders.x + 20.0, l.folders.y + 8.0);
    assert_eq!(s.folder_sel, Some(0));
    assert!(!s.click(l.remove_folder.x + 3.0, l.remove_folder.y + 3.0));
    assert!(s.take_actions().is_empty());
    // an extra one can
    s.click(l.folders.x + 20.0, l.folders.y + 4.0 + 16.0 + 4.0);
    assert_eq!(s.folder_sel, Some(1));
    assert!(s.click(l.remove_folder.x + 3.0, l.remove_folder.y + 3.0));
    assert_eq!(
        s.take_actions(),
        vec![PmAction::RemoveFolder("/home/u/plugs".into())]
    );
}

#[test]
fn set_data_keeps_the_users_place_and_forgets_what_vanished() {
    let mut s = state();
    s.vendor = "Bolt".into();
    s.selected = Some("b".into());
    let mut rows = s.rows.clone();
    rows.retain(|r| r.key != "b");
    s.set_data(rows, vec![]);
    assert_eq!(s.selected, None);
    assert_eq!(s.vendor, "", "no instrument of that vendor is left");
}

#[test]
fn every_rectangle_is_inside_the_dashboard_and_nothing_overlaps_wrongly() {
    for tab in 0..3 {
        let s = PmState {
            tab,
            ..Default::default()
        };
        let l = layout(&s);
        let rects: Vec<Rect> = if tab == 2 {
            vec![
                l.scan,
                l.rescan,
                l.cancel,
                l.progress,
                l.status,
                l.problems,
                l.duplicates,
                l.folders,
                l.folder_input,
                l.add_folder,
                l.remove_folder,
            ]
        } else {
            vec![
                l.search, l.vendor, l.category, l.view, l.table, l.fav, l.enable, l.info,
            ]
        };
        for r in &rects {
            assert!(
                r.x >= 252.0 && r.right() <= 1480.0 && r.y >= 0.0 && r.bottom() <= 900.0,
                "tab {tab}: {r:?}"
            );
        }
        assert!(l.card.bottom() <= 900.0);
        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                let overlap =
                    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
                assert!(!overlap, "tab {tab}: {a:?} overlaps {b:?}");
            }
        }
    }
}

#[test]
fn add_to_selected_track_queues_only_when_it_can_be_done_and_otherwise_says_why() {
    let mut s = PmState::default();
    s.set_data(vec![row("k1", "Gain", "V", "Fx", false)], vec![]);
    s.tab = 1;
    s.selected = Some("k1".into());
    let l = layout(&s);
    s.add_block = Some("no track is selected in the Studio".into());
    assert!(!s.click(l.add.x + 4.0, l.add.y + 4.0));
    assert!(
        s.take_actions().is_empty(),
        "a dimmed button queues nothing"
    );
    assert!(s.info_text_for_test().contains("no track is selected"));
    s.add_block = None;
    s.add_target = "Vox".into();
    assert!(s.click(l.add.x + 4.0, l.add.y + 4.0));
    assert_eq!(
        s.take_actions(),
        vec![PmAction::AddToTrack {
            key: "k1".into(),
            name: "Gain".into(),
            vendor: "V".into(),
            instrument: false
        }]
    );
    assert!(s.info_text_for_test().contains("'Vox'"));
    // a disabled class cannot be added whatever the track says
    s.rows[0].enabled = false;
    assert!(!s.click(l.add.x + 4.0, l.add.y + 4.0));
    assert!(s.take_actions().is_empty());
}

#[test]
fn browse_asks_for_the_dialog_only_when_one_exists_and_only_once() {
    let mut s = state();
    s.tab = 2;
    let l = layout(&s);
    let (x, y) = (l.browse_folder.x + 4.0, l.browse_folder.y + 4.0);
    // no dialog program: a message, no action
    s.browse_available = false;
    assert!(s.click(x, y));
    assert!(s.take_actions().is_empty());
    assert!(s.note.contains("No folder dialog program"));
    // available: one request, and a second click while it is open does nothing
    s.note.clear();
    s.browse_available = true;
    assert!(s.click(x, y));
    assert_eq!(s.take_actions(), vec![PmAction::BrowseFolder]);
    assert!(s.browse_open);
    assert!(s.click(x, y));
    assert!(s.take_actions().is_empty());
    // the new button does not overlap its neighbours
    assert!(l.folder_input.right() <= l.browse_folder.x);
    assert!(l.browse_folder.right() <= l.add_folder.x);
    assert!(l.add_folder.right() <= l.remove_folder.x);
}

#[test]
fn a_double_click_on_a_row_queues_the_add_and_selects_the_row() {
    let mut s = state();
    let (x, y) = row_point(&s, 1);
    assert!(s.activate(x, y), "the add is queued");
    assert_eq!(s.selected.as_deref(), Some("b"));
    assert_eq!(
        s.take_actions(),
        vec![PmAction::AddToTrack {
            key: "b".into(),
            name: "Beta Piano".into(),
            vendor: "Bolt".into(),
            instrument: true,
        }]
    );
}

#[test]
fn a_double_click_on_the_star_column_or_when_the_add_is_blocked_queues_nothing() {
    let mut s = state();
    let l = layout(&s);
    let (_, y) = row_point(&s, 1);
    assert!(
        !s.activate(l.table.x + 18.0, y),
        "the star column only toggles"
    );
    assert!(s.take_actions().is_empty());
    s.add_block = Some("no track is selected in the Studio".into());
    let (x, y) = row_point(&s, 1);
    assert!(!s.activate(x, y), "the same gate as the Add button");
    assert!(s.take_actions().is_empty());
    assert_eq!(
        s.selected.as_deref(),
        Some("b"),
        "the row is still selected, so the reason shows"
    );
}

#[test]
fn a_double_click_does_nothing_on_the_plugins_tab_or_outside_the_table() {
    let mut s = state();
    let (x, y) = row_point(&s, 0);
    s.set_tab(2);
    assert!(!s.activate(x, y));
    assert!(s.take_actions().is_empty());
    s.set_tab(0);
    assert!(!s.activate(5.0, 5.0));
    assert!(s.take_actions().is_empty());
}

#[test]
fn every_plugin_folder_has_a_line_that_can_be_chosen() {
    let mut s = state();
    s.tab = 2;
    s.folders = (0..9).map(|i| (format!("/plugins/{i}"), i > 3)).collect();
    let l = layout(&s);
    assert!(l.folders.bottom() <= l.folder_input.y, "above the field");
    for i in 0..9 {
        let y = l.folders.y + 4.0 + 16.0 * i as f32 + 8.0;
        assert!(y < l.folders.bottom(), "line {i} is inside the list");
        s.click(l.folders.x + 20.0, y);
        assert_eq!(s.folder_sel, Some(i));
    }
}
