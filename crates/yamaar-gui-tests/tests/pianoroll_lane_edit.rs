//! #16: editing events in the MIDI Editor's controller lanes through the real shell: a click adds an event, a drag moves it
//! (beat snapped to the grid, value from the height), Delete removes the picked one, and each gesture is one undo step.
//! AUTOMATED headless tests; the Velocity lane keeps its old behaviour (not edited here).
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, ControlEvent, Project, Track, TrackKind};
use yamaar_ui::app::PianoKey;
use yamaar_ui::pianoroll_lane as pl;

fn shell() -> StudioShell {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-lane-edit-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("lane", "Lane");
    p.tracks = vec![
        Track::new(1, "Keys", TrackKind::Midi),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(30, 1, "", 0.0, 16.0);
    c.kind = ClipKind::Midi;
    c.controls = vec![
        ControlEvent {
            id: 1,
            kind: pl::CC,
            number: 64,
            beat: 1.0,
            value: 127,
            raw: Default::default(),
        },
        ControlEvent {
            id: 2,
            kind: pl::PITCH_BEND,
            number: 0,
            beat: 3.0,
            value: -4000,
            raw: Default::default(),
        },
    ]
    .into();
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 2;
    for c in sh.app.studio.clips.iter_mut() {
        c.selected = true;
    }
    sh.app.studio.piano_lane = (pl::CC, 64);
    sh
}

fn lane_rect(sh: &StudioShell) -> Rect {
    let zone = yamaar_ui::studio::lower_zone_rect();
    let header = yamaar_ui::pianoroll::lane_header_rect(zone);
    let geo = yamaar_ui::pianoroll::editor_geometry(zone);
    let _ = sh;
    Rect::new(
        geo.grid.x,
        header.y + yamaar_ui::pianoroll::LANE_HEADER_H,
        geo.grid.w,
        yamaar_ui::pianoroll::LANE_H,
    )
}

/// Window position of (beat, value) in the current lane.
fn at(sh: &StudioShell, beat: f64, value: i64) -> (f32, f32) {
    let r = lane_rect(sh);
    let pe = &sh.app.studio.piano;
    (
        r.x + (beat * pe.ppb) as f32 - pe.scroll_x,
        pl::value_to_y(r, sh.app.studio.piano_lane.0, value as f64),
    )
}

fn events(sh: &StudioShell) -> Vec<(i64, i64, f64, i64)> {
    let mut v: Vec<_> = sh.app.studio.clips[0]
        .controls
        .iter()
        .map(|e| (e.kind, e.number, e.beat, e.value))
        .collect();
    v.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    v
}

#[test]
fn a_click_in_the_lane_adds_an_event_with_the_height_as_value_and_it_reaches_the_project() {
    let mut sh = shell();
    let (x, y) = at(&sh, 5.0, 64);
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
    let added: Vec<_> = events(&sh)
        .into_iter()
        .filter(|e| e.0 == pl::CC && e.1 == 64)
        .collect();
    assert_eq!(added.len(), 2, "{added:?}");
    let (_, _, beat, value) = added[1];
    assert!((beat - 5.0).abs() < 0.26, "snapped near beat 5, got {beat}");
    assert!(
        (value - 64).abs() <= 2,
        "value from the height, got {value}"
    );
    // the project (what is saved) has it too
    let p = sh.project().unwrap();
    assert_eq!(p.clips[0].controls.len(), 3);
    assert!(sh.app.has_unsaved_changes());
}

#[test]
fn a_drag_moves_an_event_and_the_whole_gesture_is_one_undo_step() {
    let mut sh = shell();
    let (x, y) = at(&sh, 1.0, 127);
    sh.app.mouse_down(x, y);
    let (x2, y2) = at(&sh, 4.0, 20);
    sh.app.mouse_drag(x2, y2);
    sh.app.mouse_up_at(Some((x2, y2)));
    let e = events(&sh);
    let moved = e.iter().find(|e| e.0 == pl::CC).unwrap();
    assert!((moved.2 - 4.0).abs() < 0.26, "{moved:?}");
    assert!((moved.3 - 20).abs() <= 2, "{moved:?}");
    assert_eq!(e.len(), 2, "no event was added");
    assert!(sh.app.undo());
    let e = events(&sh);
    let back = e.iter().find(|e| e.0 == pl::CC).unwrap();
    assert_eq!((back.2, back.3), (1.0, 127), "one undo restores the event");
}

#[test]
fn delete_removes_the_picked_event_and_only_in_a_controller_lane() {
    let mut sh = shell();
    let (x, y) = at(&sh, 1.0, 127);
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    assert!(sh.app.piano_key(PianoKey::Delete, false, false, false));
    assert!(
        !events(&sh).iter().any(|e| e.0 == pl::CC),
        "{:?}",
        events(&sh)
    );
    assert_eq!(events(&sh).len(), 1, "the pitch-bend event stays");
    assert!(sh.app.undo());
    assert_eq!(events(&sh).len(), 2, "undo brings it back");
}

#[test]
fn a_press_in_the_velocity_lane_adds_no_controller_event() {
    let mut sh = shell();
    sh.app.studio.piano_lane = (pl::VELOCITY, 0);
    let r = lane_rect(&sh);
    sh.app.mouse_down(r.x + 200.0, r.y + 30.0);
    sh.app.mouse_up_at(Some((r.x + 200.0, r.y + 30.0)));
    assert_eq!(events(&sh).len(), 2);
}

#[test]
fn events_stay_in_time_order_after_an_edit() {
    let mut sh = shell();
    // a new event before the existing one
    let (x, y) = at(&sh, 0.5, 90);
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    let beats: Vec<f64> = sh.app.studio.clips[0]
        .controls
        .iter()
        .filter(|e| e.kind == pl::CC)
        .map(|e| e.beat)
        .collect();
    assert!(beats.windows(2).all(|w| w[0] <= w[1]), "{beats:?}");
}
