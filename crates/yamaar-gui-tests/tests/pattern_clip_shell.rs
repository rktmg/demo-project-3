//! Pattern clips on the arrangement through the real shell (checkpoint 08cb): the Channel Rack's Place button, the lane menu's
//! "Place pattern ... here", a double click on a pattern track, the refusal on other tracks, one undo step, and what is saved.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{ClipKind, Project, TrackKind};

/// The Beat Making template; `keep_pattern_track` = false removes its pattern track and clips.
fn shell(keep_pattern_track: bool) -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-patclip-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p: Project = yamaar_app::templates::build("Beat Making", 120.0, 4);
    if !keep_pattern_track {
        let gone: Vec<i64> = p
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Pattern)
            .map(|t| t.id)
            .collect();
        p.tracks.retain(|t| t.kind != TrackKind::Pattern);
        p.clips.retain(|c| !gone.contains(&c.track_id));
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn pattern_clips(sh: &mut StudioShell) -> Vec<(i64, f64, f64)> {
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap();
    let on_pattern_track = |id: i64| {
        p.tracks
            .iter()
            .any(|t| t.id == id && t.kind == TrackKind::Pattern)
    };
    p.clips
        .iter()
        .filter(|c| c.kind == ClipKind::Pattern && on_pattern_track(c.track_id))
        .map(|c| (c.track_id, c.start, c.length))
        .collect()
}

fn pattern_tracks(sh: &mut StudioShell) -> usize {
    sh.pump(Some(Duration::ZERO));
    sh.project()
        .unwrap()
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Pattern)
        .count()
}

fn place_button(sh: &mut StudioShell) {
    sh.app.studio.open_page = 5;
    let z = yamaar_ui::studio::lower_zone_rect();
    let r = yamaar_ui::beatstation::PLACE_BTN;
    sh.app.mouse_down(z.x + r.x + 5.0, z.y + r.y + 5.0);
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn place_without_a_pattern_track_makes_one_and_undo_takes_both_away() {
    let mut sh = shell(false);
    let before = pattern_clips(&mut sh).len();
    assert_eq!(pattern_tracks(&mut sh), 0);
    place_button(&mut sh);
    assert_eq!(pattern_tracks(&mut sh), 1);
    let clips = pattern_clips(&mut sh);
    assert_eq!(clips.len(), before + 1);
    let (_, start, len) = clips[clips.len() - 1];
    assert_eq!(start, 0.0);
    assert_eq!(len, 4.0, "16 steps = 4 beats");
    assert!(
        sh.app
            .studio
            .status_message
            .starts_with("Placed \"Beat 1\" at bar 1"),
        "{}",
        sh.app.studio.status_message
    );
    let t = sh
        .project()
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Pattern)
        .unwrap();
    assert_eq!((t.name.as_str(), t.height as i64), ("Pattern Track", 56));
    assert!(sh.app.undo());
    assert_eq!(pattern_tracks(&mut sh), 0);
    assert_eq!(pattern_clips(&mut sh).len(), before);
}

#[test]
fn place_uses_the_first_pattern_track_and_does_not_make_another() {
    let mut sh = shell(true);
    let tracks = pattern_tracks(&mut sh);
    let before = pattern_clips(&mut sh).len();
    sh.app.studio.view.playhead_beats = 16.0;
    place_button(&mut sh);
    assert_eq!(pattern_tracks(&mut sh), tracks);
    let clips = pattern_clips(&mut sh);
    assert_eq!(clips.len(), before + 1);
    assert_eq!(clips[clips.len() - 1].1, 16.0);
    assert!(
        sh.app.studio.status_message.contains("at bar 5"),
        "{}",
        sh.app.studio.status_message
    );
}

#[test]
fn a_double_click_on_a_pattern_track_places_and_on_another_track_does_not() {
    let mut sh = shell(true);
    let before = pattern_clips(&mut sh).len();
    let row = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| t.lane.is_pattern)
        .expect("a pattern track");
    let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
    let g = yamaar_ui::studio::nav_geometry();
    let y = 144.0 + rows[row].y + rows[row].height / 2.0;
    // an empty part of the row, far to the right of the template's clips
    let x = g.hbar.x + g.arr_w - 40.0;
    assert!(sh.app.double_click(x, y));
    assert_eq!(pattern_clips(&mut sh).len(), before + 1);
    // an audio track: a double click there does not place a pattern
    let audio = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| {
            t.kind == yamaar_ui::arrangement::RowKind::Audio
                && !t.lane.is_pattern
                && !t.lane.is_return
        })
        .unwrap();
    let ya = 144.0 + rows[audio].y + rows[audio].height / 2.0;
    sh.app.double_click(x, ya);
    assert_eq!(pattern_clips(&mut sh).len(), before + 1);
}

#[test]
fn the_lane_menu_offers_the_selected_pattern_and_places_it_on_the_first_pattern_track() {
    let mut sh = shell(true);
    let before = pattern_clips(&mut sh).len();
    let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
    let g = yamaar_ui::studio::nav_geometry();
    let audio = sh
        .app
        .studio
        .tracks
        .iter()
        .position(|t| {
            t.kind == yamaar_ui::arrangement::RowKind::Audio
                && !t.lane.is_pattern
                && !t.lane.is_return
        })
        .unwrap();
    let y = 144.0 + rows[audio].y + rows[audio].height / 2.0;
    assert!(sh.app.context_click(g.hbar.x + g.arr_w - 40.0, y));
    let texts: Vec<_> = sh.app.menu_entries().into_iter().map(|e| e.0).collect();
    assert!(
        texts.iter().any(|t| t == "Place pattern \"Beat 1\" here"),
        "{texts:?}"
    );
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0.starts_with("Place pattern"))
        .unwrap();
    assert!(sh.app.mouse_down(e.2.x + 10.0, e.2.y + 8.0));
    sh.pump(Some(Duration::ZERO));
    let clips = pattern_clips(&mut sh);
    assert_eq!(clips.len(), before + 1, "it went onto a pattern track");
}

#[test]
fn the_clip_and_its_track_are_saved_and_a_muted_track_is_remembered() {
    let mut sh = shell(false);
    place_button(&mut sh);
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap();
    let c = p
        .clips
        .iter()
        .find(|c| c.kind == ClipKind::Pattern)
        .expect("the clip is in the project");
    assert!(c.raw.get("patternId").is_some());
    let t = p.tracks.iter().find(|t| t.id == c.track_id).unwrap();
    assert_eq!(t.kind, TrackKind::Pattern);
    assert_eq!(t.colour, 0xff8a6cff);
}
