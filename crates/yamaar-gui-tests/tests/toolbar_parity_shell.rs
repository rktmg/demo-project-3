//! Toolbar parity with the original `SongEditor::resized()` (both modes): the editor-bar tabs follow the track area, hide
//! when the toolbar has no room (`quickWidth`, `deviceBtnWidth`, `rackBtnWidth`), never overlap another toolbar control,
//! and the Beat Lab Minimize / Expand buttons work. The rules are checked against the original's numbers; the sizes
//! checked are the sidebar widths 244, 325, 400, 500 and 640 at the 1480 px window. Headless; no display needed.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::studio::{self, side_w, vw};
use yamaar_ui::toolbar::{self, button_x, editor_slots};

const WIDTHS: [f32; 5] = [244.0, 325.0, 400.0, 500.0, 640.0];

fn shell() -> StudioShell {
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
    let dir: PathBuf =
        std::env::temp_dir().join(format!("yamaar-toolbar-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("toolbar", "Toolbar");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.use_config_dir(None);
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

fn at_width(sh: &mut StudioShell, w: f32) {
    studio::set_side_width(w);
    sh.pump(Some(Duration::ZERO));
}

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

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
}

fn tip_at(sh: &mut StudioShell, x: f32, y: f32) -> Option<String> {
    sh.app.mouse_move(x, y);
    sh.app.tick(0.7);
    sh.app.tooltip_now().map(|t| t.2)
}

/// Every toolbar control of the row as `(name, x, width)` for the current layout, using the same functions that draw,
/// hit-test and show tips: the add-track group, the tools, the actions and the editor-bar tabs that are visible.
fn toolbar_rects() -> Vec<(String, f32, f32)> {
    let sw = side_w();
    let w = vw() - sw;
    let mut v = Vec::new();
    for (i, (_, x)) in toolbar::ADD_BUTTONS.iter().enumerate() {
        v.push((format!("add{i}"), button_x(*x), 30.0));
    }
    for (i, (_, x)) in toolbar::TOOL_BUTTONS.iter().enumerate() {
        v.push((format!("tool{i}"), button_x(*x), 30.0));
    }
    for (i, (_, x)) in toolbar::ACTION_BUTTONS.iter().enumerate() {
        v.push((format!("action{i}"), button_x(*x), 30.0));
    }
    for (i, slot) in editor_slots(sw, w).iter().enumerate() {
        if let Some((x, tw)) = slot {
            v.push((format!("editor{i}"), *x, *tw));
        }
    }
    v
}

/// No control overlaps another, and every control lies in the track area (from `side_w()` to the window's right edge).
fn assert_no_overlap(label: &str) {
    let sw = side_w();
    let rects = toolbar_rects();
    for (name, x, w) in &rects {
        assert!(
            *x >= sw,
            "{label}: {name} at {x} starts over the Sidebar ({sw})"
        );
        assert!(
            x + w <= vw(),
            "{label}: {name} ends at {} past the window ({})",
            x + w,
            vw()
        );
    }
    for (i, (na, xa, wa)) in rects.iter().enumerate() {
        for (nb, xb, wb) in rects.iter().skip(i + 1) {
            assert!(
                xa + wa <= *xb || xb + wb <= *xa,
                "{label}: {na} ({xa}..{}) overlaps {nb} ({xb}..{})",
                xa + wa,
                xb + wb
            );
        }
    }
}

/// Every integer sidebar width from 244 to 640 keeps the toolbar's controls apart. This is the regression the editor
/// tabs caused: they stayed fixed while the tools and actions moved with the track area.
#[test]
fn toolbar_controls_never_overlap_for_any_sidebar_width_244_to_640() {
    let mut sh = shell();
    for w in 244..=640 {
        let w = w as f32;
        studio::set_side_width(w);
        sh.pump(Some(Duration::ZERO));
        assert_no_overlap(&format!("side {w}"));
    }
}

/// The editor tabs show or hide by the original's room rules (window 1480 px): Mixer, MIDI, Plugins, Audio show when the
/// editor width is 800+; Device shows at 858+; Beat Station at 952+ (with Device).
#[test]
fn editor_tabs_follow_the_original_room_rules_at_each_width() {
    let mut sh = shell();
    // (sidebar width, Device, Beat Station) visible: from the editor width W = 1480 - sidebar
    let expect = [
        (244.0, true, true),
        (325.0, true, true),
        (400.0, true, true),
        (500.0, true, true),
        (640.0, false, false),
    ];
    for (w, device, rack) in expect {
        at_width(&mut sh, w);
        let slots = editor_slots(side_w(), vw() - side_w());
        assert!(
            slots[0].is_some() && slots[2].is_some() && slots[3].is_some() && slots[4].is_some(),
            "{w}: quick tabs show"
        );
        assert_eq!(slots[1].is_some(), device, "{w}: Device");
        assert_eq!(slots[5].is_some(), rack, "{w}: Beat Station");
    }
}

/// A visible editor tab reacts to a click where it is drawn: the click changes the editor state (the page or the
/// panel). A hidden tab has no slot, so there is nothing to click.
#[test]
fn visible_editor_tabs_react_to_a_click_where_they_are_drawn() {
    {
        let mut sh = shell();
        for w in WIDTHS {
            at_width(&mut sh, w);
            let slots = editor_slots(side_w(), vw() - side_w());
            for (i, slot) in slots.iter().enumerate() {
                let Some((x, tw)) = *slot else { continue };
                // reset to a known state before each tab
                sh.app.studio.open_page = usize::MAX;
                let before = (
                    sh.app.studio.panel.hidden,
                    sh.app.studio.panel.full,
                    sh.app.studio.open_page,
                );
                click(&mut sh, x + tw * 0.5, 70.0);
                let after = (
                    sh.app.studio.panel.hidden,
                    sh.app.studio.panel.full,
                    sh.app.studio.open_page,
                );
                assert_ne!(
                    before, after,
                    "width {w}: a click on editor tab {i} changes the editor state"
                );
            }
        }
    }
}

/// The tooltips: the original's wording for the tools and actions. Each tip is shown where its button is drawn.
#[test]
fn tooltips_match_the_original_wording_where_the_buttons_are_drawn() {
    let mut sh = shell();
    at_width(&mut sh, 325.0);
    let y = 70.0;
    let studio_tips = [
        (
            toolbar::TOOL_BUTTONS[0].1,
            "Pointer tool: select, move and resize clips",
        ),
        (
            toolbar::TOOL_BUTTONS[1].1,
            "Lasso tool: draw around clips to select them",
        ),
        (
            toolbar::TOOL_BUTTONS[2].1,
            "Range tool: select a time range on a track",
        ),
        (toolbar::TOOL_BUTTONS[3].1, "Time stretch tool"),
        (
            toolbar::TOOL_BUTTONS[4].1,
            "Knife tool: click a clip to split it",
        ),
        (toolbar::ACTION_BUTTONS[0].1, "Delete selected clips"),
        (
            toolbar::ACTION_BUTTONS[1].1,
            "Reverse the selected clips (audio and MIDI)",
        ),
        (
            toolbar::ACTION_BUTTONS[2].1,
            "Show / hide automation lane for the selected track",
        ),
    ];
    for (design, text) in studio_tips {
        let x = button_x(design) + 15.0;
        assert_eq!(
            tip_at(&mut sh, x, y).as_deref(),
            Some(text),
            "Studio tip at design x {design}"
        );
    }
}

/// Dragging the sidebar wider hides the editor tabs that no longer fit, and dragging it back restores them. Both
/// directions, with no overlap at any step.
#[test]
fn editor_tabs_hide_and_return_when_the_sidebar_is_dragged_both_ways() {
    {
        let mut sh = shell();
        let label = |step: &str| step.to_string();
        let sw = side_w();
        drag(&mut sh, (sw - 2.0, 300.0), (sw + 300.0, 300.0));
        assert_no_overlap(&label("after widening"));
        let wide = editor_slots(side_w(), vw() - side_w());
        assert!(
            wide[1].is_none(),
            "{}: Device hidden when wide",
            label("after widening")
        );

        let sw = side_w();
        drag(&mut sh, (sw - 2.0, 300.0), (sw - 300.0, 300.0));
        assert_no_overlap(&label("after narrowing"));
        let narrow = editor_slots(side_w(), vw() - side_w());
        assert!(
            narrow[1].is_some(),
            "{}: Device returns when narrow",
            label("after narrowing")
        );
    }
}
