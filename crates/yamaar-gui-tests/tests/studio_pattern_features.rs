//! Pattern work that needs no second workspace (ADR-0032): a channel's notes in the MIDI Editor, and a channel routed to a
//! Mixer Insert from the Beat Station. AUTOMATED through the real shell with real mouse events; no audio device is opened.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::rack::{Output, Rack};
use yamaar_model::{ClipKind, Project};
use yamaar_ui::beatstation as bs;
use yamaar_ui::pianoroll::{editor_geometry, EditTarget, KEY_H};
use yamaar_ui::studio::{beat_station_view, editor_target, lower_zone_rect, piano_roll_state};

fn project() -> Project {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    p.clips.retain(|c| c.kind == ClipKind::Pattern);
    p.clips[0].start = 0.0;
    p.clips[0].length = 8.0;
    p
}

fn shell(name: &str, p: &Project) -> (StudioShell, PathBuf) {
    let dir = std::env::temp_dir().join(format!("yamaar-st-pat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 5;
    sh.pump(Some(Duration::ZERO));
    (sh, dir)
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

/// Right-clicks the name of rack row `row` and picks `entry`.
fn channel_menu(sh: &mut StudioShell, row: usize, entry: &str) {
    let z = lower_zone_rect();
    let r = bs::name_area(row);
    assert!(sh
        .app
        .context_click(z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5));
    let e = sh.app.popup_entries();
    let item = e
        .iter()
        .find(|e| e.0 == entry)
        .unwrap_or_else(|| panic!("no {entry:?} in {e:?}"));
    let at = (item.3, item.4);
    click(sh, at);
}

fn at(sh: &StudioShell, beat: f64, pitch: i32) -> (f32, f32) {
    let g = editor_geometry(lower_zone_rect()).grid;
    let pe = &sh.app.studio.piano;
    (
        g.x + (beat * pe.ppb) as f32,
        g.y + (pe.top_pitch() - pitch) as f32 * KEY_H + 2.0 - pe.scroll_off() + KEY_H * 0.5,
    )
}

fn notes_in_file(p: &Project, channel: i64) -> usize {
    let st = yamaar_app::rack_io::read_rack(&p.raw);
    st.patterns[0]
        .notes_of(channel)
        .map_or(0, |s| s.notes.len())
}

#[test]
fn a_channels_notes_are_edited_in_the_piano_roll_with_undo_save_and_playback() {
    let (mut sh, _d) = shell("notes", &project());
    let channel = sh.app.studio.rack.channels[1].id;
    channel_menu(&mut sh, 1, "Edit in Piano Roll");
    assert_eq!(sh.app.studio.open_page, 2, "the MIDI Editor is shown");
    assert_eq!(
        editor_target(&sh.app.studio),
        Some(EditTarget::Pattern { id: 1, channel })
    );
    sh.app.studio.piano.scroll_y = (127 - 66) as f32 * KEY_H + 1.0;
    sh.pump(Some(Duration::ZERO));
    let a = at(&sh, 1.01, 60);
    click(&mut sh, a);
    assert_eq!(piano_roll_state(&sh.app.studio).notes.len(), 1);
    assert_eq!(notes_in_file(sh.project().unwrap(), channel), 1);
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(notes_in_file(sh.project().unwrap(), channel), 0);
    assert!(sh.app.redo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(notes_in_file(sh.project().unwrap(), channel), 1);
    // the engine plays it at beat 1 (120 bpm, 48 kHz), and it is there after a reopen
    let saved = yamaar_project::read_project_str(&yamaar_project::write_project_string(
        sh.project().unwrap(),
    ))
    .unwrap();
    assert!(yamaar_engine::rack::plan(&saved, 120.0, 48000.0)
        .hits
        .iter()
        .any(|(_, h)| h.frame == 24000));
    let (mut again, _d2) = shell("notes2", &saved);
    channel_menu(&mut again, 1, "Edit in Piano Roll");
    assert_eq!(piano_roll_state(&again.app.studio).notes.len(), 1);
}

#[test]
fn a_selected_midi_clip_wins_over_the_pattern_in_the_midi_editor() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    p.settings.bpm = 120.0;
    let (mut sh, _d) = shell("target", &p);
    let midi = sh
        .app
        .studio
        .clips
        .iter()
        .position(|c| c.pattern == 0)
        .expect("the Bass clip");
    let pattern = sh
        .app
        .studio
        .clips
        .iter()
        .position(|c| c.pattern != 0)
        .expect("the pattern clip");
    channel_menu(&mut sh, 0, "Edit in Piano Roll");
    assert!(matches!(
        editor_target(&sh.app.studio),
        Some(EditTarget::Pattern { .. })
    ));
    sh.app.studio.clips[midi].selected = true;
    assert_eq!(editor_target(&sh.app.studio), Some(EditTarget::Clip(midi)));
    // without the Beat Station's choice, a selected pattern clip opens its pattern
    sh.app.studio.piano_pattern = false;
    sh.app.studio.clips[midi].selected = false;
    sh.app.studio.clips[pattern].selected = true;
    assert!(matches!(
        editor_target(&sh.app.studio),
        Some(EditTarget::Pattern { .. })
    ));
}

#[test]
fn a_channel_is_routed_to_a_mixer_insert_from_the_beat_station() {
    let (mut sh, _d) = shell("route", &project());
    assert!(beat_station_view(&sh.app.studio).insert_slot);
    let z = lower_zone_rect();
    let r = bs::insert_selector(0);
    let (x, y) = (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    // drag the number up: one gesture, one undo step
    sh.app.mouse_down(x, y);
    sh.app.mouse_drag(x, y - 40.0);
    sh.app.mouse_up_at(Some((x, y - 40.0)));
    sh.pump(Some(Duration::ZERO));
    let out = |p: &Project| Rack::read(&p.raw).unwrap().channels[0].output;
    let Output::Insert(n) = out(sh.project().unwrap()) else {
        panic!("not routed: {:?}", out(sh.project().unwrap()))
    };
    let view = beat_station_view(&sh.app.studio);
    assert_eq!(view.channels[0].route, format!("Insert {}", n.get()));
    assert!(
        sh.app.studio.studio_inserts().contains(&n.get()),
        "its strip is in the Mixer"
    );
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert!(!matches!(out(sh.project().unwrap()), Output::Insert(_)));
}
