//! An older project whose lanes are muted or soloed (ADR-0032): Studio shows no lane, so it says that clips are silenced and
//! offers one undoable command to switch that off. AUTOMATED through the real shell; no audio device is opened.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{lanes, Project};
use yamaar_ui::appmenu::cmd;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/studio-only");

fn open(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-lane-note-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.yamaarproject");
    std::fs::copy(format!("{FIXTURES}/{name}.yamaarproject"), &path).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh
}

fn pick(sh: &mut StudioShell) {
    sh.app.menu_command(cmd::EDIT_CLEAR_LANE_MUTE);
    sh.pump(Some(Duration::ZERO));
}

fn headers(p: &Project) -> Vec<(i64, bool, bool)> {
    p.beat_lab_lanes
        .iter()
        .map(|l| (l.lane, l.mute, l.solo))
        .collect()
}

#[test]
fn a_muted_or_soloed_lane_is_announced_cleared_undone_and_saved() {
    for name in ["lanes-muted", "lanes-soloed", "lanes-rack-inserts"] {
        let mut sh = open(name);
        assert!(sh.app.studio.lane_silence, "{name}");
        let before = sh.project().unwrap().clone();
        let silenced = |p: &Project| {
            p.clips
                .iter()
                .filter(|c| lanes::clip_silenced_by_lane(p, c))
                .count()
        };
        assert!(silenced(&before) > 0, "{name}");

        pick(&mut sh);
        let after = sh.project().unwrap().clone();
        assert!(!sh.app.studio.lane_silence, "{name}");
        assert_eq!(silenced(&after), 0, "{name}");
        assert_eq!(after.clips, before.clips, "{name}: no clip changes");
        assert_eq!(after.beat_lab_lanes.len(), before.beat_lab_lanes.len());

        assert!(sh.app.undo());
        sh.pump(Some(Duration::ZERO));
        assert!(sh.app.studio.lane_silence, "{name}");
        assert_eq!(headers(sh.project().unwrap()), headers(&before), "{name}");
        assert!(sh.app.redo());
        sh.pump(Some(Duration::ZERO));
        assert!(!sh.app.studio.lane_silence, "{name}");

        let saved = yamaar_project::read_project_str(&yamaar_project::write_project_string(
            sh.project().unwrap(),
        ))
        .unwrap();
        assert!(!lanes::any_mute_or_solo(&saved), "{name}");
        assert_eq!(saved.clips.len(), before.clips.len(), "{name}");
    }
}

#[test]
fn a_project_without_lane_silence_shows_nothing_and_the_command_changes_nothing() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let dir = std::env::temp_dir().join(format!("yamaar-lane-none-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plain.yamaarproject");
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    assert!(!sh.app.studio.lane_silence);
    let before = sh.project().unwrap().clone();
    pick(&mut sh);
    assert_eq!(*sh.project().unwrap(), before);
    assert!(!sh.app.undo());
}
