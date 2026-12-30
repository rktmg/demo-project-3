//! The Undo / Redo policy of the original (`docs/R2-UNDO-AND-FILE-SAFETY.md`) through the real shell with real mouse events:
//! every edit the original lists as one Undo step is one step here too (the saved project text after Undo equals the text
//! before the edit, after Redo it equals the text after it). Also pins what is NOT a step in the original and what the Rust
//! build does about it. Automation points are covered by `studio.rs::automation_lane_points_add_drag_delete_with_undo`. AUTOMATED
//! headless tests; nothing is edited by writing into the state.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-undo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("undo", "Undo");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    let mut c = Clip::new_audio(1, 1, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    p.clips.push(c);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

/// The saved project text without the `version` line and the Beat Lab `lane` keys: those are filled in by the file writer
/// once any lane data exists and are not part of an edit.
fn text(sh: &mut StudioShell) -> String {
    sh.pump(Some(Duration::ZERO));
    let t = yamaar_project::write_project_string(sh.project().unwrap());
    let mut out = String::new();
    let mut lines = t.lines().peekable();
    while let Some(l) = lines.next() {
        if l.trim_start().starts_with("\"version\"") || l.trim_start().starts_with("\"lane\"") {
            continue;
        }
        // a line before a dropped `lane` key may end in a comma that the plain text does not have
        let l = if lines
            .peek()
            .is_some_and(|n| n.trim_start().starts_with("\"lane\""))
        {
            l.trim_end_matches(',')
        } else {
            l
        };
        out.push_str(l);
        out.push('\n');
    }
    out
}

fn pick(sh: &mut StudioShell, item: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == item)
        .unwrap_or_else(|| {
            panic!(
                "no menu entry {item}; have {:?}",
                sh.app
                    .menu_entries()
                    .iter()
                    .map(|e| e.0.clone())
                    .collect::<Vec<_>>()
            )
        });
    assert!(e.1, "{item} is disabled");
    click(sh, (e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0));
}

fn header(row: usize) -> (f32, f32) {
    (
        yamaar_ui::studio::side_w() + 30.0,
        150.0 + row as f32 * 72.0,
    )
}

/// Mixer insert slot `slot` of strip `strip`.
fn slot(strip: usize, slot: usize) -> (f32, f32) {
    (
        yamaar_ui::studio::side_w() + strip as f32 * yamaar_ui::mixer::STRIP_W + 20.0,
        yamaar_ui::studio::mixer_y() + 24.0 + slot as f32 * 17.0 + 7.0,
    )
}

/// One edit that is one Undo step: the text changes, Undo gives the old text back, Redo the new one.
fn one_step(sh: &mut StudioShell, what: &str, edit: impl FnOnce(&mut StudioShell)) {
    let before = text(sh);
    sh.app.clear_history();
    edit(sh);
    let after = text(sh);
    assert_ne!(before, after, "{what}: the edit changed nothing");
    let m = sh.app.manager.as_ref().unwrap();
    assert_eq!(
        m.unnamed_steps(),
        0,
        "{what}: the step is named by typed commands, not an untyped host edit"
    );
    assert!(
        !matches!(
            m.last_command(),
            Some(yamaar_edit::manager::ProjectCommand::Edit)
        ),
        "{what}"
    );
    assert!(sh.app.undo(), "{what}: Undo has nothing to undo");
    let undone = text(sh);
    if undone != before {
        let (a, b): (Vec<&str>, Vec<&str>) = (before.lines().collect(), undone.lines().collect());
        let d: Vec<String> = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x != y)
            .map(|(x, y)| format!("{x:?} -> {y:?}"))
            .collect();
        panic!(
            "{what}: Undo does not restore the project; {} vs {} lines; {d:?}",
            a.len(),
            b.len()
        );
    }
    assert!(sh.app.redo(), "{what}: Redo has nothing to redo");
    assert_eq!(text(sh), after, "{what}: Redo does not return the edit");
    assert!(sh.app.undo());
    assert_eq!(text(sh), before, "{what}: second Undo");
    assert!(!sh.app.undo(), "{what}: more than one step was recorded");
}

fn add_insert(sh: &mut StudioShell, row: usize, entry: &str) {
    click(sh, header(row));
    sh.app.studio.open_page = 1;
    let zone = yamaar_ui::studio::lower_zone_rect();
    let b = yamaar_ui::device::add_button(zone.w);
    click(sh, (zone.x + b.x + b.w / 2.0, zone.y + b.y + b.h / 2.0));
    pick(sh, entry);
    sh.app.studio.open_page = 0;
}

#[test]
fn adding_and_removing_an_insert_are_one_undo_step_each() {
    let mut sh = shell("insert");
    one_step(&mut sh, "add insert", |sh| {
        add_insert(sh, 0, "Parametric EQ")
    });
    // really present after Redo
    assert!(sh.app.redo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(sh.project().unwrap().tracks[0].effects.len(), 1);
    sh.app.clear_history();
    one_step(&mut sh, "remove insert", |sh| {
        assert!(sh.app.context_click(slot(0, 0).0, slot(0, 0).1));
        pick(sh, "Remove");
    });
    assert!(sh.app.redo());
    sh.pump(Some(Duration::ZERO));
    assert!(sh.project().unwrap().tracks[0].effects.is_empty());
}

#[test]
fn insert_bypass_move_and_power_through_the_strip_menu_are_undo_steps() {
    for (n, item) in ["Bypass", "Move Down", "Power Off / On"]
        .into_iter()
        .enumerate()
    {
        let mut sh = shell(&format!("insmenu{n}"));
        add_insert(&mut sh, 0, "Parametric EQ");
        add_insert(&mut sh, 0, "Compressor");
        one_step(&mut sh, item, |sh| {
            assert!(sh.app.context_click(slot(0, 0).0, slot(0, 0).1));
            pick(sh, item);
        });
    }
}

#[test]
fn track_edits_listed_by_the_original_are_undo_steps() {
    let mut sh = shell("tracks");
    one_step(&mut sh, "duplicate track", |sh| {
        assert!(sh.app.context_click(header(0).0, header(0).1));
        pick(sh, "Duplicate track");
    });
    let mut sh = shell("tracks2");
    one_step(&mut sh, "delete track", |sh| {
        assert!(sh.app.context_click(header(0).0, header(0).1));
        pick(sh, "Delete track");
    });
    let mut sh = shell("tracks3");
    one_step(&mut sh, "track icon", |sh| {
        assert!(sh.app.context_click(header(0).0, header(0).1));
        pick(sh, "Choose Track Icon...");
        click(sh, (560.0 + 20.0 + 48.0 + 108.0, 285.0 + 54.0 + 32.0)); // the second glyph
    });
    let mut sh = shell("tracks4");
    one_step(&mut sh, "add return track", |sh| {
        assert!(sh.app.context_click(400.0, 400.0));
        pick(sh, "Add return track (for sends)");
    });
}

#[test]
fn splitting_a_clip_is_one_undo_step() {
    let mut sh = shell("split");
    // select the clip with a click on it, then split at a snapped beat
    let g = yamaar_ui::studio::nav_geometry();
    let at = (g.hbar.x + 4.0 * sh.app.studio.view.ppb as f32, 166.0);
    click(&mut sh, at);
    one_step(&mut sh, "split clip", |sh| {
        assert!(sh.app.split_selected_at(4.0));
    });
}

// ---- P8: mixer and plug-in state: each edit is one Undo step, and what was edited is in the saved file and comes back ----

/// Rectangle (window coordinates) of a part of mixer strip `strip`.
fn strip_part(
    sh: &StudioShell,
    strip: usize,
    pick: impl Fn(&yamaar_ui::mixer::StripGeometry) -> yamaar_gfx::Rect,
) -> yamaar_gfx::Rect {
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let area_h = yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y();
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, area_h, &strips[strip]);
    let r = pick(&g);
    yamaar_gfx::Rect::new(
        yamaar_ui::studio::side_w() + strip as f32 * yamaar_ui::mixer::STRIP_W + r.x,
        yamaar_ui::studio::mixer_y() + r.y,
        r.w,
        r.h,
    )
}

fn centre(r: yamaar_gfx::Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn drag_by(sh: &mut StudioShell, from: (f32, f32), to: (f32, f32)) {
    sh.app.mouse_down(from.0, from.1);
    for s in 1..=6 {
        let t = s as f32 / 6.0;
        sh.app
            .mouse_drag(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
    }
    sh.app.mouse_up_at(Some(to));
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn mixer_fader_pan_mute_and_solo_are_one_undo_step_each() {
    let mut sh = shell("mixer");
    one_step(&mut sh, "mute", |sh| {
        let c = centre(strip_part(sh, 0, |g| g.mute));
        click(sh, c);
    });
    let mut sh = shell("mixer2");
    one_step(&mut sh, "solo", |sh| {
        let c = centre(strip_part(sh, 0, |g| g.solo));
        click(sh, c);
    });
    let mut sh = shell("mixer3");
    one_step(&mut sh, "fader drag", |sh| {
        let f = strip_part(sh, 0, |g| g.fader);
        drag_by(
            sh,
            (f.x + f.w / 2.0, f.y + f.h * 0.6),
            (f.x + f.w / 2.0, f.y + f.h * 0.3),
        );
    });
    let mut sh = shell("mixer4");
    one_step(&mut sh, "pan drag", |sh| {
        let c = centre(strip_part(sh, 0, |g| g.pan));
        drag_by(sh, c, (c.0 + 30.0, c.1));
    });
}

#[test]
fn an_insert_knob_drag_is_one_undo_step() {
    let mut sh = shell("knob");
    add_insert(&mut sh, 0, "Compressor");
    sh.app.studio.open_page = 3;
    let zone = yamaar_ui::studio::lower_zone_rect();
    let er = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
    let lay = yamaar_ui::fxeditor::editor_layout(er, "compressor", 0);
    let (_, k) = lay.knobs[0];
    let c = (zone.x + k.x + k.w / 2.0, zone.y + k.y + k.h / 2.0);
    one_step(&mut sh, "insert knob", |sh| {
        drag_by(sh, c, (c.0, c.1 - 40.0));
    });
}

#[test]
fn mixer_and_insert_edits_are_in_the_saved_file_and_come_back_after_loading() {
    let mut sh = shell("saveback");
    let start_volume = sh.project().unwrap().tracks[0].volume;
    add_insert(&mut sh, 0, "Compressor");
    let f = strip_part(&sh, 0, |g| g.fader);
    drag_by(
        &mut sh,
        (f.x + f.w / 2.0, f.y + f.h * 0.6),
        (f.x + f.w / 2.0, f.y + f.h * 0.3),
    );
    let c = centre(strip_part(&sh, 0, |g| g.pan));
    drag_by(&mut sh, c, (c.0 + 30.0, c.1));
    let m = centre(strip_part(&sh, 0, |g| g.mute));
    click(&mut sh, m);
    let s = centre(strip_part(&sh, 1, |g| g.solo));
    click(&mut sh, s);
    sh.app.studio.open_page = 3;
    let zone = yamaar_ui::studio::lower_zone_rect();
    let er = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
    let (_, k) = yamaar_ui::fxeditor::editor_layout(er, "compressor", 0).knobs[0];
    let kc = (zone.x + k.x + k.w / 2.0, zone.y + k.y + k.h / 2.0);
    drag_by(&mut sh, kc, (kc.0, kc.1 - 40.0));
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap().clone();
    let (t0, t1) = (&p.tracks[0], &p.tracks[1]);
    assert!(t0.mute && t1.solo, "mute/solo reached the project");
    assert!(t0.volume != start_volume, "the fader moved");
    assert!(t0.pan > 0.0, "the pan moved right");
    assert_eq!(t0.effects.len(), 1);
    let knob_before: Vec<f64> = t0.effects[0].params.clone();
    // save to a file and open it again in a new shell
    let dir = std::env::temp_dir().join(format!("yamaar-undo-back-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("again.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh2 = StudioShell::headless(1480, 900).expect("a system font");
    sh2.load_project(path.to_str().unwrap(), true).unwrap();
    sh2.pump(Some(Duration::ZERO));
    let q = sh2.project().unwrap();
    let (u0, u1) = (&q.tracks[0], &q.tracks[1]);
    assert_eq!(
        (u0.volume.to_bits(), u0.pan.to_bits(), u0.mute, u1.solo),
        (t0.volume.to_bits(), t0.pan.to_bits(), t0.mute, t1.solo)
    );
    assert_eq!(u0.effects[0].params, knob_before, "the insert's knobs");
    // and what the Studio shows is the same
    let (a, b) = (&sh.app.studio.tracks, &sh2.app.studio.tracks);
    assert_eq!(a[0].header.volume.to_bits(), b[0].header.volume.to_bits());
    assert_eq!(a[0].header.mute, b[0].header.mute);
    assert_eq!(a[1].header.solo, b[1].header.solo);
}
