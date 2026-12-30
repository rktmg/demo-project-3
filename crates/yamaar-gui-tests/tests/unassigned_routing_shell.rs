//! Unassigned content gets an explicit destination from the Browser's Unassigned Content Area (right click): a fitting track
//! (Studio Mode) or an Insert, or stays unrouted (Master). Each choice is one undo step that returns the exact project, and
//! nothing is deleted. AUTOMATED headless tests through the real shell with real mouse events.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_gfx::Rect;
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-unr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::new("unr", "Unr");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Keys", TrackKind::Midi),
        Track::new(3, "Master", TrackKind::Master),
    ];
    p.assets = vec![Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        channels: 2,
        raw: Obj::new(),
    }];
    p.clips = vec![Clip::new_audio(7, -1, "a", 4.0, 2.0)].into(); // belongs to no track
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
    yamaar_project::write_project_string(sh.project().unwrap())
}

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
}

/// Opens Browser > Home and right-clicks the Unassigned row; returns the menu entries.
fn open_menu(sh: &mut StudioShell) -> Vec<String> {
    sh.app.studio.sidebar_page = yamaar_ui::sidebar::Page::Browser;
    let area = Rect::new(0.0, 52.0, 320.0, 824.0);
    let lay = yamaar_ui::browser::BrowserLayout::new(area, sh.app.studio.browser.open);
    if sh.app.studio.browser.open != Some(0) {
        let c = lay.chips[0];
        click(sh, c.x + 40.0, c.y + 10.0);
    }
    let k = sh
        .app
        .studio
        .browser
        .rows
        .iter()
        .position(|r| r.kind == "unassigned")
        .expect("the Unassigned row is listed");
    let lay = yamaar_ui::browser::BrowserLayout::new(area, Some(0));
    let l = lay.list.unwrap();
    let y = l.y + k as f32 * yamaar_ui::browser::ROW_H - sh.app.studio.browser.scroll
        + yamaar_ui::browser::ROW_H * 0.5;
    assert!(sh.app.context_click(l.x + 60.0, y));
    sh.app.menu_entries().into_iter().map(|e| e.0).collect()
}

fn pick(sh: &mut StudioShell, item: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == item)
        .unwrap_or_else(|| panic!("no entry {item}"));
    assert!(e.1, "{item} disabled");
    click(sh, e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0);
}

#[test]
fn an_unassigned_clip_can_be_given_a_fitting_track_from_its_menu_with_one_exact_undo() {
    let mut sh = shell("assign");
    let before = text(&mut sh);
    let entries = open_menu(&mut sh);
    assert!(
        entries.contains(&"Assign to track: Vox".to_string()),
        "{entries:?}"
    );
    assert!(
        !entries.iter().any(|e| e == "Assign to track: Keys"),
        "an audio clip does not go on a MIDI track"
    );
    pick(&mut sh, "Assign to track: Vox");
    let p = sh.project().unwrap().clone();
    assert_eq!(p.clips.iter().find(|c| c.id == 7).unwrap().track_id, 1);
    assert_eq!(p.clips.len(), 1, "nothing was deleted");
    assert!(sh.app.undo());
    assert_eq!(text(&mut sh), before, "one undo returns the exact project");
    assert!(sh.app.redo());
    assert_eq!(sh.project().unwrap().clips[0].track_id, 1);
}

#[test]
fn an_unassigned_clip_can_be_routed_to_an_insert_from_its_menu_and_stays_unassigned() {
    let mut sh = shell("insert");
    let before = text(&mut sh);
    let entries = open_menu(&mut sh);
    assert!(
        entries.iter().any(|e| e == "Route to: Master (no Insert)"),
        "{entries:?}"
    );
    let new = entries
        .iter()
        .find(|e| e.starts_with("Route to: new Insert"))
        .cloned()
        .expect("a new Insert can be chosen");
    pick(&mut sh, &new);
    let c = sh.project().unwrap().clips[0].clone();
    assert_eq!(c.track_id, -1, "routing an Insert does not give it a track");
    assert!(c.insert_index > 0, "it is routed to an Insert");
    assert!(sh.app.undo());
    assert_eq!(
        text(&mut sh),
        before,
        "undo returns the exact project (Insert and routing)"
    );
}
