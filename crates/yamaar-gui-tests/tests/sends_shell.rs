//! The Sends editor through the real shell (checkpoint 08bx): the strip's Sends row, adding / changing / removing a send,
//! the level slider with Automation Write, the automation menu, undo and the saved project. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Project, Track, TrackKind};

const WRITE_BTN: (f32, f32) = (1090.0 + 15.0, 10.0 + 16.0);

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-sends-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("sends", "Sends");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(4, "Return B", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
}

/// The Sends row of strip `i`.
fn sends_row(i: usize) -> (f32, f32) {
    (
        325.0 + i as f32 * yamaar_ui::mixer::STRIP_W + 40.0,
        yamaar_ui::studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0,
    )
}

fn pick(sh: &mut StudioShell, text: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    let at = centre(e.2);
    assert!(sh.app.mouse_down(at.0, at.1));
}

fn strip_text(sh: &StudioShell, i: usize) -> Option<String> {
    yamaar_ui::studio::mixer_strips(&sh.app.studio).0[i]
        .sends_text
        .clone()
}

fn open_and_add(sh: &mut StudioShell, ret: &str) {
    click(sh, sends_row(0));
    let (l, _) = sh.app.sends_panel_view().expect("the editor is open");
    click(sh, centre(l.add.unwrap()));
    pick(sh, &format!("Send to {ret}"));
}

#[test]
fn the_strips_say_what_they_send_and_receive_and_the_row_opens_the_editor() {
    let mut sh = shell("open");
    assert_eq!(strip_text(&sh, 0).as_deref(), Some("+ Sends"));
    assert_eq!(strip_text(&sh, 1).as_deref(), Some("Return: no sends"));
    click(&mut sh, sends_row(0));
    let (_, c) = sh.app.sends_panel_view().expect("open");
    assert_eq!(c.title, "Sends of \"Vox\"");
    assert!(c.rows.is_empty() && c.can_add);
    // a press outside closes it
    click(&mut sh, (900.0, 300.0));
    assert!(sh.app.sends_panel_view().is_none());
    // a return's editor lists what sends into it and has no "+ Add send"
    click(&mut sh, sends_row(1));
    let (l, c) = sh.app.sends_panel_view().expect("open");
    assert!(c.is_return && l.add.is_none() && c.title == "Return \"Return A\"");
}

#[test]
fn adding_a_send_changes_both_strips_is_undoable_and_reaches_the_project() {
    let mut sh = shell("add");
    open_and_add(&mut sh, "Return A");
    assert_eq!(
        sh.app.studio.status_message,
        "'Vox' sends to 'Return A' (post-fader)."
    );
    assert_eq!(strip_text(&sh, 0).as_deref(), Some("Sends: 1"));
    assert_eq!(strip_text(&sh, 1).as_deref(), Some("Return: 1 send"));
    // the same return cannot be chosen twice
    let (l, _) = sh.app.sends_panel_view().unwrap();
    click(&mut sh, centre(l.add.unwrap()));
    let e = sh.app.menu_entries();
    let a = e
        .iter()
        .find(|e| e.0.starts_with("Send to Return A"))
        .unwrap();
    assert!(a.0.ends_with("(already sending)") && !a.1, "{a:?}");
    sh.app.mouse_down(5.0, 5.0); // closes the menu
    sh.pump(Some(Duration::ZERO));
    let s = &sh.project().unwrap().tracks[0].sends;
    assert_eq!(
        (s.len(), s[0].return_id, s[0].level, s[0].pre_fader),
        (1, 3, 1.0, false)
    );
    assert!(sh.app.undo());
    assert_eq!(strip_text(&sh, 0).as_deref(), Some("+ Sends"));
}

#[test]
fn the_row_buttons_the_slider_and_remove_change_the_send() {
    let mut sh = shell("rows");
    open_and_add(&mut sh, "Return B");
    let (l, _) = sh.app.sends_panel_view().unwrap();
    let g = l.rows[0];
    click(&mut sh, centre(g.pre));
    click(&mut sh, centre(g.mute));
    click(&mut sh, centre(g.on));
    let s = sh.app.studio.tracks[0].lane.sends[0].clone();
    assert!(s.pre && s.muted && !s.enabled, "{s:?}");
    // the slider: the left end is 0, the right end the top (1.25)
    click(&mut sh, (g.level.x + 6.0, g.level.y + 12.0));
    assert_eq!(sh.app.studio.tracks[0].lane.sends[0].level, 0.0);
    click(&mut sh, (g.level.x + g.level.w - 1.0, g.level.y + 12.0));
    assert_eq!(sh.app.studio.tracks[0].lane.sends[0].level, 1.25);
    // a double click goes back to 0 dB
    click(&mut sh, (g.level.x + 20.0, g.level.y + 12.0));
    click(&mut sh, (g.level.x + 20.0, g.level.y + 12.0));
    assert_eq!(sh.app.studio.tracks[0].lane.sends[0].level, 1.0);
    sh.pump(Some(Duration::ZERO));
    let p = &sh.project().unwrap().tracks[0].sends[0];
    assert!(p.pre_fader && p.muted && !p.enabled && p.level == 1.0);
    click(&mut sh, centre(g.remove));
    assert!(sh.app.studio.tracks[0].lane.sends.is_empty());
}

#[test]
fn moving_the_slider_while_playing_with_write_on_records_the_send_lane() {
    let mut sh = shell("rec");
    open_and_add(&mut sh, "Return A");
    let (l, _) = sh.app.sends_panel_view().unwrap();
    let g = l.rows[0].level;
    click(&mut sh, WRITE_BTN);
    // the press on the button closed the editor (it was outside) and switched Write on: open the editor again
    click(&mut sh, sends_row(0));
    sh.app.studio.header.playing = true;
    sh.app.studio.view.playhead_beats = 2.0;
    sh.app.mouse_down(g.x + g.w * 0.3, g.y + 12.0);
    sh.app.studio.view.playhead_beats = 3.0;
    sh.app.mouse_drag(g.x + g.w * 0.6, g.y + 12.0);
    sh.app.studio.view.playhead_beats = 4.0;
    sh.app.mouse_drag(g.x + g.w * 0.9, g.y + 12.0);
    sh.app.mouse_up_at(Some((g.x + g.w * 0.9, g.y + 12.0)));
    let pts = sh.app.studio.tracks[0].lane.sends[0].automation.clone();
    assert!(pts.len() >= 3 && pts[0].beat == 2.0, "{pts:?}");
    assert!(pts.last().unwrap().value > pts[0].value);
    sh.app.studio.header.playing = false;
    sh.app.tick(0.01);
    sh.pump(Some(Duration::ZERO));
    let p = &sh.project().unwrap().tracks[0].sends[0];
    assert!(
        p.raw.get("automation").is_some(),
        "the lane is saved with the send"
    );
    assert!(sh.app.undo());
    assert!(sh.app.studio.tracks[0].lane.sends[0].automation.is_empty());
}

#[test]
fn the_automation_menu_creates_and_clears_a_lane() {
    let mut sh = shell("menu");
    open_and_add(&mut sh, "Return A");
    let (l, _) = sh.app.sends_panel_view().unwrap();
    let at = centre(l.rows[0].level);
    assert!(sh.app.context_click(at.0, at.1));
    pick(&mut sh, "Create send level automation");
    assert_eq!(sh.app.studio.tracks[0].lane.sends[0].automation.len(), 1);
    let (l, c) = sh.app.sends_panel_view().unwrap();
    assert!(c.rows[0].automated);
    let at = centre(l.rows[0].level);
    assert!(sh.app.context_click(at.0, at.1));
    pick(&mut sh, "Clear send level automation");
    assert!(sh.app.studio.tracks[0].lane.sends[0].automation.is_empty());
}

/// Writes the screen with the editor open to `$YAMAAR_SENDS_PNG` (a look for a person; no assertion on pixels).
#[test]
fn the_editor_paints_and_can_be_saved_for_a_look() {
    let mut sh = shell("png");
    open_and_add(&mut sh, "Return A");
    sh.render();
    let (l, _) = sh.app.sends_panel_view().unwrap();
    assert!(l.panel.y >= 8.0 && l.panel.x >= 8.0);
    if let Ok(p) = std::env::var("YAMAAR_SENDS_PNG") {
        sh.save_png(&p).unwrap();
    }
}
