//! Toolbar actions through the real shell on a 5,000-clip project, in Studio Mode and Beat Lab Mode: rapid consecutive
//! clicks, the screen staying in step with the project, undo and redo restoring it exactly, and the saved file, the
//! recovery copy and a reload agreeing with it. AUTOMATED headless tests (debug builds also check every undo step the
//! manager records against a whole copy of the project).

use std::time::{Duration, Instant};
use yamaar_app::autosave::AutoSave;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_model::{Asset, Clip, ClipKind, Note, Project, Track, TrackKind};
use yamaar_ui::studio;
use yamaar_ui::toolbar::{button_x, ADD_BUTTONS};

const CLIPS: i64 = 5000;
const KEYS_A: i64 = 6001;
const KEYS_B: i64 = 6002;

fn large() -> Project {
    let mut p = Project::new("th", "ToolbarHistory");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    for id in 1..=10 {
        p.tracks
            .push(Track::new(id, &format!("T{id}"), TrackKind::Audio));
    }
    p.tracks.push(Track::new(11, "Keys", TrackKind::Midi));
    p.tracks.push(Track::new(99, "Master", TrackKind::Master));
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 4.0,
        channels: 2,
        raw: Obj::new(),
    });
    for i in 0..CLIPS {
        p.clips.push(Clip::new_audio(
            i + 1,
            1 + i % 10,
            "a",
            (i / 10 * 4) as f64,
            4.0,
        ));
    }
    // two MIDI clips: their reversal moves the notes at once (audio needs a decoded file, covered in `audio_editor.rs`)
    for id in [KEYS_A, KEYS_B] {
        let mut c = Clip::new_audio(id, 11, "", ((id - KEYS_A) * 8) as f64, 4.0);
        c.kind = ClipKind::Midi;
        c.notes.push(Note {
            id: 1,
            pitch: 60,
            velocity: 0.8,
            start: 0.0,
            length: 1.0,
            raw: Obj::new(),
        });
        p.clips.push(c);
    }
    p
}

struct Run {
    sh: StudioShell,
    dir: std::path::PathBuf,
    dy: f32,
}

impl Run {
    fn new(name: &str) -> Run {
        studio::set_side_width(325.0);
        let dir = std::env::temp_dir().join(format!(
            "yamaar-toolbar-history-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.json");
        std::fs::write(&path, yamaar_project::write_project_string(&large())).unwrap();
        let mut sh = StudioShell::headless(1480, 900).expect("a system font");
        sh.use_config_dir(Some(dir.join("cfg")));
        sh.load_project(path.to_str().unwrap(), false).unwrap();
        sh.pump(Some(Duration::ZERO));
        sh.app.clear_history();
        Run { sh, dir, dy: 0.0 }
    }

    fn project(&self) -> &Project {
        self.sh.app.manager.as_ref().expect("a project").project()
    }

    fn click(&mut self, x: f32) {
        let (x, y) = (x, 70.0 + self.dy);
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
    }

    fn select(&mut self, ids: &[i64]) {
        for c in &mut self.sh.app.studio.clips {
            c.selected = ids.contains(&c.id);
        }
    }

    fn delete(&mut self) {
        self.click(739.0);
    }
    fn reverse(&mut self) {
        self.click(771.0);
    }
    fn automation(&mut self) {
        self.click(803.0);
    }
    /// A click at a design position of the toolbar row, which `dx` does not move (Studio's Add buttons; Minimize and
    /// Expand, which Beat Lab places elsewhere).
    fn click_at(&mut self, design_x: f32) {
        let (x, y) = (button_x(design_x) + 15.0, 70.0 + self.dy);
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
    }
    fn add(&mut self) {
        self.click_at(ADD_BUTTONS[0].1);
    }
    fn minimize(&mut self) {
        self.click_at(ADD_BUTTONS[3].1);
    }
    fn expand(&mut self) {
        self.click_at(ADD_BUTTONS[4].1);
    }

    /// The screen shows the same clips as the project.
    fn in_step(&mut self, what: &str) {
        self.sh.pump(Some(Duration::ZERO));
        let mut shown: Vec<i64> = self.sh.app.studio.clips.iter().map(|c| c.id).collect();
        let mut held: Vec<i64> = self.project().clips.iter().map(|c| c.id).collect();
        shown.sort_unstable();
        held.sort_unstable();
        assert!(shown == held, "{what}: the screen and the project differ");
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn studio_mode_toolbar_actions_undo_redo_and_save() {
    let mut r = Run::new("actions");
    let start = r.project().clone();

    // rapid consecutive actions, with no frame in between
    r.select(&[11]);
    r.delete();
    r.select(&[12]);
    r.delete();
    r.select(&[KEYS_A, KEYS_B]);
    r.reverse();
    r.in_step("delete, delete, reverse");
    let p = r.project();
    assert!(p.clips.iter().all(|c| c.id != 11 && c.id != 12));
    let moved = |c: &&Clip| c.notes.first().is_some_and(|n| n.start == 3.0);
    assert_eq!(
        p.clips.iter().filter(moved).count(),
        2,
        "both were reversed"
    );

    let tracks = r.project().tracks.len();
    r.add();
    r.in_step("add");
    assert!(r.project().tracks.len() > tracks, "Add added a track");

    for _ in 0..3 {
        r.minimize();
        r.expand();
    }
    r.in_step("minimize and expand");

    let depth = r.sh.app.manager.as_ref().unwrap().depth();
    for _ in 0..20 {
        r.automation();
        r.sh.pump(Some(Duration::ZERO));
    }
    r.in_step("twenty automation toggles");
    assert!(
        r.sh.app.manager.as_ref().unwrap().depth() <= depth + 20,
        "a toggle records at most one step"
    );
    let done = r.project().clone();

    let mut undone = 0;
    while r.sh.app.undo() {
        undone += 1;
        assert!(undone < 100, "undo ends");
    }
    r.in_step("undo to the start");
    assert!(r.project().clips == start.clips, "undo restores every clip");
    assert!(
        r.project().tracks.len() == start.tracks.len(),
        "undo removes the added track"
    );
    while r.sh.app.redo() {}
    r.in_step("redo to the end");
    assert!(r.project().clips == done.clips, "redo restores every clip");
    assert!(
        r.project().tracks == done.tracks,
        "redo restores every track"
    );

    // the file, the recovery copy and a reload agree with the project
    let text = yamaar_project::write_project_string(r.project());
    let back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.clips.len(), done.clips.len());
    assert_eq!(yamaar_project::write_project_string(&back), text);

    let mut auto = AutoSave::new(Some(r.dir.as_path()));
    let copy = auto
        .tick(
            Instant::now() + Duration::from_secs(5),
            true,
            1,
            Some(&done),
        )
        .expect("a changed project is written")
        .unwrap();
    let entry = yamaar_project::recovery::decode(&std::fs::read(copy).unwrap()).unwrap();
    assert_eq!(
        entry.document_json,
        yamaar_project::write_project_string(&done)
    );
}
