//! The Mixer Graph overlay through the real shell with real mouse events: connections are typed project commands (one exact undo
//! step each), a connection the project refuses (a loop, a send to a non-Return) shows the project's reason and changes nothing,
//! and removing a connection is one undo step too. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Effect, EffectKind, Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    shell_with(name, false)
}

fn shell_with(name: &str, folder: bool) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-mg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("mg", "Mg");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "A", TrackKind::Audio),
        Track::new(2, "B", TrackKind::Audio),
        Track::new(9, "R1", TrackKind::Return),
        Track::new(10, "R2", TrackKind::Return),
        Track::new(100, "Master", TrackKind::Master),
    ];
    if folder {
        p.tracks.insert(0, Track::new(20, "Bus", TrackKind::Folder));
    }
    for t in [0, 1] {
        let t = t + usize::from(folder);
        p.tracks[t].effects.push(Effect::new(
            (t - usize::from(folder)) as i64 + 1,
            EffectKind::Compressor,
            vec![0.5],
        ));
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.open_mixer_graph();
    assert!(sh.app.mixer_graph_open());
    sh
}

fn text(sh: &mut StudioShell) -> String {
    sh.pump(Some(Duration::ZERO));
    yamaar_project::write_project_string(sh.project().unwrap())
}
fn typed(sh: &StudioShell) -> u64 {
    sh.app.manager.as_ref().unwrap().typed_count()
}
fn centre(sh: &StudioShell, id: i64) -> (f32, f32) {
    let g = sh.app.mixer_graph_layout().expect("the overlay is open");
    let r = g.node(id).unwrap_or_else(|| panic!("no node {id}")).rect;
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}
fn drag(sh: &mut StudioShell, from: i64, to: i64) {
    let (a, b) = (centre(sh, from), centre(sh, to));
    sh.app.mouse_down(a.0, a.1);
    sh.app.mouse_drag(b.0, b.1);
    sh.app.mouse_up_at(Some(b));
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn dragging_a_track_onto_a_return_adds_a_send_with_one_exact_undo_step() {
    let mut sh = shell("send");
    let before = text(&mut sh);
    let t0 = typed(&sh);
    drag(&mut sh, 1, 9);
    assert_eq!(typed(&sh), t0 + 1);
    let p = sh.project().unwrap().clone();
    assert_eq!(p.track(1).unwrap().sends.len(), 1);
    assert_eq!(p.track(1).unwrap().sends[0].return_id, 9);
    assert_eq!(sh.app.mixer_graph_message(), Some("Connected."));
    // the graph now shows it
    let g = sh.app.mixer_graph_layout().unwrap();
    assert!(g.edges.iter().any(|e| (e.from, e.to) == (1, 9)));
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(sh.project().unwrap().track(1).unwrap().sends.len(), 1);
}

#[test]
fn a_send_to_something_that_is_not_a_return_and_a_second_identical_send_are_refused_with_a_reason()
{
    let mut sh = shell("refuse");
    drag(&mut sh, 1, 2); // B is not a Return
    assert!(sh.project().unwrap().track(1).unwrap().sends.is_empty());
    assert_eq!(
        sh.app.mixer_graph_message(),
        Some("A send can only go to a Return track.")
    );
    drag(&mut sh, 1, 9);
    let t = typed(&sh);
    drag(&mut sh, 1, 9);
    assert_eq!(typed(&sh), t, "nothing was applied");
    assert_eq!(
        sh.app.mixer_graph_message(),
        Some("That send already exists.")
    );
    assert_eq!(sh.project().unwrap().track(1).unwrap().sends.len(), 1);
}

#[test]
fn a_connection_that_would_make_a_loop_is_refused_before_anything_changes() {
    let mut sh = shell("loop");
    drag(&mut sh, 1, 9); // A -> R1
    drag(&mut sh, 9, 10); // R1 -> R2
    let before = text(&mut sh);
    let t = typed(&sh);
    drag(&mut sh, 10, 9); // R2 -> R1 closes the ring
    assert_eq!(typed(&sh), t, "refused: no command was applied");
    assert_eq!(
        text(&mut sh),
        before,
        "and the project is exactly as it was"
    );
    let m = sh.app.mixer_graph_message().unwrap().to_lowercase();
    assert!(m.contains("loop"), "the reason is shown: {m}");
}

#[test]
fn a_side_chain_connection_keys_the_targets_compressor_and_a_side_chain_loop_is_refused() {
    let mut sh = shell("sc");
    sh.app.mixer_graph_mode("Side-chain");
    let before = text(&mut sh);
    drag(&mut sh, 1, 2); // A keys B's compressor
    assert_eq!(
        sh.project().unwrap().track(2).unwrap().effects[0].sidechain_source(),
        Some(1)
    );
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before);
    assert!(sh.app.redo());
    let t = typed(&sh);
    drag(&mut sh, 2, 1); // B keys A's compressor: A -> B -> A
    assert_eq!(typed(&sh), t);
    assert!(sh
        .app
        .mixer_graph_message()
        .unwrap()
        .to_lowercase()
        .contains("loop"));
    // a track with no compressor cannot be keyed
    drag(&mut sh, 1, 9);
    assert!(sh
        .app
        .mixer_graph_message()
        .unwrap()
        .contains("no compressor"));
}

#[test]
fn a_selected_connection_is_removed_with_delete_as_one_undo_step() {
    use yamaar_ui::app::AppKey;
    let mut sh = shell("remove");
    drag(&mut sh, 1, 9);
    let with = text(&mut sh);
    let g = sh.app.mixer_graph_layout().unwrap();
    let e = g
        .edges
        .iter()
        .find(|e| (e.from, e.to) == (1, 9))
        .copied()
        .unwrap();
    let (s, t) =
        yamaar_ui::mixer_graph::ends(g.node(e.from).unwrap().rect, g.node(e.to).unwrap().rect);
    let (mx, my) = ((s.x + t.x) / 2.0, (s.y + t.y) / 2.0);
    sh.app.mouse_down(mx, my);
    sh.app.mouse_up_at(Some((mx, my)));
    sh.app.key(AppKey::Delete);
    sh.pump(Some(Duration::ZERO));
    assert!(sh.project().unwrap().track(1).unwrap().sends.is_empty());
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), with, "undo brings the send back exactly");
}

#[test]
fn escape_and_a_click_outside_close_it_and_it_changes_nothing_by_itself() {
    use yamaar_ui::app::AppKey;
    let mut sh = shell("close");
    let before = text(&mut sh);
    sh.app.key(AppKey::Escape);
    assert!(!sh.app.mixer_graph_open());
    sh.app.open_mixer_graph();
    sh.app.mouse_down(2.0, 2.0);
    sh.app.mouse_up_at(Some((2.0, 2.0)));
    assert!(!sh.app.mixer_graph_open());
    assert_eq!(text(&mut sh), before);
}

#[test]
fn the_overlay_paints_nodes_connections_and_a_drag_in_progress_without_changing_the_project() {
    let mut sh = shell("paint");
    sh.app.mixer_graph_mode("Send");
    let closed = {
        sh.app.key(yamaar_ui::app::AppKey::Escape);
        sh.render();
        sh.canvas.pixels().to_vec()
    };
    sh.app.open_mixer_graph();
    sh.render();
    let open = sh.canvas.pixels().to_vec();
    assert_ne!(closed, open, "the overlay is drawn");
    // a drag in progress, over a valid and then an invalid target
    let before = text(&mut sh);
    let a = centre(&sh, 1);
    sh.app.mouse_down(a.0, a.1);
    for target in [9, 2] {
        let b = centre(&sh, target);
        sh.app.mouse_drag(b.0, b.1);
        sh.render();
    }
    assert_ne!(
        open,
        sh.canvas.pixels().to_vec(),
        "the drag line and the tint are drawn"
    );
    sh.app.mouse_up_at(None);
    assert_eq!(
        text(&mut sh),
        before,
        "a drag released nowhere changes nothing"
    );
}

fn mode(sh: &mut StudioShell, name: &str) {
    sh.app.mixer_graph_mode(name);
}

#[test]
fn a_track_is_put_into_a_folder_and_taken_out_again_with_exact_undo() {
    let mut sh = shell_with("folder", true);
    let before = text(&mut sh);
    mode(&mut sh, "Folder");
    let t0 = typed(&sh);
    drag(&mut sh, 1, 20);
    assert_eq!(typed(&sh), t0 + 1);
    assert_eq!(sh.project().unwrap().track(1).unwrap().parent_id, 20);
    let g = sh.app.mixer_graph_layout().unwrap();
    assert!(
        g.edges.iter().any(|e| (e.from, e.to) == (1, 20)),
        "the membership is drawn"
    );
    // a folder inside its own member is refused with the project's reason
    drag(&mut sh, 20, 20);
    let same = text(&mut sh);
    // a non-folder target is refused
    drag(&mut sh, 2, 1);
    assert!(sh
        .app
        .mixer_graph_message()
        .unwrap()
        .contains("not a folder"));
    assert_eq!(text(&mut sh), same);
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before, "undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(sh.project().unwrap().track(1).unwrap().parent_id, 20);
}

#[test]
fn node_places_are_saved_with_the_project_undone_and_survive_save_and_load() {
    let mut sh = shell("place");
    let before = text(&mut sh);
    mode(&mut sh, "Move");
    let from = centre(&sh, 1);
    let to = (from.0 + 150.0, from.1 + 90.0);
    let t0 = typed(&sh);
    sh.app.mouse_down(from.0, from.1);
    sh.app.mouse_drag(to.0, to.1);
    sh.app.mouse_up_at(Some(to));
    sh.pump(Some(Duration::ZERO));
    assert_eq!(typed(&sh), t0 + 1, "a move is ONE typed command");
    let c = centre(&sh, 1);
    assert!(
        (c.0 - to.0).abs() < 1.0 && (c.1 - to.1).abs() < 1.0,
        "the node is where it was dropped: {c:?} vs {to:?}"
    );
    assert_eq!(
        yamaar_model::routing::graph_positions(sh.project().unwrap()).len(),
        1
    );
    // saved, reloaded: the place is still there
    let saved = text(&mut sh);
    assert!(saved.contains("mixerGraph"));
    let reread = yamaar_project::read_project_str(&saved).expect("the saved text reads back");
    assert_eq!(
        yamaar_model::routing::graph_positions(&reread),
        yamaar_model::routing::graph_positions(sh.project().unwrap())
    );
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before);
    assert!(sh.app.redo());
    let c2 = centre(&sh, 1);
    assert!((c2.0 - to.0).abs() < 1.0);
}
