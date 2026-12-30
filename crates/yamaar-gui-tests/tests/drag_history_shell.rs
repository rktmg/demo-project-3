//! Fader, pan, send and effect-control drags through the real shell after earlier clip edits and toolbar clicks: each drag
//! is one undo step that restores the exact project, and none makes the history fall back to whole-project deltas. A press
//! on the toolbar row counts as a toolbar press only when it is on a button. Studio Mode and Beat Lab Mode. AUTOMATED
//! headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};
use yamaar_ui::mixer::{strip_geometry, StripGeometry, SCROLL_H, STRIP_W};
use yamaar_ui::studio;
use yamaar_ui::toolbar::{button_x, ACTION_BUTTONS, ADD_BUTTONS, TOOL_BUTTONS};

fn shell(name: &str, all_inserts: bool) -> StudioShell {
    studio::set_side_width(325.0);
    // Tests run side by side and some share a name: each one needs a folder that no other removes.
    static FOLDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-draghist-{name}-{all_inserts}-{}-{}",
        std::process::id(),
        FOLDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("dh", "DragHistory");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(30, 1, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    if all_inserts {
        sh.app
            .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        sh.pump(Some(Duration::ZERO));
    }
    let _ = std::fs::remove_dir_all(&dir);
    sh
}

/// The saved text without the lines the writer adds once lane data exists (they are not part of an edit).
fn text(sh: &StudioShell) -> String {
    yamaar_project::write_project_string(sh.project().unwrap())
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            !l.starts_with("\"version\"") && !l.starts_with("\"lane\"")
        })
        .map(|l| l.trim_end_matches(','))
        .collect::<Vec<_>>()
        .join("\n")
}

fn form(sh: &StudioShell) -> (usize, u64) {
    sh.app.manager.as_ref().unwrap().history_form()
}

fn depth(sh: &StudioShell) -> usize {
    sh.app.manager.as_ref().unwrap().depth()
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

fn drag(sh: &mut StudioShell, from: (f32, f32), to: (f32, f32)) {
    sh.app.mouse_down(from.0, from.1);
    for s in 1..=6 {
        let t = s as f32 / 6.0;
        sh.app
            .mouse_drag(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        sh.pump(Some(Duration::ZERO));
    }
    sh.app.mouse_up_at(Some(to));
    sh.pump(Some(Duration::ZERO));
}

fn clip_edit(sh: &mut StudioShell) {
    sh.app.remember_for_undo();
    sh.app.studio.clips[0].start += 0.25;
    sh.pump(Some(Duration::ZERO));
}

fn toolbar_clicks(sh: &mut StudioShell) {
    for b in [TOOL_BUTTONS[1].1, TOOL_BUTTONS[0].1] {
        click(sh, (button_x(b) + 15.0, 70.0));
    }
}

/// `edit` is ONE step, restores exactly both ways, adds no whole-project delta and converts nothing.
fn one_step(sh: &mut StudioShell, what: &str, edit: impl FnOnce(&mut StudioShell)) {
    for _ in 0..3 {
        clip_edit(sh);
    }
    toolbar_clicks(sh);
    // (a step the setup made may already be whole, e.g. adding a send: what counts is that `edit` adds none)
    let (before, n, was) = (text(sh), depth(sh), form(sh));
    assert_eq!(was.1, 0, "{what}: converted before the drag");
    edit(sh);
    let after = text(sh);
    assert!(after != before, "{what}: nothing changed");
    assert_eq!(depth(sh), n + 1, "{what}: one step");
    assert_eq!(form(sh), was, "{what}");
    assert!(sh.app.undo(), "{what}");
    sh.pump(Some(Duration::ZERO));
    assert!(text(sh) == before, "{what}: undo");
    assert!(sh.app.redo(), "{what}");
    sh.pump(Some(Duration::ZERO));
    assert!(text(sh) == after, "{what}: redo");
    assert_eq!(form(sh), was, "{what}: after undo / redo");
}

fn strip_part(sh: &StudioShell, pick: impl Fn(&StripGeometry) -> Rect) -> Rect {
    let a = studio::lower_zone_rect();
    let (strip, h) = if sh.app.studio.all_inserts {
        let k = 1 - sh.app.studio.inserts.first.max(1);
        assert_eq!(k, 0, "Insert 1 is the first strip in view");
        (
            studio::insert_strip(&sh.app.studio, 1),
            studio::vh() - 24.0 - studio::mixer_y() - SCROLL_H,
        )
    } else {
        (
            studio::mixer_strips(&sh.app.studio).0[0].clone(),
            studio::vh() - 24.0 - studio::mixer_y(),
        )
    };
    let r = pick(&strip_geometry(STRIP_W, h, &strip));
    Rect::new(a.x + r.x, studio::mixer_y() + r.y, r.w, r.h)
}

fn fader_and_pan(all_inserts: bool) {
    let mut sh = shell("mix", all_inserts);
    one_step(&mut sh, "fader drag", |sh| {
        let f = strip_part(sh, |g| g.fader);
        let x = f.x + f.w / 2.0;
        drag(sh, (x, f.y + f.h * 0.6), (x, f.y + f.h * 0.3));
    });
    one_step(&mut sh, "pan drag", |sh| {
        let c = centre(strip_part(sh, |g| g.pan));
        drag(sh, c, (c.0 + 30.0, c.1));
    });
}

#[test]
fn studio_fader_and_pan_drags_are_one_sparse_step() {
    fader_and_pan(false);
}

#[test]
fn all_inserts_insert_fader_and_pan_drags_are_one_sparse_step() {
    fader_and_pan(true);
}

#[test]
fn studio_send_slider_drag_is_one_sparse_step() {
    let mut sh = shell("send", false);
    let sends_row = (
        studio::side_w() + 40.0,
        studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0,
    );
    click(&mut sh, sends_row);
    let (l, _) = sh.app.sends_panel_view().expect("the editor is open");
    click(&mut sh, centre(l.add.unwrap()));
    let entry = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Send to Return A")
        .expect("the return is offered");
    click(&mut sh, centre(entry.2));
    let level = sh.app.sends_panel_view().unwrap().0.rows[0].level;
    one_step(&mut sh, "send drag", |sh| {
        // the toolbar clicks closed the panel: open it again, then drag its slider
        if sh.app.sends_panel_view().is_none() {
            click(sh, sends_row);
        }
        drag(
            sh,
            (level.x + level.w * 0.8, level.y + 12.0),
            (level.x + level.w * 0.3, level.y + 12.0),
        );
    });
}

fn effect_knob() {
    let mut sh = shell("knob", false);
    let header = (studio::side_w() + 30.0, 150.0);
    click(&mut sh, header);
    sh.app.studio.open_page = 1;
    let zone = studio::lower_zone_rect();
    let add = yamaar_ui::device::add_button(zone.w);
    click(
        &mut sh,
        (zone.x + add.x + add.w / 2.0, zone.y + add.y + add.h / 2.0),
    );
    let entry = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Compressor")
        .expect("the compressor is offered");
    click(&mut sh, centre(entry.2));
    let fx = sh.project().unwrap().tracks[0].effects.len();
    assert_eq!(fx, 1, "{}", sh.app.studio.status_message);
    sh.app.studio.open_page = 3;
    let zone = studio::lower_zone_rect();
    let er = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
    let (_, k) = yamaar_ui::fxeditor::editor_layout(er, "compressor", 0).knobs[0];
    let c = (zone.x + k.x + k.w / 2.0, zone.y + k.y + k.h / 2.0);
    one_step(&mut sh, "effect knob drag", |sh| {
        drag(sh, c, (c.0, c.1 - 40.0));
    });
}

#[test]
fn studio_effect_knob_drag_is_one_sparse_step() {
    effect_knob();
}

/// A button press whose release never arrives (the window lost the pointer) must not make the next drag lose its undo step.
fn lost_release() {
    let mut sh = shell("lost", false);
    one_step(&mut sh, "drag after a lost release", |sh| {
        sh.app.mouse_down(button_x(TOOL_BUTTONS[0].1) + 15.0, 70.0);
        let f = strip_part(sh, |g| g.fader);
        let x = f.x + f.w / 2.0;
        drag(sh, (x, f.y + f.h * 0.6), (x, f.y + f.h * 0.3));
    });
}

#[test]
fn studio_a_lost_toolbar_release_does_not_drop_the_next_gesture() {
    lost_release();
}

/// A clip dragged along its track and let go over the toolbar row is one step with exact undo and redo, and presses no
/// button. (The history's form is not asserted: the later frames of a clip drag are written with no step open.)
fn clip_drag(lost_release: bool) {
    let mut sh = shell("clip", false);
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    clip_edit(&mut sh);
    toolbar_clicks(&mut sh);
    let from = {
        let st = &sh.app.studio;
        let rows = studio::arrangement_rows(st);
        let c = st.clips.iter().find(|c| c.id == 30).expect("the clip");
        let r = yamaar_ui::arrangement::clip_rect(&st.view, &rows[c.row], c);
        (
            studio::nav_geometry().hbar.x + r.x + r.w / 2.0,
            144.0 + r.y + r.h / 2.0,
        )
    };
    let (before, n) = (text(&sh), depth(&sh));
    if lost_release {
        sh.app.mouse_down(button_x(TOOL_BUTTONS[0].1) + 15.0, 70.0);
    }
    sh.app.mouse_down(from.0, from.1);
    assert_eq!(sh.app.studio.toolbar_press, None);
    for s in 1..=4 {
        sh.app.mouse_drag(from.0 + 40.0 * s as f32, from.1);
        sh.pump(Some(Duration::ZERO));
    }
    let over = (button_x(TOOL_BUTTONS[1].1) + 15.0, 70.0);
    sh.app.mouse_drag(over.0, over.1);
    sh.app.mouse_up_at(Some(over));
    sh.pump(Some(Duration::ZERO));
    let after = text(&sh);
    assert!(after != before, "the clip moved");
    assert_eq!(depth(&sh), n + 1, "one step");
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert!(text(&sh) == before, "undo");
    assert!(sh.app.redo());
    sh.pump(Some(Duration::ZERO));
    assert!(text(&sh) == after, "redo");
}

#[test]
fn studio_a_clip_drag_ending_on_the_toolbar_is_one_step() {
    clip_drag(false);
}

#[test]
fn studio_a_clip_drag_after_a_lost_toolbar_release_is_one_step() {
    clip_drag(true);
}

/// The centre of every button of the toolbar row, and points of the row that are on none.
fn toolbar_points() -> (Vec<(f32, f32)>, Vec<(f32, f32)>) {
    let mut on: Vec<(f32, f32)> = TOOL_BUTTONS.iter().map(|b| (b.1, 30.0)).collect();
    on.extend(ADD_BUTTONS.iter().map(|b| (b.1, 30.0)));
    let mut on: Vec<(f32, f32)> = on
        .into_iter()
        .map(|(x, w)| (button_x(x) + w / 2.0, 70.0))
        .collect();
    on.extend(ACTION_BUTTONS.iter().map(|b| (button_x(b.1) + 15.0, 70.0)));
    // the track-list side of the row, and the far left of the track area's row
    let off = vec![(100.0, 70.0), (studio::side_w() + 3.0, 70.0)];
    (on, off)
}

fn toolbar_press() {
    let mut sh = shell("press", false);
    clip_edit(&mut sh);
    let (on, off) = toolbar_points();
    for at in off {
        sh.app.mouse_down(at.0, at.1);
        assert_eq!(sh.app.studio.toolbar_press, None, "not a button: {at:?}");
        sh.app.mouse_up_at(Some(at));
        sh.pump(Some(Duration::ZERO));
    }
    for at in on {
        sh.app.mouse_down(at.0, at.1);
        assert_eq!(sh.app.studio.toolbar_press, Some(at), "a button: {at:?}");
        // released elsewhere: nothing stays pressed
        sh.app.mouse_up_at(None);
        assert_eq!(sh.app.studio.toolbar_press, None);
        sh.pump(Some(Duration::ZERO));
    }
    assert_eq!(form(&sh), (0, 0));
}

#[test]
fn studio_only_a_toolbar_button_takes_a_toolbar_press() {
    toolbar_press();
}
