//! The Beat Station pattern chip's right-click menu through the real shell (checkpoint 08cd): the entries, Move earlier /
//! later, Duplicate, Rename (the clips follow), Place on a new pattern track, Delete (its clips go too) and one undo step each.
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-chip-{}-{}",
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

fn names(sh: &StudioShell) -> Vec<String> {
    sh.app
        .studio
        .rack
        .patterns
        .iter()
        .map(|p| p.name.clone())
        .collect()
}

/// Right-click the chip at list position `i`.
fn right_click_chip(sh: &mut StudioShell, i: usize) {
    let z = yamaar_ui::studio::lower_zone_rect();
    let r = yamaar_ui::beatstation::chip_rects(&names(sh))[i];
    sh.app.context_click(z.x + r.x + 4.0, z.y + r.y + 4.0);
}

fn pick(sh: &mut StudioShell, text: &str) {
    let (_, enabled, r) = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|(t, _, _)| t == text)
        .unwrap_or_else(|| panic!("no menu entry {text}"));
    assert!(enabled, "{text} is disabled");
    sh.app.mouse_down(r.x + r.w * 0.5, r.y + r.h * 0.5);
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
}

fn with_three(sh: &mut StudioShell) {
    sh.app.studio.rack.add_pattern();
    sh.app.studio.rack.add_pattern();
}

fn clips_of(sh: &StudioShell, id: i64) -> usize {
    sh.app
        .studio
        .clips
        .iter()
        .filter(|c| c.pattern == id)
        .count()
}

#[test]
fn the_menu_lists_the_original_entries_and_disables_the_ends() {
    let mut sh = shell();
    with_three(&mut sh);
    right_click_chip(&mut sh, 0);
    let e = sh.app.menu_entries();
    let texts: Vec<&str> = e
        .iter()
        .map(|x| x.0.as_str())
        .filter(|t| !t.is_empty())
        .collect();
    // (Swing, ADR-0021, follows them: nothing the user knew moved)
    assert_eq!(texts[7..], ["Swing"]);
    assert_eq!(
        texts[..7],
        [
            "Rename...",
            "Duplicate (independent copy)",
            "Move earlier",
            "Move later",
            "Place at the playhead",
            "Place on a new pattern track",
            "Delete..."
        ]
    );
    assert!(!e.iter().find(|x| x.0 == "Move earlier").unwrap().1);
    assert!(e.iter().find(|x| x.0 == "Move later").unwrap().1);
}

#[test]
fn move_later_and_earlier_are_one_undo_step_each() {
    let mut sh = shell();
    with_three(&mut sh);
    let first = names(&sh);
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Move later");
    let moved = names(&sh);
    assert_eq!(moved[1], first[0]);
    assert_eq!(moved[0], first[1]);
    right_click_chip(&mut sh, 1);
    pick(&mut sh, "Move earlier");
    assert_eq!(names(&sh), first);
    sh.app.undo();
    assert_eq!(names(&sh), moved);
}

#[test]
fn duplicate_makes_an_independent_copy_and_undo_removes_it() {
    let mut sh = shell();
    let n = names(&sh).len();
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Duplicate (independent copy)");
    assert_eq!(names(&sh).len(), n + 1);
    sh.app.undo();
    assert_eq!(names(&sh).len(), n);
}

#[test]
fn place_on_a_new_pattern_track_adds_a_track_and_a_clip() {
    let mut sh = shell();
    let id = sh.app.studio.rack.patterns[0].id;
    let (t0, c0) = (sh.app.studio.tracks.len(), clips_of(&sh, id));
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Place on a new pattern track");
    assert_eq!(sh.app.studio.tracks.len(), t0 + 1);
    assert_eq!(clips_of(&sh, id), c0 + 1);
    sh.app.undo();
    assert_eq!(sh.app.studio.tracks.len(), t0);
    assert_eq!(clips_of(&sh, id), c0);
}

#[test]
fn place_at_the_playhead_uses_the_clicked_pattern() {
    let mut sh = shell();
    with_three(&mut sh);
    let id = sh.app.studio.rack.patterns[1].id;
    let c0 = clips_of(&sh, id);
    right_click_chip(&mut sh, 1);
    pick(&mut sh, "Place at the playhead");
    assert_eq!(clips_of(&sh, id), c0 + 1);
}

#[test]
fn deleting_a_pattern_removes_its_clips_and_undo_brings_everything_back() {
    let mut sh = shell();
    with_three(&mut sh);
    let id = sh.app.studio.rack.patterns[1].id;
    right_click_chip(&mut sh, 1);
    pick(&mut sh, "Place on a new pattern track");
    assert_eq!(clips_of(&sh, id), 1);
    let n = names(&sh).len();
    right_click_chip(&mut sh, 1);
    pick(&mut sh, "Delete...");
    // it asks first: Cancel keeps everything, Enter deletes
    assert_eq!(names(&sh).len(), n);
    assert!(sh.app.prompt_text().is_some());
    assert!(sh.app.key(yamaar_ui::app::AppKey::Escape));
    assert_eq!(names(&sh).len(), n);
    assert_eq!(clips_of(&sh, id), 1);
    right_click_chip(&mut sh, 1);
    pick(&mut sh, "Delete...");
    assert!(sh.app.key(yamaar_ui::app::AppKey::Enter));
    assert_eq!(names(&sh).len(), n - 1);
    assert_eq!(clips_of(&sh, id), 0);
    assert!(sh.app.studio.status_message.contains("and its 1 clip(s)"));
    sh.app.undo();
    assert_eq!(names(&sh).len(), n);
    assert_eq!(clips_of(&sh, id), 1);
}

#[test]
fn the_last_pattern_cannot_be_deleted() {
    let mut sh = shell();
    // leave one pattern the way the model allows it: the others go with the clips that play them (a view that deleted them
    // under a clip would be refused as a pattern a clip still plays)
    sh.app.edit_project(|p| {
        let mut r = yamaar_model::rack::Rack::read(&p.raw).expect("a rack");
        r.patterns.truncate(1);
        r.selected_pattern = r.patterns[0].id.get();
        r.write(&mut p.raw);
        let keep = r.patterns[0].id.get();
        p.clips.retain(|c| {
            c.kind != yamaar_model::ClipKind::Pattern
                || yamaar_model::patterns::pattern_of(c) == Some(keep)
        });
    });
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Delete...");
    assert_eq!(names(&sh).len(), 1);
    assert_eq!(
        sh.app.studio.status_message,
        "The last pattern cannot be deleted."
    );
}

#[test]
fn renaming_a_pattern_renames_its_clips() {
    let mut sh = shell();
    let id = sh.app.studio.rack.patterns[0].id;
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Place on a new pattern track");
    right_click_chip(&mut sh, 0);
    pick(&mut sh, "Rename...");
    let old = sh.app.prompt_text().unwrap().to_string();
    for _ in 0..old.chars().count() {
        assert!(sh.app.key(yamaar_ui::app::AppKey::Backspace));
    }
    for ch in "Drums".chars() {
        assert!(sh.app.text_input(ch));
    }
    assert!(sh.app.key(yamaar_ui::app::AppKey::Enter));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(names(&sh)[0], "Drums");
    assert!(sh
        .app
        .studio
        .clips
        .iter()
        .filter(|c| c.pattern == id)
        .all(|c| c.name == "Drums"));
}

fn double_click(sh: &mut StudioShell, x: f32, y: f32) {
    for _ in 0..2 {
        sh.app.mouse_down(x, y);
        sh.app.mouse_up();
    }
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn a_double_click_on_a_chip_opens_the_rename_prompt() {
    let mut sh = shell();
    with_three(&mut sh);
    let z = yamaar_ui::studio::lower_zone_rect();
    let r = yamaar_ui::beatstation::chip_rects(&names(&sh))[1];
    double_click(&mut sh, z.x + r.x + 4.0, z.y + r.y + 4.0);
    assert_eq!(sh.app.prompt_text(), Some(names(&sh)[1].as_str()));
    assert_eq!(sh.app.studio.rack.pattern().unwrap().name, names(&sh)[1]);
}

#[test]
fn a_double_click_on_the_empty_chip_strip_makes_a_new_pattern_in_one_undo_step() {
    let mut sh = shell();
    let n = names(&sh).len();
    let z = yamaar_ui::studio::lower_zone_rect();
    double_click(&mut sh, z.x + 650.0, z.y + 15.0);
    assert_eq!(names(&sh).len(), n + 1);
    assert!(sh.app.undo());
    assert_eq!(names(&sh).len(), n);
}
