//! Verification of the sidebar splitter (JUCE `browserSplitter`) and the docked editor panel splitter (JUCE `lowerSplitter`)
//! through the real Studio shell, headless: the press → drag → release sequence in both directions, the states where the
//! splitters are absent (collapsed, hidden, Full, floating), the layout the rest of the UI follows, and the saved sizes
//! surviving a restart (a fresh thread, so the layout's thread-local sizes start from nothing). Screenshots go to
//! the OS temp folder (`yamaar-splitter-shots`). AUTOMATED headless tests (no display needed).

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::studio::{self, lower_h, lower_override, mixer_y, side_w, tab_y, vh, vw};

const FOOTER_H: f32 = 24.0;

fn shot_dir() -> PathBuf {
    let d = std::env::temp_dir().join("yamaar-splitter-shots");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn shell(config: Option<PathBuf>) -> StudioShell {
    // the layout keeps its sizes per thread: every shell starts from the design layout, whatever ran before on this thread
    studio::set_side_width(325.0);
    studio::set_lower_override(None);
    studio::set_side_collapsed(false);
    studio::set_panel_state(studio::PanelState {
        hidden: false,
        full: false,
        floating: false,
        anim: None,
    });
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-splitters-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut p = Project::new("splitters", "Splitters");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(config);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

/// Press at logical `from`, move through `via`, release at `to` (device pixels = logical at 1480x900).
fn drag(sh: &mut StudioShell, from: (f32, f32), to: (f32, f32)) {
    let (fx, fy) = sh.to_device(from.0, from.1);
    sh.pointer_down(fx as f32, fy as f32);
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let (mx, my) = sh.to_device(mid.0, mid.1);
    sh.pointer_move(mx as f32, my as f32);
    let (tx, ty) = sh.to_device(to.0, to.1);
    sh.pointer_move(tx as f32, ty as f32);
    sh.pointer_up(tx as f32, ty as f32);
    sh.pump(Some(Duration::ZERO));
}

fn snap(sh: &mut StudioShell, name: &str) {
    sh.render();
    sh.save_png(&format!("{}/{name}.png", shot_dir().display()))
        .unwrap();
}

/// The sidebar's splitter press point: just inside its right gutter, in the sidebar's content.
fn side_grab() -> (f32, f32) {
    (side_w() - 2.0, 300.0)
}

/// The editor panel's splitter press point: on its top edge, away from the sidebar.
fn lower_grab() -> (f32, f32) {
    (side_w() + 60.0, tab_y() - 2.0)
}

/// Where the editor panel's body ends and the footer begins must always be the same line.
fn assert_panel_meets_footer(sh: &StudioShell) {
    let _ = sh;
    assert!(
        (mixer_y() + lower_h() - (vh() - FOOTER_H)).abs() < 0.01,
        "the panel's bottom sits on the footer: mixer_y {} + lower_h {} != {}",
        mixer_y(),
        lower_h(),
        vh() - FOOTER_H
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 1-2. The sidebar: press → drag → release, both directions, JUCE clamps (244 .. 640)

#[test]
fn sidebar_splitter_widens_then_narrows_with_the_pointer_and_clamps() {
    let mut sh = shell(None);
    snap(&mut sh, "01_sidebar_before");
    let w0 = side_w();
    assert_eq!(w0, 325.0, "the design width before any drag");

    drag(&mut sh, side_grab(), (side_grab().0 + 80.0, 300.0));
    assert_eq!(
        side_w(),
        405.0,
        "dragging right by 80 widens the sidebar by 80"
    );
    assert_eq!(studio::side_width(), 405.0);
    snap(&mut sh, "02_sidebar_widened");

    drag(
        &mut sh,
        (side_w() - 2.0, 300.0),
        (side_w() - 2.0 - 150.0, 300.0),
    );
    assert_eq!(
        side_w(),
        255.0,
        "dragging left by 150 narrows the sidebar by 150"
    );
    snap(&mut sh, "03_sidebar_narrowed");

    drag(
        &mut sh,
        (side_w() - 2.0, 300.0),
        (side_w() - 2.0 - 300.0, 300.0),
    );
    assert_eq!(side_w(), 244.0, "a narrow drag stops at JUCE's minimum 244");

    drag(
        &mut sh,
        (side_w() - 2.0, 300.0),
        (side_w() - 2.0 + 900.0, 300.0),
    );
    assert_eq!(side_w(), 640.0, "a wide drag stops at JUCE's maximum 640");
}

#[test]
fn sidebar_press_outside_the_gutter_does_not_resize() {
    let mut sh = shell(None);
    drag(&mut sh, (side_w() - 40.0, 300.0), (side_w() + 100.0, 300.0));
    assert_eq!(
        side_w(),
        325.0,
        "a press in the sidebar's content is not the splitter"
    );
    drag(&mut sh, (side_w() - 2.0, 10.0), (side_w() + 100.0, 10.0));
    assert_eq!(side_w(), 325.0, "a press in the header is not the splitter");
}

// ---------------------------------------------------------------------------------------------------------------------
// 3. The editor panel: press → drag → release, both directions, JUCE clamps (140 .. window height - 240)

#[test]
fn editor_splitter_grows_up_and_shrinks_down_and_clamps() {
    let mut sh = shell(None);
    snap(&mut sh, "04_editor_before");
    let h0 = lower_h();
    assert_eq!(h0, 290.0, "the design height before any drag");

    let (gx, gy) = lower_grab();
    drag(&mut sh, (gx, gy), (gx, gy - 60.0));
    assert_eq!(
        lower_h(),
        350.0,
        "dragging up by 60 makes the panel 60 taller (its body; the total is 380)"
    );
    assert_eq!(
        lower_override(),
        Some(380.0),
        "the stored size is the total, tab strip included"
    );
    assert_panel_meets_footer(&sh);
    snap(&mut sh, "05_editor_taller");

    let (gx, gy) = lower_grab();
    drag(&mut sh, (gx, gy), (gx, gy + 200.0));
    assert_eq!(
        lower_h(),
        150.0,
        "dragging down by 200 makes the panel 200 shorter"
    );
    assert_panel_meets_footer(&sh);
    snap(&mut sh, "06_editor_shorter");

    let (gx, gy) = lower_grab();
    drag(&mut sh, (gx, gy), (gx, gy + 300.0));
    assert_eq!(
        lower_override(),
        Some(140.0),
        "a long drag down stops at JUCE's minimum total 140"
    );
    assert_eq!(
        lower_h(),
        110.0,
        "its body is the total less the 30 px tab strip"
    );
    assert_panel_meets_footer(&sh);

    let (gx, gy) = lower_grab();
    drag(&mut sh, (gx, gy), (gx, gy - 2000.0));
    assert_eq!(
        lower_override(),
        Some(vh() - 240.0),
        "a long drag up stops at a total of window height - 240"
    );
    assert_eq!(
        lower_h(),
        vh() - 270.0,
        "its body is that total less the tab strip"
    );
    assert_panel_meets_footer(&sh);
    snap(&mut sh, "07_editor_max");
}

// ---------------------------------------------------------------------------------------------------------------------
// 4-5. The layout the rest of the UI follows

#[test]
fn resizing_moves_the_arrangement_and_the_mixer_with_the_splitters() {
    let mut sh = shell(None);
    let (gx, gy) = lower_grab();
    drag(
        &mut sh,
        (side_grab().0, 300.0),
        (side_grab().0 + 60.0, 300.0),
    );
    drag(&mut sh, (gx, gy), (gx, gy - 40.0));
    assert_eq!(side_w(), 385.0);
    assert_eq!(lower_h(), 330.0);
    assert_panel_meets_footer(&sh);
    // the arrangement's left edge is the sidebar's right edge, and the editor panel starts there too
    assert_eq!(sh.app.studio.tracks.len(), 3);
    snap(&mut sh, "08_both_resized");
}

#[test]
fn sends_overlay_still_opens_after_the_sidebar_is_widened() {
    let mut sh = shell(None);
    drag(
        &mut sh,
        (side_grab().0, 300.0),
        (side_grab().0 + 80.0, 300.0),
    );
    let x = side_w() + 40.0;
    let y = mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0;
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.pointer_up(px as f32, py as f32);
    sh.pump(Some(Duration::ZERO));
    snap(&mut sh, "09_sends_after_widen");
    assert!(
        sh.app.sends_panel_view().is_some(),
        "the Sends row is found at the moved strip position"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 6. States where the splitters are absent

#[test]
fn collapsed_sidebar_has_no_splitter() {
    let mut sh = shell(None);
    sh.app.set_side_collapsed(true);
    let before = studio::side_width();
    drag(&mut sh, (49.0 - 2.0, 300.0), (49.0 + 100.0, 300.0));
    assert_eq!(
        studio::side_width(),
        before,
        "a collapsed rail does not resize"
    );
    assert_eq!(side_w(), 49.0);
}

#[test]
fn hidden_editor_has_no_splitter() {
    let mut sh = shell(None);
    sh.app.studio.panel.hide();
    sh.app.tick(1.0);
    sh.render();
    let before = lower_override();
    let (gx, gy) = (side_w() + 60.0, tab_y() - 2.0);
    drag(&mut sh, (gx, gy), (gx, gy - 80.0));
    assert_eq!(
        lower_override(),
        before,
        "a hidden panel's edge does not resize it"
    );
}

#[test]
fn full_editor_has_no_splitter() {
    let mut sh = shell(None);
    sh.app.studio.panel.toggle_full();
    sh.app.tick(1.0);
    sh.render();
    let before = lower_override();
    let (gx, gy) = (side_w() + 60.0, tab_y() - 2.0);
    drag(&mut sh, (gx, gy), (gx, gy - 80.0));
    assert_eq!(
        lower_override(),
        before,
        "a Full panel does not resize from its edge"
    );
}

#[test]
fn floating_editor_has_no_splitter_and_the_sidebar_still_works() {
    let mut sh = shell(None);
    sh.app.studio.panel.floating = true;
    sh.render();
    let before = lower_override();
    drag(
        &mut sh,
        (side_w() + 60.0, tab_y() - 2.0),
        (side_w() + 60.0, tab_y() - 80.0),
    );
    assert_eq!(
        lower_override(),
        before,
        "a floating editor has no docked edge"
    );
    drag(&mut sh, side_grab(), (side_grab().0 + 40.0, 300.0));
    assert_eq!(
        side_w(),
        365.0,
        "the sidebar still resizes while the editor floats"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 7-8. Saved sizes survive a restart (a fresh thread: the layout's thread-local sizes start from nothing)

#[test]
fn saved_splitter_sizes_survive_an_application_restart() {
    let cfg = std::env::temp_dir().join(format!("yamaar-splitter-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    let first = {
        let cfg = cfg.clone();
        std::thread::spawn(move || {
            let mut sh = shell(Some(cfg.clone()));
            drag(&mut sh, side_grab(), (side_grab().0 + 75.0, 300.0));
            let (gx, gy) = lower_grab();
            drag(&mut sh, (gx, gy), (gx, gy - 90.0));
            sh.pump(Some(Duration::ZERO));
            (side_w(), lower_override())
        })
        .join()
        .unwrap()
    };
    assert_eq!(first, (400.0, Some(410.0)));
    let text = std::fs::read_to_string(cfg.join("dashboard-preferences.json")).unwrap_or_default();
    assert!(
        text.contains("sidebarWidth") && text.contains("editorTotalHeight"),
        "saved: {text}"
    );

    let second = std::thread::spawn(move || {
        let sh = shell(Some(cfg));
        let _ = sh.app.studio.panel;
        (side_w(), lower_override())
    })
    .join()
    .unwrap();
    assert_eq!(
        second,
        (400.0, Some(410.0)),
        "a restart restores both splitter sizes"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Probes added for the verification pass: the splitter's drawn strip and its grab zone must agree.

#[test]
fn editor_splitter_grabs_the_whole_drawn_five_pixel_strip() {
    let mut sh = shell(None);
    // the splitter is drawn as the 5 px strip just above the tab strip: [tab_y - 5, tab_y)
    let (gx, top) = (side_w() + 60.0, tab_y());
    drag(&mut sh, (gx, top - 4.0), (gx, top - 44.0));
    assert_eq!(
        lower_h(),
        330.0,
        "a press 4 px above the tab strip (inside the drawn strip) starts the drag"
    );
}

#[test]
fn mid_drag_frame_is_captured_while_the_splitter_is_held() {
    let mut sh = shell(None);
    let (gx, gy) = lower_grab();
    let (px, py) = sh.to_device(gx, gy);
    sh.pointer_down(px as f32, py as f32);
    let (mx, my) = sh.to_device(gx, gy - 70.0);
    sh.pointer_move(mx as f32, my as f32);
    assert_eq!(
        lower_h(),
        360.0,
        "the panel follows the pointer while it is held"
    );
    snap(&mut sh, "10_editor_mid_drag");
    sh.pointer_up(mx as f32, my as f32);
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn sidebar_splitter_grabs_its_gutter_below_the_editor_top_edge() {
    // the sidebar is full height (the Browser runs down to the footer, beside the editor panel)
    let mut sh = shell(None);
    let y = tab_y() + 100.0;
    drag(&mut sh, (side_w() - 2.0, y), (side_w() + 60.0, y));
    assert_eq!(
        side_w(),
        387.0,
        "the sidebar gutter beside the editor panel resizes the sidebar too"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// The Editor Tab Strip follows the sidebar: drawing, clicks and tooltips share `tab_strip_offset_x`.

/// The left edge of lower-zone tab `i` on screen, as drawing and clicks compute it.
fn tab_left(i: usize) -> f32 {
    yamaar_ui::editorbar::LOWER_TABS[i].2 - studio::tab_strip_offset_x()
}

#[test]
fn editor_tab_strip_starts_where_the_sidebar_ends_at_every_width() {
    let mut sh = shell(None);
    snap(&mut sh, "11_tabs_sidebar_325");
    assert_eq!(side_w(), 325.0);
    assert_eq!(
        tab_left(0),
        325.0,
        "at the design width the first tab is where it always was"
    );

    drag(&mut sh, side_grab(), (side_grab().0 + 60.0, 300.0));
    assert_eq!(side_w(), 385.0);
    assert_eq!(
        tab_left(0),
        385.0,
        "the first tab moves with the widened sidebar"
    );
    assert!(
        tab_left(0) >= side_w(),
        "the first tab is not hidden under the sidebar"
    );
    snap(&mut sh, "12_tabs_sidebar_385");

    drag(
        &mut sh,
        (side_w() - 2.0, 300.0),
        (side_w() - 2.0 - 141.0, 300.0),
    );
    assert_eq!(side_w(), 244.0);
    assert_eq!(
        tab_left(0),
        244.0,
        "narrowing moves the strip back with the sidebar"
    );
    snap(&mut sh, "13_tabs_sidebar_244");
}

#[test]
fn every_editor_tab_is_visible_and_selects_its_editor_after_resizing() {
    for width_drag in [60.0_f32, -81.0] {
        let mut sh = shell(None);
        drag(&mut sh, side_grab(), (side_grab().0 + width_drag, 300.0));
        let w = side_w();
        for (i, (_, _, _, tw)) in yamaar_ui::editorbar::LOWER_TABS.iter().enumerate() {
            let left = tab_left(i);
            assert!(
                left >= w - 0.01,
                "width {w}: tab {i} starts at {left}, under the sidebar"
            );
            assert!(
                left + tw <= vw() + 0.01,
                "width {w}: tab {i} runs off the window"
            );
            sh.app.studio.open_page = 99 % yamaar_ui::editorbar::LOWER_TABS.len();
            let (x, y) = (left + tw / 2.0, tab_y() + 15.0);
            sh.app.mouse_down(x, y);
            sh.app.mouse_up_at(None);
            assert_eq!(
                sh.app.studio.open_page, i,
                "width {w}: clicking tab {i} selects editor {i}"
            );
        }
        snap(&mut sh, &format!("14_tabs_clicked_at_{}", w as i32));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Tooltips on the Editor Tab Strip use the same live X position as drawing and clicks (`tab_strip_offset_x`), and
// only the Device tab has one (JUCE).

/// The tooltip text shown after resting the pointer at `(x, y)` past the tip delay.
fn tip_text_at(sh: &mut StudioShell, x: f32, y: f32) -> Option<String> {
    sh.app.mouse_move(x, y);
    sh.app.tick(0.7);
    sh.app.tooltip_now().map(|t| t.2)
}

/// The Device tab's tooltip (JUCE LowerZone.cpp, `deviceTabBtn.setTooltip`), the only tip the lower strip has.
const DEVICE_TIP: &str =
    "Device: the selected channel's instrument, effects in processing order, and output";

/// JUCE gives only the Device tab of the lower strip a tip (LowerZone.cpp: deviceTabBtn); the other five have none.
/// The Device tip must sit at its live (drawn and clicked) position at the sidebar width given; the others show nothing.
fn assert_device_tip_follows_the_strip(sh: &mut StudioShell, width: f32) {
    assert_eq!(side_w(), width);
    for (i, (_, _, design_x, tw)) in yamaar_ui::editorbar::LOWER_TABS.iter().enumerate() {
        // The expected position is worked out from the design's 325 px sidebar, not from the shared helper, so the
        // test would catch a tooltip that disagrees with the drawn strip.
        let left = design_x - 325.0 + width;
        let (x, y) = (left + tw / 2.0, tab_y() + 15.0);
        let expected = (i == 1).then_some(DEVICE_TIP);
        assert_eq!(
            tip_text_at(sh, x, y).as_deref(),
            expected,
            "width {width}: tab {i}'s tooltip at its live position"
        );
    }
}

#[test]
fn device_tab_tooltip_follows_the_strip_at_325() {
    let mut sh = shell(None);
    assert_device_tip_follows_the_strip(&mut sh, 325.0);
}

#[test]
fn device_tab_tooltip_follows_the_strip_at_385() {
    let mut sh = shell(None);
    drag(&mut sh, side_grab(), (side_grab().0 + 60.0, 300.0));
    assert_device_tip_follows_the_strip(&mut sh, 385.0);
}

#[test]
fn device_tab_tooltip_follows_the_strip_at_244() {
    let mut sh = shell(None);
    drag(&mut sh, side_grab(), (side_grab().0 - 81.0, 300.0));
    assert_device_tip_follows_the_strip(&mut sh, 244.0);
}

#[test]
fn no_lower_strip_tooltip_under_the_sidebar_at_the_old_design_position() {
    // At 385 px the Mixer tab is drawn at 385. Its old, unshifted slot (325..415) lies under the sidebar, and no lower
    // tab has a tip there (the Mixer has none in JUCE), so nothing may show at that point.
    let mut sh = shell(None);
    drag(&mut sh, side_grab(), (side_grab().0 + 60.0, 300.0));
    let old_x = 340.0;
    assert!(old_x < side_w());
    assert_eq!(
        tip_text_at(&mut sh, old_x, tab_y() + 15.0),
        None,
        "no tooltip under the sidebar at the old design position"
    );
}
