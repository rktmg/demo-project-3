//! Where a cut pattern clip plays on (checkpoint 08cf): a split writes `patternOffset` to the project (not
//! `sourceOffsetSeconds`), it is read back for the drawing, and the engine's plan starts the right half mid-pattern.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::ClipKind;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-poff-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 5;
    sh.app.clear_history();
    sh
}

/// Places the selected pattern at beat 0 on a NEW pattern track and cuts it at beat 1.5; returns the two clip ids.
fn placed_and_cut(sh: &mut StudioShell) -> (i64, i64) {
    sh.app.studio.view.playhead_beats = 0.0;
    let id = sh.app.studio.rack.patterns[0].id;
    let z = yamaar_ui::studio::lower_zone_rect();
    let names: Vec<String> = sh
        .app
        .studio
        .rack
        .patterns
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let r = yamaar_ui::beatstation::chip_rects(&names)[0];
    sh.app.context_click(z.x + r.x + 4.0, z.y + r.y + 4.0);
    let (_, _, e) = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|(t, _, _)| t == "Place on a new pattern track")
        .unwrap();
    sh.app.mouse_down(e.x + 5.0, e.y + 5.0);
    sh.app.mouse_up();
    let first = sh
        .app
        .studio
        .clips
        .iter()
        .find(|c| c.pattern == id && c.selected)
        .map(|c| c.id)
        .expect("the placed clip is selected");
    sh.app.studio.view.playhead_beats = 1.5;
    assert!(sh.app.key(yamaar_ui::app::AppKey::Split));
    sh.pump(Some(Duration::ZERO));
    let second = sh
        .app
        .studio
        .clips
        .iter()
        .filter(|c| c.pattern == id)
        .map(|c| c.id)
        .find(|c| {
            *c != first
                && sh
                    .app
                    .studio
                    .clips
                    .iter()
                    .any(|x| x.id == *c && x.start == 1.5)
        })
        .expect("the right half");
    (first, second)
}

#[test]
fn a_split_writes_pattern_offset_and_leaves_the_audio_offset_alone() {
    let mut sh = shell();
    let (first, second) = placed_and_cut(&mut sh);
    let p = sh.project().unwrap();
    let off = |id: i64| {
        p.clips.iter().find(|c| c.id == id).map(|c| {
            (
                c.raw.get("patternOffset").and_then(|v| v.as_f64()),
                c.source_offset_seconds,
            )
        })
    };
    let (po, so) = off(second).unwrap();
    assert_eq!(po, Some(1.5));
    assert_eq!(so, 0.0);
    let (po, so) = off(first).unwrap();
    assert!(po.unwrap_or(0.0) == 0.0 && so == 0.0);
    assert!(p
        .clips
        .iter()
        .any(|c| c.id == second && c.kind == ClipKind::Pattern));
}

#[test]
fn the_offset_is_read_back_for_the_drawing() {
    let mut sh = shell();
    let (_, second) = placed_and_cut(&mut sh);
    let p = sh.project().unwrap();
    let st = yamaar_app::project_view::studio_from_project(p);
    let c = st.clips.iter().find(|c| c.id == second).unwrap();
    assert_eq!(c.trim_beats, 1.5);
}
