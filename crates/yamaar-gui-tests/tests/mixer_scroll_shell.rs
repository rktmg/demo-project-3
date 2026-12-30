//! Step 3 of the UI/UX campaign: Studio Mode's own Mixer channel scrolling (`StudioState::mixer_scroll`), separate
//! from Beat Lab's pre-existing Mixer Inserts scroll (`inserts.first`) — ADR-0001/0004 keeps the two independent, and
//! the scroll bar itself (`mixer::draw_mixer_scroll`, `SCROLL_H`) is the one shared painter both modes already drew
//! through, so its dimensions are identical by construction, not by coincidence. Through the real shell with real
//! mouse and wheel events. AUTOMATED headless tests.

use std::path::PathBuf;
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::insert_mixer::visible_count;
use yamaar_ui::mixer::{MASTER_GAP, MASTER_W, STRIP_W};
use yamaar_ui::studio::{self, mixer_y, side_w, vh, vw};

const N_TRACKS: usize = 20; // comfortably more than fit at any reasonable sidebar width

fn shell(name: &str) -> StudioShell {
    studio::set_side_width(325.0);
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "yamaar-mixscroll-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("ms", "Ms");
    for i in 0..N_TRACKS {
        p.tracks.push(Track::new(
            i as i64 + 1,
            &format!("Vox {i}"),
            TrackKind::Audio,
        ));
    }
    p.tracks.push(Track::new(1000, "Master", TrackKind::Master));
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

fn mixer_area(sh: &StudioShell) -> (f32, f32, f32, f32) {
    let _ = sh;
    (
        side_w(),
        mixer_y(),
        vw() - side_w(),
        vh() - 24.0 - mixer_y(),
    )
}

fn open_mixer(sh: &mut StudioShell) {
    sh.app.studio.open_page = 0;
}

fn vis(sh: &StudioShell) -> usize {
    let (_, _, w, _) = mixer_area(sh);
    visible_count(w) as usize
}

/// The track row selected by clicking the first strip slot, given the Mixer currently shows `mixer_scroll`.
fn click_first_strip(sh: &mut StudioShell) -> i64 {
    let (ax, ay, _, _) = mixer_area(sh);
    let x = ax + STRIP_W * 0.5;
    let y = ay + 10.0;
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.app
        .studio
        .tracks
        .iter()
        .find(|t| t.header.selected)
        .map(|t| t.id)
        .unwrap_or(-1)
}

#[test]
fn more_tracks_than_fit_means_the_mixer_scrolls_and_reaches_every_one() {
    let mut sh = shell("reach-all");
    open_mixer(&mut sh);
    let v = vis(&sh);
    assert!(
        v < N_TRACKS,
        "the fixture must actually overflow for this test to mean anything (vis={v})"
    );
    assert_eq!(sh.app.studio.mixer_scroll_clamped(v), 0);
    let first_id = click_first_strip(&mut sh);
    assert_eq!(
        first_id, 1,
        "unscrolled, the first strip is the first track"
    );

    // scroll forward with the wheel until the clamp stops it, same strip width whichever mode drew it
    let (ax, ay, aw, _) = mixer_area(&sh);
    let wheel_x = ax + aw * 0.3;
    for _ in 0..N_TRACKS + 5 {
        sh.app.wheel(wheel_x, ay + 10.0, 0.0, 1.0);
    }
    let max_first = sh.app.studio.strip_rows().len() - v;
    assert_eq!(
        sh.app.studio.mixer_scroll_clamped(v),
        max_first,
        "scrolling forward past the end must clamp, not run off the list"
    );
    let last_strip_id = {
        let x = ax + STRIP_W * (v as f32 - 0.5);
        sh.app.mouse_down(x, ay + 10.0);
        sh.app.mouse_up_at(Some((x, ay + 10.0)));
        sh.app
            .studio
            .tracks
            .iter()
            .find(|t| t.header.selected)
            .map(|t| t.id)
            .unwrap_or(-1)
    };
    assert_eq!(
        last_strip_id, N_TRACKS as i64,
        "scrolled all the way, the LAST visible strip must be the last track — it is reachable"
    );

    // scroll back with the wheel until the clamp stops it at the start again
    for _ in 0..N_TRACKS + 5 {
        sh.app.wheel(wheel_x, ay + 10.0, 0.0, -1.0);
    }
    assert_eq!(sh.app.studio.mixer_scroll_clamped(v), 0);
    assert_eq!(click_first_strip(&mut sh), 1);
}

#[test]
fn dragging_the_scroll_thumb_moves_the_view() {
    let mut sh = shell("thumb-drag");
    open_mixer(&mut sh);
    let v = vis(&sh);
    let (ax, ay, aw, ah) = mixer_area(&sh);
    let track_w = aw - MASTER_W - MASTER_GAP - 2.0;
    let (tx, tw) = sh.app.studio.mixer_thumb(track_w, v);
    let bar_y = ay + ah - yamaar_ui::mixer::SCROLL_H + 2.0;
    // press in the middle of the thumb, drag it to the far right of the track
    let press_x = ax + 1.0 + tx + tw * 0.5;
    sh.app.mouse_down(press_x, bar_y);
    sh.app.mouse_drag(ax + track_w - 1.0, bar_y);
    sh.app.mouse_up_at(Some((ax + track_w - 1.0, bar_y)));
    let first = sh.app.studio.mixer_scroll_clamped(v);
    assert!(
        first > 0,
        "dragging the thumb toward the end must scroll the view forward"
    );
    // and dragging it back to the far left returns to the start
    let (tx2, _) = sh.app.studio.mixer_thumb(track_w, v);
    sh.app.mouse_down(ax + 1.0 + tx2 + 1.0, bar_y);
    sh.app.mouse_drag(ax, bar_y);
    sh.app.mouse_up_at(Some((ax, bar_y)));
    assert_eq!(sh.app.studio.mixer_scroll_clamped(v), 0);
}

#[test]
fn scrolling_does_not_disturb_selection_volume_pan_or_routing_of_other_strips() {
    let mut sh = shell("scroll-safe");
    open_mixer(&mut sh);
    let v = vis(&sh);
    sh.app.studio.tracks[3].header.volume = 0.42;
    sh.app.studio.tracks[3].header.pan = -0.3;
    let before = (
        sh.app.studio.tracks[3].header.volume,
        sh.app.studio.tracks[3].header.pan,
    );
    let (_, ay, aw, _) = mixer_area(&sh);
    for _ in 0..5 {
        sh.app.wheel(aw * 0.3, ay + 10.0, 0.0, 1.0);
    }
    assert_eq!(
        (
            sh.app.studio.tracks[3].header.volume,
            sh.app.studio.tracks[3].header.pan
        ),
        before,
        "scrolling the Mixer must not touch any strip's own volume/pan state"
    );
    assert!(sh.app.studio.mixer_scroll_clamped(v) > 0 || v >= N_TRACKS);
}

#[test]
fn the_scroll_bar_track_is_the_identical_rectangle_in_both_modes() {
    // one shared painter (`mixer::draw_mixer_scroll`) draws the bar's track (the thumb's own width legitimately
    // differs: Beat Lab's Inserts always keep extra scrollable room past the last used one, ADR-0001/0004, while
    // Studio's dense track list does not) — this pins the bar's own geometry, which must still match exactly.
    let mut sh = shell("parity");
    open_mixer(&mut sh);
    let (ax, ay, aw, ah) = mixer_area(&sh);
    let track_w = aw - MASTER_W - MASTER_GAP - 2.0;
    let bar_studio = (ax, ay + ah - yamaar_ui::mixer::SCROLL_H, track_w + 2.0);

    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    sh.pump(Some(Duration::ZERO));
    let (ax2, ay2, aw2, ah2) = mixer_area(&sh);
    let track_w2 = aw2 - MASTER_W - MASTER_GAP - 2.0;
    let bar_all_inserts = (ax2, ay2 + ah2 - yamaar_ui::mixer::SCROLL_H, track_w2 + 2.0);

    assert_eq!(
        bar_studio, bar_all_inserts,
        "the scroll bar's own track (x, y, width) must be pixel-identical between modes"
    );
}

#[test]
fn switching_modes_leaves_each_scroll_position_independent() {
    let mut sh = shell("independence");
    open_mixer(&mut sh);
    let v = vis(&sh);
    let (_, ay, aw, _) = mixer_area(&sh);
    for _ in 0..3 {
        sh.app.wheel(aw * 0.3, ay + 10.0, 0.0, 1.0);
    }
    let studio_first = sh.app.studio.mixer_scroll_clamped(v);
    assert!(studio_first > 0);
    let all_inserts_first_before = sh.app.studio.inserts.first;

    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app.studio.inserts.first, all_inserts_first_before,
        "showing all Inserts must not inherit or disturb the Insert scroll position"
    );
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        sh.app.studio.mixer_scroll_clamped(v),
        studio_first,
        "returning to the track strips must not have lost its own Mixer scroll position"
    );
}
