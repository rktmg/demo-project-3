//! A pattern track has no Solo button and no mixer strip (checkpoint 08ce): the header, the strip list and the strip clicks
//! (a strip's place no longer equals its track row). AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-pstrip-{}-{}",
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
    sh.app.studio.open_page = 0;
    sh.app.clear_history();
    sh
}

fn pattern_rows(sh: &StudioShell) -> Vec<usize> {
    let t = &sh.app.studio.tracks;
    (0..t.len()).filter(|i| t[*i].lane.is_pattern).collect()
}

#[test]
fn the_template_pattern_track_has_no_solo_and_no_strip() {
    let sh = shell();
    let rows = pattern_rows(&sh);
    assert!(
        !rows.is_empty(),
        "the Beat Making template has a pattern track"
    );
    for r in &rows {
        assert!(!sh.app.studio.tracks[*r].header.show_solo);
    }
    let others = sh
        .app
        .studio
        .tracks
        .iter()
        .filter(|t| !t.lane.is_pattern && t.kind != yamaar_ui::arrangement::RowKind::Master)
        .count();
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    assert_eq!(strips.len(), others);
    assert_eq!(sh.app.studio.strip_rows().len(), others);
    assert!(sh.app.studio.strip_rows().iter().all(|r| !rows.contains(r)));
}

#[test]
fn a_strip_click_selects_the_track_it_shows_not_the_row_with_the_same_number() {
    let mut sh = shell();
    let rows = sh.app.studio.strip_rows();
    // the first strip whose row differs from its place (a pattern track stands before it)
    let (slot, row) = rows
        .iter()
        .enumerate()
        .find(|(i, r)| i != *r)
        .map(|(i, r)| (i, *r))
        .expect("a pattern track before another track");
    let x = 325.0 + slot as f32 * yamaar_ui::mixer::STRIP_W + 30.0;
    let y = yamaar_ui::studio::mixer_y() + 4.0;
    sh.app.mouse_down(x, y);
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
    let sel: Vec<usize> = (0..sh.app.studio.tracks.len())
        .filter(|i| sh.app.studio.tracks[*i].header.selected)
        .collect();
    assert_eq!(sel, vec![row]);
}

#[test]
fn the_header_layout_drops_the_s_button_without_solo() {
    let sh = shell();
    let r = pattern_rows(&sh)[0];
    assert!(!sh.app.studio.tracks[r].header.solo);
    let (b, _) = yamaar_ui::tracklist::compact_layout(0.0, 30.0, 0.0, false, false);
    assert_eq!(b.iter().map(|x| x.0).collect::<Vec<_>>(), vec!['M']);
    let (b, _) = yamaar_ui::tracklist::compact_layout(0.0, 30.0, 0.0, false, true);
    assert_eq!(b.iter().map(|x| x.0).collect::<Vec<_>>(), vec!['S', 'M']);
}
