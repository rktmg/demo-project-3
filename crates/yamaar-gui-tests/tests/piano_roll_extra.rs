//! MIDI Editor extras through the real shell: properties row, Scale Snap, horizontal scroll / zoom, audition queue,
//! keyboard hover, and the Window menu's Minimize / Maximize.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::{AppKey, WindowCaps};
use yamaar_ui::appmenu::{cmd, is_enabled, MenuRequest};
use yamaar_ui::pianoroll::{editor_geometry, prop_field_rect, toolbar_rect, TbItem, KEY_H};
use yamaar_ui::studio::{editor_clip_index, lower_zone_rect};

fn rig() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.app.studio.open_page = 2;
    sh.app.studio.piano.scroll_y = (127 - 72) as f32 * KEY_H + 1.0;
    sh.pump(Some(Duration::ZERO));
    sh
}
fn ci(sh: &StudioShell) -> usize {
    editor_clip_index(&sh.app.studio).expect("a MIDI clip")
}
fn click(sh: &mut StudioShell, p: (f32, f32)) {
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
}
fn field_point(i: usize) -> (f32, f32) {
    let z = lower_zone_rect();
    let r = prop_field_rect(i);
    (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5)
}

#[test]
fn properties_row_edits_the_selected_note_in_one_undo_step() {
    let mut sh = rig();
    let c = ci(&sh);
    sh.app.studio.clips[c].notes.clear();
    sh.app.studio.piano.selected.clear();
    // no selection: the pitch field is not editable
    click(&mut sh, field_point(3));
    assert!(sh.app.studio.piano.field.is_none());
    // add one note directly and select it
    let mut n = sh.app.studio.clips[c].notes.first().cloned();
    if n.is_none() {
        // build one by the draw tool
        let g = editor_geometry(lower_zone_rect()).grid;
        let pe = &sh.app.studio.piano;
        let y = g.y + (pe.top_pitch() - 69) as f32 * KEY_H + 2.0 - pe.scroll_off() + KEY_H * 0.5;
        let x0 = g.x + (0.01 * pe.ppb) as f32;
        let x1 = g.x + (1.0 * pe.ppb) as f32;
        sh.app.mouse_down(x0, y);
        sh.app.mouse_drag(x1, y);
        sh.app.mouse_up_at(Some((x1, y)));
        n = sh.app.studio.clips[c].notes.first().cloned();
    }
    assert!(n.is_some(), "a note exists");
    sh.app.studio.piano.selected = vec![0];
    sh.pump(Some(Duration::ZERO));
    let before = sh.app.studio.clips[c].notes[0].pitch;
    click(&mut sh, field_point(3));
    assert!(sh.app.studio.piano.field.is_some(), "the pitch field opens");
    for ch in "72".chars() {
        sh.app.text_input(ch);
    }
    sh.app.key(AppKey::Enter);
    assert!(sh.app.studio.piano.field.is_none());
    assert_eq!(sh.app.studio.clips[c].notes[0].pitch, 72);
    sh.app.key(AppKey::Undo);
    assert_eq!(
        sh.app.studio.clips[c].notes[0].pitch, before,
        "one undo step"
    );
    // Escape drops the typed value
    click(&mut sh, field_point(3));
    sh.app.text_input('9');
    sh.app.key(AppKey::Escape);
    assert_eq!(sh.app.studio.clips[c].notes[0].pitch, before);
}

#[test]
fn scale_snap_button_toggles_and_scroll_zoom_are_clamped() {
    let mut sh = rig();
    let z = lower_zone_rect();
    let r = toolbar_rect(TbItem::ScaleSnap);
    let was = sh.app.studio.piano.scale_snap;
    click(&mut sh, (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5));
    assert_eq!(sh.app.studio.piano.scale_snap, !was);
    // scroll never goes negative and is bounded above
    sh.app.piano_set_scroll(-50.0, sh.app.studio.piano.scroll_y);
    assert_eq!(sh.app.studio.piano.scroll_x, 0.0);
    sh.app.piano_set_scroll(1.0e9, sh.app.studio.piano.scroll_y);
    let max = sh.app.studio.piano.scroll_x;
    assert!(max > 0.0 && max < 1.0e9);
    // zoom is clamped to 8..480 pixels per beat
    sh.app.piano_set_zoom(10_000.0);
    assert_eq!(sh.app.studio.piano.ppb, 480.0);
    sh.app.piano_set_zoom(0.1);
    assert_eq!(sh.app.studio.piano.ppb, 8.0);
}

#[test]
fn wheel_scrolls_horizontally_with_shift_and_zooms_with_ctrl() {
    let mut sh = rig();
    let g = editor_geometry(lower_zone_rect()).grid;
    let (x, y) = (g.x + 50.0, g.y + 50.0);
    let s0 = sh.app.studio.piano.scroll_x;
    sh.app.shift = true;
    sh.app.wheel(x, y, 0.0, 1.0);
    sh.app.shift = false;
    assert!(sh.app.studio.piano.scroll_x > s0, "shift+wheel moves right");
    let p0 = sh.app.studio.piano.ppb;
    sh.app.ctrl = true;
    sh.app.wheel(x, y, 0.0, -1.0);
    sh.app.ctrl = false;
    assert!(sh.app.studio.piano.ppb > p0, "ctrl+wheel up zooms in");
}

#[test]
fn keyboard_click_auditions_and_always_queues_the_note_off() {
    let mut sh = rig();
    sh.app.studio.piano.audition = true;
    let _ = sh.app.take_audition_notes();
    let kb = editor_geometry(lower_zone_rect()).keyboard;
    let p = (kb.x + kb.w * 0.5, kb.y + 20.0);
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
    let q = sh.app.take_audition_notes();
    assert_eq!(q.len(), 2, "{q:?}");
    assert!(q[0].on && q[0].velocity > 0);
    assert!(!q[1].on && q[1].pitch == q[0].pitch);
    // audition off: nothing is queued
    sh.app.studio.piano.audition = false;
    sh.app.mouse_down(p.0, p.1 + KEY_H * 3.0);
    sh.app.mouse_up_at(Some((p.0, p.1 + KEY_H * 3.0)));
    assert!(sh.app.take_audition_notes().is_empty());
}

#[test]
fn keyboard_hover_tracks_the_pointer() {
    let mut sh = rig();
    let kb = editor_geometry(lower_zone_rect()).keyboard;
    sh.app.mouse_move(kb.x + 10.0, kb.y + 20.0);
    assert!(sh.app.studio.piano.hover_pitch.is_some());
    sh.app.mouse_move(kb.x + kb.w + 200.0, kb.y + 20.0);
    assert!(sh.app.studio.piano.hover_pitch.is_none());
}

#[test]
fn window_menu_minimize_and_maximize_follow_the_window_caps() {
    let mut sh = rig();
    sh.app.window_caps = WindowCaps::default();
    let st = sh.app.menu_state();
    assert!(!is_enabled(cmd::WIN_MINIMIZE, &st, &sh.app.menu_hooks()));
    assert!(!is_enabled(cmd::WIN_MAXIMIZE, &st, &sh.app.menu_hooks()));
    sh.app.menu_command(cmd::WIN_MINIMIZE);
    assert!(sh.app.take_menu_requests().is_empty());
    sh.app.window_caps = WindowCaps {
        minimize: true,
        maximize: true,
        maximised: false,
        minimize_available: true,
        custom_titlebar: false,
    };
    let st = sh.app.menu_state();
    assert!(is_enabled(cmd::WIN_MINIMIZE, &st, &sh.app.menu_hooks()));
    assert!(is_enabled(cmd::WIN_MAXIMIZE, &st, &sh.app.menu_hooks()));
    sh.app.menu_command(cmd::WIN_MINIMIZE);
    sh.app.menu_command(cmd::WIN_MAXIMIZE);
    assert_eq!(
        sh.app.take_menu_requests(),
        vec![MenuRequest::Minimize, MenuRequest::ToggleMaximize]
    );
}
