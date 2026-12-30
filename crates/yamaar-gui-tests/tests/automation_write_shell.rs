//! Automation Write through the real shell (checkpoint 08bs): the header button, its mode menu and the recording of a
//! fader move into the track's volume lane, with undo. AUTOMATED headless tests (no sound card, no real timing).

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, Project, Track, TrackKind};
use yamaar_ui::autorecord::Mode;

const WRITE_BTN: (f32, f32) = (1090.0 + 15.0, 10.0 + 16.0);

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-aw-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("aw", "Aw");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.clips.push(Clip::new_audio(30, 1, "", 0.0, 16.0));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
}

/// The first strip's fader: (x, top y, height).
fn fader() -> (f32, f32, f32) {
    let sh = shell("geo");
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let area_h = yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y();
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, area_h, &strips[0]);
    (
        325.0 + g.fader.x + g.fader.w / 2.0,
        yamaar_ui::studio::mixer_y() + g.fader.y,
        g.fader.h,
    )
}

#[test]
fn the_button_switches_it_on_and_off_and_says_so() {
    let mut sh = shell("btn");
    assert!(!sh.app.studio.header.auto_write);
    click(&mut sh, WRITE_BTN);
    assert!(sh.app.studio.header.auto_write);
    assert_eq!(
        sh.app.studio.status_message,
        "Automation write on: press play, then move a fader or pan to record it."
    );
    click(&mut sh, WRITE_BTN);
    assert!(!sh.app.studio.header.auto_write);
    assert_eq!(sh.app.studio.status_message, "Automation write off.");
}

#[test]
fn the_right_button_menu_chooses_the_mode() {
    let mut sh = shell("mode");
    assert_eq!(sh.app.studio.header.auto_mode, Mode::Write);
    sh.app.context_click(WRITE_BTN.0, WRITE_BTN.1);
    let e = sh.app.popup_entries();
    assert_eq!(e[0].0, "Automation Write mode");
    assert!(!e[0].1, "the header is not a choice");
    let (_, _, _, x, y) = e.iter().find(|e| e.0.starts_with("Touch")).unwrap().clone();
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    assert_eq!(sh.app.studio.header.auto_mode, Mode::Touch);
    assert!(sh
        .app
        .studio
        .status_message
        .starts_with("Automation Touch:"));
}

#[test]
fn a_fader_move_while_playing_is_written_into_the_lane_and_undo_removes_it() {
    let (fx, fy, fh) = fader();
    let mut sh = shell("rec");
    click(&mut sh, WRITE_BTN);
    sh.app.studio.header.playing = true;
    sh.app.studio.view.playhead_beats = 2.0;
    sh.app.mouse_down(fx, fy + fh * 0.5);
    sh.app.studio.view.playhead_beats = 3.0;
    sh.app.mouse_drag(fx, fy + fh * 0.3);
    sh.app.studio.view.playhead_beats = 4.0;
    sh.app.mouse_drag(fx, fy + fh * 0.2);
    sh.app.mouse_up_at(Some((fx, fy + fh * 0.2)));
    let row = &sh.app.studio.tracks[0];
    assert!(
        row.lane.show_automation,
        "the lane is shown under the track"
    );
    let pts = &row.lane.volume;
    assert!(pts.len() >= 3, "{pts:?}");
    assert_eq!(pts[0].beat, 2.0);
    assert_eq!(pts.last().unwrap().beat, 4.0);
    assert!(
        pts.last().unwrap().value > pts[0].value,
        "the fader went up"
    );

    // the transport stops: the take ends and says how much it wrote
    sh.app.studio.header.playing = false;
    sh.app.tick(0.01);
    assert!(
        sh.app
            .studio
            .status_message
            .starts_with("Automation write stopped: 3 points recorded."),
        "{}",
        sh.app.studio.status_message
    );
    assert!(sh.app.undo());
    assert!(
        sh.app.studio.tracks[0].lane.volume.is_empty(),
        "one undo removes the take"
    );
}

#[test]
fn nothing_is_recorded_when_off_or_stopped() {
    let (fx, fy, fh) = fader();
    let mut sh = shell("off");
    // on, but the transport is stopped
    click(&mut sh, WRITE_BTN);
    sh.app.mouse_down(fx, fy + fh * 0.5);
    sh.app.mouse_up_at(Some((fx, fy + fh * 0.5)));
    assert!(sh.app.studio.tracks[0].lane.volume.is_empty());
    // playing, but off
    click(&mut sh, WRITE_BTN);
    sh.app.studio.header.playing = true;
    sh.app.mouse_down(fx, fy + fh * 0.4);
    sh.app.mouse_up_at(Some((fx, fy + fh * 0.4)));
    assert!(sh.app.studio.tracks[0].lane.volume.is_empty());
}

#[test]
fn a_pan_move_is_written_into_the_pan_lane() {
    let mut sh = shell("pan");
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let area_h = yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y();
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, area_h, &strips[0]);
    let (x, y) = (
        325.0 + g.pan.x + g.pan.w / 2.0,
        yamaar_ui::studio::mixer_y() + g.pan.y + g.pan.h / 2.0,
    );
    click(&mut sh, WRITE_BTN);
    sh.app.studio.header.playing = true;
    sh.app.studio.view.playhead_beats = 1.0;
    sh.app.mouse_down(x, y);
    sh.app.studio.view.playhead_beats = 2.0;
    sh.app.mouse_drag(x + 30.0, y);
    sh.app.mouse_up_at(Some((x + 30.0, y)));
    let lane = &sh.app.studio.tracks[0].lane;
    assert_eq!(lane.param, yamaar_ui::studio::AutoParam::Pan);
    assert!(
        !lane.pan.is_empty() && lane.volume.is_empty(),
        "{:?}",
        lane.pan
    );
    let last = lane.pan.last().unwrap();
    assert!(
        (last.value - 0.65).abs() < 0.01,
        "pan +0.3 is 0.65 on the lane: {last:?}"
    );
}

/// An app whose first audio track has the given inserts and whose Plugins tab shows the first one.
fn plugins_app(tags: &[&str]) -> (yamaar_ui::app::StudioApp, usize, yamaar_gfx::Rect) {
    let mut a = yamaar_ui::app::StudioApp::new();
    let sel = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio)
        .unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == sel;
    }
    a.studio.tracks[sel].lane.inserts = tags.iter().map(|s| s.to_string()).collect();
    a.studio.open_page = 3;
    (a, sel, yamaar_ui::studio::lower_zone_rect())
}

#[test]
fn an_insert_knob_move_while_playing_is_written_into_its_effect_lane() {
    use yamaar_ui::fxeditor::editor_layout;
    use yamaar_ui::plugins::editor_rect;
    let (mut a, sel, zone) = plugins_app(&["compressor"]);
    let lay = editor_layout(editor_rect(zone.w, zone.h), "compressor", 1);
    let (param, r) = lay.knobs[1];
    let (x, y) = (zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    a.studio.header.auto_write = true;
    a.studio.header.playing = true;
    a.studio.view.playhead_beats = 1.0;
    a.mouse_down(x, y);
    a.studio.view.playhead_beats = 2.0;
    a.mouse_drag(x, y - 55.0);
    a.studio.view.playhead_beats = 3.0;
    a.mouse_drag(x, y - 110.0);
    a.mouse_up();
    let l = &a.studio.tracks[sel].lane;
    let lane = l
        .effect_lanes
        .iter()
        .find(|e| e.slot == 0 && e.param == param)
        .expect("a lane for the knob");
    assert!(lane.points.len() >= 2, "{:?}", lane.points);
    assert_eq!(lane.points.first().unwrap().beat, 2.0);
    let last = lane.points.last().unwrap();
    assert_eq!(last.beat, 3.0);
    assert!(
        (last.value - l.params_of(0)[param]).abs() < 1e-4,
        "the lane ends on the knob's value"
    );
    // volume / pan lanes untouched; the lane being recorded is shown under the track (`showAutomationOf`)
    assert!(l.volume.is_empty() && l.pan.is_empty());
    assert!(l.show_automation);
    assert_eq!(
        l.param,
        yamaar_ui::studio::AutoParam::Effect { slot: 0, param }
    );
    // stopping ends the take and says how much it wrote; one undo removes the whole take (and the knob move)
    a.studio.header.playing = false;
    a.tick(0.01);
    assert!(
        a.studio
            .status_message
            .starts_with("Automation write stopped: 2 points recorded."),
        "{}",
        a.studio.status_message
    );
    assert!(a.undo());
    assert!(a.studio.tracks[sel]
        .lane
        .effect_lanes
        .iter()
        .all(|e| e.points.is_empty()));
}

#[test]
fn removing_or_moving_an_insert_keeps_its_lane_with_it() {
    use yamaar_ui::studio::{AutoPoint, EffectLane};
    let mut l = yamaar_ui::studio::TrackView::default();
    let pt = |b| {
        vec![AutoPoint {
            beat: b,
            value: 0.5,
        }]
    };
    l.effect_lanes = vec![
        EffectLane {
            slot: 0,
            param: 1,
            points: pt(0.0),
        },
        EffectLane {
            slot: 1,
            param: 2,
            points: pt(1.0),
        },
        EffectLane {
            slot: 2,
            param: 3,
            points: pt(2.0),
        },
    ];
    l.effect_lanes_swap(0, 1);
    assert_eq!(
        l.effect_lanes
            .iter()
            .map(|e| (e.slot, e.param))
            .collect::<Vec<_>>(),
        [(1, 1), (0, 2), (2, 3)]
    );
    l.effect_lanes_remove(0);
    assert_eq!(
        l.effect_lanes
            .iter()
            .map(|e| (e.slot, e.param))
            .collect::<Vec<_>>(),
        [(0, 1), (1, 3)]
    );
}
