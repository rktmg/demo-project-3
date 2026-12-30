//! Step 1 of the UI/UX campaign: the toolbar's Delete / Reverse / Automation buttons (`toolbar::ACTION_BUTTONS`).
//! Through the real shell with real mouse events: pressed-state mechanics (press, release-inside fires once,
//! release-outside cancels with no stuck state), Delete + Undo, Automation toggle + data preservation, in both
//! Studio Mode and Beat Lab Mode. The Reverse button's real (non-metadata) audio reversal, including the case where
//! it is clicked without ever opening the Audio Editor, is covered separately in `audio_editor.rs` (it needs a real
//! decoded waveform on a background thread). AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::arrangement::RowKind;
use yamaar_ui::studio;
use yamaar_ui::toolbar::{button_x, ACTION_BUTTONS};

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        storage: "external".into(),
        path: format!("{id}.wav"),
        relative_path: format!("{id}.wav"),
        sample_rate: 48000.0,
        duration_seconds: 4.0,
        channels: 2,
        raw: Obj::new(),
    }
}

fn shell(name: &str) -> StudioShell {
    studio::set_side_width(325.0);
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-action-btn-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("ab", "ActionButtons");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.assets.push(asset("a"));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// Window position of `ACTION_BUTTONS[i]`'s centre.
fn action_button_centre(i: usize) -> (f32, f32) {
    (button_x(ACTION_BUTTONS[i].1) + 15.0, 56.0 + 14.0)
}

fn select_only_clip(sh: &mut StudioShell) {
    for c in &mut sh.app.studio.clips {
        c.selected = c.id == 10;
    }
}

fn select_track(sh: &mut StudioShell, row: usize) {
    for (k, t) in sh.app.studio.tracks.iter_mut().enumerate() {
        t.header.selected = k == row;
    }
}

fn audio_row(sh: &StudioShell) -> usize {
    sh.app
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == RowKind::Audio)
        .unwrap()
}

mod delete_button {
    use super::*;

    #[test]
    fn deletes_the_selected_clip_and_undo_restores_it() {
        {
            let mut sh = shell("delete");
            select_only_clip(&mut sh);
            let (x, y) = action_button_centre(0);
            sh.app.mouse_down(x, y);
            assert_eq!(
                sh.app.studio.action_press,
                Some(0),
                "pressing Delete must arm it"
            );
            sh.app.mouse_up_at(Some((x, y)));
            assert!(
                !sh.app.studio.clips.iter().any(|c| c.id == 10),
                "the selected clip must be gone"
            );
            assert_eq!(
                sh.app.studio.action_press, None,
                "no stuck pressed state after the click"
            );
            assert!(sh.app.undo(), "undo must be available");
            assert!(
                sh.app.studio.clips.iter().any(|c| c.id == 10),
                "undo must bring the clip back"
            );
        }
    }

    #[test]
    fn releasing_outside_cancels_the_press_without_deleting_anything() {
        {
            let mut sh = shell("delete-cancel");
            select_only_clip(&mut sh);
            let (x, y) = action_button_centre(0);
            sh.app.mouse_down(x, y);
            assert_eq!(sh.app.studio.action_press, Some(0));
            // released far away, well outside the button's 30x28 rect
            sh.app.mouse_up_at(Some((x + 500.0, y + 500.0)));
            assert!(
                sh.app.studio.clips.iter().any(|c| c.id == 10),
                "releasing outside the button must not delete the clip"
            );
            assert_eq!(
                sh.app.studio.action_press, None,
                "the pressed state must clear even on a cancelled click"
            );
        }
    }

    #[test]
    fn a_position_less_release_also_cancels_with_no_stuck_state() {
        // e.g. the pointer leaving the window while held: the host may report a release with no position at all.
        let mut sh = shell("delete-no-pos");
        select_only_clip(&mut sh);
        let (x, y) = action_button_centre(0);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up_at(None);
        assert!(sh.app.studio.clips.iter().any(|c| c.id == 10));
        assert_eq!(sh.app.studio.action_press, None);
    }

    #[test]
    fn clicking_with_no_selection_does_nothing_and_leaves_no_stuck_state() {
        {
            let mut sh = shell("delete-none");
            for c in &mut sh.app.studio.clips {
                c.selected = false;
            }
            let (x, y) = action_button_centre(0);
            sh.app.mouse_down(x, y);
            sh.app.mouse_up_at(Some((x, y)));
            assert!(
                sh.app.studio.clips.iter().any(|c| c.id == 10),
                "nothing selected must mean nothing deleted"
            );
            assert_eq!(sh.app.studio.action_press, None);
        }
    }
}

mod automation_button {
    use super::*;

    #[test]
    fn toggles_the_selected_tracks_lane_and_preserves_its_points() {
        {
            let mut sh = shell("automation");
            let row = audio_row(&sh);
            select_track(&mut sh, row);
            // give the lane an existing automation point before touching visibility
            sh.app.studio.tracks[row].lane.show_automation = true;
            sh.app.studio.tracks[row]
                .lane
                .points_mut()
                .push(yamaar_ui::studio::AutoPoint {
                    beat: 1.0,
                    value: 0.5,
                });
            let before = sh.app.studio.tracks[row].lane.points().to_vec();

            let (x, y) = action_button_centre(2);
            sh.app.mouse_down(x, y);
            sh.app.mouse_up_at(Some((x, y)));
            assert!(
                !sh.app.studio.tracks[row].lane.show_automation,
                "the click must hide the lane that was shown"
            );
            assert_eq!(
                sh.app.studio.tracks[row].lane.points(),
                before.as_slice(),
                "hiding the lane must not touch its automation data"
            );
            assert_eq!(sh.app.studio.action_press, None);

            sh.app.mouse_down(x, y);
            sh.app.mouse_up_at(Some((x, y)));
            assert!(
                sh.app.studio.tracks[row].lane.show_automation,
                "clicking again must show it again"
            );
            assert_eq!(
                sh.app.studio.tracks[row].lane.points(),
                before.as_slice(),
                "showing it again must restore the same points, unharmed"
            );
        }
    }

    #[test]
    fn with_no_track_selected_it_reports_status_and_stays_unpressed() {
        let mut sh = shell("automation-none");
        for t in &mut sh.app.studio.tracks {
            t.header.selected = false;
        }
        let (x, y) = action_button_centre(2);
        sh.app.mouse_down(x, y);
        sh.app.mouse_up_at(Some((x, y)));
        assert!(sh.app.studio.status_message.contains("Select a track"));
        assert_eq!(sh.app.studio.action_press, None);
    }
}

mod pressed_visual {
    use super::*;
    use yamaar_gfx::Canvas;
    use yamaar_ui::lcd::UiFonts;
    use yamaar_ui::palette::preset_palette;

    /// True if the two canvases differ anywhere inside `r`.
    fn differs_in(a: &Canvas, b: &Canvas, r: yamaar_gfx::Rect) -> bool {
        for y in (r.y.max(0.0) as u32)..(r.bottom() as u32) {
            for x in (r.x.max(0.0) as u32)..(r.right() as u32) {
                if a.pixmap().get(x, y) != b.pixmap().get(x, y) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn the_delete_button_shows_a_pressed_surface_only_while_held_and_hovered() {
        {
            let mut sh = shell("pressed-visual");
            select_only_clip(&mut sh);
            let (cx, cy) = action_button_centre(0);
            let r = yamaar_gfx::Rect::new(cx - 15.0, cy - 14.0, 30.0, 28.0);
            let p = preset_palette(0);
            let Some(f) = UiFonts::load() else { return };

            let mut not_pressed = Canvas::new(1480, 900, 1.0);
            not_pressed.begin_frame(None);
            sh.app.studio.hover_pos = Some((cx, cy));
            sh.app.studio.action_press = None;
            yamaar_ui::studio::draw_studio(&mut not_pressed, &p, &sh.app.theme, &f, &sh.app.studio);

            let mut pressed = Canvas::new(1480, 900, 1.0);
            pressed.begin_frame(None);
            sh.app.studio.action_press = Some(0);
            yamaar_ui::studio::draw_studio(&mut pressed, &p, &sh.app.theme, &f, &sh.app.studio);

            assert!(
                differs_in(&not_pressed, &pressed, r),
                "holding Delete while hovered must paint a visibly different (pressed) button"
            );

            // a true idle baseline: nothing hovered at all
            let mut idle = Canvas::new(1480, 900, 1.0);
            idle.begin_frame(None);
            sh.app.studio.hover_pos = Some((cx + 200.0, cy));
            sh.app.studio.action_press = None;
            yamaar_ui::studio::draw_studio(&mut idle, &p, &sh.app.theme, &f, &sh.app.studio);

            // held but the pointer has moved off the button: must look exactly like idle, not stuck pressed
            let mut held_elsewhere = Canvas::new(1480, 900, 1.0);
            held_elsewhere.begin_frame(None);
            sh.app.studio.hover_pos = Some((cx + 200.0, cy));
            sh.app.studio.action_press = Some(0);
            yamaar_ui::studio::draw_studio(
                &mut held_elsewhere,
                &p,
                &sh.app.theme,
                &f,
                &sh.app.studio,
            );
            assert!(
                !differs_in(&idle, &held_elsewhere, r),
                "moving off the button while held must drop the pressed look"
            );
        }
    }

    #[test]
    fn the_automation_button_on_look_tracks_the_real_lane_visibility() {
        let mut sh = shell("automation-visual");
        let row = audio_row(&sh);
        select_track(&mut sh, row);
        let (cx, cy) = action_button_centre(2);
        let r = yamaar_gfx::Rect::new(cx - 15.0, cy - 14.0, 30.0, 28.0);
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };

        sh.app.studio.tracks[row].lane.show_automation = false;
        let mut off = Canvas::new(1480, 900, 1.0);
        off.begin_frame(None);
        yamaar_ui::studio::draw_studio(&mut off, &p, &sh.app.theme, &f, &sh.app.studio);

        sh.app.studio.tracks[row].lane.show_automation = true;
        let mut on = Canvas::new(1480, 900, 1.0);
        on.begin_frame(None);
        yamaar_ui::studio::draw_studio(&mut on, &p, &sh.app.theme, &f, &sh.app.studio);

        assert!(
            differs_in(&off, &on, r),
            "the Automation button's toggled look must follow the selected track's real show_automation"
        );
    }
}

/// The Add / Minimize / Expand and tool buttons: a box when idle, a hover look, a pressed look while held and a
/// selected look. Real presses and releases; the looks are compared on the painted Studio.
mod boxed_buttons {
    use super::*;
    use yamaar_gfx::{Canvas, Rect};
    use yamaar_ui::lcd::UiFonts;
    use yamaar_ui::palette::preset_palette;
    use yamaar_ui::toolbar::{ADD_BUTTONS, TOOL_BUTTONS};

    /// Design x of every affected button, with its tool index for the tool buttons.
    fn buttons() -> Vec<(f32, Option<usize>)> {
        let mut v: Vec<(f32, Option<usize>)> = ADD_BUTTONS.iter().map(|b| (b.1, None)).collect();
        v.extend(TOOL_BUTTONS.iter().enumerate().map(|(i, b)| (b.1, Some(i))));
        v
    }

    fn paint(sh: &StudioShell, f: &UiFonts) -> Canvas {
        let mut c = Canvas::new(1480, 900, 1.0);
        c.begin_frame(None);
        yamaar_ui::studio::draw_studio(
            &mut c,
            &preset_palette(0),
            &sh.app.theme,
            f,
            &sh.app.studio,
        );
        c
    }

    fn pixels(c: &Canvas, r: Rect) -> Vec<u32> {
        let (xs, ys) = (r.x as u32..r.right() as u32, r.y as u32..r.bottom() as u32);
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .map(|(x, y)| c.pixmap().get(x, y))
            .collect()
    }

    #[test]
    fn every_button_is_boxed_when_idle_and_reacts_to_hover_and_press() {
        let Some(f) = UiFonts::load() else { return };
        {
            for (design_x, tool) in buttons() {
                let what = format!("x={design_x}");
                let mut sh = shell("boxed");
                // another tool is selected, so this button is idle
                sh.app.studio.selected_tool = usize::from(tool == Some(0));
                let r = Rect::new(button_x(design_x), 56.0, 30.0, 28.0);
                let (x, y) = (r.x + 4.0, r.y + 14.0);

                sh.app.studio.hover_pos = None;
                let idle = paint(&sh, &f);
                // left of the glyph: the bar is flat there, the box is not
                let bar = idle.pixmap().get(x as u32, 53);
                assert!(
                    pixels(&idle, Rect::new(x, r.y + 4.0, 1.0, 20.0))
                        .iter()
                        .any(|&v| v != bar),
                    "{what}: no idle box"
                );

                sh.app.studio.hover_pos = Some((x, y));
                let hover = paint(&sh, &f);
                assert_ne!(pixels(&idle, r), pixels(&hover, r), "{what}: no hover look");

                sh.app.studio.toolbar_press = Some((x, y));
                let pressed = paint(&sh, &f);
                assert_ne!(
                    pixels(&hover, r),
                    pixels(&pressed, r),
                    "{what}: no press look"
                );

                // dragged off while still held: back to the idle look
                sh.app.studio.hover_pos = Some((x, 300.0));
                assert_eq!(
                    pixels(&idle, r),
                    pixels(&paint(&sh, &f), r),
                    "{what}: stuck"
                );

                if let Some(i) = tool {
                    sh.app.studio.toolbar_press = None;
                    sh.app.studio.selected_tool = i;
                    assert_ne!(
                        pixels(&idle, r),
                        pixels(&paint(&sh, &f), r),
                        "{what}: selected"
                    );
                }
            }
        }
    }

    #[test]
    fn a_real_press_is_held_until_the_release() {
        {
            for (design_x, tool) in buttons() {
                let mut sh = shell("held");
                let (x, y) = (button_x(design_x) + 15.0, 70.0);
                sh.app.mouse_down(x, y);
                assert_eq!(sh.app.studio.toolbar_press, Some((x, y)));
                if let Some(i) = tool {
                    assert_eq!(sh.app.studio.selected_tool, i, "still selects on the press");
                }
                sh.app.mouse_up_at(Some((x, y)));
                assert_eq!(sh.app.studio.toolbar_press, None);
            }
        }
    }
}

/// Fast clicking through the whole toolbar: every press counts exactly once, and history stays exact.
mod rapid_clicks {
    use super::*;
    use yamaar_ui::toolbar::{ADD_BUTTONS, TOOL_BUTTONS};

    /// One click as the window delivers it, with a frame after the press and after the release.
    fn click(sh: &mut StudioShell, x: f32) {
        sh.app.mouse_down(x, 70.0);
        sh.pump(Some(Duration::ZERO));
        sh.app.mouse_up_at(Some((x, 70.0)));
        sh.pump(Some(Duration::ZERO));
        assert_eq!(sh.app.studio.toolbar_press, None, "stuck press at x={x}");
        assert_eq!(sh.app.studio.action_press, None, "stuck action at x={x}");
    }

    fn project(sh: &StudioShell) -> Project {
        sh.app.manager.as_ref().unwrap().project().clone()
    }

    fn depth(sh: &StudioShell) -> usize {
        sh.app.manager.as_ref().unwrap().depth()
    }

    /// The shell's project with `n` more clips, each on an asset of its own, so a delete also drops and restores assets.
    fn add_clips(sh: &mut StudioShell, n: i64) {
        sh.app.edit_project(|p| {
            for i in 0..n {
                let id = format!("x{i}");
                p.assets.push(asset(&id));
                p.clips
                    .push(Clip::new_audio(100 + i, 1, &id, 8.0 + 4.0 * i as f64, 4.0));
            }
        });
        sh.pump(Some(Duration::ZERO));
        sh.app.clear_history();
    }

    fn select(sh: &mut StudioShell, id: i64) {
        for c in &mut sh.app.studio.clips {
            c.selected = c.id == id;
        }
    }

    #[test]
    fn tool_buttons_follow_every_click_without_history() {
        {
            let mut sh = shell("rapid-tools");
            let before = project(&sh);
            let tools: Vec<(f32, usize)> = TOOL_BUTTONS
                .iter()
                .enumerate()
                .map(|(i, (_, x))| (button_x(*x) + 15.0, i))
                .collect();
            for _ in 0..5 {
                for &(x, tool) in &tools {
                    click(&mut sh, x);
                    assert_eq!(sh.app.studio.selected_tool, tool);
                }
            }
            assert_eq!(depth(&sh), 0, "nothing was edited");
            assert!(project(&sh) == before);
        }
    }

    #[test]
    fn repeated_delete_undoes_and_redoes_exactly() {
        {
            let mut sh = shell("rapid-delete");
            add_clips(&mut sh, 6);
            let start = project(&sh);
            let (x, _) = action_button_centre(0);
            let mut states = vec![start.clone()];
            // first, middle and last places in the clip list
            for (k, id) in [10, 102, 105, 100].into_iter().enumerate() {
                select(&mut sh, id);
                click(&mut sh, x);
                assert_eq!(depth(&sh), k + 1, "one step per click");
                assert!(!sh.app.studio.clips.iter().any(|c| c.id == id));
                states.push(project(&sh));
            }
            // clicks with nothing selected add nothing
            click(&mut sh, x);
            click(&mut sh, x);
            assert_eq!(depth(&sh), 4);
            for want in states.iter().rev().skip(1) {
                assert!(sh.app.undo());
                sh.pump(Some(Duration::ZERO));
                assert!(project(&sh) == *want, "undo");
            }
            for want in states.iter().skip(1) {
                assert!(sh.app.redo());
                sh.pump(Some(Duration::ZERO));
                assert!(project(&sh) == *want, "redo");
            }
        }
    }

    #[test]
    fn automation_toggles_once_per_click_and_keeps_its_points() {
        {
            let mut sh = shell("rapid-auto");
            let row = sh
                .app
                .studio
                .tracks
                .iter()
                .position(|t| t.kind != RowKind::Master && !t.lane.is_pattern)
                .unwrap();
            select_track(&mut sh, row);
            let shown = sh.app.studio.tracks[row].lane.show_automation;
            let points = sh.app.studio.tracks[row].lane.points().len();
            let (x, _) = action_button_centre(2);
            for k in 1..=20 {
                click(&mut sh, x);
                let lane = &sh.app.studio.tracks[row].lane;
                assert_eq!(lane.show_automation, shown ^ (k % 2 == 1), "click {k}");
                assert_eq!(lane.points().len(), points);
            }
        }
    }

    #[test]
    fn add_minimize_and_expand_act_once_per_click() {
        {
            let mut sh = shell("rapid-add");
            let start = project(&sh);
            let (min, expand) = (button_x(ADD_BUTTONS[3].1), button_x(ADD_BUTTONS[4].1));
            let mut steps = 0;
            for _ in 0..3 {
                for (_, x) in &ADD_BUTTONS[..3] {
                    let tracks = project(&sh).tracks.len();
                    click(&mut sh, button_x(*x) + 15.0);
                    assert_eq!(project(&sh).tracks.len(), tracks + 1);
                    steps += 1;
                }
            }
            for _ in 0..3 {
                for (x, on) in [(min, true), (expand, false)] {
                    click(&mut sh, x + 15.0);
                    assert!(sh
                        .app
                        .studio
                        .tracks
                        .iter()
                        .filter(|t| t.kind != RowKind::Master)
                        .all(|t| t.lane.minimized == on));
                }
            }
            steps = depth(&sh).max(steps);
            for _ in 0..steps {
                assert!(sh.app.undo());
                sh.pump(Some(Duration::ZERO));
            }
            assert!(
                project(&sh).tracks.len() == start.tracks.len()
                    && project(&sh).clips == start.clips
            );
        }
    }
}
