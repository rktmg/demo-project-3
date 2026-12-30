//! ADR-0004 through the real shell with real mouse events: "Delete track" keeps the clips (Unassigned content); the separate
//! "Delete track and its clips" removes the track, its clips and only the assets nobody else uses, as ONE undo step that brings
//! back the exact project. Nothing else (other tracks, clips, assets, settings) is touched. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

fn asset(id: &str) -> Asset {
    Asset {
        id: id.into(),
        storage: "external".into(),
        path: format!("{id}.wav"),
        relative_path: format!("{id}.wav"),
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        channels: 2,
        raw: Obj::new(),
    }
}

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-dtc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("dtc", "Dtc");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Audio),
        Track::new(3, "Master", TrackKind::Master),
    ];
    p.assets = vec![asset("a"), asset("b"), asset("c")];
    p.clips = vec![
        Clip::new_audio(1, 1, "a", 0.0, 2.0), // only Vox uses "a"
        Clip::new_audio(2, 1, "b", 2.0, 2.0), // "b" is shared with Keys
        Clip::new_audio(3, 2, "b", 0.0, 2.0),
        Clip::new_audio(4, 2, "c", 2.0, 2.0),
    ]
    .into();
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn text(sh: &mut StudioShell) -> String {
    sh.pump(Some(Duration::ZERO));
    let mut q = sh.project().unwrap().clone();
    q.clips.sort_by_key(|c| c.id);
    yamaar_project::write_project_string(&q)
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

fn menu(sh: &mut StudioShell, row: usize) -> Vec<(String, bool)> {
    let y = 150.0 + row as f32 * 72.0 - sh.app.studio.nav.scroll_y;
    assert!(sh.app.context_click(yamaar_ui::studio::side_w() + 30.0, y));
    sh.app
        .menu_entries()
        .into_iter()
        .map(|e| (e.0, e.1))
        .collect()
}

fn pick(sh: &mut StudioShell, item: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == item)
        .unwrap_or_else(|| panic!("no entry {item}"));
    assert!(e.1);
    click(sh, (e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0));
}

#[test]
fn delete_track_and_its_clips_removes_only_its_own_data_and_undo_restores_the_exact_project() {
    let mut sh = shell("exact");
    let before = text(&mut sh);
    let entries = menu(&mut sh, 0);
    assert!(entries.iter().any(|e| e.0 == "Delete track" && e.1));
    assert!(entries
        .iter()
        .any(|e| e.0 == "Delete track and its clips" && e.1));
    pick(&mut sh, "Delete track and its clips");
    let p = sh.project().unwrap().clone();
    assert_eq!(p.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(
        p.clips.iter().map(|c| c.id).collect::<Vec<_>>(),
        [3, 4],
        "Keys' clips stay"
    );
    let assets: Vec<_> = p.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        assets,
        ["b", "c"],
        "only the asset no other clip used goes; the shared one stays"
    );
    assert!(sh.app.undo());
    assert_eq!(
        text(&mut sh),
        before,
        "one undo step returns the exact project"
    );
    assert!(sh.app.redo());
    assert_eq!(sh.project().unwrap().clips.len(), 2);
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before);
}

#[test]
fn plain_delete_track_still_keeps_every_clip_and_a_track_without_clips_has_no_clip_deleting_entry()
{
    let mut sh = shell("plain");
    let before = text(&mut sh);
    menu(&mut sh, 0);
    pick(&mut sh, "Delete track");
    let p = sh.project().unwrap().clone();
    assert_eq!(p.clips.len(), 4, "the clips are kept as Unassigned content");
    assert_eq!(p.assets.len(), 3, "and so are their assets");
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before);
    // a track with no clips
    sh.app.edit_project(|p| p.clips.retain(|c| c.track_id != 1));
    let entries = menu(&mut sh, 0);
    assert!(
        !entries.iter().any(|e| e.0 == "Delete track and its clips"),
        "nothing to delete with it"
    );
}
