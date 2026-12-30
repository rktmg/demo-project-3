//! Linked Copy and Make Unique through the real shell (right-click menu of a pattern clip), held against the project manager's
//! commands on the same starting project (ADR-0007 differential), with undo, redo, save and load. AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::{ProjectCommand, ProjectManager};
use yamaar_model::ids::ClipId;
use yamaar_model::{ClipKind, Project};

struct Rig {
    sh: StudioShell,
    path: std::path::PathBuf,
}

fn rig() -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-patlink-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p: Project = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh, path }
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn p(&mut self) -> Project {
        self.pump();
        self.sh.project().unwrap().clone()
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    /// Right-click clip `id` and pick menu item `item`.
    fn menu(&mut self, id: i64, item: u32) {
        let (x, y) = self
            .sh
            .app
            .clip_screen_center(id)
            .expect("the clip is drawn");
        assert!(self.sh.app.context_click(x, y), "the clip has a menu");
        let items = self
            .sh
            .app
            .insert_menu_items()
            .expect("the clip menu is open");
        let (_, _, r) = items
            .iter()
            .find(|(i, _, _)| *i == item)
            .cloned()
            .expect("the item is listed");
        self.click(r.x + r.w * 0.5, r.y + r.h * 0.5);
    }
}

fn first_pattern_clip(p: &Project) -> i64 {
    p.clips
        .iter()
        .find(|c| c.kind == ClipKind::Pattern)
        .expect("the template has a pattern clip")
        .id
}

fn pid(c: &yamaar_model::Clip) -> i64 {
    yamaar_model::patterns::pattern_of(c).unwrap_or(0)
}

/// (id, name, steps) of every pattern in the project's rack.
fn patterns(p: &Project) -> Vec<(i64, String, i64)> {
    p.raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("patterns"))
        .and_then(|v| v.as_arr())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.as_obj())
        .map(|o| {
            (
                o.get("id").map_or(0.0, |v| v.f64_or(0.0)) as i64,
                o.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                o.get("steps").map_or(0.0, |v| v.f64_or(0.0)) as i64,
            )
        })
        .collect()
}

/// (track, start, length, pattern) of the pattern clips, sorted: ids may differ between the two implementations.
fn shape(p: &Project) -> Vec<(i64, i64, i64, i64)> {
    let mut v: Vec<_> = p
        .clips
        .iter()
        .filter(|c| c.kind == ClipKind::Pattern)
        .map(|c| {
            (
                c.track_id,
                (c.start * 1000.0).round() as i64,
                (c.length * 1000.0).round() as i64,
                pid(c),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn linked_copy_matches_the_manager_shares_the_pattern_and_undoes() {
    let mut r = rig();
    let start = r.p();
    let id = first_pattern_clip(&start);
    let mut m = ProjectManager::new(start.clone());
    m.apply(ProjectCommand::LinkedCopy {
        clip: ClipId::new(id),
    })
    .unwrap();

    r.sh.app.clear_history();
    r.menu(id, 20);
    assert_eq!(
        r.sh.app.manager.as_ref().unwrap().depth(),
        1,
        "ONE undo step"
    );
    assert_eq!(r.sh.app.manager.as_ref().unwrap().unnamed_steps(), 0);
    let now = r.p();
    assert_eq!(shape(&now), shape(m.project()), "clips == the manager's");
    assert_eq!(patterns(&now), patterns(m.project()), "no pattern was made");
    assert_eq!(patterns(&now), patterns(&start));
    assert_eq!(now.clips.len(), start.clips.len() + 1);
    assert!(r.sh.app.undo());
    assert_eq!(shape(&r.p()), shape(&start));
    assert!(r.sh.app.redo());
    assert_eq!(shape(&r.p()), shape(m.project()));
}

#[test]
fn make_unique_matches_the_manager_clones_for_the_selected_clip_only_and_survives_save() {
    let mut r = rig();
    let start = r.p();
    let id = first_pattern_clip(&start);
    let old = pid(start.clips.iter().find(|c| c.id == id).unwrap());
    let others_before = start
        .clips
        .iter()
        .filter(|c| c.id != id && pid(c) == old)
        .count();
    let mut m = ProjectManager::new(start.clone());
    m.apply(ProjectCommand::MakeUnique {
        clip: ClipId::new(id),
    })
    .unwrap();

    r.sh.app.clear_history();
    r.menu(id, 21);
    assert_eq!(
        r.sh.app.manager.as_ref().unwrap().depth(),
        1,
        "ONE undo step"
    );
    assert_eq!(r.sh.app.manager.as_ref().unwrap().unnamed_steps(), 0);
    let now = r.p();
    assert_eq!(
        patterns(&now),
        patterns(m.project()),
        "patterns == the manager's"
    );
    assert_eq!(shape(&now), shape(m.project()), "clips == the manager's");
    assert_eq!(patterns(&now).len(), patterns(&start).len() + 1);
    let mine = now.clips.iter().find(|c| c.id == id).unwrap();
    assert_ne!(pid(mine), old, "the clip has its own pattern now");
    assert_eq!(
        now.clips
            .iter()
            .filter(|c| c.id != id && pid(c) == old)
            .count(),
        others_before,
        "every other clip still plays the original"
    );
    assert!(r.sh.app.undo());
    let back = r.p();
    assert_eq!(
        patterns(&back),
        patterns(&start),
        "undo takes the clone away"
    );
    assert_eq!(shape(&back), shape(&start));
    assert!(r.sh.app.redo());
    r.pump();
    r.sh.app.save_requested = true;
    r.pump();
    let path = r.path.to_str().unwrap().to_string();
    r.sh.load_project(&path, false).unwrap();
    r.pump();
    let loaded = r.p();
    assert_eq!(patterns(&loaded), patterns(m.project()), "saved and loaded");
    assert_eq!(shape(&loaded), shape(m.project()));
}
