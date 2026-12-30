//! MIDI Editor note editing through the real shell: tools, move / resize / marquee, delete, copy / paste, transpose, nudge,
//! quantize, undo. Positions come from the editor's own geometry.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::app::PianoKey as K;
use yamaar_ui::pianoroll::{editor_geometry, KEY_H};
use yamaar_ui::studio::{editor_clip_index, lower_zone_rect};

fn rig() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.app.studio.open_page = 2;
    sh.app.studio.piano.scroll_y = (127 - 72) as f32 * KEY_H + 1.0; // pitches 72..66 are in view
    sh.pump(Some(Duration::ZERO));
    sh
}
fn ci(sh: &StudioShell) -> usize {
    editor_clip_index(&sh.app.studio).expect("a MIDI clip")
}
fn notes(sh: &StudioShell) -> Vec<(i32, f64, f64)> {
    let c = ci(sh);
    sh.app.studio.clips[c]
        .notes
        .iter()
        .map(|n| (n.pitch, n.start, n.length))
        .collect()
}
/// Point inside the grid for a beat and a pitch.
fn at(sh: &StudioShell, beat: f64, pitch: i32) -> (f32, f32) {
    let g = editor_geometry(lower_zone_rect()).grid;
    let pe = &sh.app.studio.piano;
    (
        g.x + (beat * pe.ppb) as f32,
        g.y + (pe.top_pitch() - pitch) as f32 * KEY_H + 2.0 - pe.scroll_off() + KEY_H * 0.5,
    )
}
fn press(sh: &mut StudioShell, p: (f32, f32)) {
    sh.app.mouse_down(p.0, p.1);
}
fn drag_to(sh: &mut StudioShell, p: (f32, f32)) {
    sh.app.mouse_drag(p.0, p.1);
}
fn release(sh: &mut StudioShell, p: (f32, f32)) {
    sh.app.mouse_up_at(Some(p));
}
fn clear(sh: &mut StudioShell) {
    let c = ci(sh);
    sh.app.studio.clips[c].notes.clear();
    sh.app.studio.piano.selected.clear();
}
fn draw(sh: &mut StudioShell, beat: f64, pitch: i32, len_beats: f64) {
    let a = at(sh, beat + 0.01, pitch);
    press(sh, a);
    let b = at(sh, beat + len_beats, pitch);
    drag_to(sh, b);
    release(sh, b);
}

#[test]
fn draw_tool_adds_a_snapped_note_and_dragging_sizes_it() {
    let mut sh = rig();
    clear(&mut sh);
    assert_eq!(sh.app.studio.piano.tool, 0);
    draw(&mut sh, 1.0, 68, 1.0);
    let n = notes(&sh);
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].0, 68);
    assert!(
        (n[0].1 - 1.0).abs() < 1e-9,
        "start snaps to the 1/16 grid: {:?}",
        n
    );
    assert!((n[0].2 - 1.0).abs() < 1e-9, "dragged length: {:?}", n);
    // a plain click uses the insert length
    let a = at(&sh, 3.0, 71);
    press(&mut sh, a);
    release(&mut sh, a);
    let n = notes(&sh);
    assert_eq!(n.len(), 2);
    assert!((n[1].2 - 0.5).abs() < 1e-9);
}

#[test]
fn one_gesture_is_one_undo_step() {
    let mut sh = rig();
    clear(&mut sh);
    sh.app.remember_for_undo();
    draw(&mut sh, 0.0, 68, 1.0);
    assert_eq!(notes(&sh).len(), 1);
    assert!(sh.app.undo());
    assert_eq!(notes(&sh).len(), 0);
    assert!(sh.app.redo());
    assert_eq!(notes(&sh).len(), 1);
}

#[test]
fn select_moves_with_the_grid_and_changes_pitch() {
    let mut sh = rig();
    clear(&mut sh);
    draw(&mut sh, 1.0, 68, 1.0);
    sh.app.studio.piano.tool = 1;
    let a = at(&sh, 1.5, 68);
    press(&mut sh, a);
    let b = at(&sh, 2.5, 70);
    drag_to(&mut sh, b);
    release(&mut sh, b);
    let n = notes(&sh);
    assert_eq!(n[0].0, 70);
    assert!((n[0].1 - 2.0).abs() < 1e-9, "{:?}", n);
    assert!((n[0].2 - 1.0).abs() < 1e-9);
}

#[test]
fn right_edge_resizes_and_marquee_selects() {
    let mut sh = rig();
    clear(&mut sh);
    draw(&mut sh, 1.0, 68, 2.0);
    draw(&mut sh, 5.0, 66, 1.0);
    sh.app.studio.piano.tool = 1;
    let edge = at(&sh, 2.97, 68);
    press(&mut sh, edge);
    let to = at(&sh, 4.0, 68);
    drag_to(&mut sh, to);
    release(&mut sh, to);
    let n = notes(&sh);
    assert!((n[0].2 - 3.0).abs() < 0.26, "resized: {:?}", n);
    // marquee over the empty area around the second note only
    sh.app.studio.piano.selected.clear();
    let a = at(&sh, 4.8, 67);
    press(&mut sh, a);
    let b = at(&sh, 6.5, 66);
    drag_to(&mut sh, b);
    release(&mut sh, b);
    assert_eq!(sh.app.studio.piano.selected, vec![1]);
}

#[test]
fn erase_tool_and_delete_key_remove_notes() {
    let mut sh = rig();
    clear(&mut sh);
    draw(&mut sh, 1.0, 68, 1.0);
    draw(&mut sh, 3.0, 70, 1.0);
    draw(&mut sh, 5.0, 71, 1.0);
    sh.app.studio.piano.tool = 2;
    let a = at(&sh, 1.5, 68);
    press(&mut sh, a);
    release(&mut sh, a);
    assert_eq!(notes(&sh).len(), 2);
    sh.app.studio.piano.tool = 1;
    let a = at(&sh, 3.5, 70);
    press(&mut sh, a);
    release(&mut sh, a);
    assert!(sh.app.piano_key(K::Delete, false, false, false));
    let n = notes(&sh);
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].0, 71);
}

#[test]
fn keys_transpose_nudge_copy_paste_and_select_all() {
    let mut sh = rig();
    clear(&mut sh);
    draw(&mut sh, 1.0, 68, 1.0);
    assert!(sh.app.piano_key(K::Up, false, false, false));
    assert_eq!(notes(&sh)[0].0, 69);
    assert!(sh.app.piano_key(K::Down, true, false, false));
    assert_eq!(notes(&sh)[0].0, 57);
    assert!(sh.app.piano_key(K::Right, false, false, false));
    assert!((notes(&sh)[0].1 - 1.25).abs() < 1e-9);
    assert!(sh.app.piano_key(K::Char('c'), false, true, false));
    assert!(sh.app.piano_key(K::Char('v'), false, true, false));
    assert_eq!(notes(&sh).len(), 2);
    assert!(sh.app.piano_key(K::Char('a'), false, true, false));
    assert_eq!(sh.app.studio.piano.selected.len(), 2);
    assert!(sh.app.piano_key(K::Char('3'), false, false, false));
    assert_eq!(sh.app.studio.piano.tool, 2);
}

#[test]
fn slice_tool_splits_a_note_at_the_grid() {
    let mut sh = rig();
    clear(&mut sh);
    draw(&mut sh, 1.0, 68, 2.0);
    sh.app.studio.piano.tool = 3;
    let a = at(&sh, 2.0, 68);
    press(&mut sh, a);
    release(&mut sh, a);
    let n = notes(&sh);
    assert_eq!(n.len(), 2);
    assert!(
        (n[0].2 - 1.0).abs() < 1e-9 && (n[1].1 - 2.0).abs() < 1e-9,
        "{:?}",
        n
    );
}

#[test]
fn quantize_key_snaps_to_the_grid_and_keys_ignored_when_unfocused() {
    let mut sh = rig();
    clear(&mut sh);
    let c = ci(&sh);
    sh.app.studio.clips[c]
        .notes
        .push(yamaar_ui::arrangement::MidiNote {
            pitch: 68,
            start: 1.07,
            length: 0.5,
            velocity: 0.8,
        });
    sh.app.studio.piano.selected = vec![0];
    sh.app.studio.piano.focused = true;
    assert!(sh.app.piano_key(K::Char('q'), false, false, false));
    assert!((notes(&sh)[0].1 - 1.0).abs() < 1e-9, "{:?}", notes(&sh));
    sh.app.studio.piano.focused = false;
    assert!(!sh.app.piano_key(K::Up, false, false, false));
}

#[test]
fn chord_tool_adds_a_stack() {
    let mut sh = rig();
    clear(&mut sh);
    sh.app.studio.piano.tool = 4;
    let a = at(&sh, 2.0, 68);
    press(&mut sh, a);
    release(&mut sh, a);
    let n = notes(&sh);
    assert!(n.len() >= 3, "a chord: {:?}", n);
    assert!(n.iter().all(|x| (x.1 - 2.0).abs() < 1e-9));
}
