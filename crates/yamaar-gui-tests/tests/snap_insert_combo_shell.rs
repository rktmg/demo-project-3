//! The arrangement's Snap and Insert combos, through the real input path. JUCE's `SongEditor`
//! owns both combos (`snapBox`, `insertBox`), so the arrangement must
//! open the same popups and store into the same state. Effects checked against JUCE:
//! - Snap: `MockProject::snap` rounds clip move, resize, split, range and placement beats to `snapBeats()`; Off (index 0)
//!   leaves them unrounded.
//! - Insert: `ArrangementView` creates an empty clip with `project.clipInsertLength` from the add-clip menu.
//!
//! AUTOMATED headless tests on the demo project.

use yamaar_gfx::Rect;
use yamaar_ui::app::{AppKey, StudioApp};
use yamaar_ui::arrangement::RowKind;
use yamaar_ui::clipbar::combo_rects;
use yamaar_ui::studio::clip_bar_rect;

/// JUCE `SongEditor.cpp` `snapBox.setTooltip` text (the Insert box has no JUCE tip).
const JUCE_SNAP_TIP: &str = "Arrangement Snap: clip move, resize, split, ranges and loop (the MIDI Editor has its own Note Snap)";

fn app() -> StudioApp {
    let mut a = StudioApp::new();
    a.set_show_tooltips(true);
    a.clear_history();
    a
}

fn combos() -> (Rect, Rect) {
    combo_rects(clip_bar_rect())
}

/// Opens a combo with a click and chooses item `index`, through the popup's own item rectangles.
fn choose(a: &mut StudioApp, anchor: Rect, index: usize, label: &str) {
    assert!(
        a.mouse_down(anchor.x + 5.0, anchor.y + 5.0),
        "{label} combo opens"
    );
    let entries = a.menu_entries();
    assert!(!entries.is_empty(), "{label} popup lists its choices");
    let (text, enabled, r) = entries[index].clone();
    assert!(enabled, "{label} choice {text:?} is enabled");
    let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    // `mouse_move` reports only whether a repaint is needed, so the click itself is the check
    a.mouse_move(x, y);
    assert!(a.mouse_down(x, y), "{label} choice {text:?} is clicked");
}

fn audio_clip(a: &StudioApp) -> usize {
    (0..a.studio.clips.len())
        .find(|&i| {
            let row = a.studio.clips[i].row;
            a.studio
                .tracks
                .get(row)
                .is_some_and(|t| t.kind == RowKind::Audio)
        })
        .expect("the demo project has an audio clip")
}

#[test]
fn snap_combo_opens_and_its_choice_is_stored_in_studio_state() {
    {
        let a = &mut app();
        let (snap, _) = combos();
        choose(a, snap, 5, "snap");
        assert_eq!(a.studio.snap_index, 5);
        assert_eq!(a.studio.snap_beats(), 0.25);
        assert_eq!(a.studio.clip_bar.snap, "1/16");
        // Off leaves beats unrounded (JUCE snapBeats() == 0 returns the beat)
        choose(a, snap, 0, "snap");
        assert_eq!(a.studio.snap_index, 0);
        assert_eq!(a.studio.snap(1.13), 1.13);
    }
}

#[test]
fn insert_combo_opens_and_its_choice_is_stored_in_studio_state() {
    {
        let a = &mut app();
        let (_, ins) = combos();
        choose(a, ins, 1, "insert");
        assert_eq!(a.studio.insert_index, 1);
        assert_eq!(a.studio.clip_bar.insert_length, "1/8");
        assert_eq!(yamaar_ui::studio::LENGTH_VALUES[a.studio.insert_index], 0.5);
    }
}

#[test]
fn a_dragged_clip_lands_on_the_chosen_snap() {
    {
        let a = &mut app();
        let (snap, _) = combos();
        choose(a, snap, 5, "snap"); // 1/16 = 0.25 beats
        let i = audio_clip(a);
        let r = a.clip_window_rect(i).expect("clip has a lane");
        let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        assert!(a.mouse_down(cx, cy));
        let s0 = a.studio.clips[i].start;
        let ppb = a.studio.view.ppb as f32;
        // drag by 1.13 beats: an unsnapped move would land off the 1/16 grid
        a.mouse_drag(cx + 1.13 * ppb, cy);
        a.mouse_up();
        // JUCE `snap` rounds the clip's absolute start to the grid (ArrangementView drag: project.snap(xToBeat - grab))
        let start = a.studio.clips[i].start;
        let grid = start / 0.25;
        assert!(
            (grid - grid.round()).abs() < 1e-9,
            "start {start} sits on the 1/16 grid"
        );
        assert!((start - s0).abs() > 1e-9, "the clip moved");
    }
}

/// A point on empty arrangement space whose right-click menu enables "Add audio clip here" (scanned, not hard-coded).
fn empty_audio_add_point(a: &mut StudioApp) -> (f32, f32) {
    for y in (100..760).step_by(12) {
        for x in (620..1300).step_by(40) {
            let (x, y) = (x as f32, y as f32);
            if a.context_click(x, y)
                && a.menu_entries()
                    .iter()
                    .any(|e| e.0 == "Add audio clip here" && e.1)
            {
                return (x, y);
            }
        }
    }
    panic!("no empty spot offers an enabled audio clip add");
}

/// JUCE `ArrangementView` add-clip menu creates a clip with `project.clipInsertLength`.
#[test]
fn an_insert_choice_sets_the_length_of_a_clip_added_from_the_empty_menu_in_studio() {
    let mut a = app();
    let (_, ins) = combos();
    choose(&mut a, ins, 4, "insert"); // "1 bar" = 4.0 beats
    assert_eq!(a.studio.insert_index, 4);
    let (x, y) = empty_audio_add_point(&mut a);
    assert!(a.context_click(x, y));
    let entries = a.menu_entries();
    let idx = entries
        .iter()
        .position(|e| e.0 == "Add audio clip here")
        .expect("the empty menu offers an audio clip");
    let before = a.studio.clips.len();
    let (_, _, rr) = entries[idx].clone();
    a.mouse_move(rr.x + rr.w * 0.5, rr.y + rr.h * 0.5);
    assert!(a.mouse_down(rr.x + rr.w * 0.5, rr.y + rr.h * 0.5));
    assert_eq!(a.studio.clips.len(), before + 1, "one clip added");
    let new = a.studio.clips.last().unwrap();
    assert_eq!(new.length, 4.0, "the new clip takes the Insert length");
    assert!(a.key(AppKey::Undo));
    assert_eq!(a.studio.clips.len(), before);
}

/// The add-clip menu places the clip at `snap(beat)` (JUCE `project.snap (xToBeat (p.x))`). Studio Mode here, as above.
#[test]
fn the_snap_choice_places_an_added_clip_on_its_grid_in_studio() {
    let mut a = app();
    let (snap, _) = combos();
    choose(&mut a, snap, 1, "snap"); // "1 bar" = 4 beats
    assert_eq!(a.studio.snap_index, 1);
    let (x, y) = empty_audio_add_point(&mut a);
    assert!(a.context_click(x, y));
    let idx = a
        .menu_entries()
        .iter()
        .position(|e| e.0 == "Add audio clip here")
        .expect("audio add item");
    let before = a.studio.clips.len();
    let (_, _, rr) = a.menu_entries()[idx].clone();
    a.mouse_move(rr.x + rr.w * 0.5, rr.y + rr.h * 0.5);
    assert!(a.mouse_down(rr.x + rr.w * 0.5, rr.y + rr.h * 0.5));
    assert_eq!(a.studio.clips.len(), before + 1);
    let start = a.studio.clips.last().unwrap().start;
    assert!(
        start >= 0.0 && (start / 4.0 - (start / 4.0).round()).abs() < 1e-9,
        "start {start} on the bar grid"
    );
}

#[test]
fn the_snap_tip_matches_juce_and_insert_has_only_the_studio_tip() {
    {
        let a = &mut app();
        let (snap, ins) = combos();
        a.mouse_move(snap.x + 5.0, snap.y + 5.0);
        a.tick(0.7);
        let shown = a.tooltip_now().map(|t| t.2);
        assert_eq!(shown.as_deref(), Some(JUCE_SNAP_TIP));
        a.mouse_move(ins.x + 5.0, ins.y + 5.0);
        a.tick(0.7);
        let shown = a.tooltip_now().map(|t| t.2);
        assert!(shown.is_some(), "Studio keeps its Insert tip");
    }
}

/// Adds an audio clip from the empty-space menu and returns its start and length.
fn add_clip(a: &mut StudioApp, at: (f32, f32)) -> (f64, f64) {
    assert!(a.context_click(at.0, at.1));
    let (_, _, r) = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Add audio clip here")
        .expect("audio add item");
    let before = a.studio.clips.len();
    a.mouse_move(r.x + r.w * 0.5, r.y + r.h * 0.5);
    assert!(a.mouse_down(r.x + r.w * 0.5, r.y + r.h * 0.5));
    a.mouse_up();
    assert_eq!(a.studio.clips.len(), before + 1, "one clip added");
    let c = a.studio.clips.last().unwrap();
    let got = (c.start, c.length);
    assert!(a.key(AppKey::Undo));
    got
}

#[test]
fn every_insert_length_and_snap_grid_applies_to_an_added_clip() {
    let mut a = app();
    let (snap, ins) = combos();
    let at = empty_audio_add_point(&mut a);
    a.key(AppKey::Escape);
    for index in 0..yamaar_ui::studio::LENGTH_VALUES.len() {
        choose(&mut a, ins, index, "insert");
        a.mouse_up();
        let (_, length) = add_clip(&mut a, at);
        assert_eq!(length, yamaar_ui::studio::LENGTH_VALUES[index], "{index}");
    }
    choose(&mut a, snap, 0, "snap");
    a.mouse_up();
    let (clicked, _) = add_clip(&mut a, at);
    for index in 1..6 {
        choose(&mut a, snap, index, "snap");
        a.mouse_up();
        let grid = a.studio.snap_beats();
        let (start, _) = add_clip(&mut a, at);
        assert!(
            (start / grid - (start / grid).round()).abs() < 1e-9 && (start - clicked).abs() <= grid,
            "snap {index}: {start} on a grid of {grid} near {clicked}"
        );
    }
}
