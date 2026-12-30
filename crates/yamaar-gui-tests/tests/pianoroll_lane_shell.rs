//! The MIDI Editor's controller lane through the real shell (checkpoint 08bt): the lane shows the controller events of the
//! selected clip, the chips pick the lane and "+ Lane" opens the other-controller menu. AUTOMATED headless tests; editing events
//! in the lane is tested in `pianoroll_lane_edit.rs`.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, ControlEvent, Project, Track, TrackKind};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::pianoroll_lane as pl;

fn event(id: i64, kind: i64, number: i64, beat: f64, value: i64) -> ControlEvent {
    ControlEvent {
        id,
        kind,
        number,
        beat,
        value,
        raw: Default::default(),
    }
}

fn shell() -> StudioShell {
    // one folder per call: the tests of this file run in parallel in one process
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-lane-{n}-{}", std::process::id()));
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
        event(1, pl::CC, 64, 1.0, 127),
        event(2, pl::CC, 64, 2.0, 0),
        event(3, pl::PITCH_BEND, 0, 3.0, -4000),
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
    sh
}

/// Where a chip is: the middle of its rectangle, in window coordinates.
fn chip_at(sh: &StudioShell, text: &str) -> (f32, f32) {
    let f = UiFonts::load().unwrap();
    let header = yamaar_ui::pianoroll::lane_header_rect(yamaar_ui::studio::lower_zone_rect());
    let lane = yamaar_ui::studio::piano_roll_state(&sh.app.studio).lane;
    let chips = pl::chips(&lane);
    let rects = pl::chip_rects(&f, &chips, Rect::new(0.0, 0.0, header.w, header.h));
    let k = chips
        .iter()
        .position(|c| c.text == text)
        .unwrap_or_else(|| panic!("no chip {text}"));
    (
        header.x + rects[k].x + rects[k].w / 2.0,
        header.y + header.h / 2.0,
    )
}

fn press(sh: &mut StudioShell, at: (f32, f32)) {
    let (px, py) = sh.to_device(at.0, at.1);
    sh.pointer_down(px as f32, py as f32);
}

#[test]
fn the_lane_gets_the_events_of_the_selected_clip() {
    let sh = shell();
    let lane = yamaar_ui::studio::piano_roll_state(&sh.app.studio).lane;
    assert_eq!(lane.controls.len(), 3);
    assert_eq!(lane.kind, pl::VELOCITY, "Velocity is shown first");
}

#[test]
fn a_chip_press_picks_the_lane() {
    let mut sh = shell();
    let at = chip_at(&sh, "Sustain CC64");
    press(&mut sh, at);
    assert_eq!(sh.app.studio.piano_lane, (pl::CC, 64));
    let at = chip_at(&sh, "Pitch Bend");
    press(&mut sh, at);
    assert_eq!(sh.app.studio.piano_lane, (pl::PITCH_BEND, 0));
    let at = chip_at(&sh, "Velocity");
    press(&mut sh, at);
    assert_eq!(sh.app.studio.piano_lane.0, pl::VELOCITY);
}

#[test]
fn plus_lane_opens_the_menu_and_the_choice_becomes_a_chip() {
    let mut sh = shell();
    let at = chip_at(&sh, "+ Lane");
    press(&mut sh, at);
    let e = sh.app.popup_entries();
    let texts: Vec<_> = e.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Volume (CC7)",
            "Pan (CC10)",
            "Channel Pressure (aftertouch)",
            "Poly Pressure of the selected note's pitch",
            "Other CC"
        ]
    );
    let (_, _, _, x, y) = e[0].clone();
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    assert_eq!(sh.app.studio.piano_lane, (pl::CC, 7));
    assert_eq!(sh.app.studio.piano_custom, Some((pl::CC, 7)));
    let texts: Vec<_> = pl::chips(&yamaar_ui::studio::piano_roll_state(&sh.app.studio).lane)
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts[5], "Volume (CC7)");
}

#[test]
fn another_tab_or_no_press_on_the_header_leaves_the_lane_alone() {
    let mut sh = shell();
    let at = chip_at(&sh, "Pitch Bend");
    sh.app.studio.open_page = 0;
    press(&mut sh, at);
    assert_eq!(sh.app.studio.piano_lane.0, pl::VELOCITY);
}

#[test]
fn the_controller_lane_draws_without_the_velocity_bars() {
    let mut sh = shell();
    let at = chip_at(&sh, "Sustain CC64");
    press(&mut sh, at);
    sh.pump(Some(Duration::ZERO));
    let st = yamaar_ui::studio::piano_roll_state(&sh.app.studio);
    assert_eq!((st.lane.kind, st.lane.number), (pl::CC, 64));
    // the drawing itself must not panic and must differ from the velocity lane
    let mut a = yamaar_gfx::Canvas::new(1480, 900, 1.0);
    let f = UiFonts::load().unwrap();
    let p = yamaar_ui::palette::preset_palette(0);
    let zone = Rect::new(0.0, 0.0, 1155.0, 290.0);
    yamaar_ui::pianoroll::draw_piano_roll(&mut a, &p, &f, zone, &st);
    let mut b = yamaar_gfx::Canvas::new(1480, 900, 1.0);
    let mut st2 = st.clone();
    st2.lane.kind = pl::VELOCITY;
    yamaar_ui::pianoroll::draw_piano_roll(&mut b, &p, &f, zone, &st2);
    assert_ne!(a.pixels(), b.pixels());
}
