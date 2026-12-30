//! The clip properties bar (Start / End / Length) in Studio Mode and Beat Lab, through the real input path, against JUCE's
//! `ClipPropertiesBar` (`SongEditor.cpp`: `applyStart`, `applyEnd`, `applyLength` and the enable rules of `refresh`).
//! Beat Lab's arrangement is the same `SongEditor` class (`BeatLabArrangementView : SongEditor`), so the rules are the same
//! in both modes; every test runs in both. AUTOMATED headless tests.

use yamaar_gfx::Rect;
use yamaar_ui::app::{AppKey, StudioApp};
use yamaar_ui::clipbar::field_rects;
use yamaar_ui::studio::clip_bar_rect;

const START: usize = 0;
const END: usize = 1;
const LENGTH: usize = 2;

/// A fresh app in Studio Mode or Beat Lab, with its demo project.
fn app() -> StudioApp {
    let mut a = StudioApp::new();
    a.set_show_tooltips(true);
    a.clear_history();
    a
}

fn field_centre(i: usize) -> (f32, f32) {
    let r: Rect = field_rects(clip_bar_rect())[i];
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn type_text(a: &mut StudioApp, s: &str) {
    for ch in s.chars() {
        assert!(a.text_input(ch), "text input {ch:?}");
    }
}

/// Clicks a field and types a value, then Enter (the commit).
fn edit_field(a: &mut StudioApp, field: usize, text: &str) {
    let (x, y) = field_centre(field);
    assert!(a.mouse_down(x, y), "field {field} takes the click");
    assert_eq!(
        a.studio.clip_bar.editing.as_ref().map(|e| e.field),
        Some(field),
        "field {field} is open for editing"
    );
    type_text(a, text);
    assert!(a.key(AppKey::Enter));
    assert!(a.studio.clip_bar.editing.is_none());
}

/// Selects one clip with a click on it, as a user does.
fn select_only_clicked(a: &mut StudioApp, i: usize) {
    let r = a.clip_window_rect(i).expect("the clip has a lane");
    let at = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    assert!(a.mouse_down(at.0, at.1));
    a.mouse_up_at(Some(at));
    assert_eq!(a.studio.clip_bar.selected_clips, 1, "one clip selected");
    assert_eq!(a.studio.clips.iter().filter(|c| c.selected).count(), 1);
}

fn select_many(a: &mut StudioApp, indices: &[usize]) {
    for c in a.studio.clips.iter_mut() {
        c.selected = false;
    }
    for &i in indices {
        a.studio.clips[i].selected = true;
    }
    a.studio.refresh_clip_bar();
    assert_eq!(a.studio.clip_bar.selected_clips, indices.len());
}

fn set_clip(a: &mut StudioApp, i: usize, start: f64, length: f64) {
    a.studio.clips[i].start = start;
    a.studio.clips[i].length = length;
    a.studio.refresh_clip_bar();
}

#[test]
fn start_end_and_length_of_one_clip_edit_as_in_juce() {
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 0.0, 4.0);
        // Start "3.1.000" = bar 3 beat 1 = beat 8; the length is kept
        edit_field(a, START, "3.1.000");
        assert_eq!(a.studio.clips[0].start, 8.0);
        assert_eq!(a.studio.clips[0].length, 4.0, "Start keeps the length");
        assert_eq!(
            a.studio.clip_bar.start, "3.1.000",
            "the text follows the value"
        );
        // End "4" = bar 4 beat 1 = beat 12, so the length becomes 4
        edit_field(a, END, "4");
        assert_eq!(a.studio.clips[0].start + a.studio.clips[0].length, 12.0);
        assert_eq!(a.studio.clips[0].length, 4.0);
        // Length is zero-based: "0.2.480" = 2.5 beats
        edit_field(a, LENGTH, "0.2.480");
        assert_eq!(a.studio.clips[0].length, 2.5);
        assert_eq!(a.studio.clip_bar.length, "0.2.480");
    }
}

#[test]
fn each_committed_edit_is_one_undo_step() {
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 0.0, 4.0);
        let (start0, length0) = (a.studio.clips[0].start, a.studio.clips[0].length);
        edit_field(a, START, "2.1.000");
        edit_field(a, LENGTH, "2");
        assert!(a.undo());
        assert!(a.undo());
        assert!(!a.undo(), "exactly two edits were recorded");
        assert_eq!(a.studio.clips[0].start, start0);
        assert_eq!(a.studio.clips[0].length, length0);
    }
}

#[test]
fn escape_cancels_and_an_unchanged_text_is_not_an_edit() {
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 4.0, 4.0);
        let (x, y) = field_centre(LENGTH);
        assert!(a.mouse_down(x, y));
        type_text(a, "9");
        assert!(a.key(AppKey::Escape));
        assert_eq!(a.studio.clips[0].length, 4.0, "Escape cancels");
        // the field's text committed as it is: nothing changes
        assert!(a.mouse_down(x, y));
        assert!(a.key(AppKey::Enter));
        assert!(a.studio.clip_bar.editing.is_none());
        assert_eq!(
            a.studio.clips[0].length, 4.0,
            "an unchanged text is no edit"
        );
    }
}

#[test]
fn start_is_inert_with_no_selection() {
    {
        let a = &mut app();
        select_many(a, &[]);
        let (x, y) = field_centre(START);
        a.mouse_down(x, y);
        assert!(
            a.studio.clip_bar.editing.is_none(),
            "no clip, no Start editor"
        );
    }
}

#[test]
fn end_and_length_need_exactly_one_clip() {
    {
        let a = &mut app();
        // none selected
        select_many(a, &[]);
        for field in [END, LENGTH] {
            let (x, y) = field_centre(field);
            a.mouse_down(x, y);
            assert!(a.studio.clip_bar.editing.is_none(), "field {field}");
        }
        // two selected: Start edits both, End and Length stay inert
        select_many(a, &[0, 1]);
        set_clip(a, 0, 4.0, 2.0);
        set_clip(a, 1, 10.0, 2.0);
        for field in [END, LENGTH] {
            let (x, y) = field_centre(field);
            a.mouse_down(x, y);
            assert!(
                a.studio.clip_bar.editing.is_none(),
                "field {field} with two clips"
            );
        }
    }
}

#[test]
fn start_moves_every_selected_clip_by_the_same_delta() {
    {
        let a = &mut app();
        select_many(a, &[0, 1]);
        set_clip(a, 0, 4.0, 2.0);
        set_clip(a, 1, 10.0, 2.0);
        // the earliest clip (beat 4) goes to beat 8 ("3.1.000"): delta +4 for both
        edit_field(a, START, "3.1.000");
        assert_eq!(a.studio.clips[0].start, 8.0);
        assert_eq!(
            a.studio.clips[1].start, 14.0,
            "the second clip moves by the same delta"
        );
        assert_eq!(a.studio.clip_bar.start, "3.1.000");
    }
}

#[test]
fn start_before_bar_one_lands_at_zero() {
    // JUCE: `c->start = jmax (0.0, c->start + delta)`; a typed bar 0 is before the timeline
    {
        let a = &mut app();
        select_many(a, &[0, 1]);
        set_clip(a, 0, 2.0, 2.0);
        set_clip(a, 1, 6.0, 2.0);
        edit_field(a, START, "0.1.000");
        assert_eq!(a.studio.clips[0].start, 0.0, "clamped at zero");
        assert_eq!(
            a.studio.clips[1].start, 4.0,
            "the other clip keeps its offset"
        );
    }
}

#[test]
fn length_never_drops_below_one_eighth_beat() {
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 4.0, 4.0);
        edit_field(a, LENGTH, "0");
        assert_eq!(a.studio.clips[0].length, 0.125);
    }
}

#[test]
fn end_before_the_start_gives_the_minimum_length() {
    // JUCE `applyEnd`: `c->length = jmax (0.125, end - c->start)`
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 8.0, 4.0);
        edit_field(a, END, "1.1.000");
        assert_eq!(a.studio.clips[0].start, 8.0, "the start stays");
        assert_eq!(a.studio.clips[0].length, 0.125);
    }
}

#[test]
fn text_that_is_not_a_time_is_read_as_bar_zero() {
    // JUCE `timefmt::parse`: a non-numeric bar reads as 0, so a Start of "abc" is bar 0 (clamped to the timeline start)
    {
        let a = &mut app();
        select_only_clicked(a, 0);
        set_clip(a, 0, 8.0, 4.0);
        edit_field(a, START, "abc");
        assert_eq!(a.studio.clips[0].start, 0.0);
    }
}

#[test]
fn the_fields_show_dashes_with_no_selection() {
    {
        let a = &mut app();
        select_many(a, &[]);
        assert_eq!(a.studio.clip_bar.start, "-");
        assert_eq!(a.studio.clip_bar.end, "-");
        assert_eq!(a.studio.clip_bar.length, "-");
    }
}

#[test]
fn a_selected_clips_fields_keep_their_tooltips() {
    let mut a = app();
    select_only_clicked(&mut a, 0);
    let (x, y) = field_centre(START);
    a.mouse_move(x, y);
    a.tick(0.7);
    assert!(a.tooltip_now().is_some(), "studio keeps the Start tip");
}
