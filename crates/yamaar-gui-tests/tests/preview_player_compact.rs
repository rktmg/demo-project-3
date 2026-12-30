//! The Browser's compact / expanded Preview Player: layout (the tree takes the space the player frees), the card's
//! header and controls, the expand / collapse toggle, and the controls' requests in both states.

use yamaar_gfx::Rect;
use yamaar_ui::app::StudioApp;
use yamaar_ui::browser::{
    format_time, player_compact, player_toggle, BrowserLayout, BrowserState, PlayerState,
    PreviewRequest, PLAYER_COMPACT_H, PLAYER_EXPANDED_H, ROW_H,
};
use yamaar_ui::sidebar::{LOOP_SPAN, SECTION_SAMPLES};

/// The side area the Browser is laid out in (the same rectangle the other shell tests click through).
fn area() -> Rect {
    Rect::new(0.0, 52.0, 320.0, 824.0)
}

fn state(open: Option<usize>, expanded: bool) -> BrowserState {
    let mut st = BrowserState {
        open,
        ..Default::default()
    };
    st.player.expanded = expanded;
    st
}

fn side_chip(i: usize, open: Option<usize>) -> (f32, f32) {
    let lay = BrowserLayout::new(area(), open);
    (lay.chips[i].x + 40.0, lay.chips[i].y + 10.0)
}

fn contains(outer: Rect, r: Rect) -> bool {
    r.x >= outer.x - 0.01
        && r.y >= outer.y - 0.01
        && r.right() <= outer.right() + 0.01
        && r.bottom() <= outer.bottom() + 0.01
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

// ---- layout ----------------------------------------------------------------------------------------------------

#[test]
fn the_player_is_compact_by_default_and_expanding_it_shows_the_waveform_height() {
    assert!(
        !BrowserState::default().player.expanded,
        "compact is the default"
    );
    assert_eq!(
        BrowserLayout::for_state(area(), &state(Some(4), false))
            .player
            .h,
        PLAYER_COMPACT_H
    );
    assert_eq!(
        BrowserLayout::for_state(area(), &state(Some(4), true))
            .player
            .h,
        PLAYER_EXPANDED_H
    );
}

#[test]
fn collapsing_the_player_gives_the_tree_exactly_the_height_the_player_frees() {
    let open = Some(3);
    let compact = BrowserLayout::for_state(area(), &state(open, false))
        .list
        .unwrap();
    let expanded = BrowserLayout::for_state(area(), &state(open, true))
        .list
        .unwrap();
    assert!(
        compact.h > expanded.h,
        "the tree is taller when the player is compact"
    );
    assert!(
        (compact.h - expanded.h - (PLAYER_EXPANDED_H - PLAYER_COMPACT_H)).abs() < 0.01,
        "the tree gains the player's difference in height and nothing else changes"
    );
}

#[test]
fn the_player_stays_anchored_to_the_bottom_edge_in_both_states() {
    let bottom = area().bottom() - 6.0;
    for expanded in [false, true] {
        let lay = BrowserLayout::for_state(area(), &state(Some(4), expanded));
        assert!(
            (lay.player.bottom() - bottom).abs() < 0.01,
            "expanded={expanded}"
        );
        assert_eq!(
            lay.player.x,
            BrowserLayout::for_state(area(), &state(Some(4), expanded))
                .search
                .x
        );
    }
}

#[test]
fn the_tree_never_overlaps_the_player_and_uses_the_space_between_list_and_player() {
    for expanded in [false, true] {
        let lay = BrowserLayout::for_state(area(), &state(Some(4), expanded));
        let list = lay.list.unwrap();
        assert!(list.bottom() <= lay.player.y + 0.01, "expanded={expanded}");
        assert!(
            list.h > 200.0,
            "the tree has room to show folders, expanded={expanded}"
        );
    }
}

#[test]
fn a_taller_window_gives_the_tree_more_height_and_the_player_still_sits_at_the_bottom() {
    let small = Rect::new(0.0, 52.0, 320.0, 600.0);
    let large = Rect::new(0.0, 52.0, 320.0, 1000.0);
    for expanded in [false, true] {
        let a = BrowserLayout::for_state(small, &state(Some(4), expanded));
        let b = BrowserLayout::for_state(large, &state(Some(4), expanded));
        assert!(b.list.unwrap().h > a.list.unwrap().h, "expanded={expanded}");
        assert!((b.player.bottom() - (large.bottom() - 6.0)).abs() < 0.01);
        assert!((a.player.bottom() - (small.bottom() - 6.0)).abs() < 0.01);
    }
}

#[test]
fn the_tree_scrolls_independently_and_its_range_follows_its_height() {
    let mut st = state(Some(4), false);
    st.rows = (0..3000)
        .map(|k| {
            let mut it = yamaar_ui::browser::BrowserItem::new(
                "sample",
                &format!("s{k}.wav"),
                "",
                &format!("k{k}"),
            );
            it.depth = 0;
            it
        })
        .collect();
    let compact = BrowserLayout::for_state(area(), &st).list.unwrap();
    let expanded_state = state(Some(4), true);
    let mut st2 = expanded_state.clone();
    st2.rows = st.rows.clone();
    let expanded = BrowserLayout::for_state(area(), &st2).list.unwrap();
    assert!(st.max_scroll(compact.h) > 0.0, "thousands of rows scroll");
    assert!(
        (st.max_scroll(compact.h) - (3000.0 * ROW_H - compact.h)).abs() < 0.01,
        "the range is the content minus the viewport"
    );
    assert!(
        st.max_scroll(compact.h) < st2.max_scroll(expanded.h),
        "the taller tree scrolls less"
    );
}

// ---- the card --------------------------------------------------------------------------------------------------

#[test]
fn the_compact_controls_sit_inside_the_card_and_do_not_overlap_each_other_or_the_toggle() {
    let card = BrowserLayout::for_state(area(), &state(Some(4), false)).player;
    let c = player_compact(card);
    let toggle = player_toggle(card);
    let controls = [c.play, c.stop, c.looping, c.volume];
    for r in controls.iter().chain([&toggle, &c.header]) {
        assert!(contains(card, *r), "{r:?} inside the card {card:?}");
    }
    for (i, a) in controls.iter().enumerate() {
        for b in controls.iter().skip(i + 1) {
            assert!(!overlaps(*a, *b), "{a:?} and {b:?} overlap");
        }
        assert!(!overlaps(*a, toggle), "{a:?} overlaps the toggle");
        assert!(
            a.y >= c.header.bottom() - 0.01,
            "controls sit below the header"
        );
    }
    // the volume track fits inside its rectangle
    assert!(c.volume.x + 2.0 + LOOP_SPAN <= c.volume.right() + 0.01);
}

#[test]
fn the_toggle_sits_on_the_header_in_both_states() {
    for expanded in [false, true] {
        let card = BrowserLayout::for_state(area(), &state(Some(4), expanded)).player;
        let t = player_toggle(card);
        assert!(contains(card, t), "expanded={expanded}");
        assert!(
            t.y < card.y + 24.0,
            "the toggle is on the header row, expanded={expanded}"
        );
    }
}

#[test]
fn the_header_text_is_the_file_name_then_the_state_and_time() {
    let mut p = yamaar_ui::browser::Player::default();
    assert_eq!(p.title(), "Select a sample to preview it");
    assert_eq!(p.status(), "");

    p.file = "/samples/drums/kick_808.wav".into();
    p.seconds = 65.0;
    p.state = PlayerState::Idle;
    assert_eq!(
        p.title(),
        "kick_808.wav",
        "the header shows the name, not the path"
    );
    assert_eq!(p.status(), "Stopped 1:05");

    p.state = PlayerState::Playing;
    p.progress = 0.5;
    assert_eq!(p.status(), "Playing 0:32 / 1:05");

    p.state = PlayerState::Paused;
    assert!(p.status().starts_with("Paused "));
}

#[test]
fn a_missing_or_unsupported_file_shows_its_message_in_the_header_and_no_time() {
    let mut p = yamaar_ui::browser::Player {
        file: "/samples/gone.wav".into(),
        seconds: 4.0,
        message: "Could not open gone.wav".into(),
        ..Default::default()
    };
    assert_eq!(p.title(), "Could not open gone.wav");
    assert_eq!(p.status(), "", "no time is shown beside a message");
    p.message.clear();
    assert_eq!(p.title(), "gone.wav");
}

#[test]
fn time_is_m_ss_and_an_unknown_length_is_dashes() {
    assert_eq!(format_time(0.0), "--:--");
    assert_eq!(format_time(-1.0), "--:--");
    assert_eq!(format_time(f64::NAN), "--:--");
    assert_eq!(format_time(5.9), "0:05");
    assert_eq!(format_time(125.0), "2:05");
}

// ---- through the app ------------------------------------------------------------------------------------------

#[test]
fn clicking_the_toggle_expands_and_collapses_the_player_and_keeps_the_tree_scroll_in_range() {
    let mut a = StudioApp::new();
    let (x, y) = side_chip(SECTION_SAMPLES, None);
    a.mouse_down(x, y);
    a.mouse_up();
    assert!(!a.studio.browser.player.expanded, "compact by default");

    let lay = BrowserLayout::for_state(area(), &a.studio.browser);
    let t = player_toggle(lay.player);
    a.mouse_down(t.x + t.w * 0.5, t.y + t.h * 0.5);
    a.mouse_up();
    assert!(
        a.studio.browser.player.expanded,
        "the toggle expands the card"
    );
    let lay = BrowserLayout::for_state(area(), &a.studio.browser);
    assert_eq!(lay.player.h, PLAYER_EXPANDED_H);

    let t = player_toggle(lay.player);
    a.mouse_down(t.x + t.w * 0.5, t.y + t.h * 0.5);
    a.mouse_up();
    assert!(!a.studio.browser.player.expanded, "and collapses it again");
    let lay = BrowserLayout::for_state(area(), &a.studio.browser);
    assert_eq!(lay.player.h, PLAYER_COMPACT_H);
}

#[test]
fn the_compact_controls_send_play_stop_loop_and_volume_requests() {
    let mut a = StudioApp::new();
    let (x, y) = side_chip(SECTION_SAMPLES, None);
    a.mouse_down(x, y);
    a.mouse_up();
    let c = player_compact(BrowserLayout::for_state(area(), &a.studio.browser).player);

    // Play with nothing chosen: a message, no crash
    a.mouse_down(c.play.x + 4.0, c.play.y + 4.0);
    a.mouse_up();
    assert_eq!(a.studio.browser.player.message, "Select a sample first.");

    // Loop turns on and tells the preview
    a.mouse_down(c.looping.x + 4.0, c.looping.y + 4.0);
    a.mouse_up();
    assert!(a.studio.browser.player.looping);
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Loop(true)));

    // Volume: a press half way along the track sets the preview volume only
    a.mouse_down(c.volume.x + 2.0 + LOOP_SPAN * 0.5, c.volume.y + 4.0);
    a.mouse_up();
    assert!(
        matches!(a.preview_requests.pop(), Some(PreviewRequest::Volume(v)) if (v - 0.5).abs() < 0.05)
    );

    // A playing sample pauses on Play, and Stop resets it
    a.studio.browser.player.file = "/samples/a.wav".into();
    a.studio.browser.player.state = PlayerState::Playing;
    a.studio.browser.player.message.clear();
    a.mouse_down(c.play.x + 4.0, c.play.y + 4.0);
    a.mouse_up();
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Pause));
    a.mouse_down(c.stop.x + 4.0, c.stop.y + 4.0);
    a.mouse_up();
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Stop));
    assert_eq!(a.studio.browser.player.state, PlayerState::Idle);
    assert_eq!(
        a.studio.browser.player.progress, 0.0,
        "Stop resets the position"
    );
}

#[test]
fn a_waveform_for_another_file_is_ignored_and_the_current_one_is_kept() {
    let mut a = StudioApp::new();
    a.studio.browser.player.file = "/samples/current.wav".into();
    assert!(
        !a.set_waveform("/samples/previous.wav", Ok(vec![(0.0, 0.5)])),
        "stale result ignored"
    );
    assert!(a.studio.browser.player.peaks.is_empty());
    assert!(a.set_waveform("/samples/current.wav", Ok(vec![(0.0, 0.5)])));
    assert_eq!(a.studio.browser.player.peaks.len(), 1);
    // a new sample clears the old peaks while the new one is decoded
    a.clear_waveform();
    assert!(a.studio.browser.player.peaks.is_empty());
    assert_eq!(a.studio.browser.player.peaks_note, "decoding…");
}
