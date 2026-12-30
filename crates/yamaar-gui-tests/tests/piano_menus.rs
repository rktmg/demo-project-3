//! The MIDI Editor's Velocity / Chords / Tools / View menus through the real mouse path. AUTOMATED headless.
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::pianoroll::{toolbar_rect, TbItem};
use yamaar_ui::studio::{editor_clip_index, lower_zone_rect};

fn rig() -> (StudioShell, usize) {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.app.studio.open_page = 2;
    sh.pump(Some(Duration::ZERO));
    let c = editor_clip_index(&sh.app.studio).expect("a MIDI clip");
    let mk = |_id: i32, pitch, start| yamaar_ui::arrangement::MidiNote {
        pitch,
        start,
        length: 0.5,
        velocity: 80.0 / 127.0,
    };
    let notes = vec![mk(1, 60, 0.0), mk(2, 64, 1.0), mk(3, 67, 2.0)];
    sh.app.studio.clips[c].notes = notes.clone();
    // the first edit of an opened editor fixes its target (and drops the selection); do it once here
    open(&mut sh, TbItem::Velocity);
    pick(&mut sh, "Set to 64");
    sh.app.studio.clips[c].notes = notes;
    sh.app.studio.piano.selected.clear();
    sh.app.clear_history();
    (sh, c)
}

fn open(sh: &mut StudioShell, item: TbItem) {
    let z = lower_zone_rect();
    let r = toolbar_rect(item);
    let p = (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    sh.app.mouse_down(p.0, p.1);
    sh.app.mouse_up_at(Some(p));
}

fn pick(sh: &mut StudioShell, text: &str) {
    let (_, enabled, r) = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|(t, _, _)| t == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    assert!(enabled, "{text} is disabled");
    sh.app.mouse_down(r.x + r.w * 0.5, r.y + r.h * 0.5);
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn every_enabled_entry_of_the_four_menus_does_something() {
    for item in [
        TbItem::Velocity,
        TbItem::Chords,
        TbItem::Tools,
        TbItem::View,
    ] {
        let (mut sh, _) = rig();
        sh.app.studio.piano.selected = vec![0, 1];
        open(&mut sh, item);
        let entries = sh.app.menu_entries();
        assert!(entries.len() > 3, "{item:?} opens a menu");
        for (text, enabled, _) in entries {
            if !enabled {
                continue;
            }
            let (mut sh, c) = rig();
            sh.app.studio.piano.selected = vec![0, 1];
            let notes0 = sh.app.studio.clips[c].notes.clone();
            sh.app.piano_set_zoom(96.0); // so that Reset / Fit have something to change
            let (ppb0, sx0) = (sh.app.studio.piano.ppb, sh.app.studio.piano.scroll_x);
            sh.app.piano_set_scroll(100.0, sh.app.studio.piano.scroll_y);
            let sx1 = sh.app.studio.piano.scroll_x;
            sh.app.studio.status_message.clear();
            open(&mut sh, item);
            pick(&mut sh, &text);
            let changed = sh.app.studio.clips[c].notes != notes0
                || sh.app.studio.piano.ppb != ppb0
                || sh.app.studio.piano.scroll_x != sx1
                || sh.app.studio.piano.selected != vec![0, 1]
                || !sh.app.studio.status_message.is_empty();
            let _ = sx0;
            assert!(changed, "{item:?} > {text} did nothing");
        }
    }
}

#[test]
fn velocity_chords_and_tools_change_notes_in_one_undo_step() {
    let (mut sh, c) = rig();
    // Velocity: no selection means all notes
    open(&mut sh, TbItem::Velocity);
    pick(&mut sh, "Set to 96");
    assert!(sh.app.studio.clips[c]
        .notes
        .iter()
        .all(|n| (n.velocity * 127.0).round() == 96.0));
    assert!(sh.app.undo());
    assert!(sh.app.studio.clips[c]
        .notes
        .iter()
        .all(|n| (n.velocity * 127.0).round() == 80.0));
    // Tools: transpose the selection by an octave
    sh.app.studio.piano.selected = vec![0];
    open(&mut sh, TbItem::Tools);
    pick(&mut sh, "Transpose up (octave)");
    assert_eq!(sh.app.studio.clips[c].notes[0].pitch, 72);
    assert_eq!(sh.app.studio.clips[c].notes[1].pitch, 64);
    // Chords: a Major chord on the first note adds two notes at the same start
    let (mut sh, c) = rig();
    sh.app.studio.piano.selected = vec![0];
    open(&mut sh, TbItem::Chords);
    let names: Vec<String> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    let major = names
        .iter()
        .find(|n| n.starts_with("Major"))
        .expect("a Major preset")
        .clone();
    pick(&mut sh, &major);
    let at0: Vec<i32> = sh.app.studio.clips[c]
        .notes
        .iter()
        .filter(|n| n.start == 0.0)
        .map(|n| n.pitch)
        .collect();
    assert!(
        at0.contains(&60) && at0.contains(&64) && at0.contains(&67),
        "{at0:?}"
    );
    assert!(sh.app.undo());
    assert_eq!(sh.app.studio.clips[c].notes.len(), 3);
}

#[test]
fn the_view_menu_zooms_and_fits() {
    let (mut sh, _) = rig();
    let z0 = sh.app.studio.piano.ppb;
    open(&mut sh, TbItem::View);
    pick(&mut sh, "Zoom in");
    assert!(sh.app.studio.piano.ppb > z0);
    open(&mut sh, TbItem::View);
    pick(&mut sh, "Reset zoom");
    assert_eq!(sh.app.studio.piano.ppb, 48.0);
}
