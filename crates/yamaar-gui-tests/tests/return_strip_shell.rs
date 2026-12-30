//! #12: a Return track's mixer strip says "Sends" where a track has its input, shows no record arm, and a normal track keeps
//! its input box. AUTOMATED headless test.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{Project, Track, TrackKind};

#[test]
fn a_return_strip_has_no_input_box_and_no_arm() {
    let dir = std::env::temp_dir().join(format!("yamaar-retstrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("ret", "Ret");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let vox = strips.iter().find(|s| s.name == "Vox").unwrap();
    let ret = strips.iter().find(|s| s.name == "Return A").unwrap();
    assert_ne!(vox.in_text, "Sends");
    assert_eq!(ret.in_text, "Sends");
    assert!(!ret.show_arm && !ret.armed);
}
